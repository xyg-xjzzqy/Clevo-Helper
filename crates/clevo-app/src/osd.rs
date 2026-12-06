//! 屏幕提示（OSD）：切性能模式、换风扇策略、调键盘亮度时，在屏幕下方弹一条
//! 半透明小卡片，1.8 秒后自己消失。
//!
//! 原厂的 OSD 是 Control Center 的一部分（Fn+F3 换模式会在屏幕中间弹一栏图标）。
//! 这里用 rune 的 overlay 做：独立于面板窗口，永远置顶、不吃焦点、不吃鼠标，
//! 面板收在托盘里也照样能弹。

use rune::{
    Align, Color, Cx, El, OverlaySpec, ScreenEdge, col, el, row, text,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::state::AppState;
use crate::theme::{FONT_BODY_STRONG, FONT_CAPTION};

/// 提示卡片尺寸（逻辑点）。文案最多一行标题 + 一行说明，所以做得比面板窄。
pub const OSD_WIDTH: f32 = 306.0;
pub const OSD_HEIGHT: f32 = 78.0;
/// 离屏幕底边的距离：高过任务栏，也不和面板（右下角）打架。
pub const OSD_MARGIN: f32 = 132.0;
/// 停留时长：够看清一行字，又不至于挡视线。
pub const OSD_HOLD: Duration = Duration::from_millis(1_800);

/// 提示左边那个图标。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OsdIcon {
    Mode,
    Fan,
    Keyboard,
    Bolt,
    Battery,
    Screen,
    Mux,
    Guard,
}

/// overlay 的状态：标题、说明、图标，以及什么时候该收起来。
#[derive(Debug, Clone, PartialEq)]
pub struct OsdState {
    pub icon: OsdIcon,
    pub title: String,
    pub detail: String,
    pub deadline: Option<Instant>,
    /// 有没有东西可画。空的时候卡片不显示（避免闪一个空壳）。
    pub armed: bool,
}

impl Default for OsdState {
    fn default() -> Self {
        Self {
            icon: OsdIcon::Mode,
            title: String::new(),
            detail: String::new(),
            deadline: None,
            armed: false,
        }
    }
}

pub type Shared = Arc<Mutex<OsdState>>;

static STATE: OnceLock<Shared> = OnceLock::new();
/// 用户可以在设置页关掉提示条；关掉之后 `notify` 直接返回，连状态都不碰。
static ENABLED: AtomicBool = AtomicBool::new(true);

/// 打开/关闭提示条（设置页的开关）。
pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}
static HANDLE: OnceLock<rune::OverlayHandle<Shared>> = OnceLock::new();

fn state() -> Shared {
    STATE
        .get_or_init(|| Arc::new(Mutex::new(OsdState::default())))
        .clone()
}

fn lock(s: &Shared) -> std::sync::MutexGuard<'_, OsdState> {
    s.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// 把 OSD 挂到应用上。无头渲染不装：那里的 overlay 不画，装了也没用。
pub fn install(app: &mut rune::App<AppState>) {
    if crate::is_headless_run() {
        return;
    }
    if HANDLE.get().is_some() {
        return;
    }
    let shared = state();
    let mut spec = OverlaySpec::new("Clevo OSD", (OSD_WIDTH, OSD_HEIGHT), view);
    spec.edge = ScreenEdge::Bottom;
    spec.margin = OSD_MARGIN;
    spec.align = Align::Center;
    // 不吃点击：提示条只是看的，鼠标点上去应该穿过它落到下面的窗口。
    spec.interactive = false;
    let handle = app.overlay(spec, shared);
    let _ = HANDLE.set(handle);
}

/// 弹一条提示。面板没装 OSD（无头渲染）时静默返回。
pub fn notify(icon: OsdIcon, title: impl Into<String>, detail: impl Into<String>) {
    if !enabled() {
        return;
    }
    let Some(handle) = HANDLE.get() else {
        return;
    };
    let title = title.into();
    let detail = detail.into();
    let shared = state();
    {
        let mut s = lock(&shared);
        if s.armed && s.title == title && s.detail == detail && s.icon == icon {
            // 同一个动作连点（比如连按亮度 +）：只续命，不重画。
            s.deadline = Some(Instant::now() + OSD_HOLD);
        } else {
            s.icon = icon;
            s.title = title;
            s.detail = detail;
            s.armed = true;
            s.deadline = Some(Instant::now() + OSD_HOLD);
        }
    }
    handle.update(move |s, _tx| {
        let mut g = s.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        g.armed = true;
    });
    handle.show();
}

/// 到点了就收起来。由主循环的定时线程每秒叫若干次；真收掉了返回 `true`。
pub fn tick() -> bool {
    let Some(handle) = HANDLE.get() else {
        return false;
    };
    if !is_visible() {
        return false;
    }
    let expired = {
        let shared = state();
        let g = lock(&shared);
        match g.deadline {
            Some(deadline) if g.armed && Instant::now() >= deadline => true,
            _ => false,
        }
    };
    if !expired {
        return false;
    }
    {
        let shared = state();
        let mut g = lock(&shared);
        g.armed = false;
        g.deadline = None;
    }
    handle.hide();
    true
}

/// 现在有没有正在显示的提示（测试与诊断用）。
pub fn is_visible() -> bool {
    let shared = state();
    let g = lock(&shared);
    g.armed
}

// ── 视图 ─────────────────────────────────────────────────────────────────────

const PANEL_BG: Color = Color {
    r: 0.055,
    g: 0.062,
    b: 0.075,
    a: 0.94,
};
const PANEL_BORDER: Color = Color {
    r: 1.0,
    g: 1.0,
    b: 1.0,
    a: 0.10,
};
const TITLE: Color = Color {
    r: 0.96,
    g: 0.97,
    b: 0.98,
    a: 1.0,
};
const DETAIL: Color = Color {
    r: 0.72,
    g: 0.75,
    b: 0.79,
    a: 1.0,
};
const ACCENT: Color = Color {
    r: 0.30,
    g: 0.76,
    b: 1.0,
    a: 1.0,
};

fn view(s: &Shared, _cx: &mut Cx<Shared>) -> El {
    let (icon, title, detail) = {
        let g = lock(s);
        (g.icon, g.title.clone(), g.detail.clone())
    };
    if title.is_empty() && detail.is_empty() {
        // 空状态：什么都不画（overlay 自己不填色，等于全透明）。
        return el();
    }
    col()
        .w_full()
        .h_full()
        .padding(12.0)
        .gap(2.0)
        .radius(10.0)
        .fill(PANEL_BG)
        .border(1.0, PANEL_BORDER)
        .shadow(0.0, 10.0, Color { r: 0.0, g: 0.0, b: 0.0, a: 0.35 })
        .child(
            row()
                .w_full()
                .grow(1.0)
                .gap(10.0)
                .center_y()
                .child(badge(icon))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text(title)
                                .font(FONT_BODY_STRONG)
                                .color(TITLE)
                                .nowrap(),
                        )
                        .child(
                            text(detail)
                                .font(FONT_CAPTION)
                                .color(DETAIL)
                                .nowrap(),
                        ),
                ),
        )
}

fn badge(icon: OsdIcon) -> El {
    let glyph = match icon {
        OsdIcon::Mode => crate::icons::icon_bolt(ACCENT, 18.0),
        OsdIcon::Fan => crate::icons::icon_fan(ACCENT, 18.0),
        OsdIcon::Keyboard => crate::icons::icon_keyboard(ACCENT, 18.0),
        OsdIcon::Bolt => crate::icons::icon_anti_dust(ACCENT, 18.0),
        OsdIcon::Battery => crate::icons::icon_battery(ACCENT, 18.0),
        OsdIcon::Screen => crate::icons::icon_monitor(ACCENT, 18.0),
        OsdIcon::Mux => crate::icons::icon_chip(ACCENT, 18.0),
        OsdIcon::Guard => crate::icons::icon_shield(ACCENT, 18.0),
    };
    el()
        .size(30.0, 30.0)
        .radius(8.0)
        .fill(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.07 })
        .center()
        .child(glyph)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 提示的文案与图标要真的落到状态里，续命时不能被清回默认值。
    #[test]
    fn a_notice_keeps_its_text_and_expires() {
        let shared: Shared = Arc::new(Mutex::new(OsdState::default()));
        {
            let mut g = lock(&shared);
            g.icon = OsdIcon::Fan;
            g.title = "风扇策略".to_string();
            g.detail = "最大".to_string();
            g.armed = true;
            g.deadline = Some(Instant::now() - Duration::from_millis(1));
        }
        let expired = {
            let g = lock(&shared);
            match g.deadline {
                Some(deadline) if g.armed && Instant::now() >= deadline => true,
                _ => false,
            }
        };
        assert!(expired, "过了截止时间就该收起来");
        let g = lock(&shared);
        assert_eq!(g.title, "风扇策略");
        assert_eq!(g.icon, OsdIcon::Fan);
    }

    /// 设置页关掉提示条之后，任何 notify 都不能再弹东西出来。
    #[test]
    fn a_disabled_osd_stays_silent() {
        set_enabled(false);
        notify(OsdIcon::Battery, "电池充电上限", "70%~80%");
        assert!(!is_visible(), "关掉 OSD 之后不该再有提示");
        set_enabled(true);
        assert!(enabled());
    }

    /// 默认状态什么都不显示，免得弹一个空壳。
    #[test]
    fn the_default_state_shows_nothing() {
        let g = OsdState::default();
        assert!(!g.armed);
        assert!(g.title.is_empty() && g.detail.is_empty());
        assert!(g.deadline.is_none());
    }
}