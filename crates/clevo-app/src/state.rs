use crate::hotkey::{AppConfig, HotkeyBinding, HotkeyController, load_config, save_config};
use crate::tray::build_tray_menu;
use clevo_core::{
    BatteryChargeLimit, BatteryHealth, FanMode, GpuMuxMode, GpuMuxState, HardwareCapabilities,
    HardwareDiagnostics, HwService, KeyboardHwSettings, KeyboardLightingState, KeyboardZone,
    MockHwService, PowerMode, PowerPlan, RgbColor, RgbEffectMode, TelemetryData,
    create_hw_service_with_diag, query_system_metrics, query_system_power_state,
};
use clevo_core::{autostart, oem_service};
use rune::Tray;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// 一键档位：把原厂拆成「性能模式 + 风扇策略」两个控件的组合收成一次点击。
///
/// 原厂本身没有这三个按钮，但它的安静 / 性能两档实际就是「模式 + 风扇」成对下发，
/// 单独点容易点出「性能模式 + 静音风扇」这种互相打架的组合。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preset {
    Quiet,
    Balanced,
    Turbo,
}

impl Preset {
    pub const ALL: [Preset; 3] = [Preset::Quiet, Preset::Balanced, Preset::Turbo];

    pub const fn label(self) -> &'static str {
        match self {
            Preset::Quiet => "静音",
            Preset::Balanced => "平衡",
            Preset::Turbo => "狂暴",
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            Preset::Quiet => "preset-quiet",
            Preset::Balanced => "preset-balanced",
            Preset::Turbo => "preset-turbo",
        }
    }

    pub const fn hint(self) -> &'static str {
        match self {
            Preset::Quiet => "安静模式 + 静音风扇，转速加成归零",
            Preset::Balanced => "娱乐模式 + 自动风扇",
            Preset::Turbo => "性能模式 + 最大风扇",
        }
    }

    const fn power(self) -> PowerMode {
        match self {
            Preset::Quiet => PowerMode::Quiet,
            Preset::Balanced => PowerMode::Entertainment,
            Preset::Turbo => PowerMode::Performance,
        }
    }

    const fn fan(self) -> FanMode {
        match self {
            Preset::Quiet => FanMode::Silent,
            Preset::Balanced => FanMode::Auto,
            Preset::Turbo => FanMode::Maximum,
        }
    }
}

/// 意图是开、计划任务却不在，才需要重建。
pub(crate) fn should_reconcile_auto_start(intent: bool, task_present: bool) -> bool {
    intent && !task_present
}

/// 托盘菜单的「指纹」：这些值变了才重建菜单。
///
/// 少一项就会出现「勾选态和实际状态不一致」的老问题——之前在 `turbo` 上踩过一次。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TraySig {
    pub power_mode: PowerMode,
    pub fan_mode: FanMode,
    pub preset: Option<Preset>,
    pub turbo_fan: bool,
    pub anti_dust: bool,
    pub osd_enabled: bool,
    /// 本机是否真的能控风扇：无风扇机型/不支持偏移的机器不该在托盘里看到风扇项。
    pub fan_control: bool,
    /// 键盘背光是否亮着（按意图，不看 EC 读回）。
    pub kb_on: bool,
    /// 本机有没有背光键盘。
    pub backlight: bool,
    /// 护眼滤镜当前档位，0 = 关。
    pub blue_light: u8,
}

impl Default for TraySig {
    fn default() -> Self {
        Self {
            power_mode: PowerMode::Entertainment,
            fan_mode: FanMode::Auto,
            preset: None,
            turbo_fan: false,
            anti_dust: false,
            osd_enabled: true,
            fan_control: true,
            kb_on: false,
            backlight: false,
            blue_light: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Overview,
    Performance,
    Cooling,
    Lighting,
    Devices,
    Settings,
}

impl Tab {
    pub const ALL: [Tab; 6] = [
        Tab::Overview,
        Tab::Performance,
        Tab::Cooling,
        Tab::Lighting,
        Tab::Devices,
        Tab::Settings,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Overview => "概览",
            Self::Performance => "性能模式",
            Self::Cooling => "散热与风扇",
            Self::Lighting => "键盘灯效",
            Self::Devices => "设备与电池",
            Self::Settings => "系统与设置",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Overview => "nav-overview",
            Self::Performance => "nav-performance",
            Self::Cooling => "nav-cooling",
            Self::Lighting => "nav-lighting",
            Self::Devices => "nav-devices",
            Self::Settings => "nav-settings",
        }
    }

    /// Short label for the compact top tab strip (the window is G-Helper sized).
    pub fn short_label(self) -> &'static str {
        match self {
            Self::Overview => "概览",
            Self::Performance => "性能",
            Self::Cooling => "散热",
            Self::Lighting => "灯效",
            Self::Devices => "设备",
            Self::Settings => "设置",
        }
    }
}

/// Shared control flags read by the background worker thread so EC I/O never runs on the UI thread.
pub struct BgShared {
    pub emergency_cooling_enabled: bool,
    pub emergency_active: bool,
    pub kb_powered: bool,
    pub kb_sleep_timeout_seconds: i32,
    pub kb_mode: RgbEffectMode,
    pub kb_speed: u8,
    pub kb_color: RgbColor,
}

pub struct TelemetrySnapshot {
    pub telemetry: TelemetryData,
    pub cpu_load: f64,
    pub ram_percent: f64,
    pub ram_used_gb: f64,
    pub ram_total_gb: f64,
    pub on_battery: bool,
    pub battery_percent: Option<u8>,
    pub power_mode: PowerMode,
    pub fan_mode: FanMode,
    pub turbo_fan: bool,
    pub emergency_active: bool,
}

pub struct AppState {
    pub hw: Arc<dyn HwService>,
    pub bg: Arc<Mutex<BgShared>>,
    pub hotkey_ctrl: Arc<HotkeyController>,
    pub hotkey: HotkeyBinding,
    pub recording_hotkey: bool,
    pub hotkey_registered: bool,
    /// 是否允许把配置写回磁盘（无头渲染会关掉，避免演示动作污染真实配置）。
    persist_enabled: bool,
    pub capabilities: HardwareCapabilities,
    pub diagnostics: HardwareDiagnostics,
    pub is_live_hardware: bool,

    pub tab: Tab,
    pub dark: bool,
    pub accent_idx: usize,
    /// Kept for config compatibility; the glass slider is gone with the Fluent
    /// redesign, so nothing reads it any more.
    pub glass_transparency: f32,

    pub power_mode: PowerMode,
    pub fan_mode: FanMode,
    pub fan_offset: u8,
    pub turbo_fan: bool,

    /// OEM 的可拖点风扇曲线：(温度 ℃, 占空比 %)，升序。打开后由 tick 线程按
    /// 当前最热的核心查曲线，把目标占空比写进 EC 的偏移通道。
    pub fan_curve: Vec<(u8, u8)>,
    pub fan_curve_enabled: bool,
    /// 正在拖动的曲线点序号；`None` 表示没在拖。
    pub fan_curve_grab: Option<usize>,

    pub kb: KeyboardLightingState,
    /// 面板认为的背光开关状态（点下去立刻变），用于开关与键盘预览；
    /// EC 的读回有一帧延迟，直接拿读回值做判断会出现「关一次没关掉」。
    pub kb_on: bool,
    /// 已下发但 EC 还没读回一致的意图；一致后清空，显示重新跟随 EC。
    kb_pending: Option<bool>,
    /// Which lighting zone the colour swatches act on. The OEM panel lets you
    /// colour the keyboard halves, the light bar and the lid logo separately.
    pub kb_zone: KeyboardZone,
    /// OEM "覆盖引导效果": keep the chosen effect during POST instead of the
    /// firmware's own boot animation.
    pub boot_effect_override: bool,
    /// OEM "防尘风扇调动程序": run the dust routine once after logon.
    pub anti_dust_on_boot: bool,
    pub power_plan: Option<PowerPlan>,
    /// 处理器状态上下限（`powercfg` 的最小/最大处理器状态，对应原厂频率限制）。
    pub cpu_limits: Option<clevo_core::CpuLimits>,
    /// 睿频档位 + 能效偏好（`PERFBOOSTMODE` / `PERFEPP`），原厂「动态加速」的官方旋钮。
    pub cpu_tuning: Option<clevo_core::CpuTuning>,
    /// 固件当前强制的封装功耗墙（`Buffer(18)` 的 PL1/PL2），只读。
    pub power_limits: Option<clevo_core::PowerLimits>,
    pub battery_health: Option<BatteryHealth>,
    /// 电池历史（`powercfg /batteryreport /xml` 的 RecentUsage），按需读取。
    pub battery_history: Option<clevo_core::BatteryHistory>,

    /// Set by the refresh button; the tick thread picks it up because the
    /// `powercfg` battery report takes about a second and must not run on the
    /// UI thread.
    pub battery_health_due: bool,
    /// 电池历史的读取请求（由 tick 线程消费）。
    pub battery_history_due: bool,
    /// 放电诊断的起点（Unix 秒）。None = 没在诊断。
    pub battery_refresh_started: Option<u64>,
    /// 放电诊断期间被临时放开的充电上限（start, stop）；结束后要还原，
    /// 否则用户设的 80% 上限会被这次诊断悄悄留成「充满」。
    pub battery_refresh_lifted: Option<(u8, u8)>,
    /// 「已跑满 24 小时」的提醒只发一次，避免每秒重复弹。
    pub battery_refresh_noted: bool,
    pub live_left: RgbColor,
    pub live_mid: RgbColor,
    pub live_right: RgbColor,
    pub battery_limit: BatteryChargeLimit,
    pub kb_hw: KeyboardHwSettings,
    pub gpu_mux: GpuMuxState,
    /// Mode written to the BIOS on the user's request; it only becomes the
    /// running mode after a reboot, so the panel must not pretend otherwise.
    pub gpu_mux_pending: Option<GpuMuxMode>,
    pub touchpad_enabled: bool,
    pub refresh_hz: u32,
    pub available_refresh_rates: Vec<u32>,
    pub blue_light_level: u8,
    /// Colour temperature of the gamma ramp; 6500 K is neutral.
    pub color_temp: u32,
    /// Minutes before the screen turns off (0 = never).
    pub monitor_timeout_min: u32,
    /// Windows app/system dark mode, mirrored so the switch can show it.
    pub system_dark: Option<bool>,
    /// 内置屏当前亮度（0–100）。只由面板写入，因此每次调整后自己更新读数。
    pub display_brightness: Option<u8>,
    /// Whether apps may use the camera (Windows privacy consent store).
    pub camera_allowed: Option<bool>,
    /// 系统色彩目录里的 ICC/ICM 文件名（排序后固定，便于按索引用固定 key）。
    pub icc_profiles: Vec<String>,
    /// 主显示器当前绑定的那份。
    pub icc_current: Option<String>,

    /// Live battery flow from `root\WMI BatteryStatus` (discharge/charge watts).
    pub battery_draw: Option<clevo_core::BatteryDraw>,
    /// Installed memory modules, read once at startup and on demand.
    pub memory_modules: Vec<clevo_core::MemoryModule>,
    /// Processor name / cores / clock / cache (WMI `Win32_Processor`).
    pub cpu_info: Option<clevo_core::CpuInfo>,
    /// Display adapters (WMI `Win32_VideoController`), real GPU first.
    pub gpus: Vec<clevo_core::GpuInfo>,
    /// 显卡实时占用（3D 引擎利用率 + 已用专用显存）。
    ///
    /// 这两项走 WMI 性能计数器，单次查询在开发机上要 400ms 左右——
    /// 所以只按需采样（进设备页、点重新读取），绝不放进 100ms 的 tick。
    pub gpu_load: Option<clevo_core::GpuLoad>,
    /// 独显频率/温度/功耗（`nvidia-smi`，约 35–70 ms，只跟着 GPU 采样一起走）。
    pub gpu_status: Option<clevo_core::GpuStatus>,
    pub gpu_load_due: bool,
    /// 物理磁盘与本地卷（原厂监控页的硬盘一栏）。存储服务要 600ms+，只按需采。
    pub disks: Vec<clevo_core::DiskInfo>,
    pub volumes: Vec<clevo_core::VolumeInfo>,
    pub storage_due: bool,

    pub telemetry: TelemetryData,
    pub temp_history: Vec<(u8, u8)>,
    pub cpu_load: f64,
    pub ram_percent: f64,
    pub ram_used_gb: f64,
    pub ram_total_gb: f64,
    pub on_battery: bool,
    pub battery_percent: Option<u8>,

    pub emergency_cooling_enabled: bool,
    /// 用户是真的要退出进程（而不是把窗口收进托盘）。
    ///
    /// 收尾（停除尘、撤强冷、还原 gamma）只该在真退出时跑：收进托盘后进程还活着，
    /// 护眼滤镜与高温熔断必须继续生效，否则「关一下窗口」就把安全网撤了。
    pub quitting: bool,
    pub emergency_active: bool,
    /// Fan dust-cleaning routine: every start carries a deadline so the UI can
    /// always show a running state and stop it (manually or on timeout).
    pub anti_dust_active: bool,
    pub anti_dust_until: Option<Instant>,
    pub minimize_to_tray: bool,
    pub auto_start: bool,
    /// 用户**想要**的「开机自启」。`auto_start` 是计划任务当前在不在，
    /// 这一份是意图：任务被系统更新/清理工具删掉时，靠它把设置补回来。
    /// 之前两者共用一个字段，于是「读实际值 → 写回配置」把意图一起抹掉了，
    /// 自愈逻辑实际上只生效过一次。
    pub auto_start_intent: bool,
    /// 屏幕提示条是否开启（设置页可关，关掉后 osd::notify 全部静默）。
    pub osd_enabled: bool,
    /// ACPI 桥 Fn 事件通道的当前状态（监听中 / 不可用）。
    pub fn_listener: clevo_core::ListenerState,
    /// EC 是否愿意把自定义风扇表读回来（读不回来就不能写，见 `hw::ec_fan_table_available`）。
    pub ec_fan_table: bool,
    /// 切性能模式时是否连带改 Windows 侧策略（原厂就是这么连动的）。
    pub perf_profile_link: bool,
    /// 待下发的联动请求。powercfg 一次要 100–250ms，不能让 UI 线程扛。
    perf_profile_due: Option<clevo_core::PowerMode>,
    pub oem_installed: bool,
    pub oem_running: bool,
    pub status_message: Option<String>,
    pub status_expires_at: Option<Instant>,
    pub tray: Option<Arc<Tray>>,
    last_tray_menu: Option<TraySig>,
    last_tray_tip: String,
}

impl AppState {
    pub fn new(live_probe: bool) -> Self {
        let (hw, diagnostics): (Arc<dyn HwService>, HardwareDiagnostics) = if live_probe {
            create_hw_service_with_diag()
        } else {
            (
                Arc::new(MockHwService::new()),
                HardwareDiagnostics::default(),
            )
        };
        let capabilities = hw.capabilities();
        let is_live_hardware = hw.is_live_hardware();
        let power_mode = hw.get_power_mode();
        let fan_mode = hw.get_fan_mode();
        let fan_offset = hw.get_fan_offset();
        let turbo_fan = hw.get_turbo_fan();
        let kb = hw.get_keyboard_state();
        let kb_on = kb.is_powered;
        let battery_limit = hw.get_battery_charge_limit();
        let kb_hw = hw.get_keyboard_hw_settings();
        let gpu_mux = hw.get_gpu_mux_state();
        let touchpad_enabled = hw.is_touchpad_enabled();
        let telemetry = hw.read_telemetry().unwrap_or_default();
        let metrics = query_system_metrics();
        let pwr = query_system_power_state();

        let (oem_installed, oem_running) = if live_probe {
            (
                oem_service::is_oem_service_installed(),
                oem_service::is_oem_service_running(),
            )
        } else {
            (false, false)
        };

        let cfg = if live_probe {
            load_config()
        } else {
            AppConfig::default()
        };

        // 护眼滤镜改的是显卡 gamma 表，进程被强杀时来不及还原，屏幕会一直
        // 泛黄。启动时先归零一次，把上一次残留的色偏清掉（面板的等级也因此
        // 从 0 开始，与实际显示一致）。
        if live_probe {
            let _ = clevo_core::set_blue_light_filter(0);
        }

        // 引导灯效覆盖是 EC 上的 app setting，必须在 `hw` 被移进结构体之前读。
        let osd_enabled = cfg.osd_enabled;
        crate::osd::set_enabled(osd_enabled);
        // 启动时不读 EC 的引导灯效位：这一步要经 ReadAppSettings 进驱动，
        // 放到切换灯效页时再读（见 `refresh_boot_effect`），启动路径只做零风险的事。
        let boot_effect_override = false;
        // 风扇表能不能读回来，同样要在 `hw` 被移进字段之前问一次。
        let ec_fan_table = if live_probe {
            hw.ec_fan_table_available()
        } else {
            false
        };
        // 固件功耗墙要在 `hw` 被移进字段之前读出来。
        let power_limits = if live_probe {
            hw.read_power_limits()
        } else {
            Some(clevo_core::PowerLimits {
                pl1_mw: 65_000,
                pl2_mw: 115_000,
            })
        };

        let bg = Arc::new(Mutex::new(BgShared {
            emergency_cooling_enabled: cfg.emergency_cooling,
            emergency_active: false,
            kb_powered: kb.is_powered,
            kb_sleep_timeout_seconds: kb.sleep_timeout_seconds,
            kb_mode: kb.mode,
            kb_speed: kb.speed,
            kb_color: kb.left_color,
        }));

        let hotkey_ctrl = Arc::new(HotkeyController::new(cfg.hotkey.clone()));

        let (refresh_hz, available_refresh_rates) = if live_probe {
            clevo_core::query_refresh_rates()
        } else {
            (165, vec![60, 165])
        };

        Self {
            hw,
            bg,
            hotkey_ctrl,
            hotkey: cfg.hotkey,
            recording_hotkey: false,
            hotkey_registered: true,
            persist_enabled: true,
            capabilities,
            diagnostics,
            is_live_hardware,
            // G-Helper 式的常驻面板默认停在总览页，用户一眼看到温度与模式
            tab: Tab::Overview,
            dark: cfg.dark,
            accent_idx: cfg.accent_idx.min(crate::theme::ACCENTS.len() - 1),
            glass_transparency: cfg.glass_transparency.clamp(0.0, 0.90),
            power_mode,
            fan_mode,
            fan_offset,
            turbo_fan,
            fan_curve: clevo_core::normalize_fan_curve(&cfg.fan_curve),
            fan_curve_enabled: cfg.fan_curve_enabled,
            fan_curve_grab: None,
            live_left: kb.left_color,
            live_mid: kb.middle_color,
            live_right: kb.right_color,
            battery_limit,
            kb_hw,
            gpu_mux,
            gpu_mux_pending: None,
            touchpad_enabled,
            refresh_hz,
            available_refresh_rates,
            blue_light_level: cfg.blue_light_level.min(3),
            color_temp: cfg.color_temp.clamp(3000, 8500),
            monitor_timeout_min: if live_probe {
                clevo_core::monitor_timeout_minutes()
            } else {
                10
            },
            system_dark: if live_probe {
                clevo_core::system_dark_mode()
            } else {
                None
            },
            display_brightness: if live_probe {
                clevo_core::display_brightness()
            } else {
                Some(70)
            },
            camera_allowed: if live_probe {
                clevo_core::camera_allowed()
            } else {
                Some(true)
            },
            icc_profiles: clevo_core::available_profiles(),
            icc_current: clevo_core::current_profile(),
            battery_draw: if live_probe {
                clevo_core::battery_draw()
            } else {
                // 模拟模式给一组演示读数，预览图与无头截图才不会全是「读取中…」。
                Some(clevo_core::BatteryDraw {
                    discharge_mw: 0,
                    charge_mw: 24_400,
                    remaining_mwh: 28_400,
                    voltage_mv: 16_700,
                    discharging: false,
                    charging: true,
                    online: true,
                })
            },
            gpu_load: if live_probe {
                // 真实查询要 400ms，启动时不同步做；init_state 会 request，tick 派后台线程补
                None
            } else {
                Some(clevo_core::GpuLoad {
                    usage_pct: 12,
                    dedicated_used_bytes: 1_342_177_280,
                })
            },
            gpu_status: if live_probe {
                None
            } else {
                Some(clevo_core::GpuStatus {
                    core_mhz: 2295,
                    memory_mhz: 8000,
                    temp_c: 70,
                    power_w: 22.6,
                })
            },
            gpu_load_due: false,
            disks: if live_probe {
                Vec::new()
            } else {
                vec![clevo_core::DiskInfo {
                    model: "WD PC SN540 SDDPNPF-512G".to_string(),
                    size_bytes: 512 * 1024 * 1024 * 1024,
                    media: "固态".to_string(),
                    interface: "NVMe".to_string(),
                }]
            },
            volumes: if live_probe {
                Vec::new()
            } else {
                vec![
                    clevo_core::VolumeInfo {
                        letter: "C:".to_string(),
                        label: String::new(),
                        total_bytes: 199 * 1024 * 1024 * 1024,
                        free_bytes: 75 * 1024 * 1024 * 1024,
                    },
                    clevo_core::VolumeInfo {
                        letter: "D:".to_string(),
                        label: "新加卷".to_string(),
                        total_bytes: 477 * 1024 * 1024 * 1024,
                        free_bytes: 42 * 1024 * 1024 * 1024,
                    },
                ]
            },
            storage_due: false,
            memory_modules: if live_probe {
                clevo_core::memory_modules()
            } else {
                vec![clevo_core::MemoryModule {
                    locator: "Controller0-ChannelA-DIMM0".to_string(),
                    capacity_bytes: 16 * 1024 * 1024 * 1024,
                    speed_mhz: 4800,
                    configured_mhz: 4800,
                    manufacturer: "Crucial Technology".to_string(),
                    part_number: "CT16G56C46S5.M8G1".to_string(),
                }]
            },
            cpu_info: if live_probe {
                clevo_core::cpu_info()
            } else {
                Some(clevo_core::CpuInfo {
                    name: "12th Gen Intel(R) Core(TM) i7-12650H".to_string(),
                    cores: 10,
                    threads: 16,
                    max_mhz: 2300,
                    current_mhz: 3420,
                    l2_kb: 9728,
                    l3_kb: 24576,
                })
            },
            gpus: if live_probe {
                clevo_core::video_controllers()
            } else {
                vec![clevo_core::GpuInfo {
                    name: "NVIDIA GeForce RTX 4060 Laptop GPU".to_string(),
                    driver_version: "31.0.15.3197".to_string(),
                    vram_bytes: 4_293_918_720,
                    current_refresh_hz: 165,
                }]
            },
            kb_zone: KeyboardZone::All,
            boot_effect_override,
            anti_dust_on_boot: cfg.anti_dust_on_boot,
            power_plan: if live_probe {
                clevo_core::active_plan()
            } else {
                Some(PowerPlan::Balanced)
            },
            cpu_limits: if live_probe {
                clevo_core::read_cpu_limits()
            } else {
                Some(clevo_core::CpuLimits::default())
            },
            cpu_tuning: if live_probe {
                clevo_core::read_cpu_tuning()
            } else {
                Some(clevo_core::CpuTuning::default())
            },
            power_limits,
            battery_health: None,
            battery_history: None,
            battery_health_due: false,
            battery_history_due: false,
            battery_refresh_started: cfg.battery_refresh_started,
            battery_refresh_lifted: cfg.battery_refresh_lifted,
            battery_refresh_noted: cfg.battery_refresh_noted,
            kb,
            kb_on,
            kb_pending: None,
            temp_history: vec![(telemetry.cpu_temp_c.max(48), telemetry.gpu_temp_c.max(42)); 16],
            telemetry,
            cpu_load: 18.0,
            ram_percent: metrics.ram_usage_percent,
            ram_used_gb: metrics.ram_used_gb,
            ram_total_gb: metrics.ram_total_gb,
            on_battery: pwr.on_battery,
            battery_percent: pwr.battery_percent,
            emergency_cooling_enabled: cfg.emergency_cooling,
            emergency_active: false,
            anti_dust_active: false,
            anti_dust_until: None,
            minimize_to_tray: cfg.minimize_to_tray,
            quitting: false,
            auto_start: if live_probe {
                autostart::is_auto_start_enabled()
            } else {
                false
            },
            auto_start_intent: cfg.auto_start,
            osd_enabled,
            fn_listener: clevo_core::fnkeys::state(),
            ec_fan_table,
            perf_profile_link: cfg.perf_profile_link,
            perf_profile_due: None,
            oem_installed,
            oem_running,
            status_message: None,
            status_expires_at: None,
            tray: None,
            last_tray_menu: None,
            last_tray_tip: String::new(),
        }
    }

    pub fn sync_tray(&mut self) {
        let Some(tray) = &self.tray else {
            return;
        };
        let gpu_part = if self.telemetry.is_gpu_active {
            format!("GPU {}°C", self.telemetry.gpu_temp_c)
        } else {
            "GPU 休眠".to_string()
        };
        let tip = format!(
            "Clevo Helper · CPU {}°C · {} · {}{}",
            self.telemetry.cpu_temp_c,
            gpu_part,
            self.power_mode.label(),
            if self.turbo_fan { " (强冷)" } else { "" }
        );
        if tip != self.last_tray_tip {
            tray.set_tooltip(&tip);
            self.last_tray_tip = tip;
        }
        let sig = TraySig {
            power_mode: self.power_mode,
            fan_mode: self.fan_mode,
            preset: self.current_preset(),
            turbo_fan: self.turbo_fan,
            anti_dust: self.anti_dust_active,
            fan_control: self.capabilities.supports_fan_control,
            kb_on: self.kb_switch_on(),
            backlight: self.capabilities.has_keyboard_backlight,
            blue_light: self.blue_light_level,
            osd_enabled: self.osd_enabled,
        };
        if self.last_tray_menu != Some(sig) {
            tray.set_menu(build_tray_menu(sig));
            // 托盘菜单重建成什么样，只有日志能事后追溯：用户反馈「勾选不对」时
            // 直接看这行就知道程序当时认为的状态是什么。
            crate::startup_log(&format!(
                "tray menu: mode={} fan={} preset={:?} turbo={} dust={} osd={} kb={} blue={}",
                sig.power_mode.label(),
                sig.fan_mode.label(),
                sig.preset.map(|p| p.label()),
                sig.turbo_fan,
                sig.anti_dust,
                sig.osd_enabled,
                sig.kb_on,
                sig.blue_light
            ));
            self.last_tray_menu = Some(sig);
        }
    }

    pub fn set_status_toast(&mut self, msg: impl Into<String>) {
        self.status_message = Some(msg.into());
        self.status_expires_at = Some(Instant::now() + Duration::from_secs(3));
    }

    pub fn clear_status(&mut self) {
        self.status_message = None;
        self.status_expires_at = None;
    }

    /// 还在有效期内的提示文案。视图每帧都会问一次，所以过期判断放这里，
    /// 不依赖遥测帧（面板隐藏时没有遥测帧，提示会一直挂着）。
    pub fn active_status_message(&self) -> Option<&str> {
        let expires = self.status_expires_at?;
        if Instant::now() >= expires {
            return None;
        }
        self.status_message.as_deref()
    }

    /// 面板收在托盘里时的遥测落地：只更新硬件读数与历史曲线，**不动**负载/
    /// 内存/电池这些按需采样的数字（它们归可见态采样管，这里写 0 会让刚唤回的
    /// 第一帧显示成 0%）。调用方用 `update_if` + 返回 false 避免重建视图树。
    pub fn apply_hidden_telemetry(&mut self, telemetry: TelemetryData) {
        let cpu_t = telemetry.cpu_temp_c;
        let gpu_t = if telemetry.is_gpu_active {
            telemetry.gpu_temp_c
        } else {
            0
        };
        if self.temp_history.len() >= 45 {
            self.temp_history.remove(0);
        }
        self.temp_history.push((cpu_t, gpu_t));
        self.telemetry = telemetry;
    }

    pub fn apply_telemetry_snapshot(&mut self, snap: TelemetrySnapshot) {
        if let Some(exp) = self.status_expires_at
            && Instant::now() >= exp
        {
            self.clear_status();
        }
        let cpu_t = snap.telemetry.cpu_temp_c;
        let gpu_t = if snap.telemetry.is_gpu_active {
            snap.telemetry.gpu_temp_c
        } else {
            0
        };
        if self.temp_history.len() >= 45 {
            self.temp_history.remove(0);
        }
        self.temp_history.push((cpu_t, gpu_t));

        self.telemetry = snap.telemetry;
        self.cpu_load = snap.cpu_load;
        self.ram_percent = snap.ram_percent;
        self.ram_used_gb = snap.ram_used_gb;
        self.ram_total_gb = snap.ram_total_gb;
        self.on_battery = snap.on_battery;
        self.battery_percent = snap.battery_percent;
        self.power_mode = snap.power_mode;
        self.fan_mode = snap.fan_mode;
        self.turbo_fan = snap.turbo_fan;
        self.emergency_active = snap.emergency_active;
        self.sync_tray();
    }

    /// 当前状态正好等于哪个档位；组合不匹配（例如手动改成性能模式 + 静音风扇）返回 None。
    pub fn current_preset(&self) -> Option<Preset> {
        Preset::ALL
            .into_iter()
            .find(|preset| self.power_mode == preset.power() && self.fan_mode == preset.fan())
    }

    /// 一键应用档位：先模式、再风扇、最后把转速加成归零（三处都写 EC，顺序不能倒）。
    pub fn apply_preset(&mut self, preset: Preset) {
        self.set_power_mode(preset.power());
        // 模式写失败时不要继续动风扇，否则界面会出现半套状态。
        if self.power_mode != preset.power() {
            return;
        }
        if self.capabilities.supports_fan_control {
            self.set_fan_mode(preset.fan());
        }
        if self.capabilities.supports_fan_offset && self.fan_offset != 0 {
            match self.hw.set_fan_offset(0) {
                Ok(()) => self.fan_offset = 0,
                Err(e) => {
                    self.set_status_toast(format!("转速加成归零失败：{}", e.message));
                    return;
                }
            }
        }
        let fan_part = if self.capabilities.supports_fan_control {
            format!(" + {}风扇", preset.fan().label())
        } else {
            String::new()
        };
        crate::osd::notify(
            crate::osd::OsdIcon::Mode,
            format!("{}档", preset.label()),
            format!("{}{}", preset.power().label(), fan_part),
        );
        self.set_status_toast(format!(
            "已切到「{}」：{}{}",
            preset.label(),
            preset.power().label(),
            fan_part
        ));
    }

    pub fn set_power_mode(&mut self, mode: PowerMode) {
        match self.hw.set_power_mode(mode) {
            Ok(()) => {
                // 原厂 IPC：把「模式变了」写进 OutLog，装着的原厂软件能跟上。
                let _ = clevo_core::oem_ipc::power_mode(mode as u8);
                self.power_mode = mode;
                self.fan_mode = self.hw.get_fan_mode();
                self.fan_offset = self.hw.get_fan_offset();
                self.turbo_fan = self.hw.get_turbo_fan();
                self.status_message = None;
                self.sync_tray();
                if self.perf_profile_link && self.is_live_hardware {
                    let profile = clevo_core::profile_for(mode);
                    self.request_perf_profile(mode);
                    crate::osd::notify(crate::osd::OsdIcon::Mode, mode.label(), profile.describe());
                } else {
                    crate::osd::notify(crate::osd::OsdIcon::Mode, "性能模式", mode.label());
                }
                // OSD 可以被用户关掉；状态条这句话保证任何情况下都有回应。
                self.set_status_toast(format!("性能模式已切换到「{}」", mode.label()));
            }
            Err(e) => self.status_message = Some(e.message),
        }
    }

    /// 排一个联动请求；真正的 powercfg 由 tick 线程做。
    pub fn request_perf_profile(&mut self, mode: clevo_core::PowerMode) {
        self.perf_profile_due = Some(mode);
    }

    /// tick 线程取走联动请求（一次 powercfg 100–250ms，不能占 UI 线程）。
    pub fn take_perf_profile_request(&mut self) -> Option<clevo_core::PowerMode> {
        self.perf_profile_due.take()
    }

    /// 采纳 tick 线程读到/写好的 Windows 侧结果，界面与状态一起对齐。
    pub fn adopt_os_profile(
        &mut self,
        plan: Option<clevo_core::PowerPlan>,
        limits: Option<clevo_core::CpuLimits>,
        tuning: Option<clevo_core::CpuTuning>,
        detail: String,
    ) {
        if plan.is_some() {
            self.power_plan = plan;
        }
        if limits.is_some() {
            self.cpu_limits = limits;
        }
        if tuning.is_some() {
            self.cpu_tuning = tuning;
        }
        self.set_status_toast(detail);
    }

    /// 开关「性能模式联动电源策略」。
    pub fn toggle_perf_profile_link(&mut self) {
        self.perf_profile_link = !self.perf_profile_link;
        self.persist_config();
        if self.perf_profile_link {
            self.set_status_toast(
                "已开启联动：切性能模式会一起改电源方案、处理器上限与睿频".to_string(),
            );
        } else {
            self.set_status_toast(
                "已关闭联动：切性能模式只改 EC 模式，Windows 策略自己管".to_string(),
            );
        }
    }

    pub fn toggle_emergency_cooling(&mut self) {
        self.emergency_cooling_enabled = !self.emergency_cooling_enabled;
        if let Ok(mut bg) = self.bg.lock() {
            bg.emergency_cooling_enabled = self.emergency_cooling_enabled;
        }
        // Turning the guard off must also release the full-speed override it
        // switched on, otherwise the fans keep roaring with no visible owner.
        let released_override = if !self.emergency_cooling_enabled && self.emergency_active {
            self.emergency_active = false;
            if let Ok(mut bg) = self.bg.lock() {
                bg.emergency_active = false;
            }
            let released = self.hw.set_turbo_fan(false);
            self.turbo_fan = false;
            self.fan_mode = self.hw.get_fan_mode();
            self.sync_tray();
            if let Err(e) = &released {
                self.set_status_toast(format!(
                    "已关闭熔断保护，但强冷指令未能撤销：{}（风扇可能仍在满转）",
                    e.message
                ));
            }
            true
        } else {
            false
        };
        // Keep the user's choice across restarts.
        self.persist_config();
        // One message per click: the release note used to be overwritten by the
        // generic "已关闭" line, so the user never learned the fans were freed.
        self.set_status_toast(match (self.emergency_cooling_enabled, released_override) {
            (true, _) => "高温熔断已开启：CPU ≥ 94℃ 或 GPU ≥ 86℃ 持续 4 秒将强制满转".to_string(),
            (false, true) => "高温熔断已关闭，强冷覆盖已解除".to_string(),
            (false, false) => "高温熔断已关闭，温度过高时不再自动强冷".to_string(),
        });
    }

    pub fn set_fan_mode(&mut self, mode: FanMode) {
        // The dust routine owns the fans while it runs, so choosing a profile ends
        // it first — otherwise two owners keep writing the same EC sub-command.
        let stopped_dust = self.halt_anti_dust();
        match self.hw.set_fan_mode(mode) {
            Ok(()) => {
                let _ = clevo_core::oem_ipc::fan_mode(mode as u8);
                self.fan_mode = mode;
                self.status_message = None;
                // 强冷必须在风扇策略写完之后才清：EC 收到风扇策略会把强冷位重新拉起来，
                // 顺序反过来的表现就是「点了自动，强冷还亮着、风扇继续满转」。
                self.turbo_fan = self.hw.get_turbo_fan();
                let mut turbo_error: Option<String> = None;
                if self.turbo_fan && mode != FanMode::Maximum {
                    match self.hw.set_turbo_fan(false) {
                        Ok(()) => self.turbo_fan = false,
                        Err(e) => turbo_error = Some(e.message),
                    }
                }
                self.sync_tray();
                crate::osd::notify(crate::osd::OsdIcon::Fan, "风扇策略", mode.label());
                // 一条消息说完所有结果：切换成功、顺带停了除尘、强冷没撤销。
                let mut note = if stopped_dust {
                    format!("已切换到「{}」，风扇除尘已停止", mode.label())
                } else {
                    format!("风扇策略已切换为「{}」", mode.label())
                };
                if let Some(err) = turbo_error {
                    note.push_str(&format!("（强冷未能关闭：{}）", err));
                }
                self.set_status_toast(note);
            }
            Err(e) => self.status_message = Some(e.message),
        }
    }

    pub fn step_fan_offset(&mut self, delta: i16) {
        // Manual trimming and the curve both own the same EC field, so trimming
        // by hand hands the fans back to the manual channel first.
        let left_curve = self.fan_curve_enabled;
        if left_curve {
            self.fan_curve_enabled = false;
            self.persist_config();
            self.set_status_toast("已关闭自定义风扇曲线：转速加成改回手动调整");
        }
        let next = (i16::from(self.fan_offset) + delta).clamp(0, 100) as u8;
        match self.hw.set_fan_offset(next) {
            Ok(()) => {
                self.fan_offset = next;
                // 不要把刚说过的「曲线已关闭」用一句“成功”清掉。
                if !left_curve {
                    self.status_message = None;
                }
            }
            Err(e) => self.status_message = Some(e.message),
        }
    }

    /// The hottest core the curve is driven by, or `None` when no temperature is
    /// known yet (a freshly started panel shows 0℃ until its first sample).
    pub fn fan_curve_temp(&self) -> Option<u8> {
        let gpu = if self.telemetry.is_gpu_active {
            self.telemetry.gpu_temp_c
        } else {
            0
        };
        let hottest = self.telemetry.cpu_temp_c.max(gpu);
        (hottest > 0).then_some(hottest)
    }

    /// The duty the curve asks for right now.
    pub fn fan_curve_target(&self) -> Option<u8> {
        self.fan_curve_temp()
            .map(|temp| self.fan_curve_target_at(temp))
    }

    /// The duty the curve asks for at a given temperature.
    pub fn fan_curve_target_at(&self, temp_c: u8) -> u8 {
        clevo_core::curve_duty(&self.fan_curve, temp_c)
    }

    pub fn toggle_fan_curve(&mut self) {
        let next = !self.fan_curve_enabled;
        if next
            && !(self.capabilities.supports_fan_control && self.capabilities.supports_fan_offset)
        {
            self.set_status_toast("本机型没有可写的风扇通道，无法接管风曲线");
            return;
        }
        self.fan_curve_enabled = next;
        self.persist_config();
        if next {
            let applied = self.poll_fan_curve();
            let target = self
                .fan_curve_target()
                .map(|d| format!("{d}%"))
                .unwrap_or_else(|| "等待首个温度采样".to_string());
            self.set_status_toast(format!(
                "已接管风扇曲线：目标 {target}{}",
                if applied { "" } else { "（已下发）" }
            ));
        } else {
            // Hand the fans back to the EC's own curve instead of freezing at the
            // last computed duty.
            let cleared = self.hw.set_fan_offset(0);
            self.fan_offset = 0;
            self.set_status_toast(match &cleared {
                Ok(()) => "已关闭自定义风扇曲线：风扇交回 EC 自动策略".to_string(),
                Err(e) => format!("已关闭风扇曲线，但转速加成清零失败：{}", e.message),
            });
        }
    }

    /// Move one curve point. Temperature is kept inside its neighbours so the
    /// curve cannot fold over while dragging.
    pub fn drag_fan_point(&mut self, index: usize, temp: u8, duty: u8) {
        if index >= self.fan_curve.len() {
            return;
        }
        let low = if index == 0 {
            20
        } else {
            self.fan_curve[index - 1].0.saturating_add(1)
        };
        let high = if index + 1 >= self.fan_curve.len() {
            100
        } else {
            self.fan_curve[index + 1].0.saturating_sub(1)
        };
        let temp = temp.clamp(low.max(20), high.max(low));
        self.fan_curve[index] = (temp, duty.min(100));
    }

    pub fn end_fan_curve_drag(&mut self) {
        if self.fan_curve_grab.take().is_some() {
            self.fan_curve = clevo_core::normalize_fan_curve(&self.fan_curve);
            self.persist_config();
            if self.fan_curve_enabled {
                self.poll_fan_curve();
            }
        }
    }

    pub fn reset_fan_curve(&mut self) {
        self.fan_curve = clevo_core::DEFAULT_FAN_CURVE.to_vec();
        self.fan_curve_grab = None;
        self.persist_config();
        if self.fan_curve_enabled {
            self.poll_fan_curve();
        }
        self.set_status_toast("风扇曲线已恢复默认");
    }

    /// One second of curve control using the panel's own last sample (used by the
    /// UI and by tests).
    pub fn poll_fan_curve(&mut self) -> bool {
        match self.fan_curve_temp() {
            Some(temp) => self.poll_fan_curve_at(temp),
            None => false,
        }
    }

    /// Curve control driven by a temperature the caller already sampled. The
    /// tick thread passes the fresh value because the panel does not push
    /// telemetry into the view while it sits in the tray.
    pub fn poll_fan_curve_at(&mut self, hottest_c: u8) -> bool {
        if !self.fan_curve_enabled
            || !self.capabilities.supports_fan_control
            || !self.capabilities.supports_fan_offset
            || hottest_c == 0
        {
            return false;
        }
        // 强冷 / 除尘 / 熔断都用自己的覆盖，曲线让路，避免两个主人抢同一字段。
        if self.turbo_fan || self.anti_dust_active || self.emergency_active {
            return false;
        }
        let target = clevo_core::curve_duty(&self.fan_curve, hottest_c);
        // 小于 3% 的变化不值得写 EC（每次写入都是一条 DCHU 命令）。
        if (i16::from(target) - i16::from(self.fan_offset)).abs() < 3 {
            return false;
        }
        match self.hw.set_fan_offset(target) {
            Ok(()) => {
                self.fan_offset = target;
                true
            }
            Err(e) => {
                self.fan_curve_enabled = false;
                self.persist_config();
                self.set_status_toast(format!(
                    "风扇曲线写入被 EC 拒绝：{}，已退回自动策略",
                    e.message
                ));
                false
            }
        }
    }

    pub fn toggle_turbo(&mut self) {
        let stopped_dust = self.halt_anti_dust();
        let next = !self.turbo_fan;
        // The high-temp guard keeps fans at full speed through the same EC
        // override. Letting the switch clear it while the guard still believes
        // it owns the fans would leave "强冷已关闭" on screen and the fans
        // roaring again four seconds later, so the guard is released with it.
        let released_guard = !next && self.emergency_active;
        match self.hw.set_turbo_fan(next) {
            Ok(()) => {
                self.turbo_fan = next;
                self.fan_mode = self.hw.get_fan_mode();
                if released_guard {
                    self.emergency_active = false;
                    self.emergency_cooling_enabled = false;
                    if let Ok(mut bg) = self.bg.lock() {
                        bg.emergency_active = false;
                        bg.emergency_cooling_enabled = false;
                    }
                    self.persist_config();
                }
                self.status_message = None;
                self.sync_tray();
                let text = match (released_guard, stopped_dust) {
                    (true, _) => "已关闭强冷：高温熔断同时被关闭，否则 4 秒后会再次强制满转",
                    (false, true) if next => "强冷已开启，风扇除尘已停止",
                    (false, true) => "强冷已关闭，风扇除尘已停止",
                    (false, false) if next => "强冷已开启，风扇将保持满转",
                    (false, false) => "强冷已关闭，风扇恢复正常策略",
                };
                self.set_status_toast(text);
                let detail = if next {
                    "风扇保持满转"
                } else if released_guard {
                    "已关闭，高温熔断一并解除"
                } else {
                    "风扇恢复正常策略"
                };
                let title = if next {
                    "强冷已开启"
                } else {
                    "强冷已关闭"
                };
                crate::osd::notify(crate::osd::OsdIcon::Bolt, title, detail);
            }
            Err(e) => self.status_message = Some(e.message),
        }
    }

    pub fn set_kb_power(&mut self, on: bool) {
        if on {
            crate::touch_keyboard_activity();
        }
        self.hw.set_keyboard_power(on);
        self.kb = self.hw.get_keyboard_state();
        self.kb_on = on;
        self.kb_pending = if self.kb.is_powered == on {
            None
        } else {
            Some(on)
        };
        if let Ok(mut bg) = self.bg.lock() {
            bg.kb_powered = self.kb.is_powered;
        }
        if !on {
            self.live_left = RgbColor::new(20, 20, 24);
            self.live_mid = self.live_left;
            self.live_right = self.live_left;
        } else {
            self.live_left = self.kb.left_color;
            self.live_mid = self.kb.middle_color;
            self.live_right = self.kb.right_color;
        }
        // 背光开关是「按下去就得有反应」的动作：EC 改完立刻回一句，
        // 否则在暗光下看不出灯是本来灭还是点没生效。
        // 提示按**请求值**说话：EC 的读回有一帧延迟，用读回值会把「刚关掉」
        // 报成「已打开」，看起来就像点了没生效。
        if self.kb.is_powered == on {
            self.set_status_toast(if on {
                "键盘背光已打开"
            } else {
                "键盘背光已关闭（灯效与颜色保留）"
            });
        } else {
            self.set_status_toast(format!(
                "背光{}指令已发出，但 EC 读回仍是{}（稍后会跟手）",
                if on { "打开" } else { "关闭" },
                if on { "开" } else { "关" }
            ));
        }
    }

    /// 背光开关给 UI 用的读数：有待确认意图时先按意图走。
    pub fn kb_switch_on(&self) -> bool {
        self.kb_pending.unwrap_or(self.kb.is_powered)
    }

    /// 背光开/关：按面板意图取反，不跟 EC 的读回延迟打架。
    pub fn toggle_kb_power(&mut self) {
        let next = !self.kb_switch_on();
        self.set_kb_power(next);
    }

    /// Touching brightness / colour / effect implies the backlight should be on.
    /// The EC keeps those values while the light is off, so without this the panel
    /// would change a number and nothing would light up.
    fn ensure_kb_on(&mut self) {
        if !self.kb_switch_on() && self.capabilities.has_keyboard_backlight {
            self.set_kb_power(true);
        }
    }

    /// One step of the brightness stepper. Boundary presses report instead of
    /// silently doing nothing, matching the battery stepper behaviour.
    pub fn step_kb_brightness(&mut self, delta: i8) {
        // 灯关着时有效亮度就是 0（EC 里可能还留着上次的数值）。
        let current = if self.kb.is_powered {
            self.kb.brightness
        } else {
            0
        };
        let raw = current as i8 + delta;
        let next = raw.clamp(0, 4) as u8;
        if next == current {
            self.set_status_toast(if delta < 0 {
                "键盘亮度已是最低（已关灯）"
            } else {
                "键盘亮度已是最亮"
            });
            return;
        }
        if next == 0 {
            // 归零等同于关灯，这句话比「0/4」更有用，别再覆盖它。
            self.set_kb_brightness(next);
            self.set_status_toast("键盘亮度已归零，背光已关闭");
            return;
        }
        self.set_kb_brightness(next);
        self.set_status_toast(format!("键盘背光 {}/4", self.kb.brightness));
    }

    pub fn set_kb_brightness(&mut self, level: u8) {
        let level = level.min(4);
        if level == 0 {
            // 亮度归零在 EC 上只是把亮度字写 0，电源位不动，面板就会出现
            // 「开关还是开、灯却不亮」的假状态。亮度归零等同关灯，把开关
            // 一起关掉，两个控件始终一致；再调亮度时 ensure_kb_on 会重新点亮。
            if self.kb.is_powered {
                self.set_kb_power(false);
            }
            return;
        }
        crate::touch_keyboard_activity();
        self.ensure_kb_on();
        self.hw.set_keyboard_brightness(level);
        self.kb = self.hw.get_keyboard_state();
        if let Ok(mut bg) = self.bg.lock() {
            bg.kb_powered = self.kb.is_powered;
        }
        crate::osd::notify(
            crate::osd::OsdIcon::Keyboard,
            "键盘背光",
            format!("{}/4", self.kb.brightness),
        );
    }

    pub fn set_kb_color(&mut self, color: RgbColor) {
        crate::touch_keyboard_activity();
        self.ensure_kb_on();
        let zone = self.kb_zone;
        self.hw.set_keyboard_color(color, zone);
        self.kb = self.hw.get_keyboard_state();
        if let Ok(mut bg) = self.bg.lock() {
            bg.kb_color = color;
        }
        match zone {
            KeyboardZone::All => {
                self.live_left = color;
                self.live_mid = color;
                self.live_right = color;
            }
            KeyboardZone::Left => self.live_left = color,
            KeyboardZone::Mid => self.live_mid = color,
            KeyboardZone::Right => self.live_right = color,
            // The light bar and the lid logo have no preview in the panel, so
            // only the hardware write matters here.
            KeyboardZone::Lightbar | KeyboardZone::Logo => {}
        }
        let zone_label = zone_label(zone);
        self.set_status_toast(format!("已把「{zone_label}」设为 {}", color_hex(color)));
    }

    /// Picks which lighting zone the colour swatches write to.
    pub fn set_kb_zone(&mut self, zone: KeyboardZone) {
        self.kb_zone = zone;
        self.set_status_toast(format!("色板将写入「{}」", zone_label(zone)));
    }

    /// 灯效页打开时再问一次 EC：引导灯效覆盖现在是不是开着。
    /// 启动时把上次的色温/护眼滤镜重新贴到屏幕上：gamma 表进程退出后会被还原，
    /// 不重贴就等于「设了但重启丢失」。
    pub fn restore_gamma(&mut self) {
        if !self.is_live_hardware {
            return;
        }
        if self.blue_light_level == 0 && self.color_temp == 6500 {
            return;
        }
        match clevo_core::apply_gamma(self.color_temp, self.blue_light_level) {
            Ok(()) => crate::startup_log(&format!(
                "gamma: restored {}K with blue-light level {}",
                self.color_temp, self.blue_light_level
            )),
            Err(e) => crate::startup_log(&format!("gamma: restore failed: {}", e.message)),
        }
    }

    pub fn refresh_boot_effect(&mut self) {
        if self.is_live_hardware {
            self.boot_effect_override = self.hw.get_boot_effect_override();
        }
    }

    pub fn toggle_boot_effect_override(&mut self) {
        let next = !self.boot_effect_override;
        match self.hw.set_boot_effect_override(next) {
            Ok(()) => {
                self.boot_effect_override = next;
                self.set_status_toast(if next {
                    "已开启引导灯效覆盖：开机时保留当前灯效"
                } else {
                    "已关闭引导灯效覆盖：开机显示固件默认灯效"
                });
            }
            Err(e) => self.set_status_toast(format!("设置引导灯效失败：{}", e.message)),
        }
    }

    /// OEM "防尘风扇调动程序" — run the dust routine once right after logon.
    /// 设置页开关：屏幕提示条开/关。
    pub fn toggle_osd(&mut self) {
        self.osd_enabled = !self.osd_enabled;
        crate::osd::set_enabled(self.osd_enabled);
        self.persist_config();
        self.set_status_toast(if self.osd_enabled {
            "已开启屏幕提示条"
        } else {
            "已关闭屏幕提示条，之后不再弹出任何提示"
        });
    }

    /// ACPI 桥送来的一条 Fn 事件：EC 已经动手了，我们只负责「跟状态 + 给提示」。
    pub fn handle_fn_event(&mut self, event: clevo_core::FnEvent) {
        use clevo_core::fnkeys::id;
        self.fn_listener = clevo_core::fnkeys::state();
        match event.id {
            id::MODE_CYCLE => {
                let order = [
                    PowerMode::Quiet,
                    PowerMode::PowerSaving,
                    PowerMode::Entertainment,
                    PowerMode::Performance,
                ];
                let next = match order.iter().position(|m| *m == self.power_mode) {
                    Some(i) => order[(i + 1) % order.len()],
                    None => PowerMode::Quiet,
                };
                self.set_power_mode(next);
            }
            id::FAN_CUSTOM => self.set_fan_mode(FanMode::Custom),
            id::FAN_AUTO => self.set_fan_mode(FanMode::Auto),
            id::FAN_MAX => self.set_fan_mode(FanMode::Maximum),
            id::FAN_TURBO => {
                self.turbo_fan = true;
                crate::osd::notify(crate::osd::OsdIcon::Bolt, "强冷", "EC 已切到强冷，风扇满转");
            }
            id::KB_DIM => self.step_kb_brightness(-1),
            id::KB_BRIGHT => self.step_kb_brightness(1),
            x if id::KB_TOGGLE.contains(&x) => {
                let next = !self.kb.is_powered;
                self.set_kb_power(next);
            }
            id::KB_NEXT_COLOR => {
                // 按 16 色板顺序轮换，和灯效页的色板一致。
                let palette = Self::swatch_palette();
                let current = self.kb.left_color;
                let next = palette
                    .iter()
                    .position(|c| *c == current)
                    .map(|i| palette[(i + 1) % palette.len()])
                    .unwrap_or(palette[0]);
                self.set_kb_color(next);
            }
            x if id::TOUCHPAD.contains(&x) => self.toggle_touchpad(),
            id::CAMERA_OFF => {
                if self.camera_allowed != Some(false) {
                    self.toggle_camera();
                }
            }
            id::CAMERA_ON => {
                if self.camera_allowed != Some(true) {
                    self.toggle_camera();
                }
            }
            id::FN_LOCK_TOGGLE => self.toggle_fn_lock(),
            id::FN_LOCK_OFF => {
                if self.kb_hw.fn_lock {
                    self.toggle_fn_lock();
                }
            }
            id::FN_LOCK_ON => {
                if !self.kb_hw.fn_lock {
                    self.toggle_fn_lock();
                }
            }
            id::AC_IN | id::AC_OUT => {
                let on_ac = event.id == id::AC_IN;
                let _ = self.hw.notify_ac_state(on_ac);
                self.on_battery = !on_ac;
                crate::osd::notify(
                    crate::osd::OsdIcon::Battery,
                    if on_ac {
                        "已接通电源"
                    } else {
                        "已改用电池"
                    },
                    if on_ac {
                        "充电策略按当前上限执行"
                    } else {
                        "功耗与亮度会自动收敛"
                    },
                );
            }
            id::MIC_MUTE => {
                crate::osd::notify(
                    crate::osd::OsdIcon::Guard,
                    "麦克风静音",
                    "由系统音量键接管，面板不改动",
                );
            }
            x if id::LOCKS.contains(&x) => {
                let label = match event.id {
                    199 => "Num Lock 关",
                    200 => "Num Lock 开",
                    201 => "Caps Lock 关",
                    202 => "Caps Lock 开",
                    203 => "Scroll Lock 关",
                    _ => "Scroll Lock 开",
                };
                crate::osd::notify(crate::osd::OsdIcon::Keyboard, label, "锁键状态");
            }
            _ => {}
        }
        self.set_status_toast(format!("Fn 事件：{}", event.describe()));
    }

    /// 灯效页 16 色板的顺序，Fn 换色热键按它轮换。
    pub fn swatch_palette() -> &'static [RgbColor] {
        &SWATCH_PALETTE
    }
}

/// 灯效页色板的固定顺序（Fn 换色与色板按钮共用）。
pub const SWATCH_PALETTE: [RgbColor; 16] = {
    use RgbColor as C;
    [
        C::new(255, 0, 0),
        C::new(255, 96, 0),
        C::new(255, 176, 0),
        C::new(255, 240, 0),
        C::new(170, 255, 0),
        C::new(64, 255, 0),
        C::new(0, 255, 64),
        C::new(0, 255, 190),
        C::new(0, 220, 255),
        C::new(0, 130, 255),
        C::new(48, 64, 255),
        C::new(130, 48, 255),
        C::new(220, 48, 255),
        C::new(255, 48, 190),
        C::new(255, 80, 120),
        C::new(255, 255, 255),
    ]
};

impl AppState {
    pub fn toggle_anti_dust_on_boot(&mut self) {
        self.anti_dust_on_boot = !self.anti_dust_on_boot;
        self.persist_config();
        self.set_status_toast(if self.anti_dust_on_boot {
            "已开启开机除尘：登录后自动执行一次"
        } else {
            "已关闭开机除尘"
        });
    }

    pub fn set_power_plan(&mut self, plan: PowerPlan) {
        if self.power_plan == Some(plan) {
            self.set_status_toast(format!("当前已是「{}」电源计划", plan.label()));
            return;
        }
        if self.simulated() {
            self.power_plan = Some(plan);
            self.set_status_toast(format!("（模拟）已切到「{}」电源计划", plan.label()));
            return;
        }
        match clevo_core::set_plan(plan) {
            Ok(()) => {
                self.power_plan = Some(plan);
                // 处理器状态是「跟着方案走」的设置，换方案后必须重读，
                // 否则界面还在显示上一个方案的上限。
                self.refresh_cpu_limits();
                self.refresh_cpu_tuning();
                self.refresh_power_limits();
                self.set_status_toast(format!("已切换到「{}」电源计划", plan.label()));
            }
            Err(e) => self.set_status_toast(format!("切换电源计划失败：{}", e.message)),
        }
    }

    pub fn refresh_power_plan(&mut self) {
        if let Some(plan) = clevo_core::active_plan() {
            self.power_plan = Some(plan);
        }
    }

    /// 重新读一遍处理器状态；切换电源计划后上限会跟着方案变，必须同步。
    pub fn refresh_cpu_limits(&mut self) {
        self.cpu_limits = clevo_core::read_cpu_limits();
    }

    /// 睿频档位与能效偏好同样是「跟着方案走」的设置。
    pub fn refresh_cpu_tuning(&mut self) {
        self.cpu_tuning = clevo_core::read_cpu_tuning();
    }

    /// 固件功耗墙只读，切模式后重新读一遍（EC 自己会按档位换墙）。
    pub fn refresh_power_limits(&mut self) {
        if self.is_live_hardware {
            self.power_limits = self.hw.read_power_limits();
        }
    }

    /// 切换睿频档位。关掉睿频是唯一能真正压住功耗墙的官方开关，提示要说清代价。
    pub fn set_boost_mode(&mut self, mode: clevo_core::BoostMode) {
        if self.cpu_tuning.map(|t| t.boost) == Some(mode) {
            self.set_status_toast(format!("睿频已经是「{}」", mode.label()));
            return;
        }
        if self.simulated() {
            let epp = self.cpu_tuning.map(|t| t.epp).unwrap_or(0);
            self.cpu_tuning = Some(clevo_core::CpuTuning { boost: mode, epp });
            self.set_status_toast(format!("（模拟）睿频已改为「{}」", mode.label()));
            return;
        }
        match clevo_core::set_boost_mode(mode) {
            Ok(applied) => {
                self.cpu_tuning = Some(applied);
                if mode.limits_turbo() {
                    self.set_status_toast(
                        "睿频已关闭：CPU 不再超过基准频率，续航变长、性能下降".to_string(),
                    );
                } else {
                    self.set_status_toast(format!("睿频已改为「{}」", mode.label()));
                }
            }
            Err(e) => self.set_status_toast(format!("设置睿频档位失败：{}", e.message)),
        }
    }

    /// 能效偏好：0 最偏性能、100 最偏省电。调度器据此决定多愿意冲高频。
    pub fn set_cpu_epp(&mut self, pct: u32) {
        let pct = pct.min(100);
        if self.cpu_tuning.map(|t| t.epp) == Some(pct) {
            self.set_status_toast(format!("能效偏好已经是「{}」", clevo_core::epp_label(pct)));
            return;
        }
        if self.simulated() {
            let boost = self
                .cpu_tuning
                .map(|t| t.boost)
                .unwrap_or(clevo_core::BoostMode::Enabled);
            self.cpu_tuning = Some(clevo_core::CpuTuning { boost, epp: pct });
            self.set_status_toast(format!(
                "（模拟）能效偏好已设为「{}」",
                clevo_core::epp_label(pct)
            ));
            return;
        }
        match clevo_core::set_cpu_epp(pct) {
            Ok(applied) => {
                self.cpu_tuning = Some(applied);
                self.set_status_toast(format!(
                    "能效偏好已设为「{}」（{}%）",
                    clevo_core::epp_label(applied.epp),
                    applied.epp
                ));
            }
            Err(e) => self.set_status_toast(format!("设置能效偏好失败：{}", e.message)),
        }
    }

    /// 步进处理器状态；`upper` 为真时调上限，反之调下限。两者被夹在同一条线上，
    /// 不会出现下限高于上限这种反向状态。
    pub fn step_cpu_limit(&mut self, upper: bool, delta: i32) {
        let Some(current) = self.cpu_limits else {
            self.set_status_toast("没有读到处理器状态设置，无法调整".to_string());
            return;
        };
        let mut min_pct = current.min_pct as i32;
        let mut max_pct = current.max_pct as i32;
        if upper {
            max_pct = (max_pct + delta).clamp(5, 100);
            if max_pct < min_pct {
                min_pct = max_pct;
            }
        } else {
            min_pct = (min_pct + delta).clamp(5, 100);
            if min_pct > max_pct {
                max_pct = min_pct;
            }
        }
        let next = clevo_core::CpuLimits::clamp(min_pct as u32, max_pct as u32);
        if next == current {
            self.set_status_toast(format!("处理器状态已经是 {}", next.label()));
            return;
        }
        match clevo_core::set_cpu_limits(next) {
            Ok(applied) => {
                self.cpu_limits = Some(applied);
                self.set_status_toast(format!(
                    "处理器状态已设为 {}（上限即频率上限）",
                    applied.label()
                ));
            }
            Err(e) => self.set_status_toast(format!("写入处理器状态失败：{}", e.message)),
        }
    }

    /// 「恢复不限制」只把上限放回 100%，下限交给用户/原方案决定——
    /// 高性能方案的下限本来就是 100%，硬改成 5% 会顺带改掉微软的默认行为。
    pub fn reset_cpu_limits(&mut self) {
        let min_pct = self.cpu_limits.map_or(5, |l| l.min_pct);
        match clevo_core::set_cpu_limits(clevo_core::CpuLimits::clamp(min_pct, 100)) {
            Ok(applied) => {
                self.cpu_limits = Some(applied);
                self.set_status_toast(format!(
                    "处理器上限已放回 100%（{}，不限制频率）",
                    applied.label()
                ));
            }
            Err(e) => self.set_status_toast(format!("恢复默认处理器状态失败：{}", e.message)),
        }
    }

    /// 读一次实时充放电功率。WMI 只读，几毫秒，跟遥测一起跑没问题。
    pub fn poll_battery_draw(&mut self) -> bool {
        let next = clevo_core::battery_draw();
        if next == self.battery_draw {
            return false;
        }
        self.battery_draw = next;
        true
    }

    /// 重新读内存条信息（换过条子或改了 BIOS 频率时用）。
    pub fn refresh_memory_modules(&mut self) {
        let modules = clevo_core::memory_modules();
        if modules.is_empty() {
            self.set_status_toast("没有读到内存信息（WMI 查询失败或机型不支持）");
            return;
        }
        let total: f64 = modules.iter().map(|m| m.capacity_gb()).sum();
        self.set_status_toast(format!(
            "已读取 {} 条内存，共 {:.0} GB",
            modules.len(),
            total
        ));
        self.memory_modules = modules;
    }

    /// Runs `powercfg /batteryreport` (about a second); call it off the UI thread.
    /// 把后台线程读到的电池报告装进状态。
    ///
    /// `powercfg /batteryreport` 要跑一秒上下，**绝不能在 UI 线程调用**：之前它写在
    /// `AppHandle::update` 的闭包里，等于每次刷新都把界面冻住一两秒（还跑两遍）。
    pub fn adopt_battery_report(
        &mut self,
        health: Option<clevo_core::BatteryHealth>,
        history: Option<clevo_core::BatteryHistory>,
    ) -> bool {
        let changed = self.battery_history != history;
        if let Some(health) = health {
            self.battery_health = Some(health);
            self.set_status_toast(format!(
                "电池健康度 {}%（设计 {:.1} Wh / 满充 {:.1} Wh）",
                health.health_percent(),
                f64::from(health.design_mwh) / 1000.0,
                f64::from(health.full_mwh) / 1000.0,
            ));
        } else {
            self.set_status_toast("未能读取电池报告（可能是台式机或无电池）");
        }
        self.battery_history = history;
        changed
    }

    /// 电池历史同样是「点一次读一次」：`powercfg` 要跑一秒，不能进节拍。
    pub fn request_battery_history(&mut self) {
        self.battery_history_due = true;
        self.set_status_toast("正在读取电池历史…");
    }

    pub fn take_battery_history_request(&mut self) -> bool {
        std::mem::take(&mut self.battery_history_due)
    }

    pub fn apply_battery_history(&mut self, history: Option<clevo_core::BatteryHistory>) -> bool {
        let changed = self.battery_history != history;
        self.battery_history = history;
        changed
    }

    /// 只刷新 CPU 当前频率（原厂「CPU 频率」的实时值）。
    ///
    /// 返回 `true` 表示读数变了，界面值得重画一次——空闲时频率几秒都不动，
    /// 不比较就直接更新会让整棵树每 5 秒重建一次。
    /// 请求后台采样一次显卡占用（WMI 性能计数器约 400ms，必须离开 UI 与 tick 线程）。
    pub fn request_gpu_load(&mut self) {
        self.gpu_load_due = true;
    }

    /// tick 线程取走请求；没有请求时返回 false，视图树不重建。
    pub fn take_gpu_load_request(&mut self) -> bool {
        std::mem::take(&mut self.gpu_load_due)
    }

    /// 把后台读到的读数写回；值没变返回 false。
    /// 写入独显读数。读数没变就不重建视图树。
    pub fn apply_gpu_status(&mut self, next: Option<clevo_core::GpuStatus>) -> bool {
        if self.gpu_status == next {
            return false;
        }
        self.gpu_status = next;
        true
    }

    pub fn apply_gpu_load(&mut self, next: Option<clevo_core::GpuLoad>) -> bool {
        if next == self.gpu_load {
            return false;
        }
        self.gpu_load = next;
        true
    }

    /// 请求后台读一次磁盘与卷（`MSFT_PhysicalDisk` 600ms+，同理不能占 UI 线程）。
    pub fn request_storage(&mut self) {
        self.storage_due = true;
    }

    pub fn take_storage_request(&mut self) -> bool {
        std::mem::take(&mut self.storage_due)
    }

    /// 把后台读到的磁盘/卷写回；内容没变返回 false。
    pub fn apply_storage(
        &mut self,
        disks: Vec<clevo_core::DiskInfo>,
        volumes: Vec<clevo_core::VolumeInfo>,
    ) -> bool {
        if disks == self.disks && volumes == self.volumes {
            return false;
        }
        self.disks = disks;
        self.volumes = volumes;
        true
    }

    pub fn poll_cpu_clock(&mut self) -> bool {
        let Some(fresh) = clevo_core::cpu_info() else {
            return false;
        };
        let changed = match &self.cpu_info {
            Some(old) => old.current_mhz != fresh.current_mhz || old.name != fresh.name,
            None => true,
        };
        if changed {
            self.cpu_info = Some(fresh);
        }
        changed
    }

    /// 完整重读处理器与显卡（换了驱动、插了外接屏之后用）。
    pub fn refresh_silicon(&mut self) {
        let cpu = clevo_core::cpu_info();
        let gpus = clevo_core::video_controllers();
        if cpu.is_none() && gpus.is_empty() {
            self.set_status_toast("没有读到处理器或显卡信息（WMI 查询失败）");
            return;
        }
        self.set_status_toast(format!("已刷新：{} 个显示适配器", gpus.len()));
        if cpu.is_some() {
            self.cpu_info = cpu;
        }
        self.gpus = gpus;
    }

    /// Asks the tick thread to read the battery report in the background.
    pub fn request_battery_health_refresh(&mut self) {
        self.battery_health_due = true;
        self.set_status_toast("正在读取电池报告…");
    }

    pub fn take_battery_health_request(&mut self) -> bool {
        std::mem::take(&mut self.battery_health_due)
    }

    /// 放电诊断已运行的时长。原厂叫 Battery Refresh：拔电源放到底再充满，
    /// 让电量计重新标定，跑完才知道真实健康度。
    pub fn battery_refresh_elapsed(&self) -> Option<u64> {
        let started = self.battery_refresh_started?;
        Some(now_unix().saturating_sub(started))
    }

    /// 开始放电诊断：记录起点，并临时放开充电上限，否则放完电也充不回来。
    pub fn start_battery_refresh(&mut self) {
        if self.battery_refresh_started.is_some() {
            self.set_status_toast("放电诊断已经在进行中");
            return;
        }
        self.battery_refresh_started = Some(now_unix());
        self.battery_refresh_noted = false;
        self.persist_config();
        let restored = if self.battery_limit.supported && self.battery_limit.enabled {
            let start = self.battery_limit.start_pct;
            let stop = self.battery_limit.stop_pct;
            match self
                .hw
                .set_battery_charge_limit(false, self.battery_limit.start_pct, stop)
            {
                Ok(()) => {
                    self.battery_limit = self.hw.get_battery_charge_limit();
                    self.battery_refresh_lifted = Some((start, stop));
                    self.persist_config();
                    true
                }
                Err(_) => false,
            }
        } else {
            false
        };
        self.set_status_toast(if restored {
            "已开始放电诊断：充电上限已临时放开，请拔掉电源放电到 5% 以下再接回来充满"
        } else {
            "已开始放电诊断：请拔掉电源放电到 5% 以下再接回来充满"
        });
    }

    /// 结束放电诊断：清掉起点、把读数刷新一次，让用户立刻看到结果。
    pub fn stop_battery_refresh(&mut self) {
        if self.battery_refresh_started.take().is_none() {
            self.set_status_toast("当前没有进行中的放电诊断");
            return;
        }
        // 诊断开始时若临时放开了充电上限，这里必须放回去——「开了能关」
        // 不只是按钮状态，也包括被它顺带改掉的设置。
        let restored = match self.battery_refresh_lifted.take() {
            Some((start, stop)) => {
                self.set_battery_limit_preset(true, start, stop);
                self.battery_limit.enabled
            }
            None => false,
        };
        self.persist_config();
        self.battery_health_due = true;
        self.set_status_toast(if restored {
            format!(
                "放电诊断已结束，充电上限已还原为 {}%–{}%，正在重新读取电池报告…",
                self.battery_limit.start_pct, self.battery_limit.stop_pct
            )
        } else {
            "放电诊断已结束，正在重新读取电池报告…".to_string()
        });
    }

    /// 跑满 24 小时就提醒可以收尾了——原厂同样要求「至少 24 小时」。
    pub fn poll_battery_refresh(&mut self) -> bool {
        let Some(elapsed) = self.battery_refresh_elapsed() else {
            return false;
        };
        if elapsed >= 24 * 3600 && !self.battery_refresh_noted {
            self.battery_refresh_noted = true;
            // 提醒过一次就记下来：否则每次重启都会再弹一遍「已满 24 小时」。
            self.persist_config();
            self.set_status_toast("放电诊断已超过 24 小时，可以接回电源充满并结束诊断");
            return true;
        }
        false
    }

    pub fn set_kb_effect(&mut self, mode: RgbEffectMode) {
        crate::touch_keyboard_activity();
        self.ensure_kb_on();
        self.hw.set_keyboard_effect(mode, self.kb.speed);
        self.kb = self.hw.get_keyboard_state();
        if let Ok(mut bg) = self.bg.lock() {
            bg.kb_mode = mode;
        }
        if mode == RgbEffectMode::Static {
            self.live_left = self.kb.left_color;
            self.live_mid = self.kb.middle_color;
            self.live_right = self.kb.right_color;
        }
        self.set_status_toast(format!("灯效已切换为「{}」", mode.label()));
    }

    pub fn step_kb_speed(&mut self, delta: i8) {
        crate::touch_keyboard_activity();
        self.ensure_kb_on();
        let raw = self.kb.speed as i8 + delta;
        let next = raw.clamp(1, 10) as u8;
        if next == self.kb.speed {
            // 到头了要说话，否则按钮像坏了。
            self.set_status_toast(if delta < 0 {
                "灯效速率已是最慢"
            } else {
                "灯效速率已是最快"
            });
            return;
        }
        self.hw.set_keyboard_effect(self.kb.mode, next);
        self.kb = self.hw.get_keyboard_state();
        if let Ok(mut bg) = self.bg.lock() {
            bg.kb_speed = self.kb.speed;
        }
        self.set_status_toast(format!("灯效速率 {}/10", self.kb.speed));
    }

    pub fn persist_config(&self) {
        // 无头渲染（`--scene`）会跑同样的界面代码，包括会产生副作用的动作；
        // 那些是演示数据，绝不能落到用户真实配置里。
        if self.persist_enabled {
            save_config(&AppConfig {
                hotkey: self.hotkey.clone(),
                dark: self.dark,
                accent_idx: self.accent_idx,
                minimize_to_tray: self.minimize_to_tray,
                glass_transparency: self.glass_transparency,
                emergency_cooling: self.emergency_cooling_enabled,
                anti_dust_on_boot: self.anti_dust_on_boot,
                osd_enabled: self.osd_enabled,
                perf_profile_link: self.perf_profile_link,
                auto_start: self.auto_start_intent,
                fan_curve: self.fan_curve.clone(),
                fan_curve_enabled: self.fan_curve_enabled,
                battery_refresh_started: self.battery_refresh_started,
                battery_refresh_noted: self.battery_refresh_noted,
                battery_refresh_lifted: self.battery_refresh_lifted,
                blue_light_level: self.blue_light_level,
                color_temp: self.color_temp,
            });
        }
    }

    /// 无头渲染时关掉落盘：演示动作不应该改用户配置。
    pub fn disable_persistence(&mut self) {
        self.persist_enabled = false;
    }

    pub fn start_hotkey_recording(&mut self) {
        self.recording_hotkey = true;
        self.hotkey_ctrl.pause();
        self.status_message = Some("请按下新快捷键（再次点击录制按钮取消）".into());
        self.status_expires_at = None;
    }

    pub fn cancel_hotkey_recording(&mut self) {
        self.recording_hotkey = false;
        self.hotkey_ctrl.resume();
        self.clear_status();
    }

    pub fn apply_recorded_hotkey(&mut self, binding: HotkeyBinding) {
        self.recording_hotkey = false;
        self.hotkey = binding.clone();
        self.persist_config();
        self.hotkey_ctrl.update_binding(binding);
        self.set_status_toast(format!("唤起快捷键已设为 {}", self.hotkey.display_label()));
    }

    /// 计划任务丢了就把用户想要的「开机自启」补回来。
    ///
    /// 光看任务在不在分不清「用户关掉的」和「被系统更新/清理工具删掉的」，
    /// 所以另存一份意图：意图是开、任务却没了，就重建一次并如实告知。
    pub fn reconcile_auto_start(&mut self, intent: bool) {
        // 老配置没有意图位（字段是后加的）：任务还在就说明用户本来就开着，
        // 把意图补成 true 并落盘，否则下次任务被删掉就再也补不回来。
        if !intent && self.auto_start {
            self.auto_start_intent = true;
            self.persist_config();
            crate::startup_log("autostart: adopted intent from the existing task");
            return;
        }
        self.auto_start_intent = intent;
        // 模拟运行（`--mock` 渲染、单元测试）绝不能真去注册计划任务：
        // 一次控件扫描就会替用户把开机自启打开。
        if self.simulated() {
            return;
        }
        if !should_reconcile_auto_start(intent, self.auto_start) {
            return;
        }
        match autostart::set_auto_start_enabled(true) {
            Ok(()) => {
                self.auto_start = true;
                self.auto_start_intent = true;
                self.persist_config();
                crate::startup_log("autostart: task was missing, re-registered");
                self.set_status_toast("开机自启任务丢失，已重新登记");
            }
            Err(e) => crate::startup_log(&format!("autostart: re-register failed: {e}")),
        }
    }

    /// 睡眠/唤醒后与 EC 对账：重读一遍硬件，把仍然成立的用户意图重新下发。
    ///
    /// 睡眠期间 EC 会被固件、原厂服务或 Fn 键改掉：模式回到默认、强冷被撤、
    /// 背光关掉、充电上限被清空。面板手里的还是睡前那份，于是界面说「强冷
    /// 开着」而风扇其实没转——这比不显示更糟。这里逐项比对，以用户选的为准
    /// 写回去，并把结果如实写进状态条。返回是否发生了需要重绘的变化。
    pub fn reconcile_after_resume(&mut self) -> bool {
        let mut notes: Vec<String> = Vec::new();
        let emergency_active = self.emergency_active;

        // 除尘是有时限的动作，睡眠里的倒计时不可信。这里无条件下发一次「停」：
        // 面板自己开的那次要在醒来时收掉，别的东西（原厂服务、上次强杀前的
        // 残留）留下的也要一起收，否则一觉醒来风扇会在无人看守的状态下狂转。
        // 一条 DCHU 命令的代价，换「醒来一定没有野除尘」。
        let was_dusting = self.anti_dust_active;
        self.anti_dust_active = false;
        self.anti_dust_until = None;
        let _ = self.hw.set_anti_dust(false);
        if was_dusting {
            notes.push("除尘已中止".to_string());
        }

        // 性能模式：固件/原厂服务经常把它拨回默认档。
        let mode = self.hw.get_power_mode();
        if mode != self.power_mode {
            match self.hw.set_power_mode(self.power_mode) {
                Ok(()) => notes.push(format!(
                    "模式被改成{}，已恢复{}",
                    mode.label(),
                    self.power_mode.label()
                )),
                Err(e) => notes.push(format!(
                    "模式被改成{}，恢复失败（{}）",
                    mode.label(),
                    e.message
                )),
            }
        }

        // 强冷要先处理：开强冷本身就会把风扇策略顶回自动（EC 与原厂面板都是这个
        // 语义，面板开强冷时也会清掉策略选择），所以先开强冷再对策略，否则刚写进去
        // 的策略立刻被自己的强冷覆盖掉。熔断在跑的时候不许碰，那是熔断自己的覆盖。
        if !emergency_active {
            let turbo = self.hw.get_turbo_fan();
            if self.turbo_fan && !turbo {
                if self.hw.set_turbo_fan(true).is_ok() {
                    notes.push("强冷被撤，已重新打开".to_string());
                }
            } else if !self.turbo_fan && turbo {
                // 反过来：用户没开却开着，说明是残留覆盖，关掉才和界面一致。
                match self.hw.set_turbo_fan(false) {
                    Ok(()) => notes.push("强冷是残留状态，已关闭".to_string()),
                    Err(e) => notes.push(format!("残留强冷关闭失败（{}）", e.message)),
                }
            }
        }

        // 风扇策略与手动偏移（强冷接管时不写；曲线开着时偏移由 tick 按温度接管）。
        if !self.turbo_fan {
            let fan = self.hw.get_fan_mode();
            if fan != self.fan_mode {
                match self.hw.set_fan_mode(self.fan_mode) {
                    Ok(()) => {
                        notes.push(format!("风扇策略被重置，已恢复{}", self.fan_mode.label()))
                    }
                    Err(e) => notes.push(format!("风扇策略恢复失败（{}）", e.message)),
                }
                if self.hw.get_fan_mode() != self.fan_mode {
                    self.fan_mode = self.hw.get_fan_mode();
                }
            }
            if !self.fan_curve_enabled {
                let offset = self.hw.get_fan_offset();
                if offset != self.fan_offset && self.hw.set_fan_offset(self.fan_offset).is_ok() {
                    notes.push(format!("风扇偏移 {}% → 恢复 {}%", offset, self.fan_offset));
                }
            }
        }

        // 键盘背光：睡眠里 EC 常把灯关了，用户却还开着。
        let kb = self.hw.get_keyboard_state();
        if kb.is_powered != self.kb_on {
            self.hw.set_keyboard_power(self.kb_on);
            notes.push(if self.kb_on {
                "背光被关掉，已重新点亮".to_string()
            } else {
                "背光被点亮，已关闭".to_string()
            });
        }
        self.kb = self.hw.get_keyboard_state();
        // 睡前没读回一致的「待确认意图」到这里已经过时，清掉免得界面卡住。
        self.kb_pending = None;
        if let Ok(mut g) = self.bg.lock()
            && g.kb_powered != self.kb_on
        {
            g.kb_powered = self.kb_on;
        }

        // 充电上限：睡眠只会被清掉，不会自己变严，所以只在「用户开着、硬件没开」时补。
        if self.battery_limit.enabled && !self.hw.get_battery_charge_limit().enabled {
            let (start, stop) = (self.battery_limit.start_pct, self.battery_limit.stop_pct);
            match self.hw.set_battery_charge_limit(true, start, stop) {
                Ok(()) => notes.push(format!("充电上限被清，已恢复 {start}–{stop}%")),
                Err(e) => notes.push(format!("充电上限恢复失败（{}）", e.message)),
            }
        }
        self.battery_limit = self.hw.get_battery_charge_limit();

        // 触摸板：EC 自己解锁的概率不高，但用户关掉后唤醒被打开会很恼人。
        let touchpad = self.hw.is_touchpad_enabled();
        if touchpad != self.touchpad_enabled
            && self.hw.set_touchpad_enabled(self.touchpad_enabled).is_ok()
        {
            notes.push(if self.touchpad_enabled {
                "触摸板被打开，已关闭".to_string()
            } else {
                "触摸板被关闭，已打开".to_string()
            });
        }

        // GPU MUX / 刷新率只能重启或重建显示模式，醒来后只同步显示，不强行改。
        self.gpu_mux = self.hw.get_gpu_mux_state();

        let message = if notes.is_empty() {
            "已从睡眠唤醒，硬件状态与面板一致".to_string()
        } else {
            format!("已从睡眠唤醒：{}", notes.join("；"))
        };
        crate::startup_log(&format!("resume: {message}"));
        // 醒来的那一刻面板多半还在托盘里：状态条没人看得见，提示条才看得见。
        // 只在真的补了设置时弹，读回来一致就不打扰（每次唤醒都闪一条很烦）。
        if !notes.is_empty() {
            crate::osd::notify(
                crate::osd::OsdIcon::Guard,
                "已从睡眠唤醒".to_string(),
                notes.join("；"),
            );
        }
        self.set_status_toast(message);
        true
    }

    /// 无头渲染、单元测试、`--mock` 演示都跑在模拟硬件上。
    ///
    /// 这类运行绝不能真去改系统（gamma、电源方案、计划任务、注册表授权）：
    /// 之前只有亮度做了保护，护眼/色温/关屏/深色模式照样会改真实系统——
    /// 一次 `--mock` 的控件扫描就把用户屏幕的 gamma 和关机时间改了。
    fn simulated(&self) -> bool {
        !self.is_live_hardware
    }

    /// 托盘的「护眼滤镜」：开就是一档，关就是 0。细档在设备页里调。
    pub fn toggle_blue_light(&mut self) {
        let next = if self.blue_light_level == 0 { 1 } else { 0 };
        self.set_blue_light(next);
    }

    pub fn toggle_auto_start(&mut self) {
        let next = !self.auto_start;
        if self.simulated() {
            self.auto_start = next;
            self.auto_start_intent = next;
            self.set_status_toast(format!(
                "（模拟）开机自启已{}",
                if next { "开启" } else { "关闭" }
            ));
            return;
        }
        match autostart::set_auto_start_enabled(next) {
            Ok(()) => {
                self.auto_start = next;
                self.auto_start_intent = next;
                self.persist_config();
                self.set_status_toast(if next {
                    "已开启开机自启：登录后在托盘里后台运行，不弹面板"
                } else {
                    "已关闭开机自启"
                });
            }
            Err(e) => self.set_status_toast(e),
        }
    }

    pub fn toggle_oem_service(&mut self) {
        if self.simulated() {
            self.oem_running = !self.oem_running;
            self.set_status_toast("（模拟）原厂服务开关已切换");
            return;
        }
        if self.oem_running {
            match oem_service::stop_oem_service() {
                Ok(()) => {
                    self.oem_running = false;
                    self.set_status_toast("已挂起原厂 CCDCHUService");
                }
                Err(e) => self.set_status_toast(format!("挂起失败（需管理员权限）: {e}")),
            }
        } else {
            match oem_service::start_oem_service() {
                Ok(()) => {
                    self.oem_running = true;
                    self.set_status_toast("已恢复原厂 CCDCHUService");
                }
                Err(e) => self.set_status_toast(format!("恢复失败（需管理员权限）: {e}")),
            }
        }
    }

    pub fn set_kb_sleep_timeout(&mut self, seconds: i32) {
        crate::touch_keyboard_activity();
        self.hw.set_keyboard_sleep_timeout(seconds);
        self.kb = self.hw.get_keyboard_state();
        if let Ok(mut bg) = self.bg.lock() {
            bg.kb_sleep_timeout_seconds = self.kb.sleep_timeout_seconds;
        }
        self.set_status_toast(if seconds <= 0 {
            "键盘背光已设为常亮不休眠".to_string()
        } else {
            format!("键盘背光将在无操作 {seconds} 秒后休眠")
        });
    }

    pub fn toggle_fn_lock(&mut self) {
        let next = !self.kb_hw.fn_lock;
        match self.hw.set_keyboard_hw_settings(
            next,
            self.kb_hw.win_disabled,
            self.kb_hw.win_fn_swapped,
        ) {
            Ok(()) => {
                self.kb_hw.fn_lock = next;
                self.set_status_toast(if next {
                    "已开启 Fn 锁定"
                } else {
                    "已关闭 Fn 锁定"
                });
            }
            Err(e) => self.set_status_toast(e.message),
        }
    }

    pub fn toggle_win_disable(&mut self) {
        let next = !self.kb_hw.win_disabled;
        match self
            .hw
            .set_keyboard_hw_settings(self.kb_hw.fn_lock, next, self.kb_hw.win_fn_swapped)
        {
            Ok(()) => {
                self.kb_hw.win_disabled = next;
                self.set_status_toast(if next {
                    "已禁用 Win 键（防误触）"
                } else {
                    "已恢复 Win 键"
                });
            }
            Err(e) => self.set_status_toast(e.message),
        }
    }

    pub fn toggle_win_fn_swap(&mut self) {
        let next = !self.kb_hw.win_fn_swapped;
        match self
            .hw
            .set_keyboard_hw_settings(self.kb_hw.fn_lock, self.kb_hw.win_disabled, next)
        {
            Ok(()) => {
                self.kb_hw.win_fn_swapped = next;
                self.set_status_toast(if next {
                    "已互换 Win / Fn 键位"
                } else {
                    "已恢复默认 Win / Fn 键位"
                });
            }
            Err(e) => self.set_status_toast(e.message),
        }
    }

    pub fn set_battery_limit_preset(&mut self, enabled: bool, start_pct: u8, stop_pct: u8) {
        let valid_stop = if self.battery_limit.stop_options.contains(&stop_pct) {
            stop_pct
        } else {
            *self.battery_limit.stop_options.last().unwrap_or(&stop_pct)
        };
        let valid_start = self
            .battery_limit
            .start_options
            .iter()
            .copied()
            .filter(|&v| v < valid_stop)
            .min_by_key(|&v| v.abs_diff(start_pct))
            .unwrap_or(start_pct);

        match self
            .hw
            .set_battery_charge_limit(enabled, valid_start, valid_stop)
        {
            Ok(()) => {
                self.battery_limit.enabled = enabled;
                self.battery_limit.start_pct = valid_start;
                self.battery_limit.stop_pct = valid_stop;
                let detail = if enabled {
                    format!("{valid_start}%~{valid_stop}%")
                } else {
                    "已关闭，允许充满 100%".to_string()
                };
                crate::osd::notify(crate::osd::OsdIcon::Battery, "电池充电上限", detail.clone());
                self.set_status_toast(if enabled {
                    format!("电池充电保护已设为 {detail}")
                } else {
                    "已关闭电池充电上限（允许充满 100%）".to_string()
                });
            }
            Err(e) => self.set_status_toast(e.message),
        }
    }

    pub fn adjust_battery_start_pct(&mut self, delta: i8) {
        if !self.battery_limit.enabled {
            return;
        }
        if delta == 0 {
            return;
        }
        let stop = self.battery_limit.stop_pct;
        // 走「实际存在的档位」而不是简单加减：EC 只接受它报上来的那几档，
        // 原来的 +5 算出一个非档位值会被就近吸附回去，用户按了 + 却毫无变化，
        // 而提示还在说「已设为同一数值」——典型的开了没反应。
        let mut options: Vec<u8> = self
            .battery_limit
            .start_options
            .iter()
            .copied()
            .filter(|&v| v < stop)
            .collect();
        options.sort_unstable();
        options.dedup();
        if options.is_empty() {
            self.set_status_toast("本机型不提供可调的起始充电阈值");
            return;
        }
        let current = self.battery_limit.start_pct;
        let next = if delta > 0 {
            options.iter().copied().find(|&v| v > current)
        } else {
            options.iter().rev().copied().find(|&v| v < current)
        };
        match next {
            Some(level) => self.set_battery_limit_preset(true, level, stop),
            None => {
                let msg = if delta > 0 {
                    format!(
                        "起始阈值最高 {}%（需低于停充上限 {}%）",
                        options.last().copied().unwrap_or(current),
                        stop
                    )
                } else {
                    format!(
                        "起始阈值最低 {}%",
                        options.first().copied().unwrap_or(current)
                    )
                };
                self.set_status_toast(msg);
            }
        }
    }

    pub fn set_display_refresh_rate(&mut self, hz: u32) {
        match clevo_core::set_refresh_rate(hz) {
            Ok(()) => {
                self.refresh_hz = hz;
                // 切换模式后系统上报的可用率会变（例如换了分辨率档位），
                // 重新枚举一次，免得面板还列着这台机器当前给不出的值。
                let (current, rates) = clevo_core::query_refresh_rates();
                self.refresh_hz = current;
                if !rates.is_empty() {
                    self.available_refresh_rates = rates;
                }
                self.set_status_toast(format!("屏幕刷新率已切换为 {} Hz", self.refresh_hz));
                crate::osd::notify(
                    crate::osd::OsdIcon::Screen,
                    "屏幕刷新率",
                    format!("{} Hz", self.refresh_hz),
                );
            }
            Err(e) => self.set_status_toast(e.message),
        }
    }

    pub fn set_blue_light(&mut self, level: u8) {
        let lvl = level.min(3);
        if self.simulated() {
            self.blue_light_level = lvl;
            self.set_status_toast(format!("（模拟）护眼滤镜已设为 {lvl} 档"));
            return;
        }
        match clevo_core::apply_gamma(self.color_temp, lvl) {
            Ok(()) => {
                self.blue_light_level = lvl;
                self.persist_config();
                let desc = match lvl {
                    0 => "已关闭护眼蓝光滤镜",
                    1 => "已开启轻度护眼滤镜",
                    2 => "已开启中度护眼滤镜",
                    _ => "已开启高度护眼滤镜",
                };
                self.set_status_toast(desc);
            }
            Err(e) => self.set_status_toast(e.message),
        }
    }

    /// 色温与蓝光滤镜共用一条 gamma ramp，所以改色温时要把当前滤镜一起写回。
    pub fn set_color_temp(&mut self, kelvin: u32) {
        if self.simulated() {
            self.color_temp = kelvin;
            self.set_status_toast(format!("（模拟）色温已设为 {kelvin}K"));
            return;
        }
        match clevo_core::apply_gamma(kelvin, self.blue_light_level) {
            Ok(()) => {
                self.color_temp = kelvin;
                self.persist_config();
                self.set_status_toast(if kelvin >= 6500 {
                    format!("色温已设为 {kelvin}K（偏冷）")
                } else if kelvin <= 4500 {
                    format!("色温已设为 {kelvin}K（偏暖）")
                } else {
                    format!("色温已设为 {kelvin}K")
                });
            }
            Err(e) => self.set_status_toast(e.message),
        }
    }

    /// 设置内置屏亮度。走 WMI 的 `WmiSetBrightness`，单次几毫秒，可直接在点击里同步调。
    pub fn set_display_brightness(&mut self, pct: u8) {
        let target = pct.min(100);
        // 无头渲染与单元测试跑在模拟硬件上，绝不能真去改屏幕亮度。
        if !self.is_live_hardware {
            self.display_brightness = Some(target);
            self.set_status_toast(format!("屏幕亮度已设为 {target}%（模拟）"));
            return;
        }
        match clevo_core::set_display_brightness(target) {
            Ok(now) => {
                self.display_brightness = Some(now);
                crate::osd::notify(crate::osd::OsdIcon::Screen, "屏幕亮度", format!("{now}%"));
                self.set_status_toast(format!("屏幕亮度已设为 {now}%"));
            }
            Err(e) => self.set_status_toast(e.message),
        }
    }

    /// 亮度步进（每档 10%）。到头时给一句话，而不是默默无反应。
    pub fn step_display_brightness(&mut self, delta: i16) {
        let current = i32::from(self.display_brightness.unwrap_or(0));
        let next = (current + i32::from(delta) * 10).clamp(10, 100);
        if next == current {
            self.set_status_toast(if delta < 0 {
                "屏幕亮度已是最低（10%）".to_string()
            } else {
                "屏幕亮度已是最高（100%）".to_string()
            });
            return;
        }
        self.set_display_brightness(next as u8);
    }

    pub fn set_monitor_timeout_minutes(&mut self, minutes: u32) {
        if self.simulated() {
            self.monitor_timeout_min = minutes;
            self.set_status_toast(format!("（模拟）屏幕关闭时间已设为 {minutes} 分钟"));
            return;
        }
        match clevo_core::set_monitor_timeout(minutes) {
            Ok(()) => {
                self.monitor_timeout_min = minutes;
                self.set_status_toast(if minutes == 0 {
                    "屏幕将不再自动关闭".to_string()
                } else {
                    format!("屏幕将在 {minutes} 分钟后关闭")
                });
            }
            Err(e) => self.set_status_toast(e.message),
        }
    }

    pub fn toggle_system_dark(&mut self) {
        let next = !self.system_dark.unwrap_or(false);
        if self.simulated() {
            self.system_dark = Some(next);
            self.set_status_toast(format!(
                "（模拟）已切到{}模式",
                if next { "深色" } else { "浅色" }
            ));
            return;
        }
        match clevo_core::set_system_dark_mode(next) {
            Ok(()) => {
                self.system_dark = Some(next);
                self.set_status_toast(if next {
                    "已切换 Windows 深色模式"
                } else {
                    "已切换 Windows 浅色模式"
                });
            }
            Err(e) => self.set_status_toast(e.message),
        }
    }

    pub fn set_gpu_mux(&mut self, mode: GpuMuxMode) {
        match self.hw.set_gpu_mux_mode(mode) {
            Ok(()) => {
                // The BIOS variable changes now, but the running GPU topology only
                // follows after a restart: keep "current" honest and track the
                // request separately so the panel can say so.
                self.gpu_mux_pending = if self.gpu_mux.current == Some(mode) {
                    None
                } else {
                    Some(mode)
                };
                self.set_status_toast(format!(
                    "显卡模式已设为「{}」，重启电脑后生效",
                    mode.label()
                ));
                crate::osd::notify(
                    crate::osd::OsdIcon::Mux,
                    "显卡模式",
                    format!("「{}」重启后生效", mode.label()),
                );
            }
            Err(e) => self.set_status_toast(e.message),
        }
    }

    pub fn toggle_touchpad(&mut self) {
        let next = !self.touchpad_enabled;
        match self.hw.set_touchpad_enabled(next) {
            Ok(()) => {
                self.touchpad_enabled = next;
                self.set_status_toast(if next {
                    "已启用精确触控板"
                } else {
                    "已禁用精确触控板"
                });
            }
            Err(e) => self.set_status_toast(e.message),
        }
    }

    /// 摄像头授权走 Windows 隐私开关（`ConsentStore\webcam`）：等价于原厂把
    /// 摄像头断电，但可逆、可查、不依赖厂商 HID。
    pub fn toggle_camera(&mut self) {
        let next = !self.camera_allowed.unwrap_or(true);
        if self.simulated() {
            self.camera_allowed = Some(next);
            self.set_status_toast(format!(
                "（模拟）摄像头已{}",
                if next { "允许" } else { "禁止" }
            ));
            return;
        }
        match clevo_core::set_camera_allowed(next) {
            Ok(()) => {
                self.camera_allowed = Some(next);
                self.set_status_toast(if next {
                    "已允许应用使用摄像头（重新打开相机生效）"
                } else {
                    "已关闭摄像头：之后打开相机的应用将无法取用画面"
                });
            }
            Err(e) => self.set_status_toast(e.message),
        }
    }

    /// How long the EC dust-cleaning routine runs before it stops itself.
    pub const ANTI_DUST_SECONDS: u64 = 60;

    /// 重新扫一遍系统色彩目录（用户可能刚用系统设置导入了一份新的）。
    pub fn refresh_icc_profiles(&mut self) {
        self.icc_profiles = clevo_core::available_profiles();
        self.icc_current = clevo_core::current_profile();
        // 扫描是纯本地动作，快得几乎没有等待感——不吭声会让人以为没点中。
        self.set_status_toast(if self.icc_profiles.is_empty() {
            "色彩目录里没有 ICC/ICM 文件".to_string()
        } else {
            format!("已重新扫描：{} 份色彩配置文件", self.icc_profiles.len())
        });
    }

    /// 把主显示器换成索引对应的配置文件，并以读回结果为准更新界面。
    pub fn apply_icc(&mut self, index: usize) {
        let Some(name) = self.icc_profiles.get(index).cloned() else {
            return;
        };
        if self.icc_current.as_deref() == Some(name.as_str()) {
            self.set_status_toast(format!("当前已经是「{name}」"));
            return;
        }
        match clevo_core::set_profile(&name) {
            Ok(applied) => {
                self.icc_current = Some(applied);
                self.set_status_toast(format!("已切换到色彩配置文件「{name}」"));
            }
            Err(e) => self.set_status_toast(e.message),
        }
    }

    /// Start or stop the fan dust-cleaning routine. Both directions go through
    /// the EC so the blades can never be left spinning on their own.
    pub fn toggle_anti_dust(&mut self) {
        if self.anti_dust_active {
            self.stop_anti_dust();
            return;
        }
        match self.hw.set_anti_dust(true) {
            Ok(()) => {
                // 除尘会接管风扇；留着强冷会让两个覆盖互相打架。
                if self.turbo_fan {
                    let _ = self.hw.set_turbo_fan(false);
                    self.turbo_fan = false;
                    self.sync_tray();
                }
                self.anti_dust_active = true;
                self.anti_dust_until =
                    Some(Instant::now() + Duration::from_secs(Self::ANTI_DUST_SECONDS));
                self.set_status_toast(format!(
                    "风扇除尘已启动，{} 秒后自动停止",
                    Self::ANTI_DUST_SECONDS
                ));
                crate::osd::notify(
                    crate::osd::OsdIcon::Bolt,
                    "风扇除尘",
                    format!("运行中，{} 秒后自动停止", Self::ANTI_DUST_SECONDS),
                );
            }
            Err(e) => {
                self.anti_dust_active = false;
                self.anti_dust_until = None;
                self.set_status_toast(format!("当前机型 EC 不支持风扇除尘: {}", e.message));
            }
        }
    }

    /// Stops the dust routine without a toast, for callers that report the
    /// combined result themselves. Returns whether it had been running.
    fn halt_anti_dust(&mut self) -> bool {
        if !self.anti_dust_active {
            return false;
        }
        let _ = self.hw.set_anti_dust(false);
        self.anti_dust_active = false;
        self.anti_dust_until = None;
        true
    }

    pub fn stop_anti_dust(&mut self) {
        let was_active = self.anti_dust_active;
        match self.hw.set_anti_dust(false) {
            Ok(()) => {
                self.anti_dust_active = false;
                self.anti_dust_until = None;
                // The EC leaves the fans on whatever the dust routine set; push
                // the user's profile back so "stopped" really means back to normal.
                // 恢复失败必须说出来：否则状态条会假报「已回到当前策略」，
                // 而风扇仍停在除尘时的占空比上（正是「关不掉」那种）。
                let restored = self.hw.set_fan_mode(self.fan_mode);
                self.fan_mode = self.hw.get_fan_mode();
                if was_active {
                    self.set_status_toast(match &restored {
                        Ok(()) => "风扇除尘已停止，风扇已回到当前策略".to_string(),
                        Err(e) => format!(
                            "风扇除尘已停止，但风扇策略恢复失败：{}（请手动重选一次风扇策略）",
                            e.message
                        ),
                    });
                    crate::osd::notify(
                        crate::osd::OsdIcon::Bolt,
                        "风扇除尘已停止",
                        self.fan_mode.label(),
                    );
                }
            }
            Err(e) => self.set_status_toast(e.message),
        }
    }

    /// Called from the telemetry tick: stops the routine when its deadline has
    /// passed, so a forgotten dust cycle still ends on its own.
    pub fn poll_anti_dust(&mut self) -> bool {
        let Some(until) = self.anti_dust_until else {
            return false;
        };
        if Instant::now() < until {
            return false;
        }
        match self.hw.set_anti_dust(false) {
            Ok(()) => {
                self.anti_dust_active = false;
                self.anti_dust_until = None;
                let restored = self.hw.set_fan_mode(self.fan_mode);
                self.fan_mode = self.hw.get_fan_mode();
                self.set_status_toast(match &restored {
                    Ok(()) => "风扇除尘已完成，风扇恢复正常策略".to_string(),
                    Err(e) => format!(
                        "风扇除尘已完成，但风扇策略恢复失败：{}（请手动重选一次风扇策略）",
                        e.message
                    ),
                });
            }
            Err(e) => {
                // Without clearing the deadline the tick would retry every second
                // and stack identical toast messages forever.
                self.anti_dust_active = false;
                self.anti_dust_until = None;
                self.set_status_toast(format!("风扇除尘结束指令未能送达：{}", e.message));
            }
        }
        true
    }

    /// Remaining whole seconds, or 0 when idle.
    pub fn anti_dust_remaining(&self) -> u64 {
        match self.anti_dust_until {
            Some(until) => {
                let now = Instant::now();
                if until > now {
                    (until - now).as_secs()
                } else {
                    0
                }
            }
            None => 0,
        }
    }

    /// Runs on the way out: nothing this app turned on may keep running after
    /// the window is gone. The EC dust routine keeps spinning for its own timer
    /// otherwise, and an auto-engaged cool boost would leave the fans pinned.
    /// 窗口关闭时的收尾入口：只有真退出才执行，收进托盘不算。
    pub fn cleanup_on_close(&mut self) {
        if self.quitting {
            self.shutdown_cleanup();
        }
    }

    pub fn shutdown_cleanup(&mut self) {
        if self.anti_dust_active {
            let _ = self.hw.set_anti_dust(false);
            self.anti_dust_active = false;
            self.anti_dust_until = None;
        }
        if self.emergency_active {
            let _ = self.hw.set_turbo_fan(false);
            self.turbo_fan = false;
            self.emergency_active = false;
            if let Ok(mut bg) = self.bg.lock() {
                bg.emergency_active = false;
            }
        }
        // 护眼滤镜改的是显卡 gamma 表，进程退出后系统不会自己还原，不清掉
        // 屏幕会一直泛黄，正是那种「开了无处关」的状态。
        if self.blue_light_level > 0 || self.color_temp != 6500 {
            let _ = clevo_core::apply_gamma(6500, 0);
            self.blue_light_level = 0;
            self.color_temp = 6500;
        }
    }
}

pub fn compute_rgb_frame(mode: RgbEffectMode, speed_level: u8, base: RgbColor, t: f64) -> RgbColor {
    let speed = f64::from(speed_level) * 0.45;
    let phase = t * speed;
    match mode {
        RgbEffectMode::Breath => {
            let b = ((phase * 1.8).sin() * 0.5 + 0.5).powf(1.4);
            RgbColor::new(
                (f64::from(base.r) * b) as u8,
                (f64::from(base.g) * b) as u8,
                (f64::from(base.b) * b) as u8,
            )
        }
        RgbEffectMode::Cycle | RgbEffectMode::Wave => hsv_to_rgb((phase * 45.0) % 360.0, 0.9, 1.0),
        RgbEffectMode::Flash => {
            if ((phase * 3.0) as u64).is_multiple_of(2) {
                base
            } else {
                RgbColor::new(0, 0, 0)
            }
        }
        _ => base,
    }
}

fn hsv_to_rgb(h: f64, s: f64, v: f64) -> RgbColor {
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = v - c;
    let (r, g, b) = match (h as u32) / 60 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    RgbColor::new(
        ((r + m) * 255.0).round() as u8,
        ((g + m) * 255.0).round() as u8,
        ((b + m) * 255.0).round() as u8,
    )
}

/// Human name for a lighting zone, used in the toast that confirms a colour.
pub fn zone_label(zone: KeyboardZone) -> &'static str {
    match zone {
        KeyboardZone::All => "全体键盘",
        KeyboardZone::Left => "键盘左区",
        KeyboardZone::Mid => "键盘中区",
        KeyboardZone::Right => "键盘右区",
        KeyboardZone::Lightbar => "光条",
        KeyboardZone::Logo => "标志灯",
    }
}

fn color_hex(color: RgbColor) -> String {
    format!("#{:02X}{:02X}{:02X}", color.r, color.g, color.b)
}

/// 把「已运行 3 小时 12 分」写成一行，避免界面里出现裸秒数。
pub fn human_duration(seconds: u64) -> String {
    let hours = seconds / 3600;
    let minutes = (seconds % 3600) / 60;
    if hours > 0 {
        format!("{hours} 小时 {minutes} 分")
    } else if minutes > 0 {
        format!("{minutes} 分")
    } else {
        format!("{seconds} 秒")
    }
}

fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
