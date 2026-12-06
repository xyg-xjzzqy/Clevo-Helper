use crate::hw::HwService;
use crate::models::{PowerMode, TelemetryData};
use std::sync::Arc;

#[derive(Debug, Clone)]
pub struct AutoModeOptions {
    pub quiet_enter_score: f64,
    pub quiet_exit_score: f64,
    pub performance_enter_score: f64,
    pub performance_exit_score: f64,
    pub battery_saving_enter_score: f64,
    pub battery_saving_exit_score: f64,
    pub cpu_thermal_limit_c: u8,
    pub gpu_thermal_limit_c: u8,
    pub up_switch_samples: u32,
    pub down_switch_samples: u32,
    pub thermal_switch_samples: u32,
    pub min_samples_between_switches: u32,
}

impl Default for AutoModeOptions {
    fn default() -> Self {
        Self {
            quiet_enter_score: 25.0,
            quiet_exit_score: 35.0,
            performance_enter_score: 68.0,
            performance_exit_score: 56.0,
            battery_saving_enter_score: 40.0,
            battery_saving_exit_score: 50.0,
            cpu_thermal_limit_c: 90,
            gpu_thermal_limit_c: 82,
            up_switch_samples: 3,
            down_switch_samples: 8,
            thermal_switch_samples: 2,
            min_samples_between_switches: 10,
        }
    }
}

pub struct AutoModeController {
    hw: Arc<dyn HwService>,
    options: AutoModeOptions,
    enabled: bool,
    effective_mode: PowerMode,
    candidate: Option<PowerMode>,
    candidate_count: u32,
    samples_since_switch: u32,
    pub last_power_index: f64,
    pub last_cpu_load_percent: f64,
    pub last_error: Option<String>,
}

impl AutoModeController {
    pub fn new(hw: Arc<dyn HwService>, options: AutoModeOptions) -> Self {
        let effective_mode = hw.get_power_mode();
        Self {
            hw,
            options,
            enabled: false,
            effective_mode,
            candidate: None,
            candidate_count: 0,
            samples_since_switch: 0,
            last_power_index: 0.0,
            last_cpu_load_percent: 0.0,
            last_error: None,
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn effective_mode(&self) -> PowerMode {
        self.effective_mode
    }

    pub fn enable(&mut self) {
        self.enabled = true;
        self.effective_mode = self.hw.get_power_mode();
        self.candidate = None;
        self.candidate_count = 0;
        self.samples_since_switch = 0;
        self.last_error = None;
    }

    pub fn disable(&mut self) {
        self.enabled = false;
        self.candidate = None;
        self.candidate_count = 0;
    }

    pub fn observe(
        &mut self,
        telemetry: &TelemetryData,
        cpu_load_percent: f64,
        on_battery: bool,
    ) -> PowerMode {
        if !self.enabled {
            return self.effective_mode;
        }

        self.samples_since_switch = self.samples_since_switch.saturating_add(1).min(1_000_000);
        self.last_cpu_load_percent = cpu_load_percent.clamp(0.0, 100.0);
        self.last_power_index = compute_power_index(telemetry, self.last_cpu_load_percent);

        let thermal = self.is_thermal_override(telemetry);
        let target = self.decide_target(self.last_power_index, on_battery, thermal);

        if target == self.effective_mode {
            self.candidate = None;
            self.candidate_count = 0;
            return self.effective_mode;
        }

        if self.candidate != Some(target) {
            self.candidate = Some(target);
            self.candidate_count = 1;
        } else {
            self.candidate_count += 1;
        }

        let required = if thermal {
            self.options.thermal_switch_samples
        } else if target.rank() > self.effective_mode.rank() {
            self.options.up_switch_samples
        } else {
            self.options.down_switch_samples
        };

        let cooldown_elapsed =
            thermal || self.samples_since_switch >= self.options.min_samples_between_switches;

        if self.candidate_count >= required && cooldown_elapsed {
            match self.hw.set_power_mode(target) {
                Ok(()) => {
                    self.effective_mode = target;
                    self.last_error = None;
                }
                Err(e) => {
                    self.last_error = Some(e.message);
                }
            }
            self.candidate = None;
            self.candidate_count = 0;
            self.samples_since_switch = 0;
        }

        self.effective_mode
    }

    fn is_thermal_override(&self, telemetry: &TelemetryData) -> bool {
        telemetry.cpu_temp_c >= self.options.cpu_thermal_limit_c
            || (telemetry.is_gpu_active && telemetry.gpu_temp_c >= self.options.gpu_thermal_limit_c)
    }

    fn decide_target(&self, index: f64, on_battery: bool, thermal: bool) -> PowerMode {
        if thermal {
            return PowerMode::Performance;
        }
        if on_battery {
            if self.effective_mode == PowerMode::PowerSaving {
                return if index < self.options.battery_saving_exit_score {
                    PowerMode::PowerSaving
                } else {
                    PowerMode::Entertainment
                };
            }
            if self.effective_mode == PowerMode::Performance
                && index >= self.options.performance_exit_score
            {
                return PowerMode::Performance;
            }
            return if index < self.options.battery_saving_enter_score {
                PowerMode::PowerSaving
            } else {
                PowerMode::Entertainment
            };
        }

        match self.effective_mode {
            PowerMode::Quiet => {
                if index <= self.options.quiet_exit_score {
                    PowerMode::Quiet
                } else if index >= self.options.performance_enter_score {
                    PowerMode::Performance
                } else {
                    PowerMode::Entertainment
                }
            }
            PowerMode::Performance => {
                if index >= self.options.performance_exit_score {
                    PowerMode::Performance
                } else if index <= self.options.quiet_enter_score {
                    PowerMode::Quiet
                } else {
                    PowerMode::Entertainment
                }
            }
            _ => {
                if index <= self.options.quiet_enter_score {
                    PowerMode::Quiet
                } else if index >= self.options.performance_enter_score {
                    PowerMode::Performance
                } else {
                    PowerMode::Entertainment
                }
            }
        }
    }
}

pub fn compute_power_index(telemetry: &TelemetryData, cpu_load_percent: f64) -> f64 {
    let cpu_norm = ((f64::from(telemetry.cpu_temp_c) - 45.0) / 45.0 * 100.0).clamp(0.0, 100.0);
    let gpu_norm = if telemetry.is_gpu_active {
        ((f64::from(telemetry.gpu_temp_c) - 45.0) / 38.0 * 100.0).clamp(0.0, 100.0)
    } else {
        0.0
    };

    let max_t = cpu_norm.max(gpu_norm);
    let min_t = cpu_norm.min(gpu_norm);
    let thermal_stress = max_t * 0.70 + min_t * 0.30;

    let mut effective_load = cpu_load_percent.clamp(0.0, 100.0);
    if telemetry.is_gpu_active && telemetry.gpu_temp_c >= 60 {
        let gpu_floor =
            ((f64::from(telemetry.gpu_temp_c) - 55.0) / 25.0 * 65.0).clamp(0.0, 65.0);
        effective_load = effective_load.max(gpu_floor);
    }

    (effective_load * 0.40 + thermal_stress * 0.60).clamp(0.0, 100.0)
}
