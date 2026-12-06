use crate::state::AppState;
use rune::{AppHandle, Key, KeyEvent};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;

/// Legacy hardware virtual-key codes from older config files that don't work via RegisterHotKey.
const LEGACY_VK_LAUNCH_APP1: u32 = 0xB6;
const LEGACY_VK_LAUNCH_APP2: u32 = 0xB7;

/// Window title used both for the app spec and for the "is the panel already open" probe.
pub const PANEL_WINDOW_TITLE: &str = "Clevo Helper";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotkeyBinding {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    /// Windows Virtual-Key code (e.g. 0x51 = 'Q', 0x43 = 'C', 0x7B = F12).
    pub vk: u32,
}

impl Default for HotkeyBinding {
    fn default() -> Self {
        Self::ctrl_q()
    }
}

impl HotkeyBinding {
    pub const fn ctrl_q() -> Self {
        Self {
            ctrl: true,
            alt: false,
            shift: false,
            win: false,
            vk: 0x51, // 'Q'
        }
    }

    pub const fn ctrl_alt_c() -> Self {
        Self {
            ctrl: true,
            alt: true,
            shift: false,
            win: false,
            vk: 0x43, // 'C'
        }
    }

    pub const fn f12() -> Self {
        Self {
            ctrl: false,
            alt: false,
            shift: false,
            win: false,
            vk: 0x7B, // F12
        }
    }

    pub fn display_label(&self) -> String {
        let mut parts = Vec::new();
        if self.ctrl {
            parts.push("Ctrl".to_string());
        }
        if self.alt {
            parts.push("Alt".to_string());
        }
        if self.shift {
            parts.push("Shift".to_string());
        }
        if self.win {
            parts.push("Win".to_string());
        }
        parts.push(vk_name(self.vk));
        parts.join(" + ")
    }

    pub fn is_valid(&self) -> bool {
        self.vk != 0 && !matches!(self.vk, LEGACY_VK_LAUNCH_APP1 | LEGACY_VK_LAUNCH_APP2)
    }
}

const fn default_glass_transparency() -> f32 {
    0.70
}

const fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub hotkey: HotkeyBinding,
    pub dark: bool,
    pub accent_idx: usize,
    pub minimize_to_tray: bool,
    #[serde(default = "default_glass_transparency")]
    pub glass_transparency: f32,
    /// High-temperature guard. Persisted so switching it off survives a restart
    /// instead of silently coming back on.
    #[serde(default = "default_true")]
    pub emergency_cooling: bool,
    /// OEM 的「防尘风扇调动程序」：登录后自动跑一次除尘。
    #[serde(default)]
    pub anti_dust_on_boot: bool,
    /// 屏幕提示条（OSD）：是否在换模式/风扇/背光时弹提示。
    #[serde(default = "default_true")]
    pub osd_enabled: bool,
    /// 切性能模式时是否一并下发 Windows 侧策略（电源方案 + 处理器上限 + 睿频）。
    #[serde(default = "default_true")]
    pub perf_profile_link: bool,
    /// 用户想要的「开机自启」状态。计划任务可能被系统更新或清理工具删掉，
    /// 光看任务是否存在无法区分「用户关了」和「任务被删了」。
    #[serde(default)]
    pub auto_start: bool,
    /// 放电诊断满 24 小时后是否已经提醒过。不落盘的话每次重启都会再提醒一次。
    #[serde(default)]
    pub battery_refresh_noted: bool,
    /// OEM 的可拖点风扇曲线：(温度 ℃, 占空比 %)，升序。
    #[serde(default = "default_fan_curve")]
    pub fan_curve: Vec<(u8, u8)>,
    /// 风扇曲线接管风扇（软件按温度算占空比并下发）。
    #[serde(default)]
    pub fan_curve_enabled: bool,

    /// 放电诊断起点（Unix 秒）；掉电重启后还能接着算时长。
    #[serde(default)]
    pub battery_refresh_started: Option<u64>,
    /// 放电诊断期间被临时放开的充电上限（起/停），结束诊断时还原。
    #[serde(default)]
    pub battery_refresh_lifted: Option<(u8, u8)>,
    /// 护眼蓝光滤镜等级（0–3）。滤镜改的是显卡 gamma，系统不会记，只能自己存。
    #[serde(default)]
    pub blue_light_level: u8,
    /// 色温（开尔文），与蓝光滤镜共用一条 gamma ramp。
    #[serde(default = "default_color_temp")]
    pub color_temp: u32,
}

fn default_fan_curve() -> Vec<(u8, u8)> {
    clevo_core::DEFAULT_FAN_CURVE.to_vec()
}

fn default_color_temp() -> u32 {
    6500
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            hotkey: HotkeyBinding::default(),
            dark: false,
            // 索引 0 = 系统蓝，和 Windows 11 强调色默认值一致
            accent_idx: 0,
            minimize_to_tray: true,
            glass_transparency: default_glass_transparency(),
            emergency_cooling: true,
            anti_dust_on_boot: false,
            osd_enabled: true,
            perf_profile_link: true,
            auto_start: false,
            battery_refresh_noted: false,
            fan_curve: default_fan_curve(),
            fan_curve_enabled: false,

            battery_refresh_started: None,
            battery_refresh_lifted: None,
            blue_light_level: 0,
            color_temp: default_color_temp(),
        }
    }
}

fn config_path() -> Option<PathBuf> {
    if let Ok(appdata) = std::env::var("APPDATA") {
        return Some(
            PathBuf::from(appdata)
                .join("ClevoControlPanel")
                .join("config.json"),
        );
    }
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("config.json")))
}

pub fn load_config() -> AppConfig {
    let Some(path) = config_path() else {
        return AppConfig::default();
    };
    // 解析失败以前是静默吞掉的：配置里某一项写坏会连带丢掉其它设置，
    // 现象只是「某些设置重启后不见了」。现在把原因写进启动日志。
    // BOM：Windows 上的编辑器（含 PowerShell 的 Set-Content -Encoding utf8）会在
    // UTF-8 前面写 EF BB BF，serde_json 不认，整份配置会被当成坏文件。
    let mut cfg: AppConfig = match std::fs::read_to_string(&path) {
        Ok(text) => match parse_config(&text) {
            Ok(parsed) => parsed,
            Err(err) => {
                crate::startup_log(&format!("配置解析失败：{err}"));
                AppConfig::default()
            }
        },
        Err(err) => {
            crate::startup_log(&format!("配置读取失败：{err}"));
            AppConfig::default()
        }
    };
    if !cfg.hotkey.is_valid() {
        cfg.hotkey = HotkeyBinding::default();
    }
    cfg.glass_transparency = cfg.glass_transparency.clamp(0.0, 0.90);
    cfg
}

/// 把配置文件文本解析成 `AppConfig`；容忍 UTF-8 BOM（Windows 编辑器常写）。
fn parse_config(text: &str) -> Result<AppConfig, serde_json::Error> {
    serde_json::from_str(text.trim_start_matches('\u{feff}'))
}

pub fn save_config(cfg: &AppConfig) {
    let Some(path) = config_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let Ok(json) = serde_json::to_string_pretty(cfg) else {
        return;
    };
    let _ = write_config_atomic(&path, &json);
}

/// 把配置整体落盘：先写 `.json.tmp`，再 rename 覆盖。
///
/// 直接 `fs::write` 覆盖，如果正好在中间被打断（断电、任务管理器结束进程），
/// 留下的是半截 JSON，下次启动整份配置都退回默认值——灯效、热键、阈值会一起消失。
fn write_config_atomic(path: &std::path::Path, json: &str) -> std::io::Result<()> {
    // 先写临时文件再替换：面板每隔几秒就可能落盘一次（风扇曲线拖动、OEM 联动），
    // 直接覆盖写如果在中间被打断（断电、任务管理器结束进程），留下的是半截 JSON，
    // 下次启动整份配置都退回默认值——用户的灯效、热键、阈值会一起消失。
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, json)?;
    if std::fs::rename(&tmp, path).is_err() {
        // 目标文件被占用时 Windows 不允许 rename 覆盖：退回直接写。
        let result = std::fs::write(path, json);
        let _ = std::fs::remove_file(&tmp);
        return result;
    }
    Ok(())
}

#[cfg(test)]
mod config_write_tests {
    use super::*;

    /// 落盘必须是「整体替换」：中途失败时不能把原配置截成半截。
    #[test]
    fn saving_a_config_replaces_the_file_whole() {
        let dir = std::env::temp_dir().join("clevo-config-atomic-test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.json");

        let first = AppConfig::default();
        std::fs::write(&path, serde_json::to_string_pretty(&first).unwrap()).unwrap();
        let mut second = first.clone();
        second.dark = true;
        second.accent_idx = 3;

        let json = serde_json::to_string_pretty(&second).unwrap();
        write_config_atomic(&path, &json).unwrap();
        let tmp = path.with_extension("json.tmp");

        let loaded: AppConfig = parse_config(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert!(loaded.dark);
        assert_eq!(loaded.accent_idx, 3);
        assert!(!tmp.exists(), "临时文件不能留在配置目录里");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

pub fn vk_name(vk: u32) -> String {
    match vk {
        0x08 => "Backspace".into(),
        0x09 => "Tab".into(),
        0x0D => "Enter".into(),
        0x13 => "Pause".into(),
        0x1B => "Esc".into(),
        0x20 => "Space".into(),
        0x21 => "PageUp".into(),
        0x22 => "PageDown".into(),
        0x23 => "End".into(),
        0x24 => "Home".into(),
        0x25 => "Left".into(),
        0x26 => "Up".into(),
        0x27 => "Right".into(),
        0x28 => "Down".into(),
        0x2C => "PrtSc".into(),
        0x2D => "Insert".into(),
        0x2E => "Delete".into(),
        0x30..=0x39 => ((vk as u8) as char).to_string(),
        0x41..=0x5A => ((vk as u8) as char).to_string(),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        0x91 => "ScrollLock".into(),
        0xBA => ";".into(),
        0xBB => "=".into(),
        0xBC => ",".into(),
        0xBD => "-".into(),
        0xBE => ".".into(),
        0xBF => "/".into(),
        0xC0 => "`".into(),
        0xDB => "[".into(),
        0xDC => "\\".into(),
        0xDD => "]".into(),
        0xDE => "'".into(),
        _ => format!("Key(0x{vk:02X})"),
    }
}

fn char_to_vk(ch: char) -> Option<u32> {
    let upper = ch.to_ascii_uppercase();
    match upper {
        'A'..='Z' | '0'..='9' => Some(upper as u32),
        ' ' => Some(0x20),
        ';' | ':' => Some(0xBA),
        '=' | '+' => Some(0xBB),
        ',' | '<' => Some(0xBC),
        '-' | '_' => Some(0xBD),
        '.' | '>' => Some(0xBE),
        '/' | '?' => Some(0xBF),
        '`' | '~' => Some(0xC0),
        '[' | '{' => Some(0xDB),
        '\\' | '|' => Some(0xDC),
        ']' | '}' => Some(0xDD),
        '\'' | '"' => Some(0xDE),
        _ => None,
    }
}

/// Convert a Rune `KeyEvent` captured during recording into a `HotkeyBinding`.
pub fn hotkey_from_key_event(ev: &KeyEvent) -> Result<Option<HotkeyBinding>, &'static str> {
    let ctrl = ev.mods.ctrl || ev.mods.cmd;
    let alt = ev.mods.alt;
    let shift = ev.mods.shift;
    let win = ev.mods.logo;

    let vk = match &ev.key {
        Key::Modifier { .. } => return Ok(None),
        Key::Function(n) if (1..=24).contains(n) => 0x6F + u32::from(*n),
        Key::Command(c) => match char_to_vk(*c) {
            Some(v) => v,
            None => return Ok(None),
        },
        Key::Text(s) => {
            let mut chars = s.chars();
            let Some(c) = chars.next() else {
                return Ok(None);
            };
            if chars.next().is_some() {
                return Ok(None);
            }
            match char_to_vk(c) {
                Some(v) => v,
                None => return Ok(None),
            }
        }
        Key::Backspace => 0x08,
        Key::Tab => 0x09,
        Key::Enter => 0x0D,
        Key::Pause => 0x13,
        Key::Escape => 0x1B,
        Key::PageUp => 0x21,
        Key::PageDown => 0x22,
        Key::End => 0x23,
        Key::Home => 0x24,
        Key::Left => 0x25,
        Key::Up => 0x26,
        Key::Right => 0x27,
        Key::Down => 0x28,
        Key::PrintScreen => 0x2C,
        Key::Insert => 0x2D,
        Key::Delete => 0x2E,
        Key::ScrollLock => 0x91,
        _ => return Ok(None),
    };

    let binding = HotkeyBinding {
        ctrl,
        alt,
        shift,
        win,
        vk,
    };

    if !binding.is_valid() {
        return Err("不支持的按键，请换一个按键");
    }

    Ok(Some(binding))
}

#[derive(Default)]
pub struct HotkeyController;

impl HotkeyController {
    pub fn new(_initial: HotkeyBinding) -> Self {
        Self
    }

    pub fn update_binding(&self, _next: HotkeyBinding) {
        #[cfg(windows)]
        win_ipc::signal_event(win_ipc::REBIND_EVENT);
    }

    pub fn pause(&self) {
        #[cfg(windows)]
        win_ipc::signal_event(win_ipc::PAUSE_EVENT);
    }

    pub fn resume(&self) {
        #[cfg(windows)]
        win_ipc::signal_event(win_ipc::RESUME_EVENT);
    }
}

/// If another main GUI instance is already running, signal it to wake up and return `true`.
/// Otherwise hold the single-instance mutex for the lifetime of the process.
pub fn acquire_main_instance_or_wake() -> bool {
    #[cfg(windows)]
    {
        win_ipc::acquire_main_instance_or_wake()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Run the ultra-lightweight resident hotkey daemon (`--hotkey-daemon`).
/// Holds `RegisterHotKey` even when the main GUI app has exited:
/// - If main app is running -> toggles show/close.
/// - If main app has exited -> launches `clevo-app.exe`.
pub fn trim_working_set() {
    #[cfg(windows)]
    win_ipc::trim_working_set();
}

pub fn stop_hotkey_daemon() {
    #[cfg(windows)]
    win_ipc::stop_daemon();
}

pub fn run_hotkey_daemon() {
    #[cfg(windows)]
    win_ipc::run_daemon();
}

/// Listen for wake-up / toggle and hotkey-registration status events from the daemon.
pub fn spawn_global_hotkey_listener(_ctrl: Arc<HotkeyController>, handle: AppHandle<AppState>) {
    #[cfg(windows)]
    win_ipc::spawn_main_listener(handle);
    #[cfg(not(windows))]
    let _ = handle;
}

#[cfg(windows)]
mod win_ipc {
    use super::*;
    use std::os::windows::process::CommandExt;
    use std::sync::OnceLock;
    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_ALREADY_EXISTS, GENERIC_READ, GENERIC_WRITE, GetLastError, HANDLE,
        INVALID_HANDLE_VALUE, WAIT_OBJECT_0,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_SHARE_NONE, OPEN_EXISTING,
    };
    use windows_sys::Win32::System::IO::DeviceIoControl;
    use windows_sys::Win32::System::Threading::{
        CREATE_NO_WINDOW, CreateEventW, CreateMutexW, DETACHED_PROCESS, EVENT_MODIFY_STATE,
        INFINITE, OpenEventW, OpenMutexW, ResetEvent, SetEvent, WaitForMultipleObjects,
        WaitForSingleObject,
    };
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, RegisterHotKey, UnregisterHotKey,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, FindWindowW, MSG, MsgWaitForMultipleObjects, PM_REMOVE, PeekMessageW,
        QS_ALLINPUT, TranslateMessage, WM_HOTKEY,
    };

    const MAIN_MUTEX: &str = "Local\\ClevoControlPanelMainMutex";
    const DAEMON_MUTEX: &str = "Local\\ClevoControlPanelDaemonMutex_v3";
    const WAKE_EVENT: &str = "Local\\ClevoControlPanelWakeEvent";
    /// Signalled by a second launch (shortcut clicked again) — the running instance re-docks
    /// and raises its window instead of a duplicate window being created.
    const LAUNCH_EVENT: &str = "Local\\ClevoControlPanelLaunchEvent";
    pub const REBIND_EVENT: &str = "Local\\ClevoControlPanelRebindEvent";
    pub const PAUSE_EVENT: &str = "Local\\ClevoControlPanelPauseEvent";
    pub const RESUME_EVENT: &str = "Local\\ClevoControlPanelResumeEvent";
    const REG_OK_EVENT: &str = "Local\\ClevoControlPanelRegOkEvent";
    const REG_FAIL_EVENT: &str = "Local\\ClevoControlPanelRegFailEvent";
    const QUIT_EVENT: &str = "Local\\ClevoControlPanelQuitEvent";

    const SYNCHRONIZE_ACCESS: u32 = 0x0010_0000;
    const HOTKEY_ID: i32 = 1;

    struct SendHandle(#[allow(dead_code)] HANDLE);
    unsafe impl Send for SendHandle {}
    unsafe impl Sync for SendHandle {}

    static MAIN_MUTEX_GUARD: OnceLock<SendHandle> = OnceLock::new();

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn create_auto_event(name: &str) -> HANDLE {
        let w = to_wide(name);
        unsafe { CreateEventW(std::ptr::null(), 0, 0, w.as_ptr()) }
    }

    pub fn trim_working_set() {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetCurrentProcess() -> HANDLE;
            fn SetProcessWorkingSetSize(
                h_process: HANDLE,
                dw_minimum_working_set_size: usize,
                dw_maximum_working_set_size: usize,
            ) -> i32;
        }
        unsafe {
            let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
        }
    }

    pub fn signal_event(name: &str) {
        let w = to_wide(name);
        unsafe {
            let h = OpenEventW(EVENT_MODIFY_STATE, 0, w.as_ptr());
            if !h.is_null() {
                let _ = SetEvent(h);
                let _ = CloseHandle(h);
            }
        }
    }

    /// Returns true when an existing window titled like the panel is already on screen.
    /// Used as a last-resort guard: the mutex can be unreachable when the running copy was
    /// started at a different integrity level, and in that case `CreateMutexW` returns a
    /// fresh handle (or NULL) without `ERROR_ALREADY_EXISTS`, which used to let a second
    /// window open.
    fn panel_window_exists() -> bool {
        let title = to_wide(crate::hotkey::PANEL_WINDOW_TITLE);
        let hwnd = unsafe { FindWindowW(std::ptr::null(), title.as_ptr()) };
        !hwnd.is_null()
    }

    pub fn acquire_main_instance_or_wake() -> bool {
        if panel_window_exists() {
            signal_event(LAUNCH_EVENT);
            return true;
        }
        let w = to_wide(MAIN_MUTEX);
        let h = unsafe { CreateMutexW(std::ptr::null(), 0, w.as_ptr()) };
        if h.is_null() {
            // Cannot even create the named mutex (usually a DACL refusal); if the panel is
            // not on screen either, let this process run rather than staying silent.
            return panel_window_exists();
        }
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            unsafe {
                let _ = CloseHandle(h);
            }
            signal_event(LAUNCH_EVENT);
            // The mutex owner may be a headless/test copy that never shows a window; in that
            // case still refuse to open a second window and keep the process silent.
            return true;
        }
        let _ = MAIN_MUTEX_GUARD.set(SendHandle(h));
        false
    }

    pub fn ensure_daemon_running() {
        let w = to_wide(DAEMON_MUTEX);
        let existing = unsafe { OpenMutexW(SYNCHRONIZE_ACCESS, 0, w.as_ptr()) };
        if !existing.is_null() {
            unsafe {
                let _ = CloseHandle(existing);
            }
            return;
        }
        if let Ok(exe) = std::env::current_exe() {
            let _ = std::process::Command::new(exe)
                .arg("--hotkey-daemon")
                .creation_flags(DETACHED_PROCESS | CREATE_NO_WINDOW)
                .spawn();
        }
    }

    fn register_binding(b: &HotkeyBinding) -> bool {
        let mut mods = MOD_NOREPEAT;
        if b.ctrl {
            mods |= MOD_CONTROL;
        }
        if b.alt {
            mods |= MOD_ALT;
        }
        if b.shift {
            mods |= MOD_SHIFT;
        }
        if b.win {
            mods |= MOD_WIN;
        }
        unsafe { RegisterHotKey(std::ptr::null_mut(), HOTKEY_ID, mods, b.vk) != 0 }
    }

    fn apply_daemon_register(reg_ok_ev: HANDLE, reg_fail_ev: HANDLE) {
        let cfg = load_config();
        unsafe {
            let _ = UnregisterHotKey(std::ptr::null_mut(), HOTKEY_ID);
        }
        if register_binding(&cfg.hotkey) {
            unsafe {
                let _ = SetEvent(reg_ok_ev);
            }
        } else {
            unsafe {
                let _ = SetEvent(reg_fail_ev);
            }
        }
    }

    fn toggle_or_launch_main(wake_ev: HANDLE) {
        let w = to_wide(MAIN_MUTEX);
        let h = unsafe { OpenMutexW(SYNCHRONIZE_ACCESS, 0, w.as_ptr()) };
        if !h.is_null() {
            unsafe {
                let _ = CloseHandle(h);
                let _ = SetEvent(wake_ev);
            }
        } else if let Ok(exe) = std::env::current_exe() {
            let _ = std::process::Command::new(exe)
                .creation_flags(DETACHED_PROCESS)
                .spawn();
        }
    }

    fn spawn_acpi_bridge_fn_listener(wake_ev: HANDLE) {
        let wake_raw = wake_ev as usize;
        std::thread::spawn(move || {
            let wake_ev = wake_raw as HANDLE;
            let dev_path =
                to_wide(r"\\?\ACPI#CLV0001#1#{86994c74-ad43-4812-b7e7-0c420b5c5fd7}");
            let dev = unsafe {
                CreateFileW(
                    dev_path.as_ptr(),
                    GENERIC_READ | GENERIC_WRITE,
                    FILE_SHARE_NONE,
                    std::ptr::null(),
                    OPEN_EXISTING,
                    0,
                    std::ptr::null_mut(),
                )
            };
            if dev == INVALID_HANDLE_VALUE || dev.is_null() {
                return;
            }

            use clevo_core::DchuTransport;
            let _ = clevo_core::DchuNative::global().try_write_settings(256 + 12, &[1]);

            let hsa_event = unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
            if hsa_event.is_null() {
                unsafe {
                    let _ = CloseHandle(dev);
                }
                return;
            }

            const IOCTL_ACPIBIOS_WAIT_EVENT: u32 = 3_286_020;
            const IOCTL_ACPIBIOS_GET_NOTIFY_VALUE: u32 = 3_286_024;
            const NOTIFY_FN_ESC: i64 = 149;

            #[repr(C)]
            struct AcpiWaitEvent {
                hsa_event: HANDLE,
            }

            let wait_in = AcpiWaitEvent { hsa_event };
            let mut out_buf = [0u8; 256];
            let mut returned: u32 = 0;
            let ok = unsafe {
                DeviceIoControl(
                    dev,
                    IOCTL_ACPIBIOS_WAIT_EVENT,
                    (&raw const wait_in).cast(),
                    std::mem::size_of::<AcpiWaitEvent>() as u32,
                    out_buf.as_mut_ptr().cast(),
                    out_buf.len() as u32,
                    &raw mut returned,
                    std::ptr::null_mut(),
                )
            };
            if ok == 0 {
                unsafe {
                    let _ = CloseHandle(hsa_event);
                    let _ = CloseHandle(dev);
                }
                return;
            }

            loop {
                unsafe {
                    WaitForSingleObject(hsa_event, INFINITE);
                    let _ = ResetEvent(hsa_event);
                }
                let mut notify_val: i64 = 0;
                let mut ret2: u32 = 0;
                let got = unsafe {
                    DeviceIoControl(
                        dev,
                        IOCTL_ACPIBIOS_GET_NOTIFY_VALUE,
                        std::ptr::null(),
                        0,
                        (&raw mut notify_val).cast(),
                        std::mem::size_of::<i64>() as u32,
                        &raw mut ret2,
                        std::ptr::null_mut(),
                    )
                };
                if got != 0 && (notify_val & 0xFF) == NOTIFY_FN_ESC {
                    toggle_or_launch_main(wake_ev);
                }
            }
        });
    }

    pub fn stop_daemon() {
        signal_event(QUIT_EVENT);
    }

    pub fn run_daemon() {
        trim_working_set();
        let dm = to_wide(DAEMON_MUTEX);
        let mut daemon_mutex = unsafe { CreateMutexW(std::ptr::null(), 0, dm.as_ptr()) };
        if daemon_mutex.is_null() {
            crate::startup_log("daemon: CreateMutexW failed, exiting");
            return;
        }
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            unsafe {
                let _ = CloseHandle(daemon_mutex);
            }
            // 安装脚本刚 kill 掉旧进程时，旧守护可能还没退干净；此时别直接放弃，
            // 等一会儿再抢一次，否则热键会整段失效直到下次手动启动。
            for _ in 0..20 {
                std::thread::sleep(std::time::Duration::from_millis(150));
                let again = unsafe { CreateMutexW(std::ptr::null(), 0, dm.as_ptr()) };
                if again.is_null() {
                    break;
                }
                if unsafe { GetLastError() } != ERROR_ALREADY_EXISTS {
                    daemon_mutex = again;
                    crate::startup_log("daemon: took over after waiting for the old one");
                    break;
                }
                unsafe {
                    let _ = CloseHandle(again);
                }
            }
            if daemon_mutex.is_null()
                || unsafe { GetLastError() } == ERROR_ALREADY_EXISTS
            {
                crate::startup_log("daemon: another daemon still holds the mutex, exiting");
                return;
            }
        }

        let wake_ev = create_auto_event(WAKE_EVENT);
        let rebind_ev = create_auto_event(REBIND_EVENT);
        let pause_ev = create_auto_event(PAUSE_EVENT);
        let resume_ev = create_auto_event(RESUME_EVENT);
        let reg_ok_ev = create_auto_event(REG_OK_EVENT);
        let reg_fail_ev = create_auto_event(REG_FAIL_EVENT);
        let quit_ev = create_auto_event(QUIT_EVENT);

        apply_daemon_register(reg_ok_ev, reg_fail_ev);
        spawn_acpi_bridge_fn_listener(wake_ev);

        let handles = [rebind_ev, pause_ev, resume_ev, quit_ev];
        let mut msg: MSG = unsafe { std::mem::zeroed() };

        loop {
            while unsafe { PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) } != 0 {
                if msg.message == WM_HOTKEY && msg.wParam == HOTKEY_ID as usize {
                    toggle_or_launch_main(wake_ev);
                }
                unsafe {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }

            let wait = unsafe {
                MsgWaitForMultipleObjects(
                    handles.len() as u32,
                    handles.as_ptr(),
                    0,
                    INFINITE,
                    QS_ALLINPUT,
                )
            };

            if wait == WAIT_OBJECT_0 {
                apply_daemon_register(reg_ok_ev, reg_fail_ev);
        spawn_acpi_bridge_fn_listener(wake_ev);
            } else if wait == WAIT_OBJECT_0 + 1 {
                unsafe {
                    let _ = UnregisterHotKey(std::ptr::null_mut(), HOTKEY_ID);
                }
            } else if wait == WAIT_OBJECT_0 + 2 {
                apply_daemon_register(reg_ok_ev, reg_fail_ev);
        spawn_acpi_bridge_fn_listener(wake_ev);
            } else if wait == WAIT_OBJECT_0 + 3 {
                unsafe {
                    let _ = UnregisterHotKey(std::ptr::null_mut(), HOTKEY_ID);
                }
                break;
            }
        }
    }

    pub fn spawn_main_listener(handle: AppHandle<AppState>) {
        ensure_daemon_running();

        std::thread::spawn(move || {
            let wake_ev = create_auto_event(WAKE_EVENT);
            let reg_ok_ev = create_auto_event(REG_OK_EVENT);
            let reg_fail_ev = create_auto_event(REG_FAIL_EVENT);
            let launch_ev = create_auto_event(LAUNCH_EVENT);
            let handles = [wake_ev, reg_ok_ev, reg_fail_ev, launch_ev];

            let mut first_ok = true;
            loop {
                let wait = unsafe {
                    WaitForMultipleObjects(handles.len() as u32, handles.as_ptr(), 0, INFINITE)
                };
                if wait == WAIT_OBJECT_0 + 3 {
                    // Another launch (shortcut / start menu / second click) asked us to show the
                    // panel: re-dock to the bottom-right corner and raise the existing window
                    // instead of letting a second window appear.
                    crate::dock_bottom_right(&handle);
                    handle.focus();
                } else if wait == WAIT_OBJECT_0 {
                    // 判据必须是「窗口真的在屏幕上」（Win32），不能用 rune 的可见位：
                    // 窗口刚被建出来时那位还是 false，热键就会一直只显示、收不回去。
                    let on_screen = crate::panel_on_screen(&handle);
                    crate::startup_log(&format!(
                        "hotkey: wake, on_screen={on_screen}, {} vs rune={}",
                        crate::panel_snapshot(),
                        handle.is_visible()
                    ));
                    if on_screen {
                        handle.close();
                        crate::startup_log("hotkey: panel hidden");
                    } else {
                        crate::dock_bottom_right(&handle);
                        crate::startup_log("hotkey: panel shown");
                    }
                } else if wait == WAIT_OBJECT_0 + 1 {
                    let show_msg = !first_ok;
                    first_ok = false;
                    handle.update(move |s, _| {
                        s.hotkey_registered = true;
                        if show_msg {
                            s.set_status_toast(format!(
                                "全局唤起快捷键已生效：{}",
                                s.hotkey.display_label()
                            ));
                        }
                    });
                } else if wait == WAIT_OBJECT_0 + 2 {
                    first_ok = false;
                    handle.update(|s, _| {
                        s.hotkey_registered = false;
                        s.set_status_toast(format!(
                            "快捷键 {} 已被其他程序占用，请更换",
                            s.hotkey.display_label()
                        ));
                    });
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::Mods;

    #[test]
    fn default_binding_is_ctrl_q() {
        let b = HotkeyBinding::default();
        assert_eq!(b.display_label(), "Ctrl + Q");
        assert!(b.is_valid());
    }

    #[test]
    fn a_config_file_with_a_bom_still_loads() {
        // PowerShell 的 Set-Content -Encoding utf8 与记事本都会写 BOM；
        // serde_json 见到 BOM 会直接报「expected value at line 1 column 1」，
        // 整份配置被当成坏文件丢掉。
        let body = "{\"hotkey\":{\"ctrl\":true,\"alt\":false,\"shift\":false,\"win\":false,\"vk\":81},\"dark\":true,\"accent_idx\":2,\"minimize_to_tray\":true}";
        let with_bom = format!("\u{feff}{body}");
        let cfg = parse_config(&with_bom).expect("BOM 不应该让配置解析失败");
        assert!(cfg.dark);
        assert_eq!(cfg.accent_idx, 2);
        assert!(parse_config(body).is_ok());
    }

    #[test]
    fn converts_rune_key_events_to_bindings() {
        let ev = KeyEvent {
            key: Key::Command('q'),
            mods: Mods {
                ctrl: true,
                cmd: true,
                alt: false,
                shift: false,
                logo: false,
            },
        };
        let b = hotkey_from_key_event(&ev).unwrap().unwrap();
        assert_eq!(b, HotkeyBinding::ctrl_q());

        let f12 = KeyEvent {
            key: Key::Function(12),
            mods: Mods::default(),
        };
        let b_f12 = hotkey_from_key_event(&f12).unwrap().unwrap();
        assert_eq!(b_f12, HotkeyBinding::f12());

        let bare_a = KeyEvent {
            key: Key::Text("a".into()),
            mods: Mods::default(),
        };
        let b_a = hotkey_from_key_event(&bare_a).unwrap().unwrap();
        assert_eq!(b_a.vk, b'A' as u32);
    }
}
