use crate::constants;
use crate::models::{HwError, TelemetryData};
use std::sync::Mutex;

/// Parses a raw Package 12 byte buffer into structured `TelemetryData`.
pub fn parse_package_12(buffer: &[u8]) -> Result<TelemetryData, HwError> {
    if buffer.len() < constants::MINIMUM_TELEMETRY_BUFFER_SIZE {
        return Err(HwError::new(format!(
            "Buffer length {} is insufficient for Package 12 telemetry. Expected at least {} bytes.",
            buffer.len(),
            constants::MINIMUM_TELEMETRY_BUFFER_SIZE
        )));
    }

    let fan1_raw_tach = u16::from_be_bytes([buffer[2], buffer[3]]);
    let fan2_raw_tach = u16::from_be_bytes([buffer[4], buffer[5]]);

    let fan1_rpm = calculate_rpm(fan1_raw_tach);
    let fan2_rpm = calculate_rpm(fan2_raw_tach);

    let fan1_duty_raw = buffer[16];
    let fan2_duty_raw = buffer[19];
    let fan1_duty_percent = calculate_duty_percent(fan1_duty_raw);
    let fan2_duty_percent = calculate_duty_percent(fan2_duty_raw);

    let cpu_temp_c = buffer[18];

    let raw_gpu_temp_c = buffer[21];
    let (is_gpu_active, gpu_temp_c) =
        if raw_gpu_temp_c == constants::GPU_STANDBY_TEMP_THRESHOLD || raw_gpu_temp_c == 0 {
            (false, 0)
        } else {
            (true, raw_gpu_temp_c)
        };

    let (fan3_rpm, fan3_duty_percent, gpu2_temp_c) = if buffer.len() >= 25 {
        let fan3_raw_tach = u16::from_be_bytes([buffer[6], buffer[7]]);
        (
            calculate_rpm(fan3_raw_tach),
            calculate_duty_percent(buffer[22]),
            buffer[24],
        )
    } else {
        (0, 0, 0)
    };

    let sys_temp_c = if buffer.len() >= 41 { buffer[40] } else { 0 };

    Ok(TelemetryData {
        cpu_temp_c,
        gpu_temp_c,
        is_gpu_active,
        fan1_rpm,
        fan2_rpm,
        fan1_duty_percent,
        fan2_duty_percent,
        fan1_duty_raw,
        fan2_duty_raw,
        fan1_raw_tach,
        fan2_raw_tach,
        raw_gpu_temp_c,
        fan3_rpm,
        fan3_duty_percent,
        gpu2_temp_c,
        sys_temp_c,
    })
}

#[inline]
pub fn calculate_rpm(raw_tach: u16) -> u32 {
    if raw_tach == 0 {
        return 0;
    }
    (constants::RPM_FORMULA_CONSTANT / f64::from(raw_tach)).round() as u32
}

#[inline]
pub fn calculate_duty_percent(raw_duty: u8) -> u8 {
    let pct = ((f64::from(raw_duty) / 255.0) * 100.0).round() as i32;
    pct.clamp(0, 100) as u8
}

/// Dependency-free system CPU load sampler based on Win32 `GetSystemTimes` deltas.
pub struct CpuLoadSampler {
    state: Mutex<Option<(u64, u64, u64)>>,
}

impl Default for CpuLoadSampler {
    fn default() -> Self {
        Self::new()
    }
}

impl CpuLoadSampler {
    pub fn new() -> Self {
        Self {
            state: Mutex::new(None),
        }
    }

    pub fn sample(&self) -> f64 {
        #[cfg(windows)]
        {
            use windows_sys::Win32::Foundation::FILETIME;
            use windows_sys::Win32::System::Threading::GetSystemTimes;

            let mut idle = FILETIME {
                dwLowDateTime: 0,
                dwHighDateTime: 0,
            };
            let mut kernel = FILETIME {
                dwLowDateTime: 0,
                dwHighDateTime: 0,
            };
            let mut user = FILETIME {
                dwLowDateTime: 0,
                dwHighDateTime: 0,
            };

            let ok = unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) };
            if ok == 0 {
                return 0.0;
            }

            let to_u64 =
                |ft: FILETIME| ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64);
            let idle_v = to_u64(idle);
            let kernel_v = to_u64(kernel);
            let user_v = to_u64(user);

            let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            let Some((prev_idle, prev_kernel, prev_user)) = *guard else {
                *guard = Some((idle_v, kernel_v, user_v));
                return 0.0;
            };
            *guard = Some((idle_v, kernel_v, user_v));

            let idle_delta = idle_v.saturating_sub(prev_idle);
            let kernel_delta = kernel_v.saturating_sub(prev_kernel);
            let user_delta = user_v.saturating_sub(prev_user);
            let total = kernel_delta + user_delta;
            if total == 0 {
                return 0.0;
            }
            let busy = total.saturating_sub(idle_delta);
            ((busy as f64) * 100.0 / (total as f64)).clamp(0.0, 100.0)
        }
        #[cfg(not(windows))]
        {
            0.0
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct PowerStatusSnapshot {
    pub on_battery: bool,
    pub battery_percent: Option<u8>,
}

pub fn query_system_power_state() -> PowerStatusSnapshot {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
        let mut status: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
        if unsafe { GetSystemPowerStatus(&mut status) } == 0 {
            return PowerStatusSnapshot::default();
        }
        let on_battery = status.ACLineStatus == 0;
        let battery_percent = if status.BatteryLifePercent <= 100 {
            Some(status.BatteryLifePercent)
        } else {
            None
        };
        PowerStatusSnapshot {
            on_battery,
            battery_percent,
        }
    }
    #[cfg(not(windows))]
    {
        PowerStatusSnapshot::default()
    }
}

#[derive(Debug, Clone, Default)]
pub struct SystemMetrics {
    pub ram_usage_percent: f64,
    pub ram_used_gb: f64,
    pub ram_total_gb: f64,
}

pub fn query_system_metrics() -> SystemMetrics {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        let mut mem: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
        mem.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        if unsafe { GlobalMemoryStatusEx(&mut mem) } == 0 || mem.ullTotalPhys == 0 {
            return SystemMetrics::default();
        }
        let total_gb = mem.ullTotalPhys as f64 / (1024.0 * 1024.0 * 1024.0);
        let avail_gb = mem.ullAvailPhys as f64 / (1024.0 * 1024.0 * 1024.0);
        let used_gb = (total_gb - avail_gb).max(0.0);
        let usage = (used_gb / total_gb * 100.0).clamp(0.0, 100.0);
        SystemMetrics {
            ram_usage_percent: usage,
            ram_used_gb: used_gb,
            ram_total_gb: total_gb,
        }
    }
    #[cfg(not(windows))]
    {
        SystemMetrics::default()
    }
}
