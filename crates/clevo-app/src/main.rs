#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod hotkey;
mod icons;
mod osd;
mod state;
mod theme;
mod tray;
mod views;
mod widgets;

use crate::state::{AppState, Tab, TelemetrySnapshot, compute_rgb_frame};
use crate::views::root_view;
use clevo_core::{
    CpuLoadSampler, PowerMode, RgbEffectMode, query_system_metrics, query_system_power_state,
};
use rune::{
    App, AppHandle, AppSpec, CloseResponse, ColorScheme, FontSmoothing, KeyEvent, Titlebar, Tx,
    WindowBackdrop, WindowOptions,
};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// G-Helper sized utility panel: narrow, tall, always docked bottom-right.
const WIN_W: f32 = 400.0;
const WIN_H: f32 = 640.0;
const CAPTION_H: f32 = 34.0;
const SCREEN_MARGIN: f32 = 16.0;

/// Park the window in the bottom-right corner of the primary work area, the way
/// G-Helper and the Windows quick-settings flyouts live.
///
/// rune's edge placement measures the **whole monitor** (it feeds the display
/// size, not the work area, into `local_rect`), so the bottom of the panel ended
/// up behind the taskbar. Let rune do the initial dock (it also picks the display
/// and fixes the size), then snap the window to the work area Windows reports.
#[cfg(windows)]
fn dock_bottom_right(handle: &AppHandle<AppState>) {
    // No `AppHandle::place` here on purpose: rune measures the **whole monitor**
    // (it feeds the display size, not the work area, into `local_rect`), so its
    // placement parks the panel ~32px too low behind the taskbar and then fights
    // the correction below. The window is created hidden (`visible == false`) and
    // only shown once the work-area dock has landed, so nothing ever flies around.
    let handle = handle.clone();
    std::thread::spawn(move || {
        for delay in [0u64, 16, 32, 64, 128, 256, 512] {
            std::thread::sleep(Duration::from_millis(delay));
            if let Some((x, y)) = work_area::dock_panel(SCREEN_MARGIN) {
                // Teach rune the settled position too: it keeps the value across
                // window recreation, so re-opening from the tray after the panel
                // was closed recreates it already in the corner — no jump.
                handle.set_position((x, y));
                handle.show();
                handle.focus();
                return;
            }
        }
        // 登录自启是 windowless，这时窗口还没被创建：先让它建出来，再重新吸附。
        // 不做这一段的话，rune 会按自己的默认位置把窗口摆在左上角，用户点托盘
        // 看到的就是面板从屏幕角落飞过去。
        handle.show();
        for _ in 0..20 {
            std::thread::sleep(Duration::from_millis(150));
            if let Some((x, y)) = work_area::dock_panel(SCREEN_MARGIN) {
                handle.set_position((x, y));
                handle.focus();
                return;
            }
        }
    });
}

#[cfg(not(windows))]
fn dock_bottom_right(handle: &AppHandle<AppState>) {
    handle.show();
}

/// 非 Windows 平台没有 Win32 窗口枚举，退回到 rune 自己的可见位。
#[cfg(not(windows))]
fn panel_on_screen(handle: &AppHandle<AppState>) -> bool {
    handle.is_visible()
}

/// 面板是否真的在屏幕上——热键「开/关」的判据（见 `work_area::panel_on_screen`）。
#[cfg(windows)]
fn panel_on_screen(_handle: &AppHandle<AppState>) -> bool {
    work_area::panel_on_screen()
}

/// 面板窗口的 Win32 快照，供热键分支写日志（`hwnd/尺寸/是否可见`）。
#[cfg(windows)]
fn panel_snapshot() -> String {
    match work_area::panel_probe() {
        Some((hwnd, w, h, vis)) => format!("hwnd={hwnd} {w}x{h} visible={vis}"),
        None => "no panel window".to_string(),
    }
}

#[cfg(not(windows))]
fn panel_snapshot() -> String {
    "no win32 snapshot".to_string()
}

/// Work-area docking through Win32, because a taskbar is invisible to the UI
/// layer's display-size math.
#[cfg(windows)]
mod work_area {
    use std::ffi::c_void;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT};
    use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible,
        SPI_GETWORKAREA, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos,
        SystemParametersInfoW,
    };

    /// Bottom-right corner of `work` (`[left, top, right, bottom]`, physical px)
    /// for a window of `size`, inset by `margin`. A window larger than the work
    /// area is pushed against the top-left instead of off-screen.
    pub(super) fn corner(work: [i32; 4], size: (i32, i32), margin: i32) -> (i32, i32) {
        let [left, top, right, bottom] = work;
        let x = (right - size.0 - margin).max(left + margin);
        let y = (bottom - size.1 - margin).max(top + margin);
        (x, y)
    }

    /// 面板本体至少这么大；屏幕提示条（OSD）只有 306×78。之前只判宽度 ≥300，
    /// 结果把 OSD 当成面板，按 78px 高去算落点，窗口被推到屏幕右下角之外
    /// （用户看到的就是「只剩一个小角在屏幕里」）。
    const PANEL_MIN_W: i32 = 360;
    const PANEL_MIN_H: i32 = 520;

    /// 是不是面板本体的尺寸（而不是 OSD 或隐藏的辅助窗口）。
    pub(super) fn is_panel_size(width: i32, height: i32) -> bool {
        width >= PANEL_MIN_W && height >= PANEL_MIN_H
    }

    struct Search {
        pid: u32,
        hwnd: HWND,
    }

    unsafe extern "system" fn find_panel(hwnd: HWND, param: LPARAM) -> i32 {
        let search = unsafe { &mut *(param as *mut Search) };
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        if pid != search.pid {
            return 1;
        }
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        if unsafe { GetWindowRect(hwnd, &mut rect) } == 0 {
            return 1;
        }
        // 先按标题认：面板标题固定，OSD 是「Clevo OSD」。
        let mut title = [0u16; 64];
        let len = unsafe { GetWindowTextW(hwnd, title.as_mut_ptr(), title.len() as i32) };
        let matched_title = len > 0 && {
            let text = String::from_utf16_lossy(&title[..len as usize]);
            text == crate::hotkey::PANEL_WINDOW_TITLE
        };
        if !matched_title && !is_panel_size(rect.right - rect.left, rect.bottom - rect.top) {
            return 1;
        }
        // 标题匹配到就直接采信；否则退回到「尺寸像面板」的第一个窗口。
        search.hwnd = hwnd;
        0
    }

    /// 面板本体此刻是否真的显示在屏幕上（Win32 口径）。
    ///
    /// 不能用 `AppHandle::is_visible()` 做热键开关的判据：那是 rune 内部按
    /// 请求/事件维护的原子位，窗口刚被 `show()` 建出来时它可能还是 false，
    /// 于是「按热键收起」会被判成「还没显示」，再按一次只是又显示一遍。
    pub(super) fn panel_on_screen() -> bool {
        // 注意是「找到窗口**且**它可见」：只判 `is_some()` 会把手感变成
        // 「按一次收起、再按还是收起」——窗口已经隐藏了却仍被判成在屏幕上。
        matches!(panel_probe(), Some((_, _, _, true)))
    }

    /// 同上的诊断版：命中面板窗口就回传 `(hwnd, 宽, 高, 是否可见)`。
    pub(super) fn panel_probe() -> Option<(isize, i32, i32, bool)> {
        let mut search = Search {
            pid: std::process::id(),
            hwnd: std::ptr::null_mut(),
        };
        unsafe { EnumWindows(Some(find_panel), &mut search as *mut Search as LPARAM) };
        if search.hwnd.is_null() {
            return None;
        }
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        if unsafe { GetWindowRect(search.hwnd, &mut rect) } == 0 {
            return None;
        }
        let visible = unsafe { IsWindowVisible(search.hwnd) } != 0;
        Some((
            search.hwnd as isize,
            rect.right - rect.left,
            rect.bottom - rect.top,
            visible,
        ))
    }

    /// Snap this process's panel into the primary work area.
    ///
    /// Returns the outer position it settled on, so the caller can hand it back to
    /// rune with `AppHandle::set_position` — rune retains that across recreation,
    /// which is what keeps the panel from jumping when it is re-opened from the
    /// tray after the window had been closed.
    pub(super) fn dock_panel(margin: f32) -> Option<(i32, i32)> {
        let mut search = Search {
            pid: std::process::id(),
            hwnd: std::ptr::null_mut(),
        };
        unsafe { EnumWindows(Some(find_panel), &mut search as *mut Search as LPARAM) };
        if search.hwnd.is_null() {
            return None;
        }

        let mut work = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        let ok = unsafe {
            SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut work as *mut RECT as *mut c_void, 0)
        };
        if ok == 0 {
            return None;
        }

        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        if unsafe { GetWindowRect(search.hwnd, &mut rect) } == 0 {
            return None;
        }
        let size = (rect.right - rect.left, rect.bottom - rect.top);
        let dpi = unsafe { GetDpiForWindow(search.hwnd) };
        let scale = if dpi == 0 { 1.0_f32 } else { dpi as f32 / 96.0 };
        let margin_px = (margin * scale).round() as i32;
        let (x, y) = corner(
            [work.left, work.top, work.right, work.bottom],
            size,
            margin_px,
        );
        if x != rect.left || y != rect.top {
            unsafe {
                SetWindowPos(
                    search.hwnd,
                    std::ptr::null_mut(),
                    x,
                    y,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                )
            };
        }
        Some((x, y))
    }

    #[cfg(test)]
    mod tests {
        use super::{corner, is_panel_size};

        #[test]
        fn the_overlay_is_not_mistaken_for_the_panel() {
            // 屏幕提示条 306×78 曾被当成面板，落点按 78px 高算，窗口被推出屏幕。
            assert!(!is_panel_size(306, 78));
            assert!(!is_panel_size(1, 1));
            assert!(is_panel_size(416, 648));
        }

        #[test]
        fn corner_sits_inside_the_work_area() {
            // 2560x1440 with a 48 px taskbar: the panel must clear the taskbar.
            let work = [0, 0, 2560, 1392];
            let (x, y) = corner(work, (400, 640), 16);
            assert_eq!((x, y), (2560 - 400 - 16, 1392 - 640 - 16));
            assert!(y + 640 <= work[3], "panel must not overlap the taskbar");
        }

        #[test]
        fn oversized_window_stays_on_screen() {
            let (x, y) = corner([0, 0, 1024, 700], (1200, 900), 16);
            assert_eq!((x, y), (16, 16));
        }
    }
}

/// 无头渲染判定：rune 的 `--snap/--tree/--script` 只在 debug 构建里存在，
/// release 带这些参数时是无效参数，不能当成无头（否则会绕过单实例守卫再开一个窗口）。
pub(crate) fn is_headless_run() -> bool {
    cfg!(debug_assertions)
        && std::env::args().any(|a| a == "--snap" || a == "--tree" || a == "--script")
}

/// 一次性的排查开关（打完就跑就退）。
///
/// 这些运行不能走「交接给资源管理器」：交接会把进程换成 explorer 拉起的
/// 那一个，它的 stdout 不在当前控制台里，诊断输出就跟着丢了（`--resume-probe`
/// 第一次跑出来是空文件就是这个原因）。
fn is_probe_run() -> bool {
    const FLAGS: [&str; 9] = [
        "--dock",
        "--profile",
        "--battery",
        "--kb-state",
        "--turbo-state",
        "--brightness",
        "--oem-ipc",
        "--fnkeys-probe",
        "--resume-probe",
    ];
    let args: Vec<String> = std::env::args().collect();
    FLAGS.iter().any(|f| args.iter().any(|a| a == f))
        || args.iter().any(|a| a.starts_with("--temp-trace="))
}

/// 在 16 MB 栈的线程里建初始状态。
///
/// 初始状态要连着读 EC、WMI、powercfg、ICC、NVAPI，单帧很深；release 下
/// rune 的 UI 线程栈不够时会直接 0xC0000005（表现为「启动即退、日志停在
/// event loop start」）。把这段搬到独立线程，栈够用，也让主线程保持干净。
fn init_state() -> AppState {
    let span = std::thread::Builder::new()
        .name("clevo-init".into())
        .stack_size(16 * 1024 * 1024)
        .spawn(build_state);
    match span {
        Ok(worker) => worker.join().unwrap_or_else(|_| build_state()),
        Err(_) => build_state(),
    }
}

fn build_state() -> AppState {
    let live = !std::env::args().any(|a| a == "--mock");
    let mut state = AppState::new(live);
    // 色温与护眼滤镜存在配置里，但改的是显卡 gamma 表：进程退出时已被还原，
    // 启动时要把上次的值重新贴回屏幕，否则用户会觉得「设了下次就丢」。
    state.restore_gamma();
    // 无头渲染会跑界面动作（例如打开某个中间态），那些只是演示数据；
    // 关掉落盘，避免把 mock 场景写进用户真实配置。
    if crate::is_headless_run() {
        state.disable_persistence();
        // 无头渲染没有 tick 线程，按需采样永远等不到结果；这里直接同步取一次，
        // 好让 `--scene devices` 能照出真实的磁盘与卷（只影响 headless 路径）。
        if live {
            let disks = clevo_core::disks();
            let volumes = clevo_core::volumes();
            state.apply_storage(disks, volumes);
            state.apply_gpu_load(clevo_core::gpu_load());
            state.apply_gpu_status(clevo_core::nvidia_status());
            state.apply_battery_history(clevo_core::battery_history());
        }
    }
    // 原厂的「防尘风扇调动程序」：登录后自跑一次除尘。它自己带 60 秒计时，
    // 到点自动收工，所以这里不需要再为它排线程。
    if live && state.anti_dust_on_boot {
        state.toggle_anti_dust();
    }
    // 电池报告要走 powercfg，放到后台线程；电源计划是注册表读，直接取。
    state.refresh_power_plan();
    state.refresh_cpu_limits();
    // 意图来自配置，实际状态来自计划任务：两者不一致说明任务被外力删掉了。
    state.reconcile_auto_start(crate::hotkey::load_config().auto_start);
    // 登录自启（`--minimized`）时这几项先跳过：显卡占用要跑 WMI 性能计数器、
    // 存储要唤醒 Storage 服务、电池报告要跑两次 powercfg，合计一秒多，
    // 而这时候窗口根本没建、用户也看不到。留到第一次显示时再发。
    let start_minimized = std::env::args().any(|a| a == "--minimized");
    state.battery_health_due = live && !start_minimized;
    if !start_minimized {
        // 启动时先要一次显卡占用；真实查询在 tick 线程派发的后台线程里做。
        state.request_gpu_load();
        state.request_storage();
    }
    state
}

/// 墙钟一次跳了多少秒才算「刚睡醒」。
///
/// 正常一拍最多几百毫秒，所以 20 秒的余量足够宽；系统时间被手动校准/对时也会
/// 跳，但那种情况下对账一遍无害——读回来一致就什么都不写，只留一条状态。
fn woke_from_sleep(gap_secs: u64) -> bool {
    gap_secs >= 20
}

/// 已经换了方案、却有后续步骤失败时，才需要把方案切回去。
fn should_roll_back(any_failure: bool, before: Option<clevo_core::PowerPlan>) -> bool {
    any_failure && before.is_some()
}

/// 联动结果的一句话：全部成功时只报结果，有失败时逐项列出失败的那一步。
fn describe_profile_result(
    mode: clevo_core::PowerMode,
    profile: clevo_core::PerfProfile,
    problems: &[String],
) -> String {
    if problems.is_empty() {
        format!("{} → {}", mode.label(), profile.describe())
    } else {
        format!("{} → 未完全生效：{}", mode.label(), problems.join("；"))
    }
}

/// 熔断的解除阈值。
///
/// 触发是「CPU≥94 且持续 4 秒」，解除必须比触发宽松得多：笔记本空闲时常年在
/// 84–88 °C，如果解除条件写成 ≤82，熔断一旦触发就再也退不出来——风扇会一直满转，
/// 用户看到的就是「强冷关不掉」。这里按「比触发低 6 °C」定阈值（88 / 80）。
fn guard_should_release(cpu_c: u8, gpu_c: u8, gpu_active: bool) -> bool {
    cpu_c <= 88 && (!gpu_active || gpu_c <= 80)
}

fn on_close_request(s: &mut AppState, tx: &mut Tx) -> CloseResponse {
    if !s.minimize_to_tray {
        s.quitting = true;
        tx.quit();
    } else {
        hotkey::trim_working_set();
    }
    CloseResponse::Close
}

/// 退出收尾：除尘程序与熔断强冷都在这里停掉，避免「关掉界面风扇还在转」。
fn on_close_cleanup(s: &mut AppState, _tx: &mut Tx) {
    // 收进托盘时窗口也会关，但进程还活着：这时撤熔断、停除尘、还原 gamma 都是错的。
    s.cleanup_on_close();
}

/// 演示 / 调试用：把能力矩阵降级为「无灯键盘 + 无风扇控制 + 无 MUX + 单一刷新率」，
/// 用于检查能力门控后各页面不会出现空卡片或失效控件。
fn degrade_capabilities(s: &mut AppState) {
    s.capabilities.keyboard_type = 0x00;
    s.capabilities.has_keyboard_backlight = false;
    s.capabilities.supports_rgb_keyboard = false;
    s.capabilities.supports_per_key_rgb = false;
    s.capabilities.is_fanless = true;
    s.capabilities.supports_fan_control = false;
    s.capabilities.supports_fan_offset = false;
    s.battery_limit.supported = false;
    s.gpu_mux.supported_mask = 0;
    s.available_refresh_rates = vec![60];
    s.refresh_hz = 60;
    s.kb_hw.fn_lock_supported = false;
    s.kb_hw.win_disable_supported = false;
    s.kb_hw.win_fn_swap_supported = false;
}

/// `--osd-demo`：每 2 秒轮着弹一条提示，用来实机确认 OSD 的位置与样式。
/// 只在带参数时启动，正常使用完全不受影响。
fn spawn_osd_demo() {
    std::thread::spawn(|| {
        let items = [
            (osd::OsdIcon::Mode, "性能模式", "性能"),
            (osd::OsdIcon::Fan, "风扇策略", "最大"),
            (osd::OsdIcon::Keyboard, "键盘背光", "3/4"),
            (osd::OsdIcon::Bolt, "强冷已开启", "风扇保持满转"),
        ];
        let mut i = 0usize;
        loop {
            let (icon, title, detail) = items[i % items.len()];
            osd::notify(icon, title, detail);
            i += 1;
            std::thread::sleep(std::time::Duration::from_millis(2_000));
        }
    });
}

fn on_key(s: &mut AppState, ev: &KeyEvent, _tx: &mut Tx) -> bool {
    if s.recording_hotkey {
        match hotkey::hotkey_from_key_event(ev) {
            Ok(Some(binding)) => s.apply_recorded_hotkey(binding),
            Ok(None) => {}
            Err(msg) => s.set_status_toast(msg),
        }
        return true;
    }
    false
}

/// `%LOCALAPPDATA%\ClevoHelper\startup.log`：启动与退出各写一行。
///
/// 开机自启失败时用户只会看到「什么都没启动」——是没被拉起、还是拉起后早期退出了，
/// 没有日志就无从判断。只追加一行，正常运行的开销可以忽略。
pub(crate) fn startup_log(msg: &str) {
    #[cfg(windows)]
    let stamp = {
        use windows_sys::Win32::Foundation::SYSTEMTIME;
        use windows_sys::Win32::System::SystemInformation::GetLocalTime;
        let mut st = SYSTEMTIME::default();
        unsafe { GetLocalTime(&mut st) };
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}",
            st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond, st.wMilliseconds
        )
    };
    #[cfg(not(windows))]
    let stamp = String::from("?");

    let Some(base) = std::env::var_os("LOCALAPPDATA") else {
        return;
    };
    let dir = std::path::PathBuf::from(base).join("ClevoHelper");
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let path = dir.join("startup.log");
    // 常驻程序不该让日志无限长大：超过 256 KB 就重新开始。
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > 256 * 1024) {
        let _ = std::fs::remove_file(&path);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        use std::io::Write;
        let _ = writeln!(f, "[{stamp}] pid={} {msg}", std::process::id());
    }
}

/// 把 panic 也写进启动日志：登录期 GPU/DWM 没就绪时的早期崩溃只留一行，
/// 事件查看器里不一定有（`windows_subsystem = "windows"` 没有 stderr）。
fn install_panic_log() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        startup_log(&format!("PANIC {info}"));
        previous(info);
    }));
}

/// `--profile quiet|saving|entertainment|performance`：排查联动用。
fn perf_profile_arg() -> Option<clevo_core::PowerMode> {
    let args: Vec<String> = std::env::args().collect();
    let idx = args.iter().position(|a| a == "--profile")?;
    let value = args.get(idx + 1)?.to_ascii_lowercase();
    Some(match value.as_str() {
        "quiet" | "4" => clevo_core::PowerMode::Quiet,
        "saving" | "1" => clevo_core::PowerMode::PowerSaving,
        "entertainment" | "3" => clevo_core::PowerMode::Entertainment,
        _ => clevo_core::PowerMode::Performance,
    })
}

/// 跑一遍「模式 → Windows 策略」，把每一步结果打出来（不写日志文件，直接 stdout）。
fn apply_perf_profile_cli(mode: clevo_core::PowerMode) {
    let profile = clevo_core::profile_for(mode);
    let plan_ok = clevo_core::set_plan(profile.plan).is_ok();
    let current = clevo_core::read_cpu_limits().unwrap_or_default();
    let wanted =
        clevo_core::CpuLimits::clamp(current.min_pct.min(profile.max_pct), profile.max_pct);
    let limits_ok = clevo_core::set_cpu_limits(wanted).is_ok();
    let boost_ok = clevo_core::set_boost_mode(profile.boost).is_ok();
    println!("mode={} target={}", mode.label(), profile.describe());
    println!("plan -> {:?} ok={}", clevo_core::active_plan(), plan_ok);
    println!(
        "limits -> {:?} ok={}",
        clevo_core::read_cpu_limits(),
        limits_ok
    );
    println!(
        "boost -> {:?} ok={}",
        clevo_core::read_cpu_tuning(),
        boost_ok
    );
}

/// `--brightness <0-100>`：排查内置屏亮度通道用，打印调前/调后读数。
fn brightness_arg() -> Option<u8> {
    let args: Vec<String> = std::env::args().collect();
    let idx = args.iter().position(|a| a == "--brightness")?;
    args.get(idx + 1)?.parse::<u8>().ok().map(|v| v.min(100))
}

/// 临时诊断：把未处理异常的模块与偏移写进启动日志。
#[cfg(windows)]
fn install_crash_filter() {
    #[repr(C)]
    struct ExceptionRecord {
        code: u32,
        flags: u32,
        next: *mut ExceptionRecord,
        address: *mut core::ffi::c_void,
        count: u32,
        information: [usize; 15],
    }
    #[repr(C)]
    struct ExceptionPointers {
        record: *mut ExceptionRecord,
        context: *mut core::ffi::c_void,
    }
    type Filter = unsafe extern "system" fn(*const ExceptionPointers) -> i32;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetUnhandledExceptionFilter(filter: Option<Filter>) -> isize;
        fn GetModuleHandleExW(flags: u32, address: *const u16, module: *mut isize) -> i32;
        fn GetModuleFileNameW(module: isize, buffer: *mut u16, size: u32) -> u32;
    }
    const FROM_ADDRESS: u32 = 0x0000_0004;
    const CONTINUE_SEARCH: i32 = 0;

    unsafe extern "system" fn filter(info: *const ExceptionPointers) -> i32 {
        // SAFETY: 系统传进来的 EXCEPTION_POINTERS 在本次回调期间有效。
        let (code, address, module, name) = unsafe {
            let (code, address) = if info.is_null() {
                (0u32, 0usize)
            } else {
                let record = (*info).record;
                if record.is_null() {
                    (0u32, 0usize)
                } else {
                    ((*record).code, (*record).address as usize)
                }
            };
            let mut module: isize = 0;
            let ok = GetModuleHandleExW(FROM_ADDRESS, address as *const u16, &mut module);
            let mut name_buf = [0u16; 512];
            let name = if ok == 0
                || module == 0
                || GetModuleFileNameW(module, name_buf.as_mut_ptr(), name_buf.len() as u32) == 0
            {
                String::from("?")
            } else {
                let len = name_buf.iter().position(|&c| c == 0).unwrap_or(0);
                String::from_utf16_lossy(&name_buf[..len])
            };
            (code, address, module, name)
        };
        let base = module as usize;
        startup_log(&format!(
            "CRASH code=0x{code:08X} fault=0x{address:016X} base=0x{base:016X} offset=0x{:X} module={name}",
            address.wrapping_sub(base)
        ));
        CONTINUE_SEARCH
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn AddVectoredExceptionHandler(
            first: u32,
            handler: Option<Filter>,
        ) -> *mut core::ffi::c_void;
    }

    unsafe extern "system" fn vectored(info: *const ExceptionPointers) -> i32 {
        // 返回 0 = 继续搜索其它处理器，不改变异常处置。
        // SAFETY: 系统传进来的 EXCEPTION_POINTERS 在本次回调期间有效。
        unsafe {
            if !info.is_null() {
                let record = (*info).record;
                if !record.is_null() {
                    let code = (*record).code;
                    if code == 0xC000_0005 {
                        let address = (*record).address as usize;
                        let mut module: isize = 0;
                        let _ =
                            GetModuleHandleExW(FROM_ADDRESS, address as *const u16, &mut module);
                        let mut name_buf = [0u16; 512];
                        let name = if module == 0
                            || GetModuleFileNameW(module, name_buf.as_mut_ptr(), 512) == 0
                        {
                            String::from("?")
                        } else {
                            let len = name_buf.iter().position(|&c| c == 0).unwrap_or(0);
                            String::from_utf16_lossy(&name_buf[..len])
                        };
                        let info_line = format!(
                            "FIRSTCHANCE code=0x{code:08X} fault=0x{address:016X} offset=0x{:X} module={name}",
                            address.wrapping_sub(module as usize)
                        );
                        // 用 stderr + 启动日志双写，避免日志锁被占时丢信息。
                        eprintln!("{info_line}");
                        startup_log(&info_line);
                    }
                }
            }
        }
        0
    }

    unsafe {
        AddVectoredExceptionHandler(1, Some(vectored));
        SetUnhandledExceptionFilter(Some(filter));
    }
}

/// 判断当前进程是否被放进了「最后一个句柄关闭就杀掉整棵树」的作业对象里。
///
/// 从终端、构建脚本或自动化宿主启动程序时，宿主通常会给子进程套一个
/// `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` 的作业对象做清理；宿主一关，
/// Windows 会把整棵树连面板一起杀掉——这就是「关掉启动它的那个程序，
/// Clevo Helper 也跟着消失」。函数名带 killer 是提醒这一点。
#[cfg(windows)]
fn in_killer_job() -> bool {
    use windows_sys::Win32::System::JobObjects::{
        IsProcessInJob, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        QueryInformationJobObject,
    };

    /// `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`
    const KILL_ON_CLOSE: u32 = 0x0000_2000;

    let mut inside: i32 = 0;
    // 空句柄 = 当前进程 / 它所在的作业。
    if unsafe { IsProcessInJob(std::ptr::null_mut(), std::ptr::null_mut(), &mut inside) } == 0 {
        return false;
    }
    if inside == 0 {
        return false;
    }

    let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
    let ok = unsafe {
        QueryInformationJobObject(
            std::ptr::null_mut(),
            JobObjectExtendedLimitInformation,
            std::ptr::from_mut(&mut limits).cast(),
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        return false;
    }
    limits.BasicLimitInformation.LimitFlags & KILL_ON_CLOSE != 0
}

/// 返回（父进程 pid, 父进程映像名，小写，不含路径）。
///
/// 用 Toolhelp 快照而不是 `OpenProcess`：面板带 `requireAdministrator`，
/// 但它的父进程往往是普通权限的终端，反过来 `OpenProcess` 查父进程名
/// 需要 `PROCESS_QUERY_LIMITED_INFORMATION`，快照一次遍历既有 pid 又有名字，
/// 权限要求也最低。
#[cfg(windows)]
fn parent_process() -> Option<(u32, String)> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };

    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot.is_null() || snapshot as isize == -1 {
        return None;
    }

    let mut rows: Vec<(u32, u32, String)> = Vec::new();
    let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
    let mut more = unsafe { Process32FirstW(snapshot, &mut entry) } != 0;
    while more {
        let len = entry
            .szExeFile
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(entry.szExeFile.len());
        let name = String::from_utf16_lossy(&entry.szExeFile[..len]).to_lowercase();
        rows.push((entry.th32ProcessID, entry.th32ParentProcessID, name));
        more = unsafe { Process32NextW(snapshot, &mut entry) } != 0;
    }
    unsafe { CloseHandle(snapshot) };

    let me = std::process::id();
    let parent_id = rows
        .iter()
        .find(|(pid, ..)| *pid == me)
        .map(|(_, ppid, _)| *ppid)?;
    let name = rows
        .iter()
        .find(|(pid, ..)| *pid == parent_id)
        .map(|(_, _, name)| name.clone())
        .unwrap_or_default();
    Some((parent_id, name))
}

/// 父进程是不是「随时会连树一起关掉」的宿主：终端、脚本宿主、自动化进程。
///
/// 从这些进程启动时，面板会跟着对方一起消失——用户的抱怨正是
/// 「关掉启动它的那个程序，Clevo Helper 也没了」。这里只列确定会这么干的，
/// 资源管理器（explorer.exe）、计划任务（svchost.exe）都不在其中。
#[cfg(windows)]
fn parent_may_kill_tree() -> bool {
    match parent_process() {
        Some((_, name)) => is_killer_host(&name),
        None => false,
    }
}

/// 判定一个父进程映像名（小写、不含路径）是否属于「连树一起关」的宿主。
#[cfg(windows)]
fn is_killer_host(name: &str) -> bool {
    const HOSTS: [&str; 11] = [
        "powershell.exe",
        "pwsh.exe",
        "cmd.exe",
        "conhost.exe",
        "windowsterminal.exe",
        "wt.exe",
        "node.exe",
        "wslhost.exe",
        "wslservice.exe",
        "python.exe",
        "bash.exe",
    ];
    HOSTS.contains(&name)
}

/// 处在「关闭即杀」的作业里、或由终端/脚本宿主拉起时，把自己交给资源管理器重启一份。
///
/// 新进程的父进程是 explorer，不在那个作业里，宿主退出也不会连坐。
/// 返回 `true` 表示已经换手成功、当前进程应当立刻退出。
#[cfg(windows)]
fn hand_over_to_explorer() -> bool {
    if std::env::args().any(|a| a == "--detached") {
        // 兜底：万一资源管理器没帮我们摘掉作业，也不要无限自我重启。
        return false;
    }
    if is_probe_run() {
        // 一次性的诊断运行：输出要留在调用者的控制台/重定向文件里。
        return false;
    }
    let job = in_killer_job();
    let host = parent_may_kill_tree();
    if !job && !host {
        return false;
    }
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let (parent_id, parent_name) = parent_process().unwrap_or_default();
    startup_log(&format!(
        "relaunch: started by {parent_name}({parent_id}) job={job}, handing over to explorer ({})",
        exe.display()
    ));
    // 注意：`explorer.exe <exe> <args>` 会把后面那段当成资源管理器自己的参数，
    // 结果是「桌面没反应、程序没起来」。只能传程序路径一个参数；
    // 防递归靠「父进程是 explorer 就不再换手」这条判据。
    match std::process::Command::new("explorer.exe").arg(&exe).spawn() {
        Ok(_) => true,
        Err(err) => {
            startup_log(&format!("relaunch: explorer hand-over failed: {err}"));
            false
        }
    }
}

fn main() {
    install_crash_filter();
    // 核心库的所有诊断输出（Fn 监听、电源策略、慢查询耗时…）都汇到同一个启动日志，
    // 否则 `fnkeys:` / `tray menu:` 这类行只在控制台可见，装成 exe 后就丢了。
    clevo_core::set_log_sink(startup_log);

    // 从终端/脚本/自动化宿主启动时，本进程会落在宿主的「关就杀树」作业里：
    // 宿主退出会把面板一起带走。先把控制权交给资源管理器，再继续跑。
    // 无头渲染不走这条路——它本来就该随调用方退出。
    #[cfg(windows)]
    if !is_headless_run() && hand_over_to_explorer() {
        startup_log("relaunch: leaving this instance, the detached one takes over");
        return;
    }
    if std::env::args().any(|a| a == "--hotkey-daemon") {
        install_panic_log();
        startup_log("hotkey daemon start");
        hotkey::run_hotkey_daemon();
        startup_log("hotkey daemon exited");
        return;
    }

    // 排查用：把某一档「性能模式联动」的 Windows 侧策略直接跑一遍并打印结果。
    // 只碰电源方案/处理器上限/睿频，不碰 EC 模式，也不开窗口。
    if let Some(mode) = perf_profile_arg() {
        apply_perf_profile_cli(mode);
        return;
    }

    // 排查用：`--brightness 40` 直接调内置屏亮度并回读，验证 WMI 通道是否可用。
    if let Some(target) = brightness_arg() {
        let before = clevo_core::display_brightness();
        println!("brightness before = {before:?}");
        match clevo_core::set_display_brightness(target) {
            Ok(now) => println!("set {target}% -> now {now}%"),
            Err(e) => println!("set {target}% failed: {}", e.message),
        }
        println!("brightness after = {:?}", clevo_core::display_brightness());
        return;
    }

    // 排查用：`--dock` 把面板重新吸附到主屏右下角并打印落点。
    // 窗口跑到屏幕外时，先跑这个：能打印出坐标说明窗口句柄找对了。
    if std::env::args().any(|a| a == "--dock") {
        match work_area::dock_panel(SCREEN_MARGIN) {
            Some((x, y)) => println!("docked panel at ({x}, {y})"),
            None => println!("no panel window found for this process"),
        }
        return;
    }

    // 排查用：`--turbo-state [on|off]` 打印 EC 读回的强冷状态，可选先切一次。
    // 强冷与风扇策略会互相拉扯（EC 收到风扇策略会把强冷位拉起来），
    // 用它可以确认「点了自动但强冷还亮着」到底是哪一层的状态。
    if std::env::args().any(|a| a == "--turbo-state") {
        let st = AppState::new(true);
        println!("before: turbo={} fan={:?}", st.turbo_fan, st.fan_mode);
        let want = match std::env::args()
            .skip_while(|a| a != "--turbo-state")
            .nth(1)
            .as_deref()
        {
            Some("on") => Some(true),
            Some("off") => Some(false),
            _ => None,
        };
        if let Some(on) = want {
            match st.hw.set_turbo_fan(on) {
                Ok(()) => println!("set_turbo_fan({on}) ok"),
                Err(e) => println!("set_turbo_fan({on}) failed: {}", e.message),
            }
        }
        let after = st.hw.get_turbo_fan();
        println!(
            "ec read back: turbo={} fan={:?}",
            after,
            st.hw.get_fan_mode()
        );
        return;
    }

    // 排查用：`--resume-probe` 立刻跑一遍「刚睡醒」的对账，打印读回的硬件
    // 状态和它做了什么。睡眠本身不好自动化验证（机器会停在这一轮），这个
    // 开关让同一条代码路径在清醒时也能被检查一遍。
    if std::env::args().any(|a| a == "--resume-probe") {
        let mut st = AppState::new(true);
        println!(
            "about to reconcile: mode={:?} fan={:?} turbo={} kb={} limit_enabled={}",
            st.power_mode, st.fan_mode, st.turbo_fan, st.kb_on, st.battery_limit.enabled
        );
        // `--resume-probe drift`：先把硬件故意改成「睡眠后被固件重置的样子」，
        // 再跑对账。真睡一觉没法自动化，这一步是同一件事的可复现替身。
        let drift = std::env::args()
            .skip_while(|a| a != "--resume-probe")
            .nth(1)
            .as_deref()
            == Some("drift");
        if drift {
            let _ = st.hw.set_power_mode(clevo_core::PowerMode::Quiet);
            let _ = st.hw.set_turbo_fan(false);
            st.hw.set_keyboard_power(false);
            let dust = st.hw.set_anti_dust(true).is_ok();
            println!(
                "ec drifted to: mode={:?} turbo={} kb={} dust_sent={dust}",
                st.hw.get_power_mode(),
                st.hw.get_turbo_fan(),
                st.hw.get_keyboard_state().is_powered,
            );
        }
        let changed = st.reconcile_after_resume();
        println!(
            "after: mode={:?} fan={:?} turbo={} kb={} panel_dust={}",
            st.hw.get_power_mode(),
            st.hw.get_fan_mode(),
            st.hw.get_turbo_fan(),
            st.hw.get_keyboard_state().is_powered,
            st.anti_dust_active
        );
        println!("changed={changed}");
        println!("status: {}", st.active_status_message().unwrap_or(""));
        return;
    }

    // 排查用：`--kb-state [on|off]` 打印 EC 读回的键盘背光状态，可选先切一次。
    if std::env::args().any(|a| a == "--kb-state") {
        let mut st = AppState::new(true);
        let before = st.hw.get_keyboard_state();
        println!(
            "before: powered={} brightness={} mode={:?} speed={}",
            before.is_powered, before.brightness, before.mode, before.speed
        );
        let want = match std::env::args()
            .skip_while(|a| a != "--kb-state")
            .nth(1)
            .as_deref()
        {
            Some("on") => Some(true),
            Some("off") => Some(false),
            _ => None,
        };
        if let Some(on) = want {
            st.set_kb_power(on);
            println!(
                "after set_kb_power({on}): kb_on={} switch_on={}",
                st.kb_on,
                st.kb_switch_on()
            );
            let after = st.hw.get_keyboard_state();
            println!("ec read back: powered={}", after.is_powered);
        }
        return;
    }

    // 排查用：`--crash-test` 故意触发一次访问违规，验证崩溃过滤器在位。
    if std::env::args().any(|a| a == "--crash-test") {
        println!("about to crash");
        unsafe { std::ptr::read_volatile(0x10 as *const u64) };
        return;
    }

    // 排查用：`--oem-ipc <消息>` 往原厂事件日志写一条，验证 IPC 通不通。
    if std::env::args().any(|a| a == "--oem-ipc") {
        let message = std::env::args()
            .skip_while(|a| a != "--oem-ipc")
            .nth(1)
            .unwrap_or_else(|| "clevo-helper^0^1".to_string());
        println!(
            "write \"{message}\" -> {}",
            clevo_core::oem_ipc::report(&message)
        );
        return;
    }

    // 排查用：`--fnkeys-probe [秒数]` 只开监听线程，把 ACPI 桥的事件打到控制台。
    // 用来确认通道能打开（"listening"），以及在真实按下 Fn 键时能收到事件号。
    if std::env::args().any(|a| a == "--fnkeys-probe") {
        let seconds: u64 = std::env::args()
            .skip_while(|a| a != "--fnkeys-probe")
            .nth(1)
            .and_then(|v| v.parse().ok())
            .unwrap_or(15);
        clevo_core::set_log_sink(|line| {
            println!("{line}");
            use std::io::Write;
            let _ = std::io::stdout().flush();
        });
        if !clevo_core::fnkeys::spawn(|event| println!("EVENT {}", event.describe())) {
            println!("failed to start the listener thread");
        }
        println!(
            "fnkeys probe: state={:?} for {seconds}s (按下 Fn 快捷键试试)",
            clevo_core::fnkeys::state()
        );
        std::thread::sleep(std::time::Duration::from_secs(seconds));
        println!("fnkeys probe done: state={:?}", clevo_core::fnkeys::state());
        return;
    }

    // 排查用：`--battery` 打印一次电池历史解析结果（只看数据，不动硬件）。
    if std::env::args().any(|a| a == "--battery") {
        match clevo_core::battery_history() {
            Some(h) => {
                println!(
                    "design={} full={} cycles={:?} samples={} days={}",
                    h.design_mwh,
                    h.full_mwh,
                    h.cycle_count,
                    h.samples.len(),
                    h.days.len()
                );
                println!("trend={:?} latest={:?}", h.capacity_trend(), h.latest_pct());
                for day in h.days.iter().take(10) {
                    println!(
                        "{}  电池 {:>4} 分  插电 {:>4} 分  满充 {} mWh  电量 {:?}–{:?}",
                        day.date,
                        day.on_battery_minutes,
                        day.plugged_minutes,
                        day.full_mwh,
                        day.min_charge_pct,
                        day.max_charge_pct
                    );
                }
            }
            None => println!("battery report unavailable"),
        }
        return;
    }

    // Rune's headless tooling (`--snap/--tree/--script`) only exists in debug builds; in a
    // release build those flags mean nothing, so treating them as "headless" let a plain
    // release launch skip the single-instance guard and open a second window.
    let is_headless = is_headless_run();
    let start_minimized = std::env::args().any(|a| a == "--minimized");

    let extra_args: Vec<String> = std::env::args().skip(1).collect();
    startup_log(&format!(
        "launch args={extra_args:?} headless={is_headless} minimized={start_minimized}"
    ));
    install_panic_log();

    if !is_headless && hotkey::acquire_main_instance_or_wake() {
        startup_log("another instance is running: woke it, exiting");
        return;
    }

    let spec = AppSpec::<AppState> {
        on_key: Some(on_key),
        scenes: &[
            ("overview", |s| {
                s.tab = Tab::Overview;
            }),
            ("performance", |s| {
                s.tab = Tab::Performance;
            }),
            ("cooling", |s| {
                s.tab = Tab::Cooling;
                s.fan_offset = 30;
            }),
            ("lighting", |s| {
                s.tab = Tab::Lighting;
            }),
            ("devices", |s| {
                s.tab = Tab::Devices;
            }),
            ("settings", |s| {
                s.tab = Tab::Settings;
            }),
            ("dark", |s| {
                s.dark = true;
            }),
            ("dark-overview", |s| {
                s.dark = true;
                s.tab = Tab::Overview;
            }),
            ("limited", |s| {
                s.tab = Tab::Devices;
                degrade_capabilities(s);
            }),
            ("limited-cooling", |s| {
                s.tab = Tab::Cooling;
                degrade_capabilities(s);
            }),
            ("limited-lighting", |s| {
                s.tab = Tab::Lighting;
                degrade_capabilities(s);
            }),
            ("limited-overview", |s| {
                s.tab = Tab::Overview;
                degrade_capabilities(s);
            }),
            ("mux-pending", |s| {
                s.tab = Tab::Devices;
                s.gpu_mux_pending = Some(clevo_core::models::GpuMuxMode::Dynamic);
            }),
            ("dust", |s| {
                s.tab = Tab::Cooling;
                s.anti_dust_active = true;
                s.anti_dust_until =
                    Some(std::time::Instant::now() + std::time::Duration::from_secs(59));
            }),
        ],
        ..AppSpec::new(
            hotkey::PANEL_WINDOW_TITLE,
            (WIN_W, WIN_H),
            init_state,
            root_view,
        )
    };

    let init_dark = if is_headless {
        false
    } else {
        hotkey::load_config().dark
    };

    let mut app = App::new(spec)
        .font_smoothing(FontSmoothing::WindfoilChromium)
        // 面板绝大多数时间不持有焦点：动画（悬停、切页）在失焦时降到 30 FPS，
        // 交互时仍是满帧。空闲帧本来就为 0，这里省的是过渡期那几帧。
        .unfocused_fps(30.0)
        .window_options(WindowOptions {
            transparent: true,
            // Fixed-size utility panel: no resize handles, but the caption bar
            // still drags, snaps and minimises like a normal window.
            resizable: false,
            min_size: Some((WIN_W, WIN_H)),
            max_size: Some((WIN_W, WIN_H)),
            // Created hidden and only shown once the Win32 work-area dock has landed,
            // so the panel never appears at rune's (taskbar-ignoring) position first.
            visible: is_headless,
            ..Default::default()
        })
        .window_backdrop(WindowBackdrop::Mica)
        .color_scheme(if init_dark {
            ColorScheme::Dark
        } else {
            ColorScheme::Light
        })
        // We draw the caption row ourselves, so the native buttons are turned
        // off (`controls(false)`) and the whole 34px strip belongs to the UI.
        .titlebar(Titlebar::new(CAPTION_H).controls(false));
    // 屏幕提示条（OSD）：独立 overlay，置顶、不吃焦点，面板收在托盘里也能弹。
    osd::install(&mut app);
    if !is_headless && std::env::args().any(|a| a == "--osd-demo") {
        spawn_osd_demo();
    }
    // ACPI 桥的 Fn 事件通道：只读监听，事件交给 AppState 跟状态 + 弹提示。
    // 原厂 FnKey 独占设备时这里会一直是「不可用」，面板照常工作。
    startup_log(&format!(
        "builder: osd installed, fnkeys gate={}",
        !std::env::args().any(|a| a == "--no-fnkeys")
    ));
    if !std::env::args().any(|a| a == "--no-fnkeys") {
        let fn_handle = app.handle();
        let wake = fn_handle.clone();
        clevo_core::fnkeys::spawn(move |event| {
            if event.id == clevo_core::fnkeys::id::OPEN_PANEL {
                crate::dock_bottom_right(&wake);
                wake.open();
                return;
            }
            fn_handle.update(move |s, _| s.handle_fn_event(event));
        });
        startup_log("builder: fnkeys listener spawned");
    }
    if !is_headless {
        let _ = rune::set_app_icon(tray::build_app_icon_png());
        if start_minimized {
            app = app.windowless();
            hotkey::trim_working_set();
        } else {
            app = app.keep_running();
        }
        app = app.on_close_request(on_close_request);
        // Runs on every exit path (tray quit, caption button, hotkey quit), so
        // the EC never keeps a dust cycle or an emergency boost alive after us.
        app = app.on_close(on_close_cleanup);

        let handle = app.handle();
        if !start_minimized {
            dock_bottom_right(&handle);
        }
        if let Some(tray_handle) = tray::create_tray(handle.clone()) {
            let t_clone = tray_handle.clone();
            handle.update(move |s, _| {
                s.tray = Some(t_clone);
                s.sync_tray();
            });
        }

        // Dedicated background worker: all EC/ACPI I/O, system sampling, and 10 FPS
        // software RGB updates run off the UI thread so animations stay lock-free.
        let bg_handle = handle.clone();
        std::thread::spawn(move || {
            // Grab shared Arc<HwService>, Arc<Mutex<BgShared>> & Arc<HotkeyController> once at startup.
            let (tx_init, rx_init) = std::sync::mpsc::channel();
            bg_handle.update(move |s, _| {
                let _ = tx_init.send((
                    Arc::clone(&s.hw),
                    Arc::clone(&s.bg),
                    Arc::clone(&s.hotkey_ctrl),
                ));
            });
            let Ok((hw, bg, hotkey_ctrl)) = rx_init.recv() else {
                return;
            };
            hotkey::spawn_global_hotkey_listener(hotkey_ctrl, bg_handle.clone());

            spawn_keyboard_idle_hook();
            let cpu_sampler = CpuLoadSampler::new();
            let start = Instant::now();
            // 各任务的到期时间用「累计毫秒」而不是拍数：面板可见时一拍 100ms，
            // 收进托盘后一拍 250ms，若按拍数计时，托盘期所有周期都会变成 2.5 倍。
            let mut kb_ms: u64 = 0;
            let mut dust_ms: u64 = 0;
            let mut tele_ms: u64 = 0;
            let mut rgb_ms: u64 = 0;
            // 电池充放电功率单独一条节拍：WMI 每次要建连接，三秒一次够看。
            let mut sys_ms: u64 = 0;
            let mut clock_ms: u64 = 0;
            // 键盘预览推给界面的节流（毫秒），见 RGB 段。
            let mut preview_ms: u64 = 1_000;
            // 面板藏起来时不再推遥测帧；重新显示时补一次，免得看到托盘期的旧数字。
            let mut ui_stale = true;
            // 以启动时的可见状态为准：`--minimized` 起的话，第一次唤回也要补读
            // 启动时跳过的 EC 状态（引导灯效覆盖等）。
            let mut was_visible = bg_handle.is_visible();
            // 只有「登录自启」（windowless 起、还没建过窗）才欠一次采样补充；
            // 普通启动的窗口是先建好再显示的，build_state 已经采过一次，
            // 用 !was_visible 判断会导致每次正常启动都重复跑两轮 WMI/powercfg。
            let mut first_show = std::env::args().any(|a| a == "--minimized");
            // 每个按需采样只允许一个任务在飞：用户连点「重新读取」时不能把一个
            // 一秒级的 WMI/powercfg 查询堆成十几个线程和进程。
            let gpu_busy = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let storage_busy = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let battery_busy = Arc::new(std::sync::atomic::AtomicBool::new(false));
            // 熔断按「累计毫秒」判定而不是按采样次数：面板隐藏时遥测降到 0.5 Hz，
            // 数次数会把「连续 4 秒」拖成 8 秒，用户看到的承诺就不成立了。
            let mut hot_ms: u64 = 0;
            let mut cool_ms: u64 = 0;
            let mut last_poll: Option<std::time::Instant> = None;
            let mut kb_auto_slept = false;
            // 键盘灯效上一帧推给 EC 的颜色：重复帧直接跳过（见 RGB 段）。
            let mut last_rgb: Option<clevo_core::RgbColor> = None;
            // 睡眠检测：睡眠期间这个线程根本不跑，醒来后第一拍的「墙钟」会一次
            // 跳过几分钟到几小时。用墙钟而不是 Instant——QPC 在部分机器进入 S3
            // 后不前进，用它量出来的间隔和没睡一样。
            let mut last_wall = std::time::SystemTime::now();

            // 计时埋点（只在设置 CLEVO_TICK_LOG=文件路径 时生效）：用来定位
            // 常驻时的 CPU 去向，正常运行完全不写盘。
            let probe_path = std::env::var_os("CLEVO_TICK_LOG");
            // 温度埋点（CLEVO_TEMP_TRACE=文件路径 或 --temp-trace=PATH）：每次遥测采样写
            // 一行「可见性 + 采样值 + 界面里真正落地的温度」。用来核对「收进托盘后
            // 温度不动」这类现场问题——只看代码猜不准是没采样，还是采样了没推给界面。
            let trace_path = std::env::args()
                .find_map(|a| {
                    a.strip_prefix("--temp-trace=")
                        .map(std::path::PathBuf::from)
                })
                .or_else(|| std::env::var_os("CLEVO_TEMP_TRACE").map(std::path::PathBuf::from));
            // 诊断：CLEVO_PANEL_TEST=hide-show 时每 12 秒走一遍托盘那条路径收起/唤回
            // 面板（`hide()` + `dock_bottom_right`），用来复现「收进托盘后温度不动」。
            let panel_test = std::env::var_os("CLEVO_PANEL_TEST").is_some();
            let mut panel_test_ms: u64 = 0;
            let mut panel_test_hidden = false;
            let state_temp = std::sync::Arc::new(std::sync::atomic::AtomicU8::new(0));
            let mut probe_ticks: u32 = 0;
            let mut probe_work_ms: f64 = 0.0;
            let mut probe_tele_ms: f64 = 0.0;
            let mut probe_osd_ms: f64 = 0.0;
            let mut probe_visible: u32 = 0;

            // 这两个标志必须活在 loop 外面：`update_if` 的闭包要等下一帧才执行，
            // 若每拍新建一个 Arc，闭包置位的结果会随上一拍的 Arc 一起被丢掉
            // （现象：请求日志打了，后台线程却永远不启动）。
            let gpu_due = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let storage_due = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let perf_due: std::sync::Arc<std::sync::Mutex<Option<clevo_core::PowerMode>>> =
                std::sync::Arc::new(std::sync::Mutex::new(None));
            let battery_due = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));

            loop {
                // 节拍自适应：面板打开 100ms（界面与遥测都要跟手），收进托盘 250ms
                // （只剩熔断监护与灯效动画，慢一点只省 CPU 不丢功能）。
                let tick_ms: u64 = if bg_handle.is_visible() { 100 } else { 250 };
                std::thread::sleep(Duration::from_millis(tick_ms));
                let probe_t0 = std::time::Instant::now();
                let probe_shown = bg_handle.is_visible();
                let elapsed = start.elapsed().as_secs_f64();
                kb_ms = kb_ms.saturating_add(tick_ms);
                dust_ms = dust_ms.saturating_add(tick_ms);
                tele_ms = tele_ms.saturating_add(tick_ms);
                rgb_ms = rgb_ms.saturating_add(tick_ms);
                sys_ms = sys_ms.saturating_add(tick_ms);

                // 睡眠/唤醒检测：正常一拍的墙钟间隔就是 tick_ms，睡眠之后第一拍会
                // 一次跳过几分钟到几小时。超过 20 秒就当作「刚醒来」，去和 EC 对账
                // （睡眠期间 EC 可能被固件/原厂服务重置成默认值）。
                let wall_now = std::time::SystemTime::now();
                let wall_gap = wall_now
                    .duration_since(last_wall)
                    .unwrap_or_default()
                    .as_secs();
                last_wall = wall_now;
                if woke_from_sleep(wall_gap) {
                    startup_log(&format!(
                        "resume: clock jumped {wall_gap}s, reconciling with the EC"
                    ));
                    // 醒来之后这些按需采样都过时了，顺手让下一次进页面重新读。
                    bg_handle.update_if(|s, _| {
                        let changed = s.reconcile_after_resume();
                        s.request_gpu_load();
                        s.request_storage();
                        changed
                    });
                }

                // Read shared control flags quickly
                let (
                    emergency_on,
                    mut emergency_active,
                    kb_on,
                    kb_sleep_timeout,
                    kb_mode,
                    kb_speed,
                    kb_color,
                ) = {
                    let g = bg.lock().unwrap_or_else(|e| e.into_inner());
                    (
                        g.emergency_cooling_enabled,
                        g.emergency_active,
                        g.kb_powered,
                        g.kb_sleep_timeout_seconds,
                        g.kb_mode,
                        g.kb_speed,
                        g.kb_color,
                    )
                };

                // Software keyboard-only idle-sleep fallback (ignores mouse; handles ECs/drivers that ignore Cmd 121:24)
                if kb_ms >= 200 {
                    kb_ms = 0;
                    if !kb_on || kb_sleep_timeout <= 0 {
                        if kb_auto_slept {
                            if kb_on {
                                hw.set_keyboard_sleep_active(false);
                            }
                            kb_auto_slept = false;
                        }
                    } else {
                        let idle_ms = keyboard_idle_ms();
                        let threshold_ms = (kb_sleep_timeout as u32).saturating_mul(1000);
                        if idle_ms >= threshold_ms {
                            if !kb_auto_slept {
                                hw.set_keyboard_sleep_active(true);
                                kb_auto_slept = true;
                            }
                        } else if kb_auto_slept {
                            hw.set_keyboard_sleep_active(false);
                            kb_auto_slept = false;
                        }
                    }
                }

                let visible = bg_handle.is_visible();

                if panel_test {
                    panel_test_ms = panel_test_ms.saturating_add(tick_ms);
                    if panel_test_ms >= 12_000 {
                        panel_test_ms = 0;
                        if panel_test_hidden {
                            crate::dock_bottom_right(&bg_handle);
                            crate::startup_log("panel-test: docked back");
                        } else {
                            bg_handle.hide();
                            crate::startup_log("panel-test: hidden");
                        }
                        panel_test_hidden = !panel_test_hidden;
                    }
                }

                // 屏幕提示条到点自己收；没弹过时这里什么都不做。
                let probe_osd_t0 = std::time::Instant::now();
                osd::tick();
                probe_osd_ms += probe_osd_t0.elapsed().as_secs_f64() * 1000.0;

                // Dust cleaning is a timed routine: stop it when its deadline has
                // passed so a forgotten cycle can never keep running.
                if dust_ms >= 1_000 {
                    dust_ms = 0;
                    // update_if: 没有正在跑的除尘时返回 false，视角树不会被无谓重建
                    // （每秒一次的重建会连带布局与描边，空闲时纯属白烧）。
                    bg_handle.update_if(|s, _| s.poll_anti_dust());
                }

                // 电池充放电功率：WMI 只读查询，三秒一次，且只在面板打开时采
                // （托盘期这行数字没人看，WMI 每次都要新建连接，白烧 1–2% CPU）。
                if visible && sys_ms >= 3_000 {
                    sys_ms = 0;
                    bg_handle.update_if(|s, _| s.poll_battery_draw());
                } else if !visible {
                    sys_ms = 0;
                }

                // 性能模式联动：切模式时排一个请求进来，这里把电源方案、处理器上限、
                // 睿频三件事一次做完（合计约 250–600ms），全程在 tick 线程上，
                // 界面不会卡。
                let perf_slot = perf_due.clone();
                bg_handle.update_if(move |s, _| {
                    if let Some(mode) = s.take_perf_profile_request()
                        && let Ok(mut slot) = perf_slot.lock()
                    {
                        *slot = Some(mode);
                    }
                    false
                });
                let pending = perf_due.lock().ok().and_then(|mut slot| slot.take());
                if let Some(mode) = pending {
                    let profile = clevo_core::profile_for(mode);
                    // 三件事分别记账：只说「部分未生效」用户不知道是方案没换还是上限没写，
                    // 也没法判断该重试哪一个。
                    let mut problems: Vec<String> = Vec::new();
                    let before_plan = clevo_core::active_plan();
                    if let Err(e) = clevo_core::set_plan(profile.plan) {
                        problems.push(format!("电源方案未切换（{}）", e.message));
                    }
                    let current = clevo_core::read_cpu_limits().unwrap_or_default();
                    let wanted = clevo_core::CpuLimits::clamp(
                        current.min_pct.min(profile.max_pct),
                        profile.max_pct,
                    );
                    if let Err(e) = clevo_core::set_cpu_limits(wanted) {
                        problems.push(format!("处理器上限未写入（{}）", e.message));
                    }
                    if let Err(e) = clevo_core::set_boost_mode(profile.boost) {
                        problems.push(format!("睿频档未生效（{}）", e.message));
                    }

                    // 半套状态比「什么都没改」更糟：方案已经换过去，上限/睿频却没跟上，
                    // 用户看到的是「模式变了但性能没变」。这种情况把方案切回去，
                    // 让整次联动要么全成、要么原样。
                    if should_roll_back(!problems.is_empty(), before_plan) {
                        match before_plan.map(clevo_core::set_plan) {
                            Some(Ok(())) => problems.push(format!(
                                "已回退到「{}」电源方案",
                                before_plan.map(|p| p.label()).unwrap_or("原")
                            )),
                            _ => problems.push("回退原电源方案失败，请手动重选一次".to_string()),
                        }
                    }
                    let plan = clevo_core::active_plan();
                    let limits = clevo_core::read_cpu_limits();
                    let tuning = clevo_core::read_cpu_tuning();
                    let detail = describe_profile_result(mode, profile, &problems);
                    bg_handle.update(move |s, _| {
                        s.adopt_os_profile(plan, limits, tuning, detail);
                    });
                }

                // CPU 当前频率：五秒一次，读数没变就不重画界面。
                clock_ms = clock_ms.saturating_add(tick_ms);
                // 显卡占用按需采样：WMI 性能计数器单次约 400ms，必须起线程做，
                // 放在 tick 线程里会把 1 Hz 的遥测拖歪。
                let gpu_flag = gpu_due.clone();
                bg_handle.update_if(move |s, _| {
                    if s.take_gpu_load_request() {
                        gpu_flag.store(true, std::sync::atomic::Ordering::Relaxed);
                    }
                    false
                });
                if gpu_due.load(std::sync::atomic::Ordering::Relaxed)
                    && !gpu_busy.swap(true, std::sync::atomic::Ordering::Relaxed)
                {
                    gpu_due.store(false, std::sync::atomic::Ordering::Relaxed);
                    let reader = bg_handle.clone();
                    let busy = gpu_busy.clone();
                    std::thread::spawn(move || {
                        // 开机那几秒 GPU 性能计数器还没注册实例，直接查会拿到 None
                        // （面板上就永远缺「显卡实时占用」）。这里重试两次再放弃。
                        let mut load = clevo_core::gpu_load();
                        for _ in 0..2 {
                            if load.is_some() {
                                break;
                            }
                            std::thread::sleep(std::time::Duration::from_millis(1_200));
                            load = clevo_core::gpu_load();
                        }
                        let status = clevo_core::nvidia_status();
                        match load {
                            Some(v) => startup_log(&format!(
                                "gpu load: {}% · {} B dedicated",
                                v.usage_pct, v.dedicated_used_bytes
                            )),
                            None => startup_log("gpu load: unavailable"),
                        }
                        match status {
                            Some(v) => startup_log(&format!(
                                "gpu clocks: {} / {} MHz · {:.1} W · {}°C",
                                v.core_mhz, v.memory_mhz, v.power_w, v.temp_c
                            )),
                            None => startup_log("gpu clocks: unavailable"),
                        }
                        reader.update(move |s, _| {
                            s.apply_gpu_load(load);
                            s.apply_gpu_status(status);
                        });
                        busy.store(false, std::sync::atomic::Ordering::Relaxed);
                    });
                }
                // 磁盘与卷按需采样：存储服务唤醒 + MSFT_PhysicalDisk 合计 600ms+，
                // 一样甩给线程，绝不放 UI 线程或常驻节拍。
                let storage_flag = storage_due.clone();
                bg_handle.update_if(move |s, _| {
                    if s.take_storage_request() {
                        storage_flag.store(true, std::sync::atomic::Ordering::Relaxed);
                    }
                    false
                });
                if storage_due.load(std::sync::atomic::Ordering::Relaxed)
                    && !storage_busy.swap(true, std::sync::atomic::Ordering::Relaxed)
                {
                    storage_due.store(false, std::sync::atomic::Ordering::Relaxed);
                    let reader = bg_handle.clone();
                    let busy = storage_busy.clone();
                    std::thread::spawn(move || {
                        let started = std::time::Instant::now();
                        let disks = clevo_core::disks();
                        let volumes = clevo_core::volumes();
                        startup_log(&format!(
                            "storage: {} disks, {} volumes in {}ms",
                            disks.len(),
                            volumes.len(),
                            started.elapsed().as_millis()
                        ));
                        reader.update(move |s, _| {
                            s.apply_storage(disks, volumes);
                        });
                        busy.store(false, std::sync::atomic::Ordering::Relaxed);
                    });
                }
                if visible && clock_ms >= 5_000 {
                    clock_ms = 0;
                    bg_handle.update_if(|s, _| s.poll_cpu_clock());
                } else if !visible {
                    clock_ms = 0;
                }

                // 放电诊断只在「跑满 24 小时」时提醒一次，轮询本身很便宜。
                if sys_ms == 0 {
                    bg_handle.update_if(|s, _| s.poll_battery_refresh());
                }

                // 电池报告请求用一个原子布尔从界面线程传到这一拍，因为
                // `AppHandle::update_if` 只回传「是否重建视图」，拿不到闭包返回值。
                let due_flag = battery_due.clone();
                bg_handle.update_if(move |s, _| {
                    let mut wanted = s.take_battery_health_request();
                    // 电池历史与健康度共用一次「读报告」请求：两者都来自
                    // `powercfg /batteryreport`，没必要让用户点两次。
                    wanted |= s.take_battery_history_request();
                    if wanted {
                        due_flag.store(true, std::sync::atomic::Ordering::Relaxed);
                    }
                    false
                });
                if battery_due.load(std::sync::atomic::Ordering::Relaxed)
                    && !battery_busy.swap(true, std::sync::atomic::Ordering::Relaxed)
                {
                    battery_due.store(false, std::sync::atomic::Ordering::Relaxed);
                    let reporter = bg_handle.clone();
                    let busy = battery_busy.clone();
                    std::thread::spawn(move || {
                        // 两次 `powercfg /batteryreport`（健康度 + 历史）都在这个线程里跑，
                        // 界面一秒都不停。
                        let started = std::time::Instant::now();
                        let health = clevo_core::read_battery_health();
                        let history = clevo_core::battery_history();
                        match health {
                            Some(h) => startup_log(&format!(
                                "battery health: {}% ({} / {} mWh)",
                                h.health_percent(),
                                h.full_mwh,
                                h.design_mwh
                            )),
                            None => startup_log("battery health: unavailable"),
                        }
                        match &history {
                            Some(h) => startup_log(&format!(
                                "battery history: {} samples, {} days, full {} mWh",
                                h.samples.len(),
                                h.days.len(),
                                h.full_mwh
                            )),
                            None => startup_log("battery history: unavailable"),
                        }
                        startup_log(&format!(
                            "battery report: took {}ms",
                            started.elapsed().as_millis()
                        ));
                        reporter.update(move |s, _| {
                            s.adopt_battery_report(health, history);
                        });
                        busy.store(false, std::sync::atomic::Ordering::Relaxed);
                    });
                }

                // Software RGB engine: 10 FPS while the panel is open, ~4 FPS while it
                // sits in the tray. Each frame is an EC write, and the phase comes
                // from `elapsed`, so a coarser tray-time rate stays in step with the
                // hardware clock instead of drifting.
                let rgb_period: u64 = if visible { 200 } else { 500 };
                if kb_on
                    && !kb_auto_slept
                    && kb_mode != RgbEffectMode::Static
                    && rgb_ms >= rgb_period
                {
                    rgb_ms %= rgb_period;
                    let c = compute_rgb_frame(kb_mode, kb_speed, kb_color, elapsed);
                    // 相位来自 `elapsed`，所以降帧只是步进变粗、动画不会跑偏。
                    // 另外「这一帧和上一帧一样」就完全不写 EC：呼吸灯在峰谷附近
                    // 会连续几百毫秒同色，跳掉这些重复帧能省掉一大半 EC 往返。
                    if Some(c) != last_rgb {
                        last_rgb = Some(c);
                        hw.set_keyboard_live_colors(c, c, c);
                    }
                    // 预览最多 5 FPS：硬件照样按 10 FPS 收帧，但每推一次预览都会
                    // 重建一次视角树，10 FPS 推预览时那点动画流畅度换不回开销。
                    preview_ms = preview_ms.saturating_add(tick_ms);
                    if visible && preview_ms >= 200 {
                        preview_ms = 0;
                        bg_handle.update(move |s, _| {
                            s.live_left = c;
                            s.live_mid = c;
                            s.live_right = c;
                        });
                    }
                }

                // 1 Hz hardware telemetry when visible; 0.5 Hz when minimized to tray
                let tele_period: u64 = if visible { 1_000 } else { 2_000 };
                if tele_ms >= tele_period {
                    tele_ms %= tele_period;
                    let probe_tele_t0 = std::time::Instant::now();
                    let telemetry = hw.read_telemetry().unwrap_or_default();
                    let power_mode = hw.get_power_mode();
                    let (cpu_load, metrics, pwr) = if visible {
                        let raw_load = cpu_sampler.sample();
                        let cpu_load = if hw.is_live_hardware() {
                            raw_load
                        } else {
                            match power_mode {
                                PowerMode::PowerSaving => 12.0,
                                PowerMode::Quiet => 20.0,
                                PowerMode::Entertainment => 45.0,
                                PowerMode::Performance => 74.0,
                            }
                        };
                        (cpu_load, query_system_metrics(), query_system_power_state())
                    } else {
                        (0.0, Default::default(), Default::default())
                    };

                    if emergency_on {
                        // 距上次采样的毫秒数，上限 3 秒：面板刚刚显示/隐藏时会有一次
                        // 长间隔，不能把它当成一整段高温时间。
                        let now = std::time::Instant::now();
                        let dt_ms = last_poll
                            .map(|t| (now - t).as_millis().min(3000) as u64)
                            .unwrap_or(1000);
                        last_poll = Some(now);

                        let hot = telemetry.cpu_temp_c >= 94
                            || (telemetry.is_gpu_active && telemetry.gpu_temp_c >= 86);
                        let cooled = guard_should_release(
                            telemetry.cpu_temp_c,
                            telemetry.gpu_temp_c,
                            telemetry.is_gpu_active,
                        );

                        if hot {
                            hot_ms = hot_ms.saturating_add(dt_ms);
                            cool_ms = 0;
                        } else if cooled {
                            cool_ms = cool_ms.saturating_add(dt_ms);
                            hot_ms = 0;
                        } else {
                            hot_ms = 0;
                            cool_ms = 0;
                        }

                        // Require 4 s of high temperature to ignore boost spikes.
                        if hot_ms >= 4_000 && !emergency_active {
                            match hw.set_turbo_fan(true) {
                                Ok(()) => {
                                    emergency_active = true;
                                    // 熔断是后台自己动的手，用户没点任何按钮，
                                    // 所以必须靠 OSD 说一声，否则只会觉得风扇突然狂转。
                                    osd::notify(
                                        osd::OsdIcon::Guard,
                                        "高温熔断",
                                        "风扇已强制满转，温度回落 3 秒后恢复",
                                    );
                                }
                                Err(e) => {
                                    // 强冷写不进去时不要假装已接管：清零计时、把错误
                                    // 交给状态条，下一次采样再试。
                                    hot_ms = 0;
                                    let msg = format!("高温保护未能强制满转：{}", e.message);
                                    bg_handle.update(move |s, _| s.set_status_toast(msg));
                                }
                            }
                        } else if cool_ms >= 3_000 && emergency_active {
                            emergency_active = false;
                            let _ = hw.set_turbo_fan(false);
                        }
                        if let Ok(mut g) = bg.lock() {
                            g.emergency_active = emergency_active;
                        }
                    } else if emergency_active {
                        emergency_active = false;
                        hot_ms = 0;
                        cool_ms = 0;
                        last_poll = None;
                        let _ = hw.set_turbo_fan(false);
                        if let Ok(mut g) = bg.lock() {
                            g.emergency_active = false;
                        }
                    }

                    // 风扇曲线要在 snap 被移入闭包之前拿到温度。
                    let hottest = telemetry.cpu_temp_c.max(if telemetry.is_gpu_active {
                        telemetry.gpu_temp_c
                    } else {
                        0
                    });
                    // 采样值先存一份：`telemetry` 马上会被移进快照。
                    let sampled = (
                        telemetry.cpu_temp_c,
                        telemetry.gpu_temp_c,
                        telemetry.is_gpu_active,
                    );
                    if visible {
                        let snap = TelemetrySnapshot {
                            telemetry,
                            cpu_load,
                            ram_percent: metrics.ram_usage_percent,
                            ram_used_gb: metrics.ram_used_gb,
                            ram_total_gb: metrics.ram_total_gb,
                            on_battery: pwr.on_battery,
                            battery_percent: pwr.battery_percent,
                            power_mode,
                            fan_mode: hw.get_fan_mode(),
                            turbo_fan: hw.get_turbo_fan(),
                            emergency_active,
                        };
                        let land = state_temp.clone();
                        let landed_temp = snap.telemetry.cpu_temp_c;
                        bg_handle.update(move |s, _| {
                            land.store(landed_temp, std::sync::atomic::Ordering::Relaxed);
                            s.apply_telemetry_snapshot(snap)
                        });
                        ui_stale = false;
                    } else {
                        // 面板收在托盘里：遥测照样写进状态（温度、风扇、转速、历史
                        // 曲线都跟着走），只是**不重建视图树**——省下来的正是每秒
                        // 一次的布局成本。这样唤回面板时第一帧就是此刻的温度，
                        // 历史曲线也不会在托盘期留一段虚假的平地。
                        // 负载/内存/电池那几项按需采样不在这里写：它们由可见态采样，
                        // 托盘期写 0 会让刚唤回的第一帧显示成 0%。
                        let land = state_temp.clone();
                        bg_handle.update_if(move |s, _| {
                            land.store(telemetry.cpu_temp_c, std::sync::atomic::Ordering::Relaxed);
                            s.apply_hidden_telemetry(telemetry);
                            false
                        });
                        ui_stale = false;
                    }
                    if let Some(path) = trace_path.as_ref() {
                        let win32 = panel_on_screen(&bg_handle);
                        let line = format!(
                            "t={:.0}s cpu={} gpu={} gpu_on={} mode={:?} vis_rune={} vis_win32={} applied={} state={}\n",
                            start.elapsed().as_secs_f32(),
                            sampled.0,
                            sampled.1,
                            sampled.2,
                            power_mode,
                            visible,
                            win32,
                            visible,
                            state_temp.load(std::sync::atomic::Ordering::Relaxed),
                        );
                        if let Ok(mut f) = std::fs::OpenOptions::new()
                            .create(true)
                            .append(true)
                            .open(path)
                        {
                            use std::io::Write;
                            let _ = f.write_all(line.as_bytes());
                        }
                    }
                    // 风扇曲线跟着刚采到的温度走，托盘期也照常调速——否则用户
                    // 收起面板就等于曲线失灵。
                    bg_handle.update_if(move |s, _| s.poll_fan_curve_at(hottest));
                    probe_tele_ms += probe_tele_t0.elapsed().as_secs_f64() * 1000.0;
                } else if visible && ui_stale {
                    // 刚重新显示：下一拍立刻补一次采样，别让用户盯着托盘期的旧值。
                    tele_ms = tele_period;
                }

                // 面板刚被唤回：把启动时没读的 EC 状态补上（引导灯效覆盖只在灯效页
                // 点开时才刷新，用户不点就一直是「关」的假象）。
                if visible && !was_visible {
                    if first_show {
                        // 登录自启是 windowless：那一刻的存储/显卡/电池采样被故意跳过，
                        // 面板真正显示出来时再补，用户看到的第一帧就不是「读取中…」。
                        first_show = false;
                        bg_handle.update_if(|s, _| {
                            s.refresh_boot_effect();
                            s.request_gpu_load();
                            s.request_storage();
                            s.battery_health_due = s.is_live_hardware;
                            s.poll_cpu_clock();
                            s.poll_battery_draw();
                            false
                        });
                    } else {
                        bg_handle.update_if(|s, _| {
                            s.refresh_boot_effect();
                            // 托盘期这两行是停采的（省 WMI 往返），唤回时立刻补上。
                            s.poll_cpu_clock();
                            s.poll_battery_draw();
                            false
                        });
                    }
                }
                if !visible && was_visible {
                    // 窗口已经关闭，渲染缓存成了死重：收起时把工作集还给系统。
                    hotkey::trim_working_set();
                }
                was_visible = visible;

                if let Some(path) = &probe_path {
                    probe_ticks += 1;
                    probe_work_ms += probe_t0.elapsed().as_secs_f64() * 1000.0;
                    if probe_shown {
                        probe_visible += 1;
                    }
                    if probe_ticks >= 20 {
                        let line = format!(
                            "ticks=20 shown={} work_ms={:.2} tele_ms={:.2} osd_ms={:.2}\n",
                            probe_visible, probe_work_ms, probe_tele_ms, probe_osd_ms
                        );
                        if let Ok(mut f) = std::fs::OpenOptions::new()
                            .create(true)
                            .append(true)
                            .open(path)
                        {
                            use std::io::Write as _;
                            let _ = f.write_all(line.as_bytes());
                        }
                        probe_ticks = 0;
                        probe_work_ms = 0.0;
                        probe_tele_ms = 0.0;
                        probe_osd_ms = 0.0;
                        probe_visible = 0;
                    }
                }
            }
        });
    }

    startup_log("event loop start");
    app.run();
    startup_log("event loop returned: exiting");
    hotkey::stop_hotkey_daemon();
}

#[cfg(windows)]
static LAST_KB_TICK: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

#[cfg(windows)]
pub fn touch_keyboard_activity() {
    use std::sync::atomic::Ordering;
    use windows_sys::Win32::System::SystemInformation::GetTickCount;
    LAST_KB_TICK.store(unsafe { GetTickCount() }, Ordering::Relaxed);
}

#[cfg(not(windows))]
pub fn touch_keyboard_activity() {}

#[cfg(windows)]
fn keyboard_idle_ms() -> u32 {
    use std::sync::atomic::Ordering;
    use windows_sys::Win32::System::SystemInformation::GetTickCount;
    let last = LAST_KB_TICK.load(Ordering::Relaxed);
    unsafe { GetTickCount() }.wrapping_sub(last)
}

#[cfg(not(windows))]
fn keyboard_idle_ms() -> u32 {
    0
}

#[cfg(windows)]
fn spawn_keyboard_idle_hook() {
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Input::{RAWINPUTDEVICE, RIDEV_INPUTSINK, RegisterRawInputDevices};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, HWND_MESSAGE, MSG,
        RegisterClassExW, TranslateMessage, WM_INPUT, WNDCLASSEXW,
    };

    unsafe extern "system" fn raw_input_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_INPUT {
            touch_keyboard_activity();
            return 0;
        }
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }

    touch_keyboard_activity();
    std::thread::spawn(|| unsafe {
        let hinstance = GetModuleHandleW(std::ptr::null());
        let class_name: Vec<u16> = "ClevoKbRawInput\0".encode_utf16().collect();
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            lpfnWndProc: Some(raw_input_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: std::ptr::null_mut(),
            hCursor: std::ptr::null_mut(),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: class_name.as_ptr(),
            hIconSm: std::ptr::null_mut(),
        };
        if RegisterClassExW(&wc) == 0 {
            return;
        }
        let hwnd = CreateWindowExW(
            0,
            class_name.as_ptr(),
            std::ptr::null(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            std::ptr::null_mut(),
            hinstance,
            std::ptr::null(),
        );
        if hwnd.is_null() {
            return;
        }
        // Subscribe to HID Generic Desktop (0x01) Keyboard (0x06) hardware input only.
        let rid = RAWINPUTDEVICE {
            usUsagePage: 0x01,
            usUsage: 0x06,
            dwFlags: RIDEV_INPUTSINK,
            hwndTarget: hwnd,
        };
        if RegisterRawInputDevices(&rid, 1, std::mem::size_of::<RAWINPUTDEVICE>() as u32) == 0 {
            return;
        }
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, hwnd, 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    });
}

#[cfg(not(windows))]
fn spawn_keyboard_idle_hook() {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Preset;
    use clevo_core::FanMode;
    use rune::{Env, Runtime};

    #[test]
    fn switching_tabs_and_power_mode_updates_state() {
        let env = Env::new(false, 1.0);
        let mut rt = Runtime::new(AppState::new(false), root_view, (WIN_W, WIN_H), env);
        rt.frame(0.0);

        let (px, py) = rt.find("power-performance").expect("performance card");
        rt.pointer_down(px, py);
        rt.pointer_up(px, py);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.power_mode, clevo_core::PowerMode::Performance);

        let (cx, cy) = rt.find("nav-cooling").expect("cooling nav");
        rt.pointer_down(cx, cy);
        rt.pointer_up(cx, cy);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.tab, Tab::Cooling);

        let (inc_x, inc_y) = rt.find("offset-inc").expect("offset +10%");
        rt.pointer_down(inc_x, inc_y);
        rt.pointer_up(inc_x, inc_y);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.fan_offset, 10);

        let (dx, dy) = rt.find("nav-devices").expect("devices nav");
        rt.pointer_down(dx, dy);
        rt.pointer_up(dx, dy);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.tab, Tab::Devices);

        let (bx, by) = rt.find("bat-limit-80").expect("bat limit 80");
        rt.pointer_down(bx, by);
        rt.pointer_up(bx, by);
        rt.frame(1.0 / 60.0);
        assert!(rt.state.battery_limit.enabled);

        let (tx, ty) = rt.find("touchpad-switch").expect("touchpad switch");
        let prev_tp = rt.state.touchpad_enabled;
        rt.pointer_down(tx, ty);
        rt.pointer_up(tx, ty);
        rt.frame(1.0 / 60.0);
        assert_ne!(rt.state.touchpad_enabled, prev_tp);

        let (fx, fy) = rt.find("kb-fn-lock").expect("fn lock btn");
        rt.pointer_down(fx, fy);
        rt.pointer_up(fx, fy);
        rt.frame(1.0 / 60.0);
        assert!(rt.state.kb_hw.fn_lock);

        let (mx, my) = rt.find("mux-hybrid").expect("mux hybrid btn");
        rt.pointer_down(mx, my);
        rt.pointer_up(mx, my);
        rt.frame(1.0 / 60.0);
        assert_eq!(
            rt.state.gpu_mux.current,
            Some(clevo_core::GpuMuxMode::MsHybrid)
        );
    }

    #[test]
    fn lighting_tab_scrolls_vertically_when_overflowing() {
        let env = Env::new(false, 1.0);
        let mut rt = Runtime::new(AppState::new(false), root_view, (WIN_W, WIN_H), env);
        rt.frame(0.0);

        let (lx, ly) = rt.find("nav-lighting").expect("lighting nav");
        rt.pointer_down(lx, ly);
        rt.pointer_up(lx, ly);
        for _ in 0..10 {
            rt.frame(1.0 / 60.0);
        }

        let (_, before_y) = rt.find("kb-sleep-30").expect("kb-sleep-30");
        rt.fling(260.0, 300.0, -1800.0);
        for _ in 0..10 {
            rt.frame(1.0 / 60.0);
        }
        let (_, after_y) = rt.find("kb-sleep-30").expect("kb-sleep-30 after scroll");
        assert!(
            after_y < before_y - 5.0,
            "expected lighting tab to scroll up: before_y={before_y}, after_y={after_y}"
        );
    }

    /// 亮度归零必须等同关灯，否则面板会出现「开关是开、灯却不亮」的假状态。
    #[test]
    fn zero_brightness_turns_the_backlight_switch_off() {
        let mut state = AppState::new(false);
        state.set_kb_power(true);
        assert!(state.kb.is_powered, "backlight should be on first");

        state.set_kb_brightness(0);
        assert!(
            !state.kb.is_powered,
            "brightness 0 must also drop the power bit"
        );

        state.set_kb_brightness(2);
        assert!(
            state.kb.is_powered,
            "raising brightness from 0 must light it again"
        );
        assert_eq!(state.kb.brightness, 2);
    }

    /// 除尘进行中手动换风扇策略：除尘先结束，提示里两种结果都说到。
    #[test]
    fn choosing_a_fan_profile_ends_a_running_dust_cycle() {
        let mut state = AppState::new(false);
        state.toggle_anti_dust();
        assert!(state.anti_dust_active);

        state.set_fan_mode(clevo_core::FanMode::Silent);
        assert!(
            !state.anti_dust_active,
            "dust must stop when a profile takes over"
        );
        let msg = state.status_message.clone().unwrap_or_default();
        assert!(msg.contains("风扇除尘已停止"), "unexpected toast: {msg}");
        assert_eq!(state.fan_mode, clevo_core::FanMode::Silent);
    }

    /// 强冷是叠在风扇策略上的一层覆盖：手动选策略时必须真的把它摘掉，
    /// 而且要在策略写完**之后**摘——EC 收到风扇策略的瞬间会把强冷位重新拉起来。
    #[test]
    fn choosing_a_fan_profile_also_drops_the_turbo_overlay() {
        let mut state = AppState::new(false);
        state.toggle_turbo();
        assert!(state.turbo_fan, "前置条件：强冷已开");

        state.set_fan_mode(FanMode::Silent);

        assert_eq!(state.fan_mode, FanMode::Silent);
        assert!(!state.turbo_fan, "选了静音策略，强冷必须被摘掉");
    }

    /// 电池起始阈值只在 EC 报出的档位间跳，到顶时给出解释而不是静默吸附。
    #[test]
    fn battery_start_stepper_advances_through_real_levels_and_explains_the_top() {
        let mut state = AppState::new(false);
        state.set_battery_limit_preset(true, 60, 90);
        let first = state.battery_limit.start_pct;
        state.adjust_battery_start_pct(5);
        assert!(
            state.battery_limit.start_pct > first,
            "one click must move to the next real level, got {} after {}",
            state.battery_limit.start_pct,
            first
        );

        for _ in 0..10 {
            state.adjust_battery_start_pct(5);
        }
        assert!(state.battery_limit.start_pct < state.battery_limit.stop_pct);
        let msg = state.status_message.clone().unwrap_or_default();
        assert!(msg.contains("最高"), "unexpected toast: {msg}");
    }

    /// 放电诊断为了把电放空会临时放开充电上限，结束时必须放回去——
    /// 否则用户设的 80% 会被这次诊断悄悄留成「充满」。
    #[test]
    fn a_diagnosis_lifts_the_charge_limit_and_gives_it_back() {
        let mut state = AppState::new(false);
        state.set_battery_limit_preset(true, 60, 80);
        assert!(state.battery_limit.enabled);

        state.start_battery_refresh();
        assert!(!state.battery_limit.enabled, "诊断期间上限要临时放开");
        assert_eq!(state.battery_refresh_lifted, Some((60, 80)));

        state.stop_battery_refresh();
        assert!(state.battery_limit.enabled, "诊断结束后上限要还原");
        assert_eq!(state.battery_limit.stop_pct, 80);
        assert_eq!(state.battery_refresh_lifted, None);
        let msg = state.status_message.clone().unwrap_or_default();
        assert!(msg.contains("还原"), "unexpected toast: {msg}");
    }

    /// 背光开关按「面板意图」取反：EC 读回有一帧延迟，跟着读回走会点了没反应。
    #[test]
    fn the_backlight_switch_follows_the_click_not_the_readback() {
        let mut state = AppState::new(false);
        state.set_kb_power(true);
        let before = state.kb_switch_on();

        state.toggle_kb_power();
        assert_ne!(state.kb_switch_on(), before, "一次点击必须真的改状态");

        state.toggle_kb_power();
        assert_eq!(state.kb_switch_on(), before, "再点一次要回到原状态");
    }

    /// 关掉高温熔断时，解除掉的那次强冷要说出来，不能被通用文案盖掉。
    #[test]
    fn disabling_the_guard_reports_the_released_override() {
        let mut state = AppState::new(false);
        state.emergency_active = true;
        state.toggle_emergency_cooling();
        assert!(!state.emergency_cooling_enabled);
        assert!(!state.emergency_active);
        assert!(!state.turbo_fan);
        let msg = state.status_message.clone().unwrap_or_default();
        assert!(msg.contains("强冷覆盖已解除"), "unexpected toast: {msg}");
    }

    /// 熔断正在强制满转时手动关强冷：熔断必须一起关，否则 4 秒后风扇又满转，
    /// 屏幕上却写着「已关闭」。
    #[test]
    fn autostart_is_reconciled_only_when_the_task_vanished() {
        use crate::state::should_reconcile_auto_start;
        assert!(
            should_reconcile_auto_start(true, false),
            "任务被删了要补回来"
        );
        assert!(!should_reconcile_auto_start(true, true));
        assert!(
            !should_reconcile_auto_start(false, false),
            "用户关掉的自启不能被偷偷打开"
        );
    }

    /// 「用户想要自启」和「任务当前在不在」必须分开记：
    /// 之前两者共用一个字段，`persist_config` 把实际值写回配置，
    /// 于是任务被删掉之后意图也变成「不要」，自愈只可能生效一次。
    #[test]
    fn the_autostart_intent_outlives_a_vanished_task() {
        let mut s = AppState::new(false);
        s.auto_start = true; // 任务现在在（实际状态）
        s.auto_start_intent = false; // 老配置没有意图位

        // 迁移：任务在、意图缺 → 认定用户要自启，补成 true。
        s.reconcile_auto_start(false);
        assert!(s.auto_start_intent);

        // 任务后来被删掉：意图仍然是「开」，所以还会去补。
        s.auto_start = false;
        s.reconcile_auto_start(true);
        assert!(s.auto_start_intent);
        // 模拟运行不会真去注册任务，实际状态保持原样。
        assert!(!s.auto_start);
    }

    /// 托盘期（面板藏着）也要把遥测落进状态：温度、风扇、历史曲线都得跟着走，
    /// 否则「收进后台一阵子再唤回」的第一帧就是旧温度，曲线还会缺一段。
    /// 但负载/内存/电池那几项归可见态采样管，这里不能写 0。
    #[test]
    fn hidden_telemetry_refreshes_temps_without_zeroing_the_load() {
        let mut s = AppState::new(false);
        s.cpu_load = 42.0;
        s.ram_percent = 63.0;
        let before_hist = s.temp_history.len();

        let mut telemetry = s.telemetry.clone();
        telemetry.cpu_temp_c = 55;
        telemetry.gpu_temp_c = 61;
        telemetry.is_gpu_active = true;
        s.apply_hidden_telemetry(telemetry);

        assert_eq!(s.telemetry.cpu_temp_c, 55);
        assert_eq!(s.telemetry.gpu_temp_c, 61);
        assert_eq!(s.temp_history.last(), Some(&(55, 61)));
        assert!(s.temp_history.len() >= before_hist);
        // 按需采样的数字必须原样留着。
        assert_eq!(s.cpu_load, 42.0);
        assert_eq!(s.ram_percent, 63.0);
    }

    /// 睡眠醒来后，EC 可能已经被固件/原厂服务拨回默认：模式、风扇、背光、
    /// 充电上限都要以用户睡的意图为准写回去，除尘那种有时限的动作直接收掉。
    #[test]
    fn a_wake_up_puts_the_user_choices_back_on_the_hardware() {
        use clevo_core::{FanMode, PowerMode};

        let mut s = AppState::new(false);
        // 用户在睡前选的是「性能 + 强冷 + 背光亮 + 除尘在跑」。强冷与策略互斥：
        // 面板开强冷时会清掉策略选择，所以这里的策略是自动。
        s.power_mode = PowerMode::Performance;
        s.fan_mode = FanMode::Auto;
        s.kb_on = true;
        s.turbo_fan = true;
        s.anti_dust_active = true;
        s.anti_dust_until = Some(std::time::Instant::now() + std::time::Duration::from_secs(60));

        // 模拟 EC 被睡眠外的东西改过：模式回到安静、强冷被撤、除尘自己跑起来了。
        s.hw.set_power_mode(PowerMode::Quiet).unwrap();
        s.hw.set_turbo_fan(false).unwrap();
        s.hw.set_anti_dust(true).unwrap();

        let changed = s.reconcile_after_resume();
        assert!(changed, "醒来对账必须让界面重绘");
        assert_eq!(s.hw.get_power_mode(), PowerMode::Performance);
        assert!(s.hw.get_turbo_fan(), "强冷被撤要重新打开");
        assert!(!s.anti_dust_active, "有时限的除尘不能跨睡眠继续算");
        assert!(s.kb_on && s.hw.get_keyboard_state().is_powered);

        let note = s.active_status_message().unwrap_or_default().to_string();
        assert!(
            note.contains("已从睡眠唤醒"),
            "要如实告诉用户改了什么：{note}"
        );
        assert!(note.contains("性能"), "报告里要点名恢复了哪个模式：{note}");

        // 再验一遍「只有策略、没有强冷」的那条路：策略被 EC 重置成自动。
        s.turbo_fan = false;
        s.fan_mode = FanMode::Maximum;
        s.hw.set_fan_mode(FanMode::Auto).unwrap();
        s.reconcile_after_resume();
        assert_eq!(s.hw.get_fan_mode(), FanMode::Maximum, "风扇策略要写回去");
    }

    /// 「关掉启动它的那个程序，Clevo Helper 也没了」——那种宿主只包括终端、
    /// 一拍最多几百毫秒，所以 20 秒的跳变只可能是睡眠（或有人动了系统时间）。
    #[test]
    fn a_long_clock_jump_is_treated_as_a_wake_up() {
        assert!(!woke_from_sleep(0));
        assert!(!woke_from_sleep(1));
        assert!(!woke_from_sleep(19), "一次卡顿不该被当成睡醒");
        assert!(woke_from_sleep(20));
        assert!(woke_from_sleep(3_600), "睡一小时醒来也要对账");
    }

    /// 脚本宿主和自动化进程；资源管理器与计划任务（svchost）不算。
    #[cfg(windows)]
    #[test]
    fn the_hosts_that_kill_their_children_are_known() {
        for host in [
            "powershell.exe",
            "pwsh.exe",
            "cmd.exe",
            "windowsterminal.exe",
            "node.exe",
            "python.exe",
        ] {
            assert!(is_killer_host(host), "{host} 应当触发自脱离");
        }
        for host in [
            "explorer.exe",
            "svchost.exe",
            "taskeng.exe",
            "clevo-app.exe",
        ] {
            assert!(!is_killer_host(host), "{host} 不应该触发自脱离");
        }
    }

    /// 模拟模式（`--mock` 渲染、单元测试、控件扫描）绝不能改真实系统：
    /// 之前护眼、色温、关屏、深色模式、电源方案、自启、原厂服务、摄像头都会真改，
    /// 一次控件扫描就把用户的屏幕 gamma 和关机时间改掉了。
    #[test]
    fn a_simulated_run_only_updates_its_own_state() {
        let mut s = AppState::new(false);

        s.set_monitor_timeout_minutes(5);
        assert_eq!(s.monitor_timeout_min, 5);
        assert!(
            s.status_message
                .as_deref()
                .unwrap_or_default()
                .contains("模拟")
        );

        s.set_blue_light(2);
        assert_eq!(s.blue_light_level, 2);
        s.set_color_temp(4000);
        assert_eq!(s.color_temp, 4000);

        let before_plan = s.power_plan;
        s.set_power_plan(clevo_core::PowerPlan::PowerSaver);
        assert_eq!(s.power_plan, Some(clevo_core::PowerPlan::PowerSaver));
        assert_ne!(before_plan, s.power_plan);

        let auto = s.auto_start;
        s.toggle_auto_start();
        assert_ne!(auto, s.auto_start);
        s.toggle_auto_start();
        assert_eq!(auto, s.auto_start, "来回切一次要回到原值");

        let oem = s.oem_running;
        s.toggle_oem_service();
        assert_ne!(oem, s.oem_running);

        let cam = s.camera_allowed;
        s.toggle_camera();
        assert_ne!(cam, s.camera_allowed);
    }

    #[test]
    fn a_half_applied_profile_rolls_the_plan_back() {
        use clevo_core::PowerPlan;
        assert!(should_roll_back(true, Some(PowerPlan::Balanced)));
        assert!(!should_roll_back(false, Some(PowerPlan::Balanced)));
        assert!(
            !should_roll_back(true, None),
            "拿不到原方案时不要瞎切，留在原地更安全"
        );
    }

    #[test]
    fn a_half_applied_profile_names_the_step_that_failed() {
        let mode = clevo_core::PowerMode::Quiet;
        let profile = clevo_core::profile_for(mode);
        let clean = describe_profile_result(mode, profile, &[]);
        assert!(clean.contains("节能"), "unexpected: {clean}");
        assert!(!clean.contains("未完全生效"));

        let broken = describe_profile_result(
            mode,
            profile,
            &["处理器上限未写入（被组策略锁定）".to_string()],
        );
        assert!(broken.contains("未完全生效"), "unexpected: {broken}");
        assert!(broken.contains("处理器上限未写入"), "unexpected: {broken}");
    }

    #[test]
    fn the_guard_releases_on_warm_idle_not_only_on_paper_cool() {
        // 笔记本空闲常在 84–88 °C：这个区间必须能退出熔断，否则风扇永远满转。
        assert!(guard_should_release(84, 74, true));
        assert!(guard_should_release(88, 80, true));
        assert!(
            guard_should_release(70, 90, false),
            "独显未激活时 GPU 温度不参与判定"
        );
        // 仍在高温区就不能撤。
        assert!(!guard_should_release(89, 70, true));
        assert!(!guard_should_release(70, 81, true));
    }

    #[test]
    fn turning_turbo_off_while_the_guard_holds_releases_the_guard() {
        let mut state = AppState::new(false);
        state.emergency_cooling_enabled = true;
        state.emergency_active = true;
        state.turbo_fan = true;

        state.toggle_turbo();
        assert!(!state.turbo_fan);
        assert!(
            !state.emergency_active,
            "the guard override must be released too"
        );
        assert!(
            !state.emergency_cooling_enabled,
            "the guard itself is switched off so it cannot re-arm immediately"
        );
        let msg = state.status_message.clone().unwrap_or_default();
        assert!(
            msg.contains("高温熔断同时被关闭"),
            "unexpected toast: {msg}"
        );
    }

    /// 灯效速率到达两端时给解释，而不是按了没反应。
    #[test]
    fn keyboard_speed_boundaries_explain_themselves() {
        let mut state = AppState::new(false);
        state.set_kb_effect(clevo_core::RgbEffectMode::Breath);
        for _ in 0..12 {
            state.step_kb_speed(1);
        }
        assert_eq!(state.kb.speed, 10);
        let msg = state.status_message.clone().unwrap_or_default();
        assert!(msg.contains("最快"), "unexpected toast: {msg}");

        for _ in 0..15 {
            state.step_kb_speed(-1);
        }
        assert_eq!(state.kb.speed, 1);
        let msg = state.status_message.clone().unwrap_or_default();
        assert!(msg.contains("最慢"), "unexpected toast: {msg}");
    }

    /// 亮度步进到 0 就是关灯，再按「-」要说明而不是静默。
    #[test]
    fn brightness_stepper_stops_at_off() {
        let mut state = AppState::new(false);
        state.set_kb_power(true);
        state.set_kb_brightness(1);
        state.step_kb_brightness(-1);
        assert!(
            !state.kb.is_powered,
            "step down from 1 must switch the light off"
        );
        let msg = state.status_message.clone().unwrap_or_default();
        assert!(msg.contains("背光已关闭"), "unexpected toast: {msg}");

        // 已在 0 时再按「-」：同样要解释，不能静默。
        state.step_kb_brightness(-1);
        let msg = state.status_message.clone().unwrap_or_default();
        assert!(msg.contains("最低"), "unexpected toast: {msg}");
    }

    /// 风扇曲线：按最热核心查表下发，死区内不重复写 EC。
    #[test]
    fn a_battery_report_request_survives_until_the_tick_takes_it() {
        let mut s = AppState::new(false);
        assert!(!s.take_battery_health_request(), "启动时不该有电池报告请求");
        s.request_battery_health_refresh();
        assert!(s.take_battery_health_request(), "点击后应该能被 tick 取走");
        assert!(!s.take_battery_health_request(), "取走之后不该重复触发");
    }

    #[test]
    fn the_eye_care_filter_and_color_temperature_survive_a_restart() {
        // 只走 serde，不碰 %APPDATA%：并行测试会互相踩配置文件。
        let cfg = crate::hotkey::AppConfig {
            blue_light_level: 2,
            color_temp: 5000,
            ..crate::hotkey::AppConfig::default()
        };
        let text = serde_json::to_string(&cfg).expect("serialize");
        let back: crate::hotkey::AppConfig = serde_json::from_str(&text).expect("parse");
        assert_eq!(back.blue_light_level, 2);
        assert_eq!(back.color_temp, 5000);

        // 老配置文件里没有这两项时，必须回退到「中性白、不过滤」。
        // 用默认配置序列化后删掉这两个键，模拟升级前的文件。
        let mut value: serde_json::Value = serde_json::to_value(&cfg).expect("value");
        if let Some(map) = value.as_object_mut() {
            map.remove("blue_light_level");
            map.remove("color_temp");
        }
        let legacy = value.to_string();
        let parsed: crate::hotkey::AppConfig = serde_json::from_str(&legacy).expect("legacy");
        assert_eq!(parsed.blue_light_level, 0);
        assert_eq!(parsed.color_temp, 6500);
    }

    #[test]
    fn closing_to_the_tray_keeps_the_guard_and_the_dust_cycle_alive() {
        // 收进托盘时窗口会关，但进程还在：这时候撤熔断、停除尘都是错的。
        let mut s = AppState::new(false);
        s.anti_dust_active = true;
        s.cleanup_on_close();
        assert!(
            s.anti_dust_active,
            "hiding the panel must not stop the dust cycle"
        );

        s.quitting = true;
        s.cleanup_on_close();
        assert!(!s.anti_dust_active, "a real exit must stop the dust cycle");
    }

    #[test]
    fn the_performance_profile_link_defaults_on_and_survives_a_round_trip() {
        // 不碰磁盘上的用户配置：别的测试会同时抽写 config.json，读文件会互相踩。
        let mut s = AppState::new(false);
        assert!(s.perf_profile_link, "默认开启联动");
        s.toggle_perf_profile_link();
        assert!(!s.perf_profile_link);
        s.toggle_perf_profile_link();
        assert!(s.perf_profile_link);

        let json = serde_json::to_string(&hotkey::AppConfig::default()).expect("config serialises");
        assert!(
            json.contains("\"perf_profile_link\":true"),
            "默认值要落进配置：{json}"
        );
        let parsed: hotkey::AppConfig = serde_json::from_str(&json).expect("config parses");
        assert!(parsed.perf_profile_link);
        let off = json.replace("\"perf_profile_link\":true", "\"perf_profile_link\":false");
        let parsed_off: hotkey::AppConfig = serde_json::from_str(&off).expect("config parses");
        assert!(!parsed_off.perf_profile_link);

        // 老配置里没有这个键时，要回退成「开启」而不是关掉联动。
        let legacy_json = json.replace(",\"perf_profile_link\":true", "");
        assert!(!legacy_json.contains("perf_profile_link"));
        let legacy: hotkey::AppConfig =
            serde_json::from_str(&legacy_json).expect("legacy config parses");
        assert!(legacy.perf_profile_link, "缺字段时要回退成开启");
    }

    #[test]
    fn a_performance_profile_request_is_taken_once_and_its_result_is_adopted() {
        let mut s = AppState::new(false);
        assert_eq!(s.take_perf_profile_request(), None, "启动时不该有联动请求");

        s.request_perf_profile(clevo_core::PowerMode::Quiet);
        assert_eq!(
            s.take_perf_profile_request(),
            Some(clevo_core::PowerMode::Quiet),
            "请求应该能被 tick 取走"
        );
        assert_eq!(s.take_perf_profile_request(), None, "取走之后不该重放");

        // 采纳 tick 线程的结果：三个值都要落到状态里，界面跟着刷新。
        s.adopt_os_profile(
            Some(clevo_core::PowerPlan::PowerSaver),
            Some(clevo_core::CpuLimits::clamp(5, 65)),
            Some(clevo_core::CpuTuning {
                boost: clevo_core::BoostMode::Efficient,
                epp: 60,
            }),
            "安静 → 节能 · 上限 65% · 睿频 高效率".to_string(),
        );
        assert_eq!(s.power_plan, Some(clevo_core::PowerPlan::PowerSaver));
        assert_eq!(s.cpu_limits.map(|l| l.max_pct), Some(65));
        assert_eq!(
            s.cpu_tuning.map(|t| t.boost),
            Some(clevo_core::BoostMode::Efficient)
        );
        assert!(
            s.active_status_message()
                .unwrap_or_default()
                .contains("上限 65%")
        );
    }

    #[test]
    fn a_preset_sets_mode_and_fan_together_and_reports_itself() {
        let mut s = AppState::new(false);
        // 手动凑出「性能 + 最大风扇」时，界面应该认得出这就是狂暴档。
        s.set_power_mode(clevo_core::PowerMode::Performance);
        s.set_fan_mode(clevo_core::FanMode::Maximum);
        assert_eq!(s.current_preset(), Some(Preset::Turbo));

        s.apply_preset(Preset::Quiet);
        assert_eq!(s.power_mode, clevo_core::PowerMode::Quiet);
        assert_eq!(s.fan_mode, clevo_core::FanMode::Silent);
        assert_eq!(s.current_preset(), Some(Preset::Quiet));

        s.apply_preset(Preset::Turbo);
        assert_eq!(s.power_mode, clevo_core::PowerMode::Performance);
        assert_eq!(s.fan_mode, clevo_core::FanMode::Maximum);
        assert_eq!(s.current_preset(), Some(Preset::Turbo));

        // 手动把风扇改回自动后就不配套了，界面不能再声称还在「狂暴」档。
        s.set_fan_mode(clevo_core::FanMode::Auto);
        assert_eq!(s.current_preset(), None, "风扇改成自动后就不算任何档位");
    }

    #[test]
    fn a_preset_clears_the_fan_offset_so_the_quiet_profile_is_really_quiet() {
        let mut s = AppState::new(false);
        s.step_fan_offset(30);
        assert_eq!(s.fan_offset, 30);

        s.apply_preset(Preset::Quiet);
        assert_eq!(
            s.fan_offset, 0,
            "档位要把转速加成归零，否则「静音」名不副实"
        );
    }

    #[test]
    fn the_brightness_stepper_stops_at_ten_and_a_hundred() {
        let mut s = AppState::new(false);
        assert_eq!(s.display_brightness, Some(70), "模拟态给一个中间读数");
        for _ in 0..5 {
            s.step_display_brightness(1);
        }
        assert_eq!(s.display_brightness, Some(100), "到顶停在 100%");
        s.step_display_brightness(1);
        assert_eq!(s.display_brightness, Some(100), "再往上加也不越界");
        for _ in 0..12 {
            s.step_display_brightness(-1);
        }
        assert_eq!(s.display_brightness, Some(10), "到底停在 10%");
        s.step_display_brightness(-1);
        assert_eq!(s.display_brightness, Some(10), "再往下减也不越界");
        assert!(
            s.active_status_message()
                .unwrap_or_default()
                .contains("最低"),
            "到下限要说明原因"
        );
    }

    #[test]
    fn a_gpu_status_sample_only_rebuilds_the_tree_when_it_changes() {
        let mut s = AppState::new(false);
        let sample = clevo_core::GpuStatus {
            core_mhz: 1800,
            memory_mhz: 7000,
            temp_c: 62,
            power_w: 14.5,
        };
        assert!(s.apply_gpu_status(Some(sample)), "首次写入要重建视图");
        assert!(!s.apply_gpu_status(Some(sample)), "同一个读数不该重复重建");
        assert!(s.apply_gpu_status(None), "读不到时也要把旧值清掉");
        assert_eq!(s.gpu_status, None);
    }

    #[test]
    fn a_storage_sample_replaces_both_lists_and_is_deduped() {
        let mut s = AppState::new(false);
        assert!(!s.take_storage_request(), "启动时不该有待处理的采样请求");

        s.request_storage();
        assert!(s.take_storage_request(), "请求应该能被 tick 线程取走");
        assert!(!s.take_storage_request(), "取走之后就没了");

        let disks = vec![clevo_core::DiskInfo {
            model: "KPART512GBC2DVT".to_string(),
            size_bytes: 512 * 1024 * 1024 * 1024,
            media: "固态".to_string(),
            interface: "NVMe".to_string(),
        }];
        let volumes = vec![clevo_core::VolumeInfo {
            letter: "C:".to_string(),
            label: String::new(),
            total_bytes: 200 * 1024 * 1024 * 1024,
            free_bytes: 50 * 1024 * 1024 * 1024,
        }];
        assert!(
            s.apply_storage(disks.clone(), volumes.clone()),
            "首次写入要重建视图"
        );
        assert_eq!(s.disks.len(), 1);
        assert_eq!(s.volumes[0].letter, "C:");
        assert!(!s.apply_storage(disks, volumes), "内容没变不该重建视图树");
    }

    #[test]
    fn a_gpu_sample_is_taken_once_per_request_and_deduped() {
        let mut s = AppState::new(false);
        assert!(!s.take_gpu_load_request(), "启动时不该有待处理的采样请求");
        s.request_gpu_load();
        assert!(s.take_gpu_load_request(), "请求应该能被 tick 线程取走");
        assert!(!s.take_gpu_load_request(), "取走之后就没了");

        let sample = clevo_core::GpuLoad {
            usage_pct: 41,
            dedicated_used_bytes: 2 * 1024 * 1024 * 1024,
        };
        assert!(s.apply_gpu_load(Some(sample)), "首次写入要重建视图");
        assert!(!s.apply_gpu_load(Some(sample)), "读数没变不该重建");
        assert_eq!(s.gpu_load.map(|g| g.usage_pct), Some(41));
        assert!(s.apply_gpu_load(None), "读不到时要能回退");
        assert_eq!(s.gpu_load, None);
    }

    #[test]
    fn the_fan_curve_writes_the_duty_its_points_ask_for() {
        let mut state = AppState::new(false);
        // 默认曲线在 90℃ 就是满转。
        assert_eq!(state.fan_curve_target_at(90), 100);
        state.toggle_fan_curve();
        assert!(state.fan_curve_enabled);
        // 第一次下发：90℃ → 100%。
        assert!(
            state.poll_fan_curve_at(90),
            "curve must write when it differs"
        );
        assert_eq!(state.fan_offset, 100);
        // 同一温度再来一次：死区内，不写。
        assert!(!state.poll_fan_curve_at(90));
        // 掉到 40℃ 附近：曲线要求低占空比，必须降下来。
        assert!(state.poll_fan_curve_at(40));
        assert!(
            state.fan_offset < 40,
            "offset {} should drop at 40C",
            state.fan_offset
        );
    }

    /// 强冷 / 除尘 / 熔断占用风扇时，曲线让路且不偷偷改偏移。
    #[test]
    fn the_fan_curve_yields_to_overrides_and_manual_trimming() {
        let mut state = AppState::new(false);
        state.toggle_fan_curve();
        state.toggle_turbo();
        assert!(state.turbo_fan);
        assert!(!state.poll_fan_curve_at(95), "strong cooling owns the fans");
        let during = state.fan_offset;

        // 手动调偏移 = 关掉曲线，交回手动通道。
        state.step_fan_offset(10);
        assert!(!state.fan_curve_enabled, "manual trimming ends the curve");
        assert_eq!(state.fan_offset, during + 10);
        let msg = state.status_message.clone().unwrap_or_default();
        assert!(
            msg.contains("手动调整") || msg.contains("已关闭"),
            "unexpected toast: {msg}"
        );
    }

    /// 拖点被夹在相邻点之间，松手后曲线仍然升序。
    #[test]
    fn dragging_a_point_keeps_the_curve_ascending() {
        let mut state = AppState::new(false);
        let n = state.fan_curve.len();
        // 把第二个点拖到比第一个还低、比第三个还高，都会被邻居夹住。
        state.drag_fan_point(1, 5, 90);
        assert_eq!(state.fan_curve[1].0, state.fan_curve[0].0 + 1);
        state.drag_fan_point(1, 250, 90);
        state.fan_curve_grab = Some(1);
        state.end_fan_curve_drag();
        for pair in state.fan_curve.windows(2) {
            assert!(pair[0].0 < pair[1].0, "curve folded at {:?}", pair);
        }
        assert_eq!(state.fan_curve.len(), n);
        assert_eq!(state.fan_curve[1].1, 90);
    }
}
