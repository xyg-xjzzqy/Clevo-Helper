//! 原厂「系统监控 / 内存资讯 / 功耗监控」三页里我们能真读到的部分。
//!
//! 这些数据都走 WMI 只读查询（`root\WMI:BatteryStatus` 与
//! `root\CIMV2:Win32_PhysicalMemory`），不写任何硬件状态，所以刷新再频繁也
//! 不会把机器搞坏；代价是每次查询要建一次 COM/服务连接，因此由界面按需触发
//! 或跟着遥测每秒读一次，不做更密的轮询。

/// 电池的实时充放电信息（`root\WMI BatteryStatus`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BatteryDraw {
    /// 放电功率（mW），充电或接电待机时为 0。
    pub discharge_mw: i64,
    /// 充电功率（mW）。
    pub charge_mw: i64,
    /// 剩余容量（mWh）。
    pub remaining_mwh: i64,
    /// 电池端电压（mV）。
    pub voltage_mv: i64,
    pub discharging: bool,
    pub charging: bool,
    /// 是否接着适配器。
    pub online: bool,
}

impl BatteryDraw {
    /// 当前这一刻真正在流动的功率（mW），正数放电、负数充电。
    pub fn net_mw(self) -> i64 {
        if self.discharging {
            self.discharge_mw
        } else if self.charging {
            -self.charge_mw
        } else {
            0
        }
    }

    /// 「12.4 W 放电」这种给人看的短句。
    pub fn describe(self) -> String {
        if self.discharging {
            format!("{} 放电", watts(self.discharge_mw))
        } else if self.charging {
            format!("{} 充电", watts(self.charge_mw))
        } else if self.online {
            "已接电源，电池未充放".to_string()
        } else {
            "电池状态未知".to_string()
        }
    }
}

/// 把 mW 折成一位小数的瓦数。
///
/// 先四舍五入到 0.1 W 再格式化：直接 `{:.1}` 走的是「银行家舍入」，
/// 9.45 W 会显示成 9.4，读数看起来像丢了一位。
pub fn watts(mw: i64) -> String {
    let w = (mw as f64 / 100.0).round() / 10.0;
    format!("{w:.1} W")
}

/// 处理器信息（`root\CIMV2 Win32_Processor`）——原厂「CPU 频率 / 时序」页的主体。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CpuInfo {
    pub name: String,
    pub cores: u32,
    pub threads: u32,
    /// 标称最高频率（`MaxClockSpeed`，MHz）。
    pub max_mhz: u32,
    /// 当前频率（`CurrentClockSpeed`，MHz）。空闲时会明显低于标称值。
    pub current_mhz: u32,
    pub l2_kb: u32,
    pub l3_kb: u32,
}

impl CpuInfo {
    /// 「4 性能核 / 8 线程」这类紧凑描述；核数为 0 时返回空串。
    pub fn core_label(&self) -> String {
        if self.cores == 0 && self.threads == 0 {
            return String::new();
        }
        format!("{} 核 / {} 线程", self.cores.max(1), self.threads.max(1))
    }

    /// 当前频率与标称值的对照，例如「3.42 / 最高 4.40 GHz」；两者相同时只写一次。
    pub fn clock_label(&self) -> String {
        match (self.current_mhz, self.max_mhz) {
            (0, 0) => String::new(),
            (0, max) => format!("最高 {}", mhz_label(max)),
            (cur, 0) => mhz_label(cur),
            (cur, max) if cur.abs_diff(max) < 50 => mhz_label(cur),
            (cur, max) => format!("{} / {}", mhz_label(cur), mhz_label(max)),
        }
    }

    /// 「L3 24 · L2 9 MB」——面板右列只有约 110px，单位只写一次。
    pub fn cache_label(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if self.l3_kb > 0 {
            parts.push(format!("L3 {}", cache_size(self.l3_kb)));
        }
        if self.l2_kb > 0 {
            parts.push(format!("L2 {}", cache_size(self.l2_kb)));
        }
        if parts.is_empty() {
            return String::new();
        }
        format!("{} MB", parts.join(" · ").replace(" MB", ""))
    }
}

/// 显卡信息（`root\CIMV2 Win32_VideoController`）——原厂「GPU 资讯」条目。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GpuInfo {
    pub name: String,
    pub driver_version: String,
    /// 驱动上报的显存（`AdapterRAM`，32 位上限约 4 GB，超过就不可信）。
    pub vram_bytes: u64,
    pub current_refresh_hz: u32,
}

impl GpuInfo {
    pub fn vram_label(&self) -> String {
        if self.vram_bytes == 0 {
            return String::new();
        }
        let mb = self.vram_bytes / (1024 * 1024);
        if mb >= 1024 {
            // 4 GB 以上 `AdapterRAM` 会卡在 32 位上界，直接标出来免得误导。
            if mb >= 4095 {
                "≥ 4 GB（驱动上限）".to_string()
            } else {
                format!("{:.0} GB", mb as f64 / 1024.0)
            }
        } else {
            format!("{mb} MB")
        }
    }
}

/// 显卡实时占用：3D 引擎利用率 + 已用专用显存。
///
/// 原厂监控页有「GPU 使用率 / 显存占用」，这两项在 Windows 侧对应
/// `root\CIMV2` 的性能计数器类（`Win32_PerfFormattedData_GPUPerformanceCounters_*`），
/// 只读、不需要驱动、也不需要管理员权限。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GpuLoad {
    /// 所有 `engtype_3D` 引擎利用率之和（跨进程），夹在 0–100。
    pub usage_pct: u8,
    /// 专用显存已用字节数（取占用最多的那块适配器，也就是真正在跑的那块）。
    pub dedicated_used_bytes: u64,
}

impl GpuLoad {
    pub fn memory_label(self) -> String {
        let mb = self.dedicated_used_bytes / (1024 * 1024);
        if mb >= 1024 {
            format!("{:.1} GB", mb as f64 / 1024.0)
        } else {
            format!("{mb} MB")
        }
    }

    pub fn usage_label(self) -> String {
        format!("{}%", self.usage_pct)
    }
}

/// 独显的实时读数（原厂「GPU 资讯」里的频率与功耗）。
///
/// 走 `nvidia-smi`（系统自带，约 35–70 ms）：NVAPI 的 `NvAPI_GPU_GetPstates20`
/// 在笔记本上被驱动锁死（全尺寸×版本都回 `0xfffffff7`），命令行反而稳定。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct GpuStatus {
    /// 核心当前频率（MHz）。
    pub core_mhz: u32,
    /// 显存等效频率（MHz）。
    pub memory_mhz: u32,
    /// 核心温度（°C）。
    pub temp_c: u8,
    /// 整卡功耗（W）。
    pub power_w: f32,
}

impl GpuStatus {
    /// 「2295 / 8000 MHz」——面板右列只有约 140px。
    pub fn clock_label(self) -> String {
        if self.core_mhz == 0 && self.memory_mhz == 0 {
            return String::new();
        }
        format!("{} / {} MHz", self.core_mhz, self.memory_mhz)
    }

    pub fn power_label(self) -> String {
        if self.power_w <= 0.0 {
            return String::new();
        }
        format!("{:.1} W · {}°C", self.power_w, self.temp_c)
    }
}

/// 解析 `nvidia-smi --query-gpu=clocks.gr,clocks.mem,temperature.gpu,power.draw`
/// 的 `noheader,nounits` 输出，例如 `2295, 8000, 70, 22.62`。
pub fn parse_nvidia_status(text: &str) -> Option<GpuStatus> {
    let line = text.lines().next()?;
    let cells: Vec<&str> = line.split(',').map(str::trim).collect();
    if cells.len() < 2 {
        return None;
    }
    let read = |idx: usize| -> Option<f32> { cells.get(idx)?.parse::<f32>().ok() };
    let core_mhz = read(0)?;
    let memory_mhz = read(1)?;
    if core_mhz <= 0.0 && memory_mhz <= 0.0 {
        return None;
    }
    Some(GpuStatus {
        core_mhz: core_mhz.max(0.0) as u32,
        memory_mhz: memory_mhz.max(0.0) as u32,
        temp_c: read(2).unwrap_or(0.0).clamp(0.0, 120.0) as u8,
        power_w: read(3).unwrap_or(0.0).max(0.0),
    })
}

/// 一块物理磁盘（`Win32_DiskDrive`）。原厂监控页只读，不提供分区操作。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DiskInfo {
    pub model: String,
    pub size_bytes: u64,
    pub media: String,
    pub interface: String,
}

impl DiskInfo {
    /// 「477 GB」——面板宽度有限，只留整数 GB。
    pub fn size_label(&self) -> String {
        gb_label(self.size_bytes)
    }

    /// 「固态 · NVMe」这类补充说明，取不到的字段自动省略。
    pub fn kind_label(&self) -> String {
        let media = self.media.trim();
        let interface = self.interface.trim();
        match (media.is_empty(), interface.is_empty()) {
            (false, false) => format!("{media} · {interface}"),
            (false, true) => media.to_string(),
            (true, false) => interface.to_string(),
            (true, true) => String::new(),
        }
    }
}

/// 一个逻辑卷（`Win32_LogicalDisk`，只收本地固定盘）。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct VolumeInfo {
    pub letter: String,
    pub label: String,
    pub total_bytes: u64,
    pub free_bytes: u64,
}

impl VolumeInfo {
    pub fn title(&self) -> String {
        if self.label.trim().is_empty() {
            self.letter.clone()
        } else {
            format!("{} · {}", self.label.trim(), self.letter)
        }
    }

    /// 已用比例，用于进度条；容量未知时返回 0。
    pub fn used_percent(&self) -> f32 {
        if self.total_bytes == 0 {
            return 0.0;
        }
        let used = self.total_bytes.saturating_sub(self.free_bytes);
        (used as f32 / self.total_bytes as f32).clamp(0.0, 1.0)
    }

    /// 「75 GB 可用 / 199 GB」
    pub fn usage_label(&self) -> String {
        format!(
            "{} 可用 / {}",
            gb_label(self.free_bytes),
            gb_label(self.total_bytes)
        )
    }
}

/// 字节折成「477 GB」/「2.0 TB」——和内存、显存的写法保持一致（1024 进位）。
pub fn gb_label(bytes: u64) -> String {
    let gb = bytes as f64 / (1024.0 * 1024.0 * 1024.0);
    if gb >= 1024.0 {
        format!("{:.1} TB", gb / 1024.0)
    } else {
        format!("{gb:.0} GB")
    }
}

/// 把 MHz 折成「3.42 GHz」/「800 MHz」。
pub fn mhz_label(mhz: u32) -> String {
    if mhz >= 1000 {
        let ghz = (mhz as f64 / 10.0).round() / 100.0;
        format!("{ghz:.2} GHz")
    } else {
        format!("{mhz} MHz")
    }
}

fn cache_size(kb: u32) -> String {
    if kb >= 1024 {
        format!("{} MB", kb / 1024)
    } else {
        format!("{kb} KB")
    }
}

/// 会被「飞行模式」关掉的适配器种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum WirelessKind {
    Wifi,
    Bluetooth,
}

impl WirelessKind {
    pub const fn label(self) -> &'static str {
        match self {
            WirelessKind::Wifi => "Wi-Fi",
            WirelessKind::Bluetooth => "蓝牙",
        }
    }
}

/// 一条无线适配器（Wi-Fi 或蓝牙）。`connection` 是 `netsh` / `* -NetAdapter`
/// 认的那个连接名（本机是「WLAN」「蓝牙网络连接」）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WirelessAdapter {
    pub connection: String,
    pub description: String,
    pub kind: WirelessKind,
    pub enabled: bool,
}

impl WirelessAdapter {
    /// 「WLAN · Intel(R) Wi-Fi 6E AX211 160MHz」——型号写太长会撑爆面板右列，
    /// 由调用方决定是否截断。
    pub fn label(&self) -> String {
        if self.description.is_empty() {
            self.connection.clone()
        } else {
            format!("{} · {}", self.connection, self.description)
        }
    }
}

/// 全部无线适配器都关着时视为飞行模式生效；没有无线硬件时返回 `None`。
pub fn airplane_mode(adapters: &[WirelessAdapter]) -> Option<bool> {
    if adapters.is_empty() {
        return None;
    }
    Some(adapters.iter().all(|a| !a.enabled))
}

/// 一条内存条（`Win32_PhysicalMemory`）。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MemoryModule {
    pub locator: String,
    pub capacity_bytes: u64,
    pub speed_mhz: u32,
    /// 实际跑着的频率，低于 `speed_mhz` 说明没开满（原厂内存页的重点信息）。
    pub configured_mhz: u32,
    pub manufacturer: String,
    pub part_number: String,
}

impl MemoryModule {
    pub fn capacity_gb(&self) -> f64 {
        self.capacity_bytes as f64 / 1024.0 / 1024.0 / 1024.0
    }

    /// 「16 GB · 4800 MT/s（标称 4800）」这样的一行说明。
    pub fn describe(&self) -> String {
        let capacity = format!("{:.0} GB", self.capacity_gb());
        if self.configured_mhz == 0 || self.configured_mhz >= self.speed_mhz {
            format!(
                "{capacity} · {} MT/s",
                self.speed_mhz.max(self.configured_mhz)
            )
        } else {
            format!(
                "{capacity} · {} MT/s（标称 {}）",
                self.configured_mhz, self.speed_mhz
            )
        }
    }

    /// 「Controller0-ChannelA-DIMM0」这种全路径在 400px 面板里放不下，
    /// 缩成「ChannelA-DIMM0」——槽位信息一点没丢，只是省掉了控制器前缀。
    pub fn slot_label(&self) -> String {
        if self.locator.is_empty() {
            return "内存".to_string();
        }
        let parts: Vec<&str> = self.locator.split('-').collect();
        if parts.len() <= 2 {
            return self.locator.clone();
        }
        parts[parts.len() - 2..].join("-")
    }

    /// 给界面用的一行标题：槽位 + 厂商 + 料号。
    pub fn label(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if !self.locator.is_empty() {
            parts.push(self.locator.clone());
        }
        if !self.manufacturer.is_empty() {
            parts.push(self.manufacturer.clone());
        }
        if !self.part_number.is_empty() {
            parts.push(self.part_number.clone());
        }
        if parts.is_empty() {
            "内存".to_string()
        } else {
            parts.join(" · ")
        }
    }
}

#[cfg(windows)]
mod imp {
    use super::{
        BatteryDraw, CpuInfo, DiskInfo, GpuInfo, GpuLoad, GpuStatus, MemoryModule, VolumeInfo,
        WirelessAdapter, WirelessKind, parse_nvidia_status,
    };
    use crate::models::HwError;
    use std::os::windows::process::CommandExt;
    use windows::Win32::Foundation::{RPC_E_CHANGED_MODE, S_FALSE, S_OK};
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
        CoSetProxyBlanket, CoUninitialize, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL,
        RPC_C_IMP_LEVEL_IMPERSONATE,
    };
    use windows::Win32::System::Variant::{
        VARIANT, VT_BOOL, VT_BSTR, VT_I1, VT_I2, VT_I4, VT_I8, VT_UI1, VT_UI2, VT_UI4, VT_UI8,
    };
    use windows::Win32::System::Wmi::{
        IWbemClassObject, IWbemLocator, IWbemServices, WBEM_FLAG_FORWARD_ONLY,
        WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_FLAG_RETURN_WBEM_COMPLETE, WbemLocator,
    };
    use windows::core::{BSTR, PCWSTR};

    const RPC_C_AUTHN_WINNT: u32 = 10;
    const RPC_C_AUTHZ_NONE: u32 = 0;

    /// COM 套间的“只借用不永久占用”守卫。
    ///
    /// rune 在 UI 线程创建窗口/overlay 时会调 `OleInitialize`，而 `OleInitialize`
    /// 内部是 `CoInitializeEx(STA | DISABLE_OLE1DDE)`；只要该线程已经被任何方式
    /// 初始化过 COM（不论 STA 还是 MTA），这次调用都会返回 `RPC_E_CHANGED_MODE`，
    /// winit 直接 panic。
    ///
    /// 因此我们的 WMI 查询只在需要时临时初始化：线程原本没初始化过，就在作用域
    /// 结束时 `CoUninitialize`，把线程还原成“干净”状态；线程已经初始化过（例如
    /// 窗口已建好），就只借用，绝不 uninit。
    struct ComGuard {
        owned: bool,
    }

    impl ComGuard {
        fn enter() -> Option<Self> {
            unsafe {
                let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                if hr == S_OK {
                    Some(Self { owned: true })
                } else if hr == S_FALSE || hr == RPC_E_CHANGED_MODE {
                    Some(Self { owned: false })
                } else {
                    None
                }
            }
        }
    }

    impl Drop for ComGuard {
        fn drop(&mut self) {
            if self.owned {
                unsafe {
                    CoUninitialize();
                }
            }
        }
    }

    /// 打开一个命名空间并跑一条 WQL，把命中的实例交给回调。
    fn with_instances<F: FnMut(&IWbemClassObject)>(namespace: &str, query: &str, mut each: F) {
        unsafe {
            let Some(_com) = ComGuard::enter() else {
                return;
            };
            let Ok(locator) =
                CoCreateInstance::<_, IWbemLocator>(&WbemLocator, None, CLSCTX_INPROC_SERVER)
            else {
                return;
            };
            let ns = BSTR::from(namespace);
            let Ok(services) = locator.ConnectServer(
                &ns,
                &BSTR::new(),
                &BSTR::new(),
                &BSTR::new(),
                0,
                &BSTR::new(),
                None,
            ) else {
                return;
            };
            let services: IWbemServices = services;
            let _ = CoSetProxyBlanket(
                &services,
                RPC_C_AUTHN_WINNT,
                RPC_C_AUTHZ_NONE,
                PCWSTR::null(),
                RPC_C_AUTHN_LEVEL_CALL,
                RPC_C_IMP_LEVEL_IMPERSONATE,
                None,
                EOAC_NONE,
            );
            let language = BSTR::from("WQL");
            let wql = BSTR::from(query);
            let Ok(enumerator) = services.ExecQuery(
                &language,
                &wql,
                WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                None,
            ) else {
                return;
            };
            loop {
                let mut objs: [Option<IWbemClassObject>; 1] = [None];
                let mut returned = 0u32;
                if enumerator.Next(2000, &mut objs, &mut returned).is_err() || returned == 0 {
                    break;
                }
                let Some(obj) = objs[0].take() else { break };
                each(&obj);
            }
        }
    }

    /// 连到某个命名空间，把 `IWbemServices` 交给回调。
    ///
    /// 枚举实例只需要 `with_instances`，但调用 WMI 类方法（例如
    /// `WmiMonitorBrightnessMethods.WmiSetBrightness`）必须先拿到服务对象，
    /// 因此单独留一条通道。
    fn with_services<F: FnOnce(&IWbemServices)>(namespace: &str, each: F) {
        unsafe {
            let Some(_com) = ComGuard::enter() else {
                return;
            };
            let Ok(locator) =
                CoCreateInstance::<_, IWbemLocator>(&WbemLocator, None, CLSCTX_INPROC_SERVER)
            else {
                return;
            };
            let ns = BSTR::from(namespace);
            let Ok(services) = locator.ConnectServer(
                &ns,
                &BSTR::new(),
                &BSTR::new(),
                &BSTR::new(),
                0,
                &BSTR::new(),
                None,
            ) else {
                return;
            };
            let services: IWbemServices = services;
            let _ = CoSetProxyBlanket(
                &services,
                RPC_C_AUTHN_WINNT,
                RPC_C_AUTHZ_NONE,
                PCWSTR::null(),
                RPC_C_AUTHN_LEVEL_CALL,
                RPC_C_IMP_LEVEL_IMPERSONATE,
                None,
                EOAC_NONE,
            );
            each(&services);
        }
    }

    fn value_of(obj: &IWbemClassObject, name: &str) -> Option<VARIANT> {
        unsafe {
            let mut var = VARIANT::default();
            let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
            let hr = obj.Get(PCWSTR(wide.as_ptr()), 0, &mut var, None, None);
            if hr.is_err() {
                return None;
            }
            Some(var)
        }
    }

    fn as_i64(var: &VARIANT) -> Option<i64> {
        unsafe {
            let raw = &var.Anonymous.Anonymous;
            match raw.vt {
                VT_I1 => Some(raw.Anonymous.cVal as i64),
                VT_I2 => Some(raw.Anonymous.iVal as i64),
                VT_I4 => Some(raw.Anonymous.lVal as i64),
                VT_I8 => Some(raw.Anonymous.llVal),
                VT_UI1 => Some(raw.Anonymous.bVal as i64),
                VT_UI2 => Some(raw.Anonymous.uiVal as i64),
                VT_UI4 => Some(raw.Anonymous.ulVal as i64),
                VT_UI8 => Some(raw.Anonymous.ullVal as i64),
                VT_BOOL => Some(i64::from(raw.Anonymous.boolVal.0 != 0)),
                // WMI 会把 64 位整数（Capacity 等）以 BSTR 形式返回，
                // 直接按 INT 读会一律拿到 0，内存条就全被当成无效条跳过。
                VT_BSTR => raw.Anonymous.bstrVal.to_string().trim().parse::<i64>().ok(),
                _ => None,
            }
        }
    }

    /// 造一个无符号整型 VARIANT。`WmiSetBrightness` 的两个入参类型不同
    /// （`Timeout: uint32`、`Brightness: uint8`），传错类型 WMI 会回 `WBEM_E_TYPE_MISMATCH`
    /// （0x80041005），所以按需分开构造。
    fn variant_u32(value: u32) -> VARIANT {
        let mut var = VARIANT::default();
        unsafe {
            let raw = &mut *var.Anonymous.Anonymous;
            raw.vt = VT_I4;
            raw.Anonymous.lVal = value as i32;
        }
        var
    }

    fn variant_u8(value: u8) -> VARIANT {
        let mut var = VARIANT::default();
        unsafe {
            let raw = &mut *var.Anonymous.Anonymous;
            raw.vt = VT_UI1;
            raw.Anonymous.bVal = value;
        }
        var
    }

    fn as_bool(var: &VARIANT) -> Option<bool> {
        as_i64(var).map(|v| v != 0)
    }

    fn as_string(var: &VARIANT) -> Option<String> {
        unsafe {
            let raw = &var.Anonymous.Anonymous;
            if raw.vt != VT_BSTR {
                return None;
            }
            Some(raw.Anonymous.bstrVal.to_string())
        }
    }

    fn int_field(obj: &IWbemClassObject, name: &str) -> i64 {
        value_of(obj, name).and_then(|v| as_i64(&v)).unwrap_or(0)
    }

    /// 读 32 位无符号字段。WMI 有时把 `AdapterRAM` 这类超过 `i32::MAX` 的值按
    /// 有符号整数返回（4 GB 会变成 -1048576），直接 `max(0)` 会把显存读成 0。
    fn u32_field(obj: &IWbemClassObject, name: &str) -> u32 {
        let raw = int_field(obj, name);
        if raw < 0 {
            (raw as i32) as u32
        } else {
            raw as u32
        }
    }

    fn bool_field(obj: &IWbemClassObject, name: &str) -> bool {
        value_of(obj, name)
            .and_then(|v| as_bool(&v))
            .unwrap_or(false)
    }

    /// 64 位计数器：WMI 常常把它们当成十进制字符串给出（`"850722816"`），
    /// 直接按整数读会拿到 0，所以先按字符串解析，再退回整数通道。
    fn u64_field(obj: &IWbemClassObject, name: &str) -> u64 {
        let Some(var) = value_of(obj, name) else {
            return 0;
        };
        if let Some(text) = as_string(&var) {
            if let Ok(v) = text.trim().parse::<u64>() {
                return v;
            }
        }
        as_i64(&var).filter(|v| *v > 0).map_or(0, |v| v as u64)
    }

    fn string_field(obj: &IWbemClassObject, name: &str) -> String {
        value_of(obj, name)
            .and_then(|v| as_string(&v))
            .unwrap_or_default()
            .trim()
            .to_string()
    }

    pub fn battery_draw() -> Option<BatteryDraw> {
        let mut found: Option<BatteryDraw> = None;
        with_instances(
            r"root\WMI",
            "SELECT Discharging, Charging, DischargeRate, ChargeRate, RemainingCapacity, Voltage, PowerOnline FROM BatteryStatus",
            |obj| {
                if found.is_some() {
                    return;
                }
                found = Some(BatteryDraw {
                    discharge_mw: int_field(obj, "DischargeRate").max(0),
                    charge_mw: int_field(obj, "ChargeRate").max(0),
                    remaining_mwh: int_field(obj, "RemainingCapacity").max(0),
                    voltage_mv: int_field(obj, "Voltage").max(0),
                    discharging: bool_field(obj, "Discharging"),
                    charging: bool_field(obj, "Charging"),
                    online: bool_field(obj, "PowerOnline"),
                });
            },
        );
        found
    }

    pub fn cpu_info() -> Option<CpuInfo> {
        let mut found: Option<CpuInfo> = None;
        with_instances(
            r"root\CIMV2",
            "SELECT Name, NumberOfCores, NumberOfLogicalProcessors, MaxClockSpeed, CurrentClockSpeed, L2CacheSize, L3CacheSize FROM Win32_Processor",
            |obj| {
                if found.is_some() {
                    return;
                }
                let name = string_field(obj, "Name");
                if name.is_empty() {
                    return;
                }
                found = Some(CpuInfo {
                    name,
                    cores: int_field(obj, "NumberOfCores").max(0) as u32,
                    threads: int_field(obj, "NumberOfLogicalProcessors").max(0) as u32,
                    max_mhz: int_field(obj, "MaxClockSpeed").max(0) as u32,
                    current_mhz: int_field(obj, "CurrentClockSpeed").max(0) as u32,
                    l2_kb: int_field(obj, "L2CacheSize").max(0) as u32,
                    l3_kb: int_field(obj, "L3CacheSize").max(0) as u32,
                });
            },
        );
        found
    }

    pub fn video_controllers() -> Vec<GpuInfo> {
        let mut gpus: Vec<GpuInfo> = Vec::new();
        with_instances(
            r"root\CIMV2",
            "SELECT Name, DriverVersion, AdapterRAM, CurrentRefreshRate FROM Win32_VideoController",
            |obj| {
                let name = string_field(obj, "Name");
                if name.is_empty() {
                    return;
                }
                gpus.push(GpuInfo {
                    name,
                    driver_version: string_field(obj, "DriverVersion"),
                    vram_bytes: u64::from(u32_field(obj, "AdapterRAM")),
                    current_refresh_hz: u32_field(obj, "CurrentRefreshRate"),
                });
            },
        );
        // 显存大的排前面：本机常年挂着远程控制软件的虚拟显示适配器（Idd/Zako 等），
        // 不带显存信息，排在真正的独显后面才不会把 GPU 资讯挤掉。
        gpus.sort_by(|a, b| {
            b.vram_bytes
                .cmp(&a.vram_bytes)
                .then_with(|| a.name.cmp(&b.name))
        });
        gpus
    }

    /// 读独显频率/温度/功耗。没有 NVIDIA 卡或没装驱动时返回 None。
    pub fn nvidia_status() -> Option<GpuStatus> {
        let mut command = std::process::Command::new("nvidia-smi");
        command.args([
            "--query-gpu=clocks.gr,clocks.mem,temperature.gpu,power.draw",
            "--format=csv,noheader,nounits",
        ]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let output = command.output().ok()?;
        if !output.status.success() {
            return None;
        }
        parse_nvidia_status(&String::from_utf8_lossy(&output.stdout))
    }

    pub fn gpu_load() -> Option<GpuLoad> {
        let mut usage = 0u32;
        // 有实例但 3D 引擎占用是 0，说明「显卡闲着」，这是有效读数；
        // 一个实例都没枚举到才是查询失败，这时才返回 None。
        let mut saw_engine = false;
        with_instances(
            r"root\CIMV2",
            "SELECT Name, UtilizationPercentage FROM Win32_PerfFormattedData_GPUPerformanceCounters_GPUEngine",
            |obj| {
                saw_engine = true;
                // 实例名形如 pid_1796_luid_0x0_0xE6B8_phys_0_eng_0_engtype_3D。
                // 只统计 3D 引擎：Copy / VideoDecode 之类平时就几十个点，
                // 全加起来会让人以为显卡一直在满载。
                if !string_field(obj, "Name").contains("engtype_3D") {
                    return;
                }
                usage = usage.saturating_add(u32_field(obj, "UtilizationPercentage"));
            },
        );
        let mut dedicated = 0u64;
        with_instances(
            r"root\CIMV2",
            "SELECT Name, DedicatedUsage FROM Win32_PerfFormattedData_GPUPerformanceCounters_GPUAdapterMemory",
            |obj| {
                // 每块适配器各一行；取占用最大的那块（虚拟适配器通常是 0）。
                dedicated = dedicated.max(u64_field(obj, "DedicatedUsage"));
            },
        );
        if !saw_engine && dedicated == 0 {
            return None;
        }
        Some(GpuLoad {
            usage_pct: usage.min(100) as u8,
            dedicated_used_bytes: dedicated,
        })
    }

    /// 物理磁盘（原厂「系统监控」页的硬盘一栏）。实测 57 ms，按需采样即可。
    pub fn disks() -> Vec<DiskInfo> {
        let mut disks: Vec<DiskInfo> = Vec::new();
        with_instances(
            r"root\CIMV2",
            "SELECT Model, Size, MediaType, InterfaceType FROM Win32_DiskDrive",
            |obj| {
                let size = u64_field(obj, "Size");
                if size == 0 {
                    return;
                }
                let model = string_field(obj, "Model").trim().to_string();
                disks.push(DiskInfo {
                    model,
                    size_bytes: size,
                    // Win32_DiskDrive 的 MediaType 对 NVMe 盘只会报「Fixed hard disk media」，
                    // 分不出固态还是机械，所以这里留空，交给 MSFT_PhysicalDisk 补。
                    media: String::new(),
                    interface: string_field(obj, "InterfaceType"),
                });
            },
        );
        // 大容量在前，同名时按型号，刷新两次顺序一致。
        attach_storage_media(&mut disks);
        disks.sort_by(|a, b| {
            b.size_bytes
                .cmp(&a.size_bytes)
                .then_with(|| a.model.cmp(&b.model))
        });
        disks
    }

    /// 用 `MSFT_PhysicalDisk` 补上「固态/机械」与总线类型。
    ///
    /// 这一步实测 670 ms（存储服务要唤醒），所以整个存储刷新只在按需时跑、且在后台线程；
    /// 查不到就保留 `Win32_DiskDrive` 的 InterfaceType（SCSI/IDE），不硬猜介质。
    fn attach_storage_media(disks: &mut [DiskInfo]) {
        if disks.is_empty() {
            return;
        }
        let mut found: Vec<(String, String, String)> = Vec::new();
        with_instances(
            r"root\Microsoft\Windows\Storage",
            "SELECT FriendlyName, MediaType, BusType FROM MSFT_PhysicalDisk",
            |obj| {
                let media = match u32_field(obj, "MediaType") {
                    3 => "机械",
                    4 => "固态",
                    _ => "",
                };
                let bus = match u32_field(obj, "BusType") {
                    3 => "ATA",
                    7 => "USB",
                    8 => "RAID",
                    11 => "SATA",
                    17 => "NVMe",
                    _ => "",
                };
                found.push((
                    string_field(obj, "FriendlyName").trim().to_string(),
                    media.to_string(),
                    bus.to_string(),
                ));
            },
        );
        for disk in disks.iter_mut() {
            // 型号名在两个提供程序里一致（如 WD PC SN540 SDDPNPF-512G），直接按名字对齐。
            if let Some((_, media, bus)) = found.iter().find(|(name, _, _)| name == &disk.model) {
                if !media.is_empty() {
                    disk.media.clone_from(media);
                }
                if !bus.is_empty() {
                    disk.interface.clone_from(bus);
                }
            }
        }
    }

    /// 本地固定盘（`DriveType = 3`），读卡器/U 盘/光驱都不算。实测 12 ms。
    pub fn volumes() -> Vec<VolumeInfo> {
        let mut volumes: Vec<VolumeInfo> = Vec::new();
        with_instances(
            r"root\CIMV2",
            "SELECT DeviceID, VolumeName, Size, FreeSpace FROM Win32_LogicalDisk WHERE DriveType = 3",
            |obj| {
                let total = u64_field(obj, "Size");
                if total == 0 {
                    return;
                }
                volumes.push(VolumeInfo {
                    letter: string_field(obj, "DeviceID"),
                    label: string_field(obj, "VolumeName"),
                    total_bytes: total,
                    free_bytes: u64_field(obj, "FreeSpace").min(total),
                });
            },
        );
        volumes.sort_by(|a, b| a.letter.cmp(&b.letter));
        volumes
    }

    pub fn memory_modules() -> Vec<MemoryModule> {
        let mut modules: Vec<MemoryModule> = Vec::new();
        with_instances(
            r"root\CIMV2",
            "SELECT DeviceLocator, Capacity, Speed, ConfiguredClockSpeed, Manufacturer, PartNumber FROM Win32_PhysicalMemory",
            |obj| {
                let capacity = int_field(obj, "Capacity").max(0) as u64;
                if capacity == 0 {
                    return;
                }
                modules.push(MemoryModule {
                    locator: string_field(obj, "DeviceLocator"),
                    capacity_bytes: capacity,
                    speed_mhz: int_field(obj, "Speed").max(0) as u32,
                    configured_mhz: int_field(obj, "ConfiguredClockSpeed").max(0) as u32,
                    manufacturer: string_field(obj, "Manufacturer"),
                    part_number: string_field(obj, "PartNumber"),
                });
            },
        );
        // 槽位顺序稳定，界面上不会每次刷新跳来跳去。
        modules.sort_by(|a, b| a.locator.cmp(&b.locator));
        modules
    }

    /// 无线网卡 / 蓝牙这类「飞行模式」会关掉的适配器。
    ///
    /// 用 `MSFT_NetAdapter` 而不是 `Win32_NetworkAdapter`：后者对蓝牙 PAN 这种
    /// 「已启用但没连上」的适配器会报 `NetEnabled = false`，界面就会把一个好好的
    /// 蓝牙适配器显示成「已关闭」。MSFT 的 `NdisPhysicalMedium` 还能干净地把
    /// Wi-Fi(9) 与蓝牙(10) 分开，不用靠名字猜。
    /// 读内置屏当前亮度（`root\WMI` 的 `WmiMonitorBrightness`）。
    pub fn display_brightness() -> Option<u8> {
        let mut out = None;
        with_instances(
            "root\\WMI",
            "SELECT CurrentBrightness FROM WmiMonitorBrightness",
            |obj| {
                if out.is_none() {
                    out = Some(int_field(obj, "CurrentBrightness").clamp(0, 100) as u8);
                }
            },
        );
        out
    }

    /// 调内置屏亮度并回读确认。
    ///
    /// `Get-CimInstance | Invoke-CimMethod` 在 PowerShell 里要 1.5 秒；直接走
    /// `IWbemServices::ExecMethod` 调 `WmiMonitorBrightnessMethods.WmiSetBrightness`
    /// 只要几毫秒，面板才能像系统亮度键一样跟手。
    pub fn set_display_brightness(pct: u8) -> Result<u8, HwError> {
        let pct = pct.min(100);
        let mut instance = None;
        with_instances(
            "root\\WMI",
            "SELECT InstanceName FROM WmiMonitorBrightnessMethods",
            |obj| {
                if instance.is_none() {
                    instance = value_of(obj, "InstanceName").and_then(|v| as_string(&v));
                }
            },
        );
        let Some(instance) = instance else {
            return Err(HwError::new("本机没有报告可调亮度的内置屏"));
        };
        // CIM 路径里的反斜杠要写成双反斜杠，否则解析不出实例名。
        let path = format!(
            "WmiMonitorBrightnessMethods.InstanceName=\"{}\"",
            instance.replace('\\', "\\\\")
        );

        let mut outcome: Result<(), HwError> = Err(HwError::new("亮度设置被系统拒绝"));
        with_services("root\\WMI", |services| unsafe {
            let mut class = None;
            let got = services.GetObject(
                &BSTR::from("WmiMonitorBrightnessMethods"),
                WBEM_FLAG_RETURN_WBEM_COMPLETE,
                None,
                Some(&mut class),
                None,
            );
            if let Err(e) = got {
                outcome = Err(HwError::new(format!("取不到亮度类定义：{}", e.code().0)));
                return;
            }
            let Some(class) = class else {
                outcome = Err(HwError::new("亮度类定义为空"));
                return;
            };

            let method: Vec<u16> = "WmiSetBrightness"
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            let timeout_key: Vec<u16> =
                "Timeout".encode_utf16().chain(std::iter::once(0)).collect();
            let brightness_key: Vec<u16> = "Brightness"
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();

            let mut in_signature = None;
            let mut out_signature = None;
            if let Err(e) = class.GetMethod(
                PCWSTR::from_raw(method.as_ptr()),
                0,
                &mut in_signature,
                &mut out_signature,
            ) {
                outcome = Err(HwError::new(format!(
                    "取不到 WmiSetBrightness 签名：{}",
                    e.code().0
                )));
                return;
            }
            let Some(in_signature) = in_signature else {
                outcome = Err(HwError::new("WmiSetBrightness 没有入参签名"));
                return;
            };
            let params = match in_signature.SpawnInstance(0) {
                Ok(params) => params,
                Err(e) => {
                    outcome = Err(HwError::new(format!("亮度入参构造失败：{}", e.code().0)));
                    return;
                }
            };

            let timeout = variant_u32(0);
            let brightness = variant_u8(pct);
            if let Err(e) = params.Put(PCWSTR::from_raw(timeout_key.as_ptr()), 0, &timeout, 0) {
                outcome = Err(HwError::new(format!("写入 Timeout 失败：{}", e.code().0)));
                return;
            }
            if let Err(e) = params.Put(
                PCWSTR::from_raw(brightness_key.as_ptr()),
                0,
                &brightness,
                VT_UI1.0 as i32,
            ) {
                outcome = Err(HwError::new(format!(
                    "写入 Brightness 失败：{}",
                    e.code().0
                )));
                return;
            }

            outcome = match services.ExecMethod(
                &BSTR::from(path.as_str()),
                &BSTR::from("WmiSetBrightness"),
                WBEM_FLAG_RETURN_WBEM_COMPLETE,
                None,
                &params,
                None,
                None,
            ) {
                Ok(()) => Ok(()),
                Err(e) => Err(HwError::new(format!("亮度写入失败：{}", e.code().0))),
            };
        });

        outcome?;
        match display_brightness() {
            Some(now) if now == pct => Ok(now),
            Some(now) => Err(HwError::new(format!(
                "系统没有接受该亮度（当前仍是 {now}%）"
            ))),
            None => Ok(pct),
        }
    }

    pub fn wireless_adapters() -> Vec<WirelessAdapter> {
        let mut adapters: Vec<WirelessAdapter> = Vec::new();
        with_instances(
            r"root\StandardCimv2",
            "SELECT Name, InterfaceDescription, State, NdisPhysicalMedium FROM MSFT_NetAdapter",
            |obj| {
                let medium = u32_field(obj, "NdisPhysicalMedium");
                let kind = match medium {
                    9 => WirelessKind::Wifi,
                    10 => WirelessKind::Bluetooth,
                    _ => return,
                };
                let connection = string_field(obj, "Name");
                if connection.is_empty() {
                    return;
                }
                adapters.push(WirelessAdapter {
                    description: string_field(obj, "InterfaceDescription"),
                    connection,
                    kind,
                    // State: 2 = 已启动，3 = 已禁用（设备管理里禁用网卡后的取值）。
                    enabled: u32_field(obj, "State") != 3,
                });
            },
        );
        // Wi-Fi 在前、蓝牙在后；同类按名字稳定排序。
        adapters.sort_by(|a, b| {
            (a.kind as u8)
                .cmp(&(b.kind as u8))
                .then_with(|| a.connection.cmp(&b.connection))
        });
        adapters
    }

    /// 一次性开关全部无线适配器。逐个调 `Disable-NetAdapter` / `Enable-NetAdapter`，
    /// 返回成功切换的适配器数量；全部失败时把第一个错误带出去。
    pub fn set_wireless_enabled(enabled: bool) -> Result<usize, HwError> {
        let adapters = wireless_adapters();
        if adapters.is_empty() {
            return Err(HwError::new("没有找到无线网卡或蓝牙适配器"));
        }
        let verb = if enabled {
            "Enable-NetAdapter"
        } else {
            "Disable-NetAdapter"
        };
        let mut changed = 0usize;
        let mut first_error: Option<String> = None;
        for adapter in &adapters {
            if adapter.enabled == enabled {
                continue;
            }
            let quoted = adapter.connection.replace('\'', "''");
            let script = format!("{verb} -Name '{quoted}' -Confirm:$false -ErrorAction Stop");
            match run_hidden(
                "powershell",
                &["-NoProfile", "-NonInteractive", "-Command", &script],
            ) {
                Ok(()) => changed += 1,
                Err(message) => {
                    first_error.get_or_insert(message);
                }
            }
        }
        if changed == 0
            && let Some(message) = first_error
        {
            return Err(HwError::new(format!("无线适配器切换被系统拒绝：{message}")));
        }
        Ok(changed)
    }

    /// 跑一个隐藏窗口的子进程，失败时把 stderr/stdout 尾巴带出来。
    fn run_hidden(program: &str, args: &[&str]) -> Result<(), String> {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let output = std::process::Command::new(program)
            .args(args)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| e.to_string())?;
        if output.status.success() {
            return Ok(());
        }
        let mut text = String::from_utf8_lossy(&output.stderr).trim().to_string();
        if text.is_empty() {
            text = String::from_utf8_lossy(&output.stdout).trim().to_string();
        }
        if text.is_empty() {
            text = format!("退出码 {}", output.status.code().unwrap_or(-1));
        }
        Err(text)
    }
}

#[cfg(not(windows))]
mod imp {
    use super::{
        BatteryDraw, CpuInfo, DiskInfo, GpuInfo, GpuLoad, GpuStatus, MemoryModule, VolumeInfo,
        WirelessAdapter,
    };
    use crate::models::HwError;

    pub fn battery_draw() -> Option<BatteryDraw> {
        None
    }

    pub fn disks() -> Vec<DiskInfo> {
        Vec::new()
    }

    pub fn volumes() -> Vec<VolumeInfo> {
        Vec::new()
    }

    pub fn cpu_info() -> Option<CpuInfo> {
        None
    }

    pub fn video_controllers() -> Vec<GpuInfo> {
        Vec::new()
    }

    pub fn nvidia_status() -> Option<GpuStatus> {
        None
    }

    pub fn gpu_load() -> Option<GpuLoad> {
        None
    }

    pub fn memory_modules() -> Vec<MemoryModule> {
        Vec::new()
    }

    pub fn wireless_adapters() -> Vec<WirelessAdapter> {
        Vec::new()
    }

    pub fn display_brightness() -> Option<u8> {
        None
    }

    pub fn set_display_brightness(_pct: u8) -> Result<u8, HwError> {
        Err(HwError::new("亮度控制只在 Windows 上可用"))
    }

    pub fn set_wireless_enabled(_enabled: bool) -> Result<usize, HwError> {
        Err(HwError::new("飞行模式只在 Windows 上可用"))
    }
}

pub use imp::{
    battery_draw, cpu_info, disks, display_brightness, gpu_load, memory_modules, nvidia_status,
    set_display_brightness, set_wireless_enabled, video_controllers, volumes, wireless_adapters,
};

// ── 电池历史（OEM Battery 页）──────────────────────────────────────────────
// `powercfg /batteryreport /xml` 的 RecentUsage 里每条 UsageEntry 带
// LocalTimestamp / Ac / ChargeCapacity / FullChargeCapacity / Duration（100ns）。
// 这里只做纯解析与按天聚合，取报告的动作放在 imp 里。

/// One usage-report row, normalised to what the panel draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BatterySample {
    /// Minutes since 1970-01-01 in **local** time, so days line up with the user.
    pub minutes: i64,
    pub on_ac: bool,
    /// 0–100, or `None` when the row has no usable capacity.
    pub charge_pct: Option<u8>,
    pub charge_mwh: u32,
    pub full_mwh: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BatteryDay {
    /// `YYYY-MM-DD` in local time.
    pub date: String,
    pub on_battery_minutes: u32,
    pub plugged_minutes: u32,
    /// Highest full-charge capacity seen that day — the degradation trend.
    pub full_mwh: u32,
    pub min_charge_pct: Option<u8>,
    pub max_charge_pct: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BatteryHistory {
    pub design_mwh: u32,
    pub full_mwh: u32,
    pub cycle_count: Option<u32>,
    pub samples: Vec<BatterySample>,
    /// Newest first, at most 31 entries.
    pub days: Vec<BatteryDay>,
}

impl BatteryHistory {
    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }

    /// 报告里最近一条电量（用于「上次记录」这类文案）。
    pub fn latest_pct(&self) -> Option<u8> {
        self.samples.last().and_then(|s| s.charge_pct)
    }

    /// 满充容量的最早/最新值，用来看衰减。
    ///
    /// 只在「满充容量接近设计容量」的日子里比较：刚换电池或刚做完标定时，
    /// 早期记录会从 19 Wh 一路爬到 53 Wh，那是电池在学习，不是衰减。
    pub fn capacity_trend(&self) -> Option<(u32, u32)> {
        let ceiling = self.days.iter().map(|d| d.full_mwh).max()?;
        if ceiling == 0 {
            return None;
        }
        let floor = ceiling / 10 * 8; // 80% 的容差，挡掉学习阶段的低值
        let mut iter = self
            .days
            .iter()
            .filter(|d| d.full_mwh >= floor)
            .map(|d| d.full_mwh);
        let newest = iter.next()?;
        let oldest = iter.last().unwrap_or(newest);
        Some((oldest, newest))
    }
}

/// `Duration` 属性是 100ns tick，换算成分钟（1 分钟 = 6e8 tick）。
fn ticks_to_minutes(ticks: u64) -> u32 {
    (ticks / 600_000_000).min(u32::MAX as u64) as u32
}

/// 把 `LocalTimestamp`（`2026-11-29T13:02:00`）折成「1970-01-01 起的本地分钟」。
fn local_minutes(stamp: &str) -> Option<i64> {
    let bytes = stamp.as_bytes();
    if bytes.len() < 16 {
        return None;
    }
    let num = |range: std::ops::Range<usize>| stamp.get(range)?.parse::<i64>().ok();
    let (year, month, day) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (hour, minute) = (num(11..13)?, num(14..16)?);
    // Howard Hinnant 的 days_from_civil，避免引入 chrono。
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 1440 + hour * 60 + minute)
}

fn day_key(minutes: i64) -> String {
    let days = minutes.div_euclid(1440);
    // 反向 days_from_civil，只为输出 `YYYY-MM-DD`。
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{year:04}-{m:02}-{d:02}")
}

fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let needle = format!("{name}=\"");
    let start = tag.find(&needle)? + needle.len();
    let rest = &tag[start..];
    let end = rest.find('"')?;
    Some(&rest[..end])
}

/// 解析 `powercfg /batteryreport /xml` 的输出。任何字段缺失都退回 0/None。
pub fn parse_battery_history(xml: &str) -> BatteryHistory {
    let tag_value = |name: &str| -> Option<u32> {
        let open = format!("<{name}>");
        let close = format!("</{name}>");
        let start = xml.find(&open)? + open.len();
        let end = xml[start..].find(&close)? + start;
        xml[start..end].trim().parse().ok()
    };

    let mut history = BatteryHistory {
        design_mwh: tag_value("DesignCapacity").unwrap_or(0),
        full_mwh: tag_value("FullChargeCapacity").unwrap_or(0),
        cycle_count: tag_value("CycleCount"),
        ..Default::default()
    };

    let mut samples: Vec<BatterySample> = Vec::new();
    let mut cursor = 0usize;
    while let Some(rel) = xml[cursor..].find("<UsageEntry") {
        let start = cursor + rel;
        let Some(close_rel) = xml[start..].find('>') else {
            break;
        };
        let tag = &xml[start..start + close_rel];
        cursor = start + close_rel + 1;

        let Some(minutes) = attr(tag, "LocalTimestamp").and_then(local_minutes) else {
            continue;
        };
        let on_ac = attr(tag, "Ac").map(|v| v == "1").unwrap_or(false);
        let charge_mwh = attr(tag, "ChargeCapacity")
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(0);
        let full_mwh = attr(tag, "FullChargeCapacity")
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(0);
        let charge_pct = if full_mwh > 0 && charge_mwh > 0 {
            Some(((u64::from(charge_mwh) * 100 / u64::from(full_mwh)).min(100)) as u8)
        } else {
            None
        };
        let duration_min = attr(tag, "Duration")
            .and_then(|v| v.parse::<u64>().ok())
            .map(ticks_to_minutes)
            .unwrap_or(0);

        // 同一条记录既带时刻也带「这段状态持续了多久」，把时长记到那一天。
        let key = day_key(minutes);
        let index = match history.days.iter().position(|d| d.date == key) {
            Some(i) => i,
            None => {
                history.days.push(BatteryDay {
                    date: key,
                    ..Default::default()
                });
                history.days.len() - 1
            }
        };
        let day = &mut history.days[index];
        if on_ac {
            day.plugged_minutes = day.plugged_minutes.saturating_add(duration_min);
        } else {
            day.on_battery_minutes = day.on_battery_minutes.saturating_add(duration_min);
        }
        day.full_mwh = day.full_mwh.max(full_mwh);
        if let Some(pct) = charge_pct {
            day.min_charge_pct = Some(day.min_charge_pct.map_or(pct, |v| v.min(pct)));
            day.max_charge_pct = Some(day.max_charge_pct.map_or(pct, |v| v.max(pct)));
        }

        samples.push(BatterySample {
            minutes,
            on_ac,
            charge_pct,
            charge_mwh,
            full_mwh,
        });
    }

    samples.sort_by_key(|s| s.minutes);
    // 电量曲线只留最后 240 个点（够画 24 小时的高频段，也不会让视图树过大）。
    if samples.len() > 240 {
        samples.drain(..samples.len() - 240);
    }
    history.samples = samples;

    history.days.sort_by(|a, b| b.date.cmp(&a.date));
    history.days.truncate(31);
    history
}

#[cfg(windows)]
fn battery_report_xml() -> Option<String> {
    use std::os::windows::process::CommandExt;
    let path = std::env::temp_dir().join(format!("clevo-battery-{}.xml", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let status = std::process::Command::new("powercfg")
        .args(["/batteryreport", "/xml", "/output"])
        .arg(&path)
        .creation_flags(0x0800_0000)
        .status()
        .ok()?;
    if !status.success() {
        return None;
    }
    let text = std::fs::read(&path).ok().and_then(|bytes| {
        // 报告是 UTF-8；解码失败时仍返回能读的部分。
        String::from_utf8(bytes).ok()
    });
    let _ = std::fs::remove_file(&path);
    text
}

/// 读一次电池历史。`powercfg` 要跑一秒上下，**不要放在 UI 或节拍线程**。
pub fn battery_history() -> Option<BatteryHistory> {
    #[cfg(windows)]
    {
        let xml = battery_report_xml()?;
        let history = parse_battery_history(&xml);
        (!history.is_empty() || history.full_mwh > 0).then_some(history)
    }
    #[cfg(not(windows))]
    {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_volume_says_how_much_is_left_and_how_full_it_is() {
        let volume = VolumeInfo {
            letter: "C:".to_string(),
            label: "系统".to_string(),
            total_bytes: 200 * 1024 * 1024 * 1024,
            free_bytes: 50 * 1024 * 1024 * 1024,
        };
        assert_eq!(volume.title(), "系统 · C:");
        assert_eq!(volume.usage_label(), "50 GB 可用 / 200 GB");
        assert!((volume.used_percent() - 0.75).abs() < 0.001);

        // 未命名的卷只写盘符；容量未知时不能除零。
        let bare = VolumeInfo {
            letter: "D:".to_string(),
            ..Default::default()
        };
        assert_eq!(bare.title(), "D:");
        assert_eq!(bare.used_percent(), 0.0);
        assert_eq!(bare.usage_label(), "0 GB 可用 / 0 GB");
    }

    #[test]
    fn a_disk_describes_itself_in_two_short_lines() {
        let ssd = DiskInfo {
            model: "WD PC SN540 SDDPNPF-512G".to_string(),
            size_bytes: 512 * 1024 * 1024 * 1024,
            media: "固态".to_string(),
            interface: "NVMe".to_string(),
        };
        assert_eq!(ssd.size_label(), "512 GB");
        assert_eq!(ssd.kind_label(), "固态 · NVMe");

        // 存储服务没唤醒时只剩 Win32 的 InterfaceType，不能硬猜介质。
        let unknown = DiskInfo {
            model: "KPART512GBC2DVT".to_string(),
            size_bytes: 477 * 1024 * 1024 * 1024,
            interface: "SCSI".to_string(),
            ..Default::default()
        };
        assert_eq!(unknown.kind_label(), "SCSI");

        let no_media = DiskInfo {
            interface: "NVMe".to_string(),
            ..Default::default()
        };
        assert_eq!(no_media.kind_label(), "NVMe");
        assert_eq!(gb_label(2 * 1024 * 1024 * 1024 * 1024), "2.0 TB");
        assert_eq!(gb_label(0), "0 GB");
    }

    #[test]
    fn watts_stay_readable_on_both_sides_of_ten() {
        assert_eq!(watts(12_400), "12.4 W");
        assert_eq!(watts(9_450), "9.5 W");
        assert_eq!(watts(0), "0.0 W");
        assert_eq!(watts(25_501), "25.5 W");
        assert_eq!(watts(255), "0.3 W");
    }

    #[test]
    fn a_drawing_battery_reports_a_positive_flow() {
        let drawing = BatteryDraw {
            discharge_mw: 18_200,
            discharging: true,
            online: false,
            ..Default::default()
        };
        assert_eq!(drawing.net_mw(), 18_200);
        assert_eq!(drawing.describe(), "18.2 W 放电");

        let charging = BatteryDraw {
            charge_mw: 25_501,
            charging: true,
            online: true,
            ..Default::default()
        };
        assert_eq!(charging.net_mw(), -25_501);
        assert_eq!(charging.describe(), "25.5 W 充电");

        let idle = BatteryDraw {
            online: true,
            ..Default::default()
        };
        assert_eq!(idle.net_mw(), 0);
        assert!(idle.describe().contains("已接电源"));
    }

    #[test]
    fn a_gpu_load_formats_usage_and_memory_compact() {
        let load = GpuLoad {
            usage_pct: 37,
            dedicated_used_bytes: 1_342_177_280,
        };
        assert_eq!(load.usage_label(), "37%");
        assert_eq!(load.memory_label(), "1.2 GB");
        let small = GpuLoad {
            usage_pct: 0,
            dedicated_used_bytes: 512 * 1024 * 1024,
        };
        assert_eq!(small.memory_label(), "512 MB");
        assert_eq!(GpuLoad::default().usage_label(), "0%");
    }

    #[test]
    fn a_throttled_module_says_so() {
        let rated = MemoryModule {
            locator: "Controller0-ChannelA-DIMM0".into(),
            capacity_bytes: 16 * 1024 * 1024 * 1024,
            speed_mhz: 4800,
            configured_mhz: 4800,
            manufacturer: "Crucial Technology".into(),
            part_number: "CT16G56C46S5.M8G1".into(),
        };
        assert_eq!(rated.describe(), "16 GB · 4800 MT/s");
        let throttled = MemoryModule {
            configured_mhz: 4000,
            ..rated.clone()
        };
        assert_eq!(throttled.describe(), "16 GB · 4000 MT/s（标称 4800）");
        assert!(rated.label().contains("DIMM0"));
        assert!(rated.label().contains("Crucial"));
        assert_eq!(rated.slot_label(), "ChannelA-DIMM0");
        assert_eq!(MemoryModule::default().slot_label(), "内存");
        assert_eq!(MemoryModule::default().label(), "内存");
    }

    #[test]
    fn cpu_labels_stay_short_enough_for_a_400px_panel() {
        let cpu = CpuInfo {
            name: "12th Gen Intel(R) Core(TM) i7-12650H".into(),
            cores: 10,
            threads: 16,
            max_mhz: 2300,
            current_mhz: 3420,
            l2_kb: 9728,
            l3_kb: 24576,
        };
        assert_eq!(cpu.core_label(), "10 核 / 16 线程");
        assert_eq!(cpu.clock_label(), "3.42 GHz / 2.30 GHz");
        assert_eq!(cpu.cache_label(), "L3 24 · L2 9 MB");
        // 当前频率与标称值基本一致时不重复写两遍。
        let steady = CpuInfo {
            current_mhz: 2300,
            ..cpu.clone()
        };
        assert_eq!(steady.clock_label(), "2.30 GHz");
        // 没有读数时不显示「0 MHz」这种废话。
        let bare = CpuInfo::default();
        assert_eq!(bare.core_label(), "");
        assert_eq!(bare.clock_label(), "");
        assert_eq!(bare.cache_label(), "");
        assert_eq!(mhz_label(800), "800 MHz");
        assert_eq!(mhz_label(2300), "2.30 GHz");
    }

    #[test]
    fn a_virtual_display_adapter_does_not_claim_a_vram_size() {
        let real = GpuInfo {
            name: "NVIDIA GeForce RTX 4060 Laptop GPU".into(),
            driver_version: "31.0.15.3197".into(),
            vram_bytes: 4_293_918_720,
            current_refresh_hz: 165,
        };
        assert_eq!(real.vram_label(), "≥ 4 GB（驱动上限）");
        let small = GpuInfo {
            vram_bytes: 2 * 1024 * 1024 * 1024,
            ..real.clone()
        };
        assert_eq!(small.vram_label(), "2 GB");
        assert_eq!(GpuInfo::default().vram_label(), "");
    }

    #[test]
    fn nvidia_status_reads_the_four_csv_columns_and_survives_garbage() {
        let status = parse_nvidia_status("2295, 8000, 70, 22.62\n").expect("正常输出应能解析");
        assert_eq!(status.core_mhz, 2295);
        assert_eq!(status.memory_mhz, 8000);
        assert_eq!(status.temp_c, 70);
        assert!((status.power_w - 22.62).abs() < 0.01);
        assert_eq!(status.clock_label(), "2295 / 8000 MHz");
        assert_eq!(status.power_label(), "22.6 W · 70°C");

        assert!(parse_nvidia_status("N/A, N/A, N/A, N/A").is_none());
        assert!(parse_nvidia_status("").is_none());
        assert!(parse_nvidia_status("0, 0").is_none(), "全零当作没读到");
        let bare = parse_nvidia_status("1200, 6000").expect("缺温度和功耗也要能用");
        assert_eq!(bare.temp_c, 0);
        assert_eq!(bare.power_w, 0.0);
        assert_eq!(bare.power_label(), "");
    }

    #[test]
    fn airplane_mode_is_on_only_when_every_radio_is_off() {
        assert_eq!(airplane_mode(&[]), None);
        let on = WirelessAdapter {
            connection: "WLAN".into(),
            description: "Intel(R) Wi-Fi 6E AX211 160MHz".into(),
            kind: WirelessKind::Wifi,
            enabled: false,
        };
        let bt = WirelessAdapter {
            connection: "蓝牙网络连接".into(),
            description: "Bluetooth Device (Personal Area Network)".into(),
            kind: WirelessKind::Bluetooth,
            enabled: false,
        };
        assert_eq!(airplane_mode(&[on.clone(), bt.clone()]), Some(true));
        // 只要还有一个开着，就不算飞行模式（蓝牙单独开着也一样）。
        assert_eq!(
            airplane_mode(&[
                on.clone(),
                WirelessAdapter {
                    enabled: true,
                    ..bt.clone()
                }
            ]),
            Some(false)
        );
        assert_eq!(on.label(), "WLAN · Intel(R) Wi-Fi 6E AX211 160MHz");
        assert_eq!(WirelessKind::Wifi.label(), "Wi-Fi");
        assert_eq!(WirelessKind::Bluetooth.label(), "蓝牙");
    }
}
