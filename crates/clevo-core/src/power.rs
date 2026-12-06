//! Windows power plan and battery-health helpers.
//!
//! The OEM panel exposes two things here that our EC layer cannot provide:
//! switching the Windows power scheme from inside the panel, and the battery
//! report (design capacity, full charge capacity, cycle count).  Both are
//! read/nanny-friendly: the scheme switch goes through `powercfg /setactive`
//! and the report is parsed from `powercfg /batteryreport /xml`.

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum PowerPlan {
    PowerSaver,
    Balanced,
    HighPerformance,
}

impl PowerPlan {
    /// GUIDs are fixed by Windows and identical on every machine.
    pub const fn guid(self) -> &'static str {
        match self {
            Self::PowerSaver => "a1841308-3541-4fab-bc81-f71556f20b4a",
            Self::Balanced => "381b4222-f694-41f0-9685-ff5bb260df2e",
            Self::HighPerformance => "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::PowerSaver => "节能",
            Self::Balanced => "平衡",
            Self::HighPerformance => "高性能",
        }
    }

    pub const ALL: [Self; 3] = [Self::PowerSaver, Self::Balanced, Self::HighPerformance];

    pub fn from_guid(text: &str) -> Option<Self> {
        let needle = text.trim().to_ascii_lowercase();
        Self::ALL.into_iter().find(|p| p.guid() == needle)
    }
}

/// 一个星期里所有天的掩码（周一 = 位 0）。
pub const EVERY_DAY: u8 = 0b0111_1111;

/// 「Energy Save」的时间窗口：在指定日期的指定时段里把 Windows 电源计划
/// 切成节能，退出时段后还原。原厂是把这套做成计划任务 + 电源计划切换，
/// 这里做成常驻进程内的判定，省掉一个后台任务。
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct EnergyWindow {
    /// 位 0 = 周一 … 位 6 = 周日。
    pub days: u8,
    /// 起点（当日分钟数）。
    pub start_min: u16,
    /// 终点；小于起点表示跨夜（例如 22:00–08:00）。
    pub end_min: u16,
}

impl Default for EnergyWindow {
    fn default() -> Self {
        Self {
            days: EVERY_DAY,
            start_min: 9 * 60,
            end_min: 18 * 60,
        }
    }
}

impl EnergyWindow {
    /// `weekday` 用 0 = 周一 … 6 = 周日；`now_min` 为当日分钟数。
    pub const fn covers(&self, weekday: u8, now_min: u16) -> bool {
        if self.start_min == self.end_min || weekday > 6 {
            return false;
        }
        let today = self.days & (1 << weekday) != 0;
        if self.start_min < self.end_min {
            return today && now_min >= self.start_min && now_min < self.end_min;
        }
        // 跨夜：今天从 start 到午夜，或昨天开始的那一段到今天 end。
        if today && now_min >= self.start_min {
            return true;
        }
        let yesterday = (weekday + 6) % 7;
        self.days & (1 << yesterday) != 0 && now_min < self.end_min
    }

    pub const fn day_on(&self, weekday: u8) -> bool {
        weekday <= 6 && self.days & (1 << weekday) != 0
    }

    pub fn describe(&self) -> String {
        let names = ["一", "二", "三", "四", "五", "六", "日"];
        let days: Vec<&str> = (0..7u8)
            .filter(|d| self.day_on(*d))
            .map(|d| names[d as usize])
            .collect();
        let day_text = if days.is_empty() {
            "未选日期".to_string()
        } else if days.len() == 7 {
            "每天".to_string()
        } else {
            format!("周{}", days.join("、"))
        };
        format!(
            "{} {}–{}",
            day_text,
            minute_label(self.start_min),
            minute_label(self.end_min)
        )
    }
}

/// `9:05` 这样的短时间，给界面和提示用。
pub fn minute_label(minute: u16) -> String {
    let m = minute % (24 * 60);
    format!("{:02}:{:02}", m / 60, m % 60)
}

#[cfg(windows)]
mod energy_impl {
    /// 本地时间：返回 (0=周一 … 6=周日, 当日分钟数)。
    pub fn now_local() -> (u8, u16) {
        use windows_sys::Win32::Foundation::SYSTEMTIME;
        use windows_sys::Win32::System::SystemInformation::GetLocalTime;

        unsafe {
            let mut st: SYSTEMTIME = std::mem::zeroed();
            GetLocalTime(&mut st);
            // SYSTEMTIME.wDayOfWeek: 0 = 周日 … 6 = 周六，换成 0 = 周一。
            let weekday = ((st.wDayOfWeek + 6) % 7) as u8;
            let minute = u16::from(st.wHour) * 60 + u16::from(st.wMinute);
            (weekday, minute)
        }
    }
}

#[cfg(not(windows))]
mod energy_impl {
    pub fn now_local() -> (u8, u16) {
        (0, 0)
    }
}

pub use energy_impl::now_local;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct BatteryHealth {
    /// Design capacity in mWh as reported by the battery report.
    pub design_mwh: u32,
    /// Last full-charge capacity in mWh; below design means the cells aged.
    pub full_mwh: u32,
    /// Charge cycles, when the battery exposes a counter.
    pub cycle_count: Option<u32>,
}

impl BatteryHealth {
    /// Health as a percentage of the design capacity, clamped to 0..=100.
    pub fn health_percent(self) -> u8 {
        if self.design_mwh == 0 {
            return 0;
        }
        let pct = (u64::from(self.full_mwh) * 100 / u64::from(self.design_mwh)) as u32;
        pct.min(100) as u8
    }

    pub fn is_meaningful(self) -> bool {
        self.design_mwh > 0 && self.full_mwh > 0
    }
}

/// 处理器电源管理的两个真旋钮：最小 / 最大处理器状态（百分比）。
/// 100% 表示不限制；调低上限就是原厂「频率限制 / 功耗墙」的实际效果。
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CpuLimits {
    pub min_pct: u32,
    pub max_pct: u32,
}

impl Default for CpuLimits {
    fn default() -> Self {
        Self {
            min_pct: 5,
            max_pct: 100,
        }
    }
}

impl CpuLimits {
    /// 下限最低 5%（Windows 允许 0，但 0 会让机器在电池上几乎不跑），
    /// 并且下限不能高于上限。
    pub const fn clamp(min_pct: u32, max_pct: u32) -> Self {
        let max_pct = if max_pct > 100 {
            100
        } else if max_pct < 5 {
            5
        } else {
            max_pct
        };
        let min_pct = if min_pct < 5 {
            5
        } else if min_pct > max_pct {
            max_pct
        } else {
            min_pct
        };
        Self { min_pct, max_pct }
    }

    pub const fn is_default(self) -> bool {
        self.min_pct == 5 && self.max_pct == 100
    }

    /// 「5% – 60%」这样的短标签。
    pub fn label(self) -> String {
        format!("{}% – {}%", self.min_pct, self.max_pct)
    }
}

/// 处理器性能提升模式（Windows 的 `PERFBOOSTMODE`，原厂面板里的「涡轮模式 /
/// 动态加速」就是它在 BIOS 侧的对应物）。0 = 完全关掉睿频，这是唯一能真正
/// 限制功耗墙的官方旋钮；其余档位只在激进程度上不同。
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum BoostMode {
    Disabled,
    Enabled,
    Aggressive,
    Efficient,
    EfficientAggressive,
    AggressiveGuaranteed,
    EfficientAggressiveGuaranteed,
}

impl BoostMode {
    pub const fn value(self) -> u8 {
        match self {
            Self::Disabled => 0,
            Self::Enabled => 1,
            Self::Aggressive => 2,
            Self::Efficient => 3,
            Self::EfficientAggressive => 4,
            Self::AggressiveGuaranteed => 5,
            Self::EfficientAggressiveGuaranteed => 6,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Disabled => "关闭",
            Self::Enabled => "开启",
            Self::Aggressive => "高性能",
            Self::Efficient => "高效率",
            Self::EfficientAggressive => "高效高性能",
            Self::AggressiveGuaranteed => "积极有保障",
            Self::EfficientAggressiveGuaranteed => "高效积极有保障",
        }
    }

    /// 面板上给五个档位；5/6 是「有保障」变体，只在检测到当前值时显示。
    pub const UI: [Self; 5] = [
        Self::Disabled,
        Self::Enabled,
        Self::Aggressive,
        Self::Efficient,
        Self::EfficientAggressive,
    ];

    pub fn from_value(value: u32) -> Option<Self> {
        Some(match value {
            0 => Self::Disabled,
            1 => Self::Enabled,
            2 => Self::Aggressive,
            3 => Self::Efficient,
            4 => Self::EfficientAggressive,
            5 => Self::AggressiveGuaranteed,
            6 => Self::EfficientAggressiveGuaranteed,
            _ => return None,
        })
    }

    /// 关掉睿频会掉一大截性能，界面用危险色提醒。
    pub const fn limits_turbo(self) -> bool {
        matches!(self, Self::Disabled)
    }
}

/// 处理器能效偏好（`PERFEPP`）：0 最偏性能、100 最偏省电。
/// 它和「频率上限」是两件事——上限削减峰值，EPP 决定调度器多愿意往上冲。
pub const EPP_CHOICES: [u32; 5] = [0, 25, 50, 75, 100];

pub const fn epp_label(pct: u32) -> &'static str {
    match pct {
        0 => "性能优先",
        1..=24 => "偏性能",
        25..=49 => "偏性能",
        50..=74 => "偏均衡",
        75..=99 => "偏省电",
        _ => "省电优先",
    }
}

/// 原厂「性能模式」不只是给 EC 发一条命令：四档背后各对应一套 Windows 侧策略
/// （电源方案 + 处理器频率上限 + 睿频档位）。这里把那张表固定下来，面板在切换模式时
/// 一次性下发，避免「EC 已经切性能了，Windows 还在省电方案」这种半截状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PerfProfile {
    pub plan: PowerPlan,
    pub max_pct: u32,
    pub boost: BoostMode,
}

/// 四档模式对应的 Windows 侧策略。
///
/// 取舍：安静档要「听不见」，所以压上限但不关睿频（短时突发仍然可用）；
/// 省电档是电池档，直接关睿频换续航；娱乐/性能档放开上限，
/// 性能档用「高性能」方案 + 高性能睿频，娱乐档留在平衡方案。
pub const fn profile_for(mode: crate::models::PowerMode) -> PerfProfile {
    use crate::models::PowerMode;
    match mode {
        PowerMode::Quiet => PerfProfile {
            plan: PowerPlan::PowerSaver,
            max_pct: 65,
            boost: BoostMode::Efficient,
        },
        PowerMode::PowerSaving => PerfProfile {
            plan: PowerPlan::PowerSaver,
            max_pct: 50,
            boost: BoostMode::Disabled,
        },
        PowerMode::Entertainment => PerfProfile {
            plan: PowerPlan::Balanced,
            max_pct: 100,
            boost: BoostMode::Enabled,
        },
        PowerMode::Performance => PerfProfile {
            plan: PowerPlan::HighPerformance,
            max_pct: 100,
            boost: BoostMode::Aggressive,
        },
    }
}

impl PerfProfile {
    /// 一行摘要，用来做 toast / OSD 的副标题。
    pub fn describe(self) -> String {
        format!(
            "{} · 上限 {}% · 睿频 {}",
            self.plan.label(),
            self.max_pct,
            self.boost.label()
        )
    }
}

/// 处理器调度的两个真值：睿频档位 + 能效偏好。
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CpuTuning {
    pub boost: BoostMode,
    pub epp: u32,
}

impl Default for CpuTuning {
    fn default() -> Self {
        Self {
            boost: BoostMode::Enabled,
            epp: 0,
        }
    }
}

impl CpuTuning {
    pub fn label(self) -> String {
        format!("{} · {}", self.boost.label(), epp_label(self.epp))
    }
}

#[cfg(windows)]
mod win_impl {
    use super::{BatteryHealth, BoostMode, CpuLimits, CpuTuning, PowerPlan};
    use crate::models::HwError;
    use std::os::windows::process::CommandExt;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    /// 处理器子组与两个「处理器状态」设置的 GUID。
    const SUB_PROCESSOR: &str = "54533251-82be-4824-96c1-47b60b740d00";
    const PROCTHROTTLE_MIN: &str = "893dee8e-2bef-41e0-89c6-b55d0929964c";
    const PROCTHROTTLE_MAX: &str = "bc5038f7-23e0-4960-96da-33abaf5935ec";
    /// 处理器性能提升模式（`PERFBOOSTMODE`）。
    const PERFBOOSTMODE: &str = "be337238-0d82-4146-a960-4f3749d470c7";
    /// 处理器能效偏好（`PERFEPP`）。
    const PERFEPP: &str = "36687f9e-e3a5-4dbf-b1dc-15eb381c6863";

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// Reads `HKLM\SYSTEM\CurrentControlSet\Control\Power\User\PowerSchemes`.
    fn active_scheme_guid() -> Option<String> {
        use windows_sys::Win32::System::Registry::{
            HKEY, HKEY_LOCAL_MACHINE, KEY_READ, RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
        };

        let mut hkey: HKEY = std::ptr::null_mut();
        let sub = wide(r"SYSTEM\CurrentControlSet\Control\Power\User\PowerSchemes");
        let rc = unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, sub.as_ptr(), 0, KEY_READ, &mut hkey) };
        if rc != 0 || hkey.is_null() {
            return None;
        }
        let name = wide("ActivePowerScheme");
        let mut buf = [0u16; 128];
        let mut bytes = (buf.len() * 2) as u32;
        let mut kind = 0u32;
        let qrc = unsafe {
            RegQueryValueExW(
                hkey,
                name.as_ptr(),
                std::ptr::null(),
                &mut kind,
                buf.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        unsafe { RegCloseKey(hkey) };
        if qrc != 0 {
            return None;
        }
        let len = (bytes as usize / 2).min(buf.len());
        Some(
            String::from_utf16_lossy(&buf[..len])
                .trim_end_matches('\0')
                .to_string(),
        )
    }

    pub fn active_plan() -> Option<PowerPlan> {
        active_scheme_guid()
            .as_deref()
            .and_then(PowerPlan::from_guid)
    }

    pub fn set_plan(plan: PowerPlan) -> Result<(), HwError> {
        let status = std::process::Command::new("powercfg")
            .args(["/setactive", plan.guid()])
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .map_err(|e| HwError::new(format!("无法调用 powercfg：{e}")))?;
        if status.success() {
            Ok(())
        } else {
            Err(HwError::new(format!(
                "切换电源计划失败（powercfg 退出码 {:?}）",
                status.code()
            )))
        }
    }

    fn tag_value<'a>(xml: &'a str, tag: &str) -> Option<&'a str> {
        let open = format!("<{tag}>");
        let start = xml.find(&open)? + open.len();
        let rest = &xml[start..];
        let end = rest.find('<')?;
        Some(&rest[..end])
    }

    /// Runs `powercfg /batteryreport /xml` into a temp file and parses the three
    /// numbers the OEM battery page shows.  Returns None when the machine has no
    /// battery or the report cannot be produced.
    pub fn read_battery_health() -> Option<BatteryHealth> {
        let path = std::env::temp_dir().join("clevo-helper-battery.xml");
        let _ = std::fs::remove_file(&path);
        let status = std::process::Command::new("powercfg")
            .args(["/batteryreport", "/xml", "/output"])
            .arg(&path)
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .ok()?;
        if !status.success() {
            return None;
        }
        let xml = std::fs::read_to_string(&path).ok()?;
        let _ = std::fs::remove_file(&path);

        let design = tag_value(&xml, "DesignCapacity")
            .and_then(|v| v.trim().parse::<u32>().ok())
            .unwrap_or(0);
        let full = tag_value(&xml, "FullChargeCapacity")
            .and_then(|v| v.trim().parse::<u32>().ok())
            .unwrap_or(0);
        let cycles = tag_value(&xml, "CycleCount").and_then(|v| v.trim().parse::<u32>().ok());
        let health = BatteryHealth {
            design_mwh: design,
            full_mwh: full,
            cycle_count: cycles,
        };
        health.is_meaningful().then_some(health)
    }

    pub(super) fn hex_values(text: &str) -> Vec<u32> {
        let mut out = Vec::new();
        for line in text.lines() {
            let Some(pos) = line.find("0x") else {
                continue;
            };
            let hex: String = line[pos + 2..]
                .chars()
                .take_while(|c| c.is_ascii_hexdigit())
                .collect();
            if let Ok(v) = u32::from_str_radix(&hex, 16) {
                out.push(v);
            }
        }
        out
    }

    /// `powercfg /q` 的字段顺序是固定的：[最小可能, 最大可能, 增量, 交流, 直流]，
    /// 因此取最后两个就是当前生效值——不依赖本地化文案（GBK 输出用 UTF-8 读会乱码）。
    fn query_setting(guid: &str) -> Option<(u32, u32)> {
        let output = std::process::Command::new("powercfg")
            .args(["/q", "scheme_current", SUB_PROCESSOR, guid])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .ok()?;
        let text = String::from_utf8_lossy(&output.stdout);
        let values = hex_values(&text);
        let last = *values.last()?;
        let prev = if values.len() >= 2 {
            values[values.len() - 2]
        } else {
            last
        };
        Some((prev, last))
    }

    /// 读当前电源方案里的处理器状态上下限（交流侧，面板只在插电场景给建议）。
    pub fn read_cpu_limits() -> Option<CpuLimits> {
        let (min_pct, _) = query_setting(PROCTHROTTLE_MIN)?;
        let (max_pct, _) = query_setting(PROCTHROTTLE_MAX)?;
        Some(CpuLimits::clamp(min_pct, max_pct))
    }

    /// 交流与直流一起写，策略跟着走；写完立刻 `/setactive scheme_current`
    /// 让新值生效（不改这一句的话要等下次切换方案）。
    pub fn set_cpu_limits(limits: CpuLimits) -> Result<CpuLimits, HwError> {
        let limits = CpuLimits::clamp(limits.min_pct, limits.max_pct);
        for (guid, pct) in [
            (PROCTHROTTLE_MIN, limits.min_pct),
            (PROCTHROTTLE_MAX, limits.max_pct),
        ] {
            let value = pct.to_string();
            for flag in ["/setacvalueindex", "/setdcvalueindex"] {
                let status = std::process::Command::new("powercfg")
                    .args([flag, "scheme_current", SUB_PROCESSOR, guid, &value])
                    .creation_flags(CREATE_NO_WINDOW)
                    .status()
                    .map_err(|e| HwError::new(format!("无法调用 powercfg：{e}")))?;
                if !status.success() {
                    return Err(HwError::new(format!(
                        "写入处理器状态失败（powercfg 退出码 {:?}）",
                        status.code()
                    )));
                }
            }
        }
        let status = std::process::Command::new("powercfg")
            .args(["/setactive", "scheme_current"])
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .map_err(|e| HwError::new(format!("无法调用 powercfg：{e}")))?;
        if !status.success() {
            return Err(HwError::new("处理器状态已写入，但让方案重新生效时失败"));
        }
        Ok(limits)
    }

    /// 直接读注册表里的方案设定值：`powercfg /q` 对隐藏设置要加 `/qh`，
    /// 而且中文是 GBK 输出，位置解析容易错；注册表是同样一份数据，没有编码问题。
    /// 方案没显式写过这一项时（睿频在多数机器上就是这种）退回 `/qh` 的输出。
    fn read_scheme_value(setting: &str) -> Option<u32> {
        read_scheme_registry_value(setting).or_else(|| query_hidden_setting(setting))
    }

    /// 隐藏设置只能从 `powercfg /qh` 读到；候选档位行是 `000`/`001`（无 0x 前缀），
    /// 只有「当前交流/直流电源设置索引」两行带 `0x`，所以取带 0x 的值即可。
    fn query_hidden_setting(setting: &str) -> Option<u32> {
        let output = std::process::Command::new("powercfg")
            .args(["/qh", "scheme_current", SUB_PROCESSOR, setting])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .ok()?;
        let text = String::from_utf8_lossy(&output.stdout);
        let values = hex_values(&text);
        let last = *values.last()?;
        if last > 0x100 {
            // 这不是索引值，说明输出格式和预期不同，宁可不显示也不要写错档位。
            return None;
        }
        Some(last)
    }

    fn read_scheme_registry_value(setting: &str) -> Option<u32> {
        use windows_sys::Win32::System::Registry::{
            HKEY, HKEY_LOCAL_MACHINE, KEY_READ, RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
        };

        let scheme = active_scheme_guid()?;
        let path = format!(
            r"SYSTEM\CurrentControlSet\Control\Power\User\PowerSchemes\{scheme}\{SUB_PROCESSOR}\{setting}"
        );
        let sub = wide(&path);
        let mut hkey: HKEY = std::ptr::null_mut();
        let rc = unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, sub.as_ptr(), 0, KEY_READ, &mut hkey) };
        if rc != 0 || hkey.is_null() {
            return None;
        }
        let name = wide("ACSettingIndex");
        let mut value: u32 = 0;
        let mut bytes = std::mem::size_of::<u32>() as u32;
        let mut kind = 0u32;
        let qrc = unsafe {
            RegQueryValueExW(
                hkey,
                name.as_ptr(),
                std::ptr::null(),
                &mut kind,
                (&mut value as *mut u32).cast(),
                &mut bytes,
            )
        };
        unsafe { RegCloseKey(hkey) };
        (qrc == 0).then_some(value)
    }

    /// 交流与直流一起写，再让当前方案重新生效。
    fn write_scheme_value(setting: &str, value: u32) -> Result<(), HwError> {
        let text = value.to_string();
        for flag in ["/setacvalueindex", "/setdcvalueindex"] {
            let status = std::process::Command::new("powercfg")
                .args([flag, "scheme_current", SUB_PROCESSOR, setting, &text])
                .creation_flags(CREATE_NO_WINDOW)
                .status()
                .map_err(|e| HwError::new(format!("无法调用 powercfg：{e}")))?;
            if !status.success() {
                return Err(HwError::new(format!(
                    "写入处理器设置失败（powercfg 退出码 {:?}）",
                    status.code()
                )));
            }
        }
        let status = std::process::Command::new("powercfg")
            .args(["/setactive", "scheme_current"])
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .map_err(|e| HwError::new(format!("无法调用 powercfg：{e}")))?;
        if !status.success() {
            return Err(HwError::new("设置已写入，但让方案重新生效时失败"));
        }
        Ok(())
    }

    /// 读睿频档位与能效偏好；两样都读不到才算失败（不同机型暴露的设置不一样）。
    pub fn read_cpu_tuning() -> Option<CpuTuning> {
        let boost = read_scheme_value(PERFBOOSTMODE).and_then(BoostMode::from_value);
        let epp = read_scheme_value(PERFEPP).map(|v| v.min(100));
        if boost.is_none() && epp.is_none() {
            return None;
        }
        let fallback = CpuTuning::default();
        Some(CpuTuning {
            boost: boost.unwrap_or(fallback.boost),
            epp: epp.unwrap_or(fallback.epp),
        })
    }

    pub fn set_boost_mode(mode: BoostMode) -> Result<CpuTuning, HwError> {
        write_scheme_value(PERFBOOSTMODE, u32::from(mode.value()))?;
        Ok(read_cpu_tuning().unwrap_or(CpuTuning {
            boost: mode,
            epp: 0,
        }))
    }

    pub fn set_cpu_epp(pct: u32) -> Result<CpuTuning, HwError> {
        let pct = pct.min(100);
        write_scheme_value(PERFEPP, pct)?;
        Ok(read_cpu_tuning().unwrap_or(CpuTuning {
            boost: BoostMode::Enabled,
            epp: pct,
        }))
    }
}

#[cfg(not(windows))]
mod win_impl {
    use super::{BatteryHealth, BoostMode, CpuLimits, CpuTuning, PowerPlan};
    use crate::models::HwError;

    pub fn active_plan() -> Option<PowerPlan> {
        Some(PowerPlan::Balanced)
    }

    pub fn set_plan(_plan: PowerPlan) -> Result<(), HwError> {
        Ok(())
    }

    pub fn read_battery_health() -> Option<BatteryHealth> {
        None
    }

    pub fn read_cpu_limits() -> Option<CpuLimits> {
        None
    }

    pub fn set_cpu_limits(limits: CpuLimits) -> Result<CpuLimits, HwError> {
        Ok(CpuLimits::clamp(limits.min_pct, limits.max_pct))
    }

    pub fn read_cpu_tuning() -> Option<CpuTuning> {
        None
    }

    pub fn set_boost_mode(mode: BoostMode) -> Result<CpuTuning, HwError> {
        Ok(CpuTuning {
            boost: mode,
            epp: 0,
        })
    }

    pub fn set_cpu_epp(pct: u32) -> Result<CpuTuning, HwError> {
        Ok(CpuTuning {
            boost: BoostMode::Enabled,
            epp: pct.min(100),
        })
    }
}

pub use win_impl::{
    active_plan, read_battery_health, read_cpu_limits, read_cpu_tuning, set_boost_mode,
    set_cpu_epp, set_cpu_limits, set_plan,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(windows)]
    fn the_effective_index_is_the_last_hex_pair() {
        use super::win_impl::hex_values;
        // 真实输出顺序是 [最小可能, 最大可能, 增量, 交流, 直流]；取前两个会读出 0。
        // 用 UTF-8 读 GBK 输出时中文是乱码，所以只能靠位置，不能靠文案。
        let sample = "      最小可能的设置: 0x00000000\n\
                      最大可能的设置: 0x00000064\n\
                      可能的设置增量: 0x00000001\n\
                    当前交流电源设置索引: 0x00000064\n\
                    当前直流电源设置索引: 0x00000005\n";
        assert_eq!(hex_values(sample), vec![0, 100, 1, 100, 5]);
        let tail = hex_values(sample);
        assert_eq!((tail[tail.len() - 2], tail[tail.len() - 1]), (100, 5));
        assert!(hex_values("nothing here").is_empty());
    }

    #[test]
    fn cpu_limits_never_invert_and_keep_a_floor() {
        assert_eq!(
            CpuLimits::clamp(0, 250),
            CpuLimits {
                min_pct: 5,
                max_pct: 100
            }
        );
        assert_eq!(
            CpuLimits::clamp(80, 60),
            CpuLimits {
                min_pct: 60,
                max_pct: 60
            }
        );
        assert_eq!(
            CpuLimits::clamp(5, 60),
            CpuLimits {
                min_pct: 5,
                max_pct: 60
            }
        );
        assert!(CpuLimits::default().is_default());
        assert!(
            !CpuLimits {
                min_pct: 5,
                max_pct: 60
            }
            .is_default()
        );
        assert_eq!(
            CpuLimits {
                min_pct: 5,
                max_pct: 60
            }
            .label(),
            "5% – 60%"
        );
    }

    #[test]
    fn each_power_mode_maps_to_one_windows_side_profile() {
        use crate::models::PowerMode;
        let quiet = profile_for(PowerMode::Quiet);
        assert_eq!(quiet.plan, PowerPlan::PowerSaver);
        assert_eq!(quiet.max_pct, 65);
        assert_eq!(quiet.boost, BoostMode::Efficient);

        let saving = profile_for(PowerMode::PowerSaving);
        assert_eq!(saving.plan, PowerPlan::PowerSaver);
        assert_eq!(saving.max_pct, 50);
        assert!(saving.boost.limits_turbo(), "省电档要关睿频才是真的省电");

        let entertainment = profile_for(PowerMode::Entertainment);
        assert_eq!(entertainment.plan, PowerPlan::Balanced);
        assert_eq!(entertainment.max_pct, 100);
        assert!(!entertainment.boost.limits_turbo());

        let performance = profile_for(PowerMode::Performance);
        assert_eq!(performance.plan, PowerPlan::HighPerformance);
        assert_eq!(performance.max_pct, 100);
        assert_eq!(performance.boost, BoostMode::Aggressive);

        // 越安静的档位，上限与噪音都不该反而更高。
        assert!(quiet.max_pct >= saving.max_pct);
        assert!(performance.max_pct >= quiet.max_pct);
        assert!(quiet.describe().contains("65%"));
    }

    #[test]
    fn boost_modes_round_trip_and_only_disabled_limits_turbo() {
        for value in 0..=6u32 {
            let mode = BoostMode::from_value(value).expect("0..=6 都是合法档位");
            assert_eq!(u32::from(mode.value()), value);
            assert_eq!(mode.limits_turbo(), value == 0);
        }
        assert_eq!(BoostMode::from_value(7), None);
        assert!(BoostMode::UI.contains(&BoostMode::Disabled));
        assert!(BoostMode::UI.contains(&BoostMode::EfficientAggressive));
        assert!(!BoostMode::UI.contains(&BoostMode::AggressiveGuaranteed));
        assert_eq!(BoostMode::Disabled.label(), "关闭");
        assert_eq!(
            CpuTuning {
                boost: BoostMode::Disabled,
                epp: 75
            }
            .label(),
            "关闭 · 偏省电"
        );
    }

    #[test]
    fn epp_buckets_cover_the_whole_range() {
        assert_eq!(epp_label(0), "性能优先");
        assert_eq!(epp_label(25), "偏性能");
        assert_eq!(epp_label(50), "偏均衡");
        assert_eq!(epp_label(75), "偏省电");
        assert_eq!(epp_label(100), "省电优先");
        // 每个 0..=100 的值都要有标签，不能出现空字符串。
        for pct in 0..=100u32 {
            assert!(!epp_label(pct).is_empty(), "{pct}");
        }
        assert_eq!(CpuTuning::default().epp, 0);
    }

    #[test]
    fn plan_guids_round_trip() {
        for plan in PowerPlan::ALL {
            assert_eq!(PowerPlan::from_guid(plan.guid()), Some(plan));
        }
        assert_eq!(
            PowerPlan::from_guid(" 381B4222-F694-41F0-9685-FF5BB260DF2E "),
            Some(PowerPlan::Balanced)
        );
        assert_eq!(PowerPlan::from_guid("nope"), None);
    }

    #[test]
    fn health_percent_never_exceeds_a_hundred() {
        let fresh = BatteryHealth {
            design_mwh: 57_000,
            full_mwh: 57_000,
            cycle_count: Some(12),
        };
        assert_eq!(fresh.health_percent(), 100);
        let aged = BatteryHealth {
            design_mwh: 57_000,
            full_mwh: 47_500,
            cycle_count: None,
        };
        assert_eq!(aged.health_percent(), 83);
        let odd = BatteryHealth {
            design_mwh: 0,
            full_mwh: 10,
            cycle_count: None,
        };
        assert_eq!(odd.health_percent(), 0);
        assert!(!odd.is_meaningful());
    }

    #[test]
    fn a_daytime_window_only_covers_its_own_days() {
        // 周一到周五 09:00–18:00
        let work = EnergyWindow {
            days: 0b001_1111,
            start_min: 9 * 60,
            end_min: 18 * 60,
        };
        assert!(work.covers(0, 9 * 60));
        assert!(work.covers(4, 17 * 60 + 59));
        assert!(!work.covers(4, 18 * 60));
        assert!(!work.covers(0, 8 * 60 + 59));
        assert!(!work.covers(5, 12 * 60), "周六不在窗口里");
        assert!(!work.covers(6, 12 * 60));
    }

    #[test]
    fn an_overnight_window_carries_into_the_next_morning() {
        // 每天 22:00–08:00
        let night = EnergyWindow {
            days: EVERY_DAY,
            start_min: 22 * 60,
            end_min: 8 * 60,
        };
        assert!(night.covers(2, 23 * 60));
        assert!(night.covers(2, 7 * 60 + 59));
        assert!(!night.covers(2, 8 * 60));
        assert!(!night.covers(2, 12 * 60));
        // 只在周五开：周五 23:00 与周六 07:00 都算，周六夜里不算。
        let friday_only = EnergyWindow {
            days: 0b001_0000,
            start_min: 22 * 60,
            end_min: 8 * 60,
        };
        assert!(friday_only.covers(4, 23 * 60));
        assert!(friday_only.covers(5, 7 * 60));
        assert!(!friday_only.covers(5, 23 * 60));
    }

    #[test]
    fn an_empty_window_never_fires_and_reads_back_in_chinese() {
        let empty = EnergyWindow {
            days: EVERY_DAY,
            start_min: 600,
            end_min: 600,
        };
        assert!(!empty.covers(0, 600));
        let described = EnergyWindow {
            days: 0b001_1111,
            start_min: 9 * 60 + 30,
            end_min: 18 * 60,
        }
        .describe();
        assert!(described.contains("周"), "{described}");
        assert!(described.contains("09:30"), "{described}");
        assert!(described.contains("18:00"), "{described}");
        assert_eq!(minute_label(0), "00:00");
        assert_eq!(minute_label(24 * 60 + 5), "00:05");
    }
}
