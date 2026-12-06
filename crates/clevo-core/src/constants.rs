//! Authoritative constants for Clevo InsydeDCHU FFI, WMI ACPI commands,
//! and AppSettings NVRAM layout.

pub const CMD_FAN_TELEMETRY: i32 = 12;
pub const CMD_HW_CAPABILITIES: i32 = 13;
pub const CMD_FAN_DUTY_TARGET: i32 = 22;
pub const CMD_SET_WHITE_LED_KB: i32 = 39;
pub const CMD_GET_WHITE_LED_KB: i32 = 61;
pub const CMD_GET_SUPPORT_FEATURE: i32 = 70;
pub const CMD_ENERGY_STAR: i32 = 79;
pub const CMD_WMI_FAN_OFFSET_CAP: i32 = 96;
pub const CMD_FAN_CONTROL_ALT: i32 = 98;
pub const CMD_KB_LED: i32 = 103;
pub const CMD_SYS_CONTROL: i32 = 121;
pub const CMD_BIOS_SPECIAL_FEATURE: i32 = 122;

// Command 121 SubCommands
pub const SUB_FAN_MODE: u8 = 1;
pub const SUB_FAN_OFFSET: u8 = 14; // 0x0E
pub const SUB_SLEEP_TIMER: u8 = 24; // 0x18
pub const SUB_POWER_MODE: u8 = 25; // 0x19
pub const SUB_FAN_SCHEDULE: u8 = 40; // 0x28
pub const SUB_ANTI_DUST: u8 = 41; // 0x29
/// 电源插拔通知：2 = 接上电源，3 = 拔掉电源（原厂 FnKey 用同一组值）。
pub const SUB_ACDC_NOTIFY: u8 = 44; // 0x2C

// Buffer and Math Constants
pub const BUFFER_SIZE_256: usize = 256;
/// 传给 DCHU 驱动的缓冲一律按这个大小分配：驱动不看调用方给的长度，
/// 自己按内部块大小整块读写（256 字节的缓冲实测会被写穿）。
pub const DRIVER_SCRATCH_SIZE: usize = 4096;
pub const MINIMUM_TELEMETRY_BUFFER_SIZE: usize = 24;
pub const GPU_STANDBY_TEMP_THRESHOLD: u8 = 20;
pub const RPM_FORMULA_CONSTANT: f64 = 2_156_250.0;

pub mod app_settings {
    #[inline]
    pub const fn page(key: i32) -> i32 {
        key / 256
    }

    #[inline]
    pub const fn offset(key: i32) -> i32 {
        key % 256
    }

    // Page 1: Power & System Settings
    pub const POWER_MODE: i32 = 257;
    pub const DTT_STATUS: i32 = 288;

    // Page 2: Keyboard & RGB Lighting
    pub const KB_TYPE: i32 = 516;
    pub const OVERRIDE_BOOT_EFFECT: i32 = 519;
    pub const LED_KB_APP_LAUNCH: i32 = 520;
    pub const KB_EFFECT: i32 = 544;
    pub const KB_STATIC_STATUS: i32 = 545;
    pub const KB_SPEED: i32 = 546;
    pub const KB_BRIGHTNESS: i32 = 547;
    pub const KB_SLEEP_TIMER_TRIGGER: i32 = 548;
    pub const KB_SLEEP_TIMER_HOUR: i32 = 549;
    pub const KB_SLEEP_TIMER_MINUTE: i32 = 550;
    pub const KB_SLEEP_TIMER_SECOND: i32 = 551;
    pub const KB_POWER_STATUS: i32 = 592;
    pub const KB_ALL_COLOR: i32 = 593;
    pub const KB_LEFT_COLOR: i32 = 597;
    pub const KB_MID_COLOR: i32 = 601;
    pub const KB_RIGHT_COLOR: i32 = 605;

    // Page 4: Fan & Thermal Settings
    pub const FAN_MODE: i32 = 1029;
    pub const FAN_OFFSET: i32 = 1031;
    pub const TURBO_FAN_STATUS: i32 = 1032;
    pub const NOISELESS_FAN_STATUS: i32 = 1033;

    // Per-PowerMode Saved Fan Profiles
    pub const FAN_MODE_QUIET: i32 = 1094;
    pub const FAN_MODE_POWER_SAVING: i32 = 1095;
    pub const FAN_MODE_PERFORMANCE: i32 = 1096;
    pub const FAN_MODE_ENTERTAINMENT: i32 = 1097;

    pub const FAN_OFFSET_QUIET: i32 = 1098;
    pub const FAN_OFFSET_POWER_SAVING: i32 = 1099;
    pub const FAN_OFFSET_PERFORMANCE: i32 = 1100;
    pub const FAN_OFFSET_ENTERTAINMENT: i32 = 1101;
}

pub mod rgb {
    pub const ZONE_LEFT: u8 = 0xF0;
    pub const ZONE_MID: u8 = 0xF1;
    pub const ZONE_RIGHT: u8 = 0xF2;
    pub const ZONE_LIGHTBAR: u8 = 0xF3;
    pub const ZONE_LOGO: u8 = 0xF6;

    pub const BRIGHTNESS_PREFIX: u32 = 0xF400_0000;
    pub const BRIGHTNESS_STEPS: [u8; 5] = [0, 47, 95, 143, 191];

    pub const MASTER_POWER_PREFIX: u32 = 0xE000_0000;
    pub const MASTER_POWER_SUBFLAG: u32 = 7;
    pub const MASTER_POWER_BIT_ENABLE: u32 = 12;
    pub const MASTER_POWER_BIT_LOGO: u32 = 13;
    pub const MASTER_POWER_BIT_LIGHTBAR: u32 = 15;
    pub const MASTER_POWER_BIT_LEFT: u32 = 16;
    pub const MASTER_POWER_BIT_MID: u32 = 17;
    pub const MASTER_POWER_BIT_RIGHT: u32 = 18;

    pub const EFFECT_RANDOM: u32 = 0x7000_0000;
    pub const EFFECT_BREATH: u32 = 0x1002_A000;
    pub const EFFECT_CYCLE: u32 = 0x3301_0000;
    pub const EFFECT_WAVE: u32 = 0xB000_0000;
    pub const EFFECT_DANCE: u32 = 0x8000_0000;
    pub const EFFECT_TEMPO: u32 = 0x9000_0000;
    pub const EFFECT_FLASH: u32 = 0xA000_0000;

    pub const SLEEP_TIMER_PREFIX: u32 = 0x1800_0000;
    pub const SLEEP_TIMER_ENABLE_FLAG: u8 = 0xFF;
    pub const SLEEP_TIMER_DISABLE_FLAG: u8 = 0x00;
    pub const MIN_SLEEP_TIMEOUT_SECONDS: i32 = 5;

    pub const BLUE_SCALE_FACTOR: f64 = 200.0 / 255.0;
}
