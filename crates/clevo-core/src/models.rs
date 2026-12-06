use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum PowerMode {
    Quiet = 0,
    PowerSaving = 1,
    Performance = 2,
    Entertainment = 3,
}

impl PowerMode {
    pub const ALL: [PowerMode; 4] = [
        PowerMode::Quiet,
        PowerMode::PowerSaving,
        PowerMode::Performance,
        PowerMode::Entertainment,
    ];

    pub fn from_byte(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Quiet),
            1 => Some(Self::PowerSaving),
            2 => Some(Self::Performance),
            3 => Some(Self::Entertainment),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Quiet => "安静",
            Self::PowerSaving => "省电",
            Self::Performance => "性能",
            Self::Entertainment => "娱乐",
        }
    }

    pub fn rank(self) -> u8 {
        match self {
            Self::PowerSaving => 0,
            Self::Quiet => 1,
            Self::Entertainment => 2,
            Self::Performance => 3,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum FanMode {
    Auto = 0,
    Maximum = 1,
    Silent = 2,
    MaxQ = 3,
    Custom = 4,
    Noiseless = 5,
}

impl FanMode {
    pub const UI_MODES: [FanMode; 4] = [
        FanMode::Auto,
        FanMode::Maximum,
        FanMode::Silent,
        FanMode::Noiseless,
    ];

    pub fn from_byte(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Auto),
            1 => Some(Self::Maximum),
            2 => Some(Self::Silent),
            3 => Some(Self::MaxQ),
            4 => Some(Self::Custom),
            5 => Some(Self::Noiseless),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "自动",
            Self::Maximum => "最大",
            Self::Silent => "静音",
            Self::MaxQ => "Max-Q",
            Self::Custom => "自定义",
            Self::Noiseless => "无噪",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TelemetryData {
    pub cpu_temp_c: u8,
    pub gpu_temp_c: u8,
    pub is_gpu_active: bool,
    pub fan1_rpm: u32,
    pub fan2_rpm: u32,
    pub fan1_duty_percent: u8,
    pub fan2_duty_percent: u8,
    pub fan1_duty_raw: u8,
    pub fan2_duty_raw: u8,
    pub fan1_raw_tach: u16,
    pub fan2_raw_tach: u16,
    pub raw_gpu_temp_c: u8,
    pub fan3_rpm: u32,
    pub fan3_duty_percent: u8,
    pub gpu2_temp_c: u8,
    pub sys_temp_c: u8,
}

impl Default for TelemetryData {
    fn default() -> Self {
        Self {
            cpu_temp_c: 0,
            gpu_temp_c: 0,
            is_gpu_active: false,
            fan1_rpm: 0,
            fan2_rpm: 0,
            fan1_duty_percent: 0,
            fan2_duty_percent: 0,
            fan1_duty_raw: 0,
            fan2_duty_raw: 0,
            fan1_raw_tach: 0,
            fan2_raw_tach: 0,
            raw_gpu_temp_c: 0,
            fan3_rpm: 0,
            fan3_duty_percent: 0,
            gpu2_temp_c: 0,
            sys_temp_c: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct HardwareCapabilities {
    pub keyboard_type: u8,
    pub has_keyboard_backlight: bool,
    pub supports_rgb_keyboard: bool,
    pub supports_per_key_rgb: bool,
    pub is_fanless: bool,
    pub supports_fan_control: bool,
    pub supports_fan_offset: bool,
}

impl Default for HardwareCapabilities {
    fn default() -> Self {
        Self {
            keyboard_type: 0xFF,
            has_keyboard_backlight: true,
            supports_rgb_keyboard: true,
            supports_per_key_rgb: false,
            is_fanless: false,
            supports_fan_control: true,
            supports_fan_offset: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RgbColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl RgbColor {
    pub const BLUE: Self = Self {
        r: 0,
        g: 120,
        b: 255,
    };
    pub const WHITE: Self = Self {
        r: 255,
        g: 255,
        b: 255,
    };
    pub const RED: Self = Self {
        r: 255,
        g: 48,
        b: 48,
    };
    pub const GREEN: Self = Self {
        r: 34,
        g: 197,
        b: 94,
    };
    pub const CYAN: Self = Self {
        r: 6,
        g: 182,
        b: 212,
    };
    pub const PURPLE: Self = Self {
        r: 168,
        g: 85,
        b: 247,
    };
    pub const AMBER: Self = Self {
        r: 245,
        g: 158,
        b: 11,
    };

    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum KeyboardZone {
    All,
    Left,
    Mid,
    Right,
    Lightbar,
    Logo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum RgbEffectMode {
    Static = 0,
    Random = 1,
    Breath = 2,
    Cycle = 3,
    Wave = 4,
    Dance = 5,
    Tempo = 6,
    Flash = 7,
}

impl RgbEffectMode {
    pub const UI_MODES: [RgbEffectMode; 5] = [
        RgbEffectMode::Static,
        RgbEffectMode::Breath,
        RgbEffectMode::Cycle,
        RgbEffectMode::Wave,
        RgbEffectMode::Flash,
    ];

    pub fn from_byte(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Static),
            1 => Some(Self::Random),
            2 => Some(Self::Breath),
            3 => Some(Self::Cycle),
            4 => Some(Self::Wave),
            5 => Some(Self::Dance),
            6 => Some(Self::Tempo),
            7 => Some(Self::Flash),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Static => "常亮",
            Self::Random => "随机",
            Self::Breath => "呼吸",
            Self::Cycle => "循环",
            Self::Wave => "波浪",
            Self::Dance => "律动",
            Self::Tempo => "节奏",
            Self::Flash => "闪烁",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyboardLightingState {
    pub brightness: u8,
    pub is_powered: bool,
    pub mode: RgbEffectMode,
    pub speed: u8,
    pub sleep_timeout_seconds: i32,
    pub left_color: RgbColor,
    pub middle_color: RgbColor,
    pub right_color: RgbColor,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct BatteryChargeLimit {
    pub supported: bool,
    pub enabled: bool,
    pub start_pct: u8,
    pub stop_pct: u8,
    pub start_options: Vec<u8>,
    pub stop_options: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct KeyboardHwSettings {
    pub fn_lock_supported: bool,
    pub fn_lock: bool,
    pub win_disable_supported: bool,
    pub win_disabled: bool,
    pub win_fn_swap_supported: bool,
    pub win_fn_swapped: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum GpuMuxMode {
    IntegratedOnly = 1,
    DiscreteOnly = 2,
    MsHybrid = 3,
    Dynamic = 4,
}

impl GpuMuxMode {
    pub fn from_byte(v: u8) -> Option<Self> {
        match v {
            1 => Some(Self::IntegratedOnly),
            2 => Some(Self::DiscreteOnly),
            3 => Some(Self::MsHybrid),
            4 => Some(Self::Dynamic),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::IntegratedOnly => "仅核显",
            Self::DiscreteOnly => "独显直连",
            Self::MsHybrid => "混合输出",
            Self::Dynamic => "动态切换",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GpuMuxState {
    pub current: Option<GpuMuxMode>,
    /// Support bitmap reported by the EC: bit `mode - 1` is set when that mode
    /// can be selected.  A hybrid-capable board answering `0b0000_0110` therefore
    /// supports `DiscreteOnly` (bit 1) and `MsHybrid` (bit 2).
    pub supported_mask: u8,
}

impl GpuMuxState {
    pub fn supports(self, mode: GpuMuxMode) -> bool {
        self.supported_mask & (1u8 << (mode as u8 - 1)) != 0
    }
}

/// The two package power limits the EC is currently enforcing, in milliwatts.
///
/// `Buffer(18)` reports them at offsets 8 and 12 (`PL1`, `PL2`).  They are read
/// only: the wall itself is written by the EC firmware from its own profile
/// table, so the panel shows what is enforced instead of pretending to own it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PowerLimits {
    pub pl1_mw: u32,
    pub pl2_mw: u32,
}

impl PowerLimits {
    /// A zero pair means the firmware did not report a wall (desktop EC, or the
    /// buffer came back empty), which is different from "0 W".
    pub fn is_meaningful(self) -> bool {
        self.pl1_mw > 0 || self.pl2_mw > 0
    }

    pub fn label(self) -> String {
        if !self.is_meaningful() {
            return String::new();
        }
        let w = |mw: u32| {
            let watts = mw as f32 / 1000.0;
            if (watts - watts.round()).abs() < 0.05 {
                format!("{} W", watts.round() as u32)
            } else {
                format!("{watts:.1} W")
            }
        };
        if self.pl2_mw > 0 {
            format!("{} / {}", w(self.pl1_mw), w(self.pl2_mw))
        } else {
            w(self.pl1_mw)
        }
    }
}

impl Default for KeyboardLightingState {
    fn default() -> Self {
        Self {
            brightness: 4,
            is_powered: true,
            mode: RgbEffectMode::Static,
            speed: 5,
            sleep_timeout_seconds: 30,
            left_color: RgbColor::BLUE,
            middle_color: RgbColor::BLUE,
            right_color: RgbColor::BLUE,
        }
    }
}

#[derive(Debug, Clone)]
pub struct HwError {
    pub message: String,
}

impl HwError {
    pub fn new(msg: impl Into<String>) -> Self {
        Self {
            message: msg.into(),
        }
    }
}

impl fmt::Display for HwError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for HwError {}

/// The OEM's fan curve, as (温度 ℃, 占空比 %) points in ascending temperature
/// order. Five points is what the OEM editor shows by default.
pub const DEFAULT_FAN_CURVE: [(u8, u8); 5] = [(35, 28), (50, 40), (65, 55), (78, 78), (90, 100)];

/// Sort, clamp and de-duplicate a curve so a dragged point can never produce a
/// curve that runs backwards in temperature (which would make interpolation
/// depend on point order instead of on the temperature).
pub fn normalize_fan_curve(points: &[(u8, u8)]) -> Vec<(u8, u8)> {
    let mut out: Vec<(u8, u8)> = points
        .iter()
        .map(|&(temp, duty)| (temp.clamp(20, 100), duty.min(100)))
        .collect();
    out.sort_by_key(|&(temp, _)| temp);
    out.dedup_by_key(|p| p.0);
    out
}

/// Duty for a temperature, linearly interpolated between the curve's points.
/// Below the first point and above the last one the nearest duty is held, which
/// is what the OEM curve does at its ends.
pub fn curve_duty(points: &[(u8, u8)], temp_c: u8) -> u8 {
    let points = normalize_fan_curve(points);
    let Some(&first) = points.first() else {
        return 0;
    };
    let Some(&last) = points.last() else {
        return first.1;
    };
    let temp = f32::from(temp_c);
    if temp <= f32::from(first.0) {
        return first.1;
    }
    if temp >= f32::from(last.0) {
        return last.1;
    }
    for pair in points.windows(2) {
        let (t0, d0) = (f32::from(pair[0].0), f32::from(pair[0].1));
        let (t1, d1) = (f32::from(pair[1].0), f32::from(pair[1].1));
        if temp >= t0 && temp <= t1 {
            let span = (t1 - t0).max(1.0);
            let ratio = (temp - t0) / span;
            let duty = d0 + (d1 - d0) * ratio;
            return duty.round().clamp(0.0, 100.0) as u8;
        }
    }
    last.1
}
