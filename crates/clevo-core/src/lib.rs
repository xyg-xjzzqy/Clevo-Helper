pub mod auto_mode;
pub mod autostart;
pub mod capabilities;
pub mod colorprofile;
pub mod constants;
pub mod diag;
pub mod display;
pub mod fnkeys;
pub mod hw;
pub mod models;
pub mod native;
pub mod oem_ipc;
pub mod oem_service;
pub mod power;
pub mod privacy;
pub mod rgb;
pub mod sysinfo;
pub mod telemetry;
pub mod wmi_fallback;

/// 核心库的日志出口。默认什么都不做；应用启动时装一个 sink 就能把这些行
/// 落到自己的启动日志里（`crate::startup_log`），不引入日志框架。
type LogSink = std::sync::Mutex<Option<Box<dyn Fn(&str) + Send + Sync>>>;
static LOG_SINK: std::sync::OnceLock<LogSink> = std::sync::OnceLock::new();

pub fn set_log_sink(sink: impl Fn(&str) + Send + Sync + 'static) {
    let slot = LOG_SINK.get_or_init(|| std::sync::Mutex::new(None));
    if let Ok(mut guard) = slot.lock() {
        *guard = Some(Box::new(sink));
    }
}

pub fn log_line(message: &str) {
    let Some(slot) = LOG_SINK.get() else {
        return;
    };
    if let Ok(guard) = slot.lock()
        && let Some(sink) = guard.as_ref()
    {
        sink(message);
    }
}

pub use auto_mode::{AutoModeController, AutoModeOptions};
pub use colorprofile::{available_profiles, current_profile, set_profile};
pub use diag::{HardwareDiagnostics, TransportKind, collect_system_board_info};
pub use display::{
    apply_gamma, monitor_timeout_minutes, query_refresh_rates, set_blue_light_filter,
    set_monitor_timeout, set_refresh_rate, set_system_dark_mode, system_dark_mode,
};
pub use fnkeys::{FnEvent, ListenerState};
pub use hw::{
    ClevoHwService, HwService, MockHwService, create_hw_service, create_hw_service_with_diag,
};
pub use models::{
    BatteryChargeLimit, DEFAULT_FAN_CURVE, FanMode, GpuMuxMode, GpuMuxState, HardwareCapabilities,
    HwError, KeyboardHwSettings, KeyboardLightingState, KeyboardZone, PowerLimits, PowerMode,
    RgbColor, RgbEffectMode, TelemetryData, curve_duty, normalize_fan_curve,
};
pub use native::{DchuNative, DchuTransport};
pub use power::{
    BatteryHealth, BoostMode, CpuLimits, CpuTuning, EPP_CHOICES, EVERY_DAY, EnergyWindow,
    PerfProfile, PowerPlan, active_plan, epp_label, minute_label, now_local, profile_for,
    read_battery_health, read_cpu_limits, read_cpu_tuning, set_boost_mode, set_cpu_epp,
    set_cpu_limits, set_plan,
};
pub use privacy::{camera_allowed, set_camera_allowed};
pub use sysinfo::{
    BatteryDay, BatteryDraw, BatteryHistory, BatterySample, CpuInfo, DiskInfo, GpuInfo, GpuLoad,
    GpuStatus, MemoryModule, VolumeInfo, WirelessAdapter, WirelessKind, airplane_mode,
    battery_draw, battery_history, cpu_info, disks, display_brightness, gb_label, gpu_load,
    memory_modules, mhz_label, nvidia_status, parse_battery_history, parse_nvidia_status,
    set_display_brightness, set_wireless_enabled, video_controllers, volumes, watts,
    wireless_adapters,
};
pub use telemetry::{
    CpuLoadSampler, PowerStatusSnapshot, SystemMetrics, parse_package_12, query_system_metrics,
    query_system_power_state,
};
