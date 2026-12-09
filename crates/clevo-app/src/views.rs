//! G-Helper style shell + pages, drawn with Windows 11 (Fluent) tokens.
//!
//! The window is a small, always-bottom-right utility panel instead of a
//! desktop-class settings app: a 34px caption bar with self-drawn minimise /
//! close buttons, a 6-item tab strip, one scrolling single-column page, and a
//! 24px live status strip. Everything that can be switched on can also be
//! switched off from the same row (that is the whole point of a helper).

use crate::icons::{
    brand_badge, icon_balance, icon_bolt, icon_close, icon_command, icon_devices, icon_fan,
    icon_gauge, icon_keyboard, icon_leaf, icon_minimize, icon_quiet, icon_shield, icon_sliders,
};
use crate::state::{AppState, Tab};
use crate::theme::{
    ACCENTS, AppTheme, FONT_BODY, FONT_BODY_STRONG, FONT_CAPTION, FONT_CARD_TITLE, FONT_METRIC,
    FONT_MONO_VAL,
};
use crate::widgets::{fan_curve_canvas, keyboard_preview, temp_trend_chart};
use clevo_core::{
    FanMode, GpuMuxMode, KeyboardZone, PowerMode, PowerPlan, RgbColor, RgbEffectMode,
};
use rune::tok::motion;
use rune::{
    Color, ColorScheme, Curve, Cx, Easing, El, ScrollSpec, Spring, Transition, Tx, col, el, row,
    text,
};

const TRANSPARENT: Color = Color {
    r: 0.0,
    g: 0.0,
    b: 0.0,
    a: 0.0,
};

const CAPTION_H: f32 = 34.0;
const TABBAR_H: f32 = 32.0;
const STATUS_H: f32 = 24.0;
/// 卡片内每一行的左右内缩，全页统一（卡片自身不设内边距）。
const CARD_PAD: f32 = 12.0;

const MODE_KEYS: [&str; 4] = [
    "power-quiet",
    "power-saving",
    "power-performance",
    "power-entertainment",
];
const FAN_KEYS: [&str; 4] = ["fan-auto", "fan-maximum", "fan-silent", "fan-noiseless"];
const EFFECT_KEYS: [&str; 5] = [
    "kb-mode-static",
    "kb-mode-breath",
    "kb-mode-cycle",
    "kb-mode-wave",
    "kb-mode-flash",
];
const SLEEP_KEYS: [&str; 6] = [
    "kb-sleep-off",
    "kb-sleep-15",
    "kb-sleep-30",
    "kb-sleep-60",
    "kb-sleep-180",
    "kb-sleep-300",
];
const SLEEP_VALUES: [i32; 6] = [0, 15, 30, 60, 180, 300];
const SWATCH_KEYS: [&str; 16] = [
    "kb-color-0",
    "kb-color-1",
    "kb-color-2",
    "kb-color-3",
    "kb-color-4",
    "kb-color-5",
    "kb-color-6",
    "kb-color-7",
    "kb-color-8",
    "kb-color-9",
    "kb-color-10",
    "kb-color-11",
    "kb-color-12",
    "kb-color-13",
    "kb-color-14",
    "kb-color-15",
];
const SWATCHES: [RgbColor; 16] = [
    RgbColor::new(255, 255, 255),
    RgbColor::new(255, 214, 10),
    RgbColor::new(245, 158, 11),
    RgbColor::new(255, 48, 48),
    RgbColor::new(236, 72, 153),
    RgbColor::new(168, 85, 247),
    RgbColor::new(88, 101, 242),
    RgbColor::new(0, 120, 255),
    RgbColor::new(6, 182, 212),
    RgbColor::new(16, 185, 129),
    RgbColor::new(34, 197, 94),
    RgbColor::new(163, 230, 53),
    RgbColor::new(255, 122, 24),
    RgbColor::new(120, 113, 108),
    RgbColor::new(30, 41, 59),
    RgbColor::new(0, 0, 0),
];
const ACCENT_KEYS: [&str; 6] = [
    "accent-0", "accent-1", "accent-2", "accent-3", "accent-4", "accent-5",
];
const ZONE_KEYS: [&str; 6] = [
    "zone-all",
    "zone-left",
    "zone-mid",
    "zone-right",
    "zone-lightbar",
    "zone-logo",
];
const ZONES: [KeyboardZone; 6] = [
    KeyboardZone::All,
    KeyboardZone::Left,
    KeyboardZone::Mid,
    KeyboardZone::Right,
    KeyboardZone::Lightbar,
    KeyboardZone::Logo,
];
const PLAN_KEYS: [&str; 3] = ["plan-saver", "plan-balanced", "plan-high"];
/// 睿频档位（`BoostMode::UI` 的 5 档）与能效偏好（`EPP_CHOICES` 的 5 档）。
const BOOST_KEYS: [&str; 5] = [
    "boost-off",
    "boost-on",
    "boost-high",
    "boost-eff",
    "boost-eff-high",
];
const EPP_KEYS: [&str; 5] = ["epp-0", "epp-25", "epp-50", "epp-75", "epp-100"];
const TEMP_KEYS: [&str; 5] = ["temp-3k", "temp-4k", "temp-5k", "temp-65k", "temp-8k"];
const TEMPS: [u32; 5] = [3000, 4000, 5000, 6500, 8000];
const TIMEOUT_KEYS: [&str; 5] = ["off-0", "off-5", "off-10", "off-30", "off-60"];
/// 色彩配置文件按顺序取固定 key（rune 的 key 必须是 'static，不能由文件名拼出来）。
const ICC_KEYS: [&str; 8] = [
    "icc-0", "icc-1", "icc-2", "icc-3", "icc-4", "icc-5", "icc-6", "icc-7",
];
const TIMEOUTS: [u32; 5] = [0, 5, 10, 30, 60];
const BATTERY_KEYS: [&str; 4] = [
    "bat-limit-off",
    "bat-limit-80",
    "bat-limit-90",
    "bat-limit-100",
];
const MUX_KEYS: [&str; 4] = ["mux-igpu", "mux-dgpu", "mux-hybrid", "mux-dynamic"];
const BLUE_KEYS: [&str; 4] = ["blue-0", "blue-1", "blue-2", "blue-3"];

pub fn root_view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let mica = cx.window_backdrop().is_active();
    let t = AppTheme::build(s.dark, s.accent_idx, mica);
    cx.caption_color(t.text);

    let tab_key = match s.tab {
        Tab::Overview => "page-overview",
        Tab::Performance => "page-performance",
        Tab::Cooling => "page-cooling",
        Tab::Lighting => "page-lighting",
        Tab::Devices => "page-devices",
        Tab::Settings => "page-settings",
    };

    let page = col()
        .key(tab_key)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(8.0)
        .padding(CARD_PAD)
        .scroll(ScrollSpec::default())
        .motion_snaps()
        .transition(Transition::opacity())
        .transition_motion(
            Curve::tween(0.12, Easing::EASE_OUT),
            Curve::tween(0.07, Easing::EASE_IN),
        )
        .child(match s.tab {
            Tab::Overview => overview_view(s, t),
            Tab::Performance => performance_view(s, t),
            Tab::Cooling => cooling_view(s, t),
            Tab::Lighting => lighting_view(s, t),
            Tab::Devices => devices_view(s, t),
            Tab::Settings => settings_view(s, t),
        });

    col()
        .key("root")
        .w_full()
        .h_full()
        .fill(t.bg)
        .child(title_bar(s, t))
        .child(divider(t))
        .child(tab_strip(s, t))
        .child(page)
        .child(divider(t))
        .child(status_bar(s, t))
}

// ─────────────────────────────── chrome ───────────────────────────────

fn title_bar(s: &AppState, t: AppTheme) -> El {
    row()
        .key("title-bar")
        .w_full()
        .h(CAPTION_H)
        .gap(6.0)
        .center_y()
        .fill(t.bg)
        .window_drag()
        .child(el().w(9.0).h(1.0))
        .child(brand_badge(15.0))
        .child(text("Clevo Helper").font(FONT_BODY_STRONG).color(t.text))
        .child(badge(
            if s.is_live_hardware { "EC" } else { "模拟" },
            if s.is_live_hardware {
                t.success
            } else {
                t.warning
            },
            t,
        ))
        .child(el().grow(1.0))
        .child(caption_button(
            "caption-min",
            icon_minimize(t.text, 14.0),
            t,
            false,
        ))
        .child(caption_button(
            "caption-close",
            icon_close(t.text, 14.0),
            t,
            true,
        ))
        // Keep the close button off the window's rounded corner.
        .child(el().w(4.0).h(1.0))
}

fn caption_button(key: &'static str, glyph: El, t: AppTheme, is_close: bool) -> El {
    el().key(key)
        .role("button")
        .label(if is_close { "关闭" } else { "最小化" })
        .focusable(true)
        .size(32.0, 24.0)
        .radius(4.0)
        .fill(TRANSPARENT)
        .hover(if is_close { t.danger } else { t.control_hover })
        .press_scale(0.94)
        .motion(Spring::from_motion(0.22, 0.12))
        .center()
        .on_press_tx(move |s: &mut AppState, tx: &mut Tx| {
            if is_close {
                // Same contract as the standard close button: hide to tray when
                // the user asked for that, otherwise end the process.
                if s.minimize_to_tray {
                    tx.close_window();
                } else {
                    s.quitting = true;
                    tx.quit();
                }
            } else {
                tx.minimize();
            }
        })
        .child(glyph)
}

fn tab_strip(s: &AppState, t: AppTheme) -> El {
    let mut items: Vec<El> = Vec::with_capacity(Tab::ALL.len());
    for tab in Tab::ALL {
        items.push(tab_item(s, tab, t));
    }
    row()
        .key("tab-strip")
        .w_full()
        .h(TABBAR_H)
        .gap(2.0)
        .padding(4.0)
        .fill(t.bg)
        // 4px padding + 6px spacer lines the first tab up with the cards below.
        .child(el().w(4.0).h(1.0))
        .children(items)
        .child(el().w(6.0).h(1.0))
}

fn tab_item(s: &AppState, tab: Tab, t: AppTheme) -> El {
    let active = s.tab == tab;
    let label = tab.short_label();
    row()
        .key(tab.key())
        .role("tab")
        .label(tab.label())
        .focusable(true)
        .grow(1.0)
        .min_w(0.0)
        .h(23.0)
        .radius(5.0)
        .gap(4.0)
        .center()
        .fill(if active { t.surface } else { TRANSPARENT })
        .border(1.0, if active { t.border } else { TRANSPARENT })
        .hover(t.nav_hover)
        .press_scale(0.97)
        .motion(Spring::smooth(0.3, 0.0))
        .on_press(move |s: &mut AppState| {
            s.tab = tab;
            // 灯效页要显示「引导灯效覆盖」，这一步要问 EC，进页面时读一次就够。
            if tab == Tab::Lighting {
                s.refresh_boot_effect();
            }
            // 设备页要显示显卡占用，WMI 性能计数器单次约 400ms，交给后台线程采。
            if tab == Tab::Devices {
                s.request_gpu_load();
                s.request_storage();
            }
        })
        .child(tab_icon(tab, if active { t.accent } else { t.text_muted }))
        .child(
            text(label)
                .font(if active { FONT_BODY_STRONG } else { FONT_BODY })
                .color(if active { t.text } else { t.text_muted }),
        )
}

fn tab_icon(tab: Tab, color: Color) -> El {
    match tab {
        Tab::Overview => icon_gauge(color, 13.0),
        Tab::Performance => icon_bolt(color, 13.0),
        Tab::Cooling => icon_fan(color, 13.0),
        Tab::Lighting => icon_keyboard(color, 13.0),
        Tab::Devices => icon_devices(color, 13.0),
        Tab::Settings => icon_sliders(color, 13.0),
    }
}

fn status_bar(s: &AppState, t: AppTheme) -> El {
    let gpu = if s.telemetry.is_gpu_active {
        format!("GPU {}°", s.telemetry.gpu_temp_c)
    } else {
        "GPU --".to_string()
    };
    let fans = if s.capabilities.supports_fan_control {
        format!("扇 {}", s.telemetry.fan1_rpm)
    } else {
        String::new()
    };
    let mut bar = row()
        .key("status-bar")
        .w_full()
        .h(STATUS_H)
        .gap(8.0)
        .center_y()
        .fill(t.bg)
        .child(el().w(2.0).h(1.0));
    // 有提示时优先显示提示：按钮失败、阈值越界这类反馈都在这里，
    // 之前这里没有出口，所有 toast 都写进状态却没画出来。
    if let Some(message) = s.active_status_message() {
        bar = bar
            .child(
                text(message.to_string())
                    .font(FONT_BODY)
                    .color(t.accent_text)
                    .grow(1.0)
                    .min_w(0.0)
                    .truncate(),
            )
            .child(el().w(2.0).h(1.0));
    } else {
        bar = bar
            .child(status_cell(format!("CPU {}°", s.telemetry.cpu_temp_c), t))
            .child(status_cell(gpu, t));
        if !fans.is_empty() {
            bar = bar.child(status_cell(fans, t));
        }
        bar = bar
            .child(status_cell(
                format!("{:.0}%", s.cpu_load.clamp(0.0, 100.0)),
                t,
            ))
            .child(el().grow(1.0));
    }
    if s.anti_dust_active {
        bar = bar.child(badge(
            format!("除尘 {}", s.anti_dust_remaining()),
            t.accent,
            t,
        ));
    }
    if s.emergency_active {
        bar = bar.child(badge("熔断", t.danger, t));
    }
    bar.child(badge(
        if s.turbo_fan {
            "强冷".to_string()
        } else {
            s.power_mode.label().to_string()
        },
        t.accent,
        t,
    ))
    .child(el().w(8.0).h(1.0))
}

fn status_cell(value: String, t: AppTheme) -> El {
    text(value).font(FONT_MONO_VAL).color(t.text_muted)
}

fn model_name(s: &AppState) -> String {
    let d = &s.diagnostics;
    if !d.system_product.trim().is_empty() {
        d.system_product.clone()
    } else if !d.baseboard_product.trim().is_empty() {
        d.baseboard_product.clone()
    } else {
        "Clevo 笔记本".to_string()
    }
}

// ─────────────────────────────── pages ───────────────────────────────

fn overview_view(s: &AppState, t: AppTheme) -> El {
    let fan_ctl = s.capabilities.supports_fan_control;
    let backlight = s.capabilities.has_keyboard_backlight;

    let mut quick: Vec<El> = Vec::new();
    if fan_ctl {
        quick.push(switch_row(
            "强冷模式",
            "四风扇满转，优先压制温度",
            switch(
                "ov-turbo",
                "强冷模式",
                s.turbo_fan,
                t,
                |s: &mut AppState| s.toggle_turbo(),
            ),
            t,
        ));
        quick.push(switch_row(
            "高温熔断",
            "CPU≥94°C 或 GPU≥86°C 连续 4 秒自动强冷",
            switch(
                "ov-guard",
                "高温熔断",
                s.emergency_cooling_enabled,
                t,
                |s: &mut AppState| s.toggle_emergency_cooling(),
            ),
            t,
        ));
    }
    if backlight {
        quick.push(switch_row(
            "键盘背光",
            "关闭后灯光立即熄灭，可随时再打开",
            switch(
                "ov-kb",
                "键盘背光",
                s.kb.is_powered,
                t,
                |s: &mut AppState| s.set_kb_power(!s.kb.is_powered),
            ),
            t,
        ));
    }
    if fan_ctl {
        quick.push(dust_row(s, t));
    }

    let quick_card = if quick.is_empty() {
        note_card(
            "没有可用的快捷开关",
            "本机型未提供风扇或键盘背光控制能力。",
            t,
        )
    } else {
        rows_card(quick, t)
    };

    col()
        .w_full()
        .gap(8.0)
        .child(identity_card(s, t))
        .child(metrics_card(s, t))
        .child(section_row("快捷档位", t))
        .child(preset_card(s, t))
        .child(section_row("性能模式", t))
        .child(power_mode_row(s, t))
        .child(if s.gpu_mux.supported_mask != 0 {
            col()
                .w_full()
                .gap(8.0)
                .child(section_row("显卡模式", t))
                .child(overview_mux_card(s, t))
        } else {
            el().h(0.0)
        })
        .child(section_row("快捷开关", t))
        .child(quick_card)
        .child(section_row("设备信息", t))
        .child(rows_card(
            vec![
                info_row("机型", model_name(s), t),
                info_row(
                    "通信通道",
                    s.diagnostics.transport.badge_label().to_string(),
                    t,
                ),
                info_row(
                    "风扇控制",
                    if fan_ctl { "EC 直通" } else { "不支持" }.to_string(),
                    t,
                ),
            ],
            t,
        ))
}

fn identity_card(s: &AppState, t: AppTheme) -> El {
    let battery = match s.battery_percent {
        Some(p) => {
            if s.on_battery {
                format!("{p}%（放电）")
            } else {
                format!("{p}%（充电中）")
            }
        }
        None => "未检测到电池".to_string(),
    };
    card(t)
        .padding(CARD_PAD)
        .gap(2.0)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(6.0)
                .child(text(model_name(s)).font(FONT_CARD_TITLE).color(t.text))
                .child(el().grow(1.0))
                .child(badge(
                    if s.is_live_hardware {
                        "EC 在线"
                    } else {
                        "模拟模式"
                    },
                    if s.is_live_hardware {
                        t.success
                    } else {
                        t.warning
                    },
                    t,
                )),
        )
        .child(
            text(format!("{} · 电池 {battery}", s.power_mode.label()))
                .font(FONT_CAPTION)
                .color(t.text_muted),
        )
}

fn metrics_card(s: &AppState, t: AppTheme) -> El {
    let fan_ctl = s.capabilities.supports_fan_control;
    let fan_value = if fan_ctl {
        format!("{}", s.telemetry.fan1_rpm / 100)
    } else {
        "--".to_string()
    };
    let fan_unit = if fan_ctl { "×100 RPM" } else { "" };
    let mut inner = vec![
        row()
            .w_full()
            .gap(12.0)
            .child(metric_cell(
                "CPU",
                format!("{}", s.telemetry.cpu_temp_c),
                "°C",
                f32::from(s.telemetry.cpu_temp_c) / 100.0,
                t.accent,
                t,
            ))
            .child(metric_cell(
                "GPU",
                if s.telemetry.is_gpu_active {
                    format!("{}", s.telemetry.gpu_temp_c)
                } else {
                    "--".to_string()
                },
                if s.telemetry.is_gpu_active { "°C" } else { "" },
                f32::from(s.telemetry.gpu_temp_c) / 100.0,
                t.success,
                t,
            )),
    ];
    inner.push(
        row()
            .w_full()
            .gap(12.0)
            .child(metric_cell(
                "风扇",
                fan_value,
                fan_unit,
                (s.telemetry.fan1_rpm as f32 / 6000.0).min(1.0),
                t.warning,
                t,
            ))
            .child(metric_cell(
                "CPU 负载",
                format!("{:.0}", s.cpu_load.clamp(0.0, 100.0)),
                "%",
                (s.cpu_load / 100.0) as f32,
                t.accent,
                t,
            )),
    );
    card(t).padding(CARD_PAD).gap(9.0).children(inner)
}

fn metric_cell(label: &str, value: String, unit: &str, ratio: f32, tint: Color, t: AppTheme) -> El {
    col()
        .grow(1.0)
        .min_w(0.0)
        .gap(3.0)
        .child(text(label).font(FONT_CAPTION).color(t.text_muted))
        .child(
            row()
                .gap(3.0)
                .center_y()
                .child(text(value).font(FONT_METRIC).color(t.text))
                .child(text(unit).font(FONT_CAPTION).color(t.text_muted)),
        )
        .child(
            el().w_full().h(3.0).radius(1.5).fill(t.track).child(
                el().w_frac(ratio.clamp(0.0, 1.0))
                    .h_full()
                    .radius(1.5)
                    .fill(tint)
                    .motion(motion::CALM),
            ),
        )
}

/// 一键档位：模式与风扇成对下发，避免点出「性能 + 静音」这种自相矛盾的组合。
fn preset_card(s: &AppState, t: AppTheme) -> El {
    let active = s.current_preset();
    let mut chips: Vec<El> = Vec::with_capacity(crate::state::Preset::ALL.len());
    for preset in crate::state::Preset::ALL {
        chips.push(chip(
            preset.key(),
            preset.label(),
            active == Some(preset),
            t,
            move |s: &mut AppState| s.apply_preset(preset),
        ));
    }
    let hint = match active {
        Some(preset) => format!("当前「{}」：{}", preset.label(), preset.hint()),
        None => "当前组合是手动调出来的（模式和风扇不配套），点一个档位会一起改。".to_string(),
    };
    card(t)
        .padding(CARD_PAD)
        .gap(6.0)
        .child(row().w_full().gap(6.0).flex_wrap().children(chips))
        .child(text(hint).font(FONT_CAPTION).color(t.text_muted).wrap())
}

fn power_mode_row(s: &AppState, t: AppTheme) -> El {
    let mut pair_a: Vec<El> = Vec::with_capacity(2);
    let mut pair_b: Vec<El> = Vec::with_capacity(2);
    for (i, mode) in PowerMode::ALL.iter().copied().enumerate() {
        let card_el = mode_card(s, mode, t);
        if i < 2 {
            pair_a.push(card_el);
        } else {
            pair_b.push(card_el);
        }
    }
    col()
        .w_full()
        .gap(6.0)
        .child(row().w_full().gap(6.0).children(pair_a))
        .child(row().w_full().gap(6.0).children(pair_b))
}

/// Compact GPU output switch on the overview page. Only the modes the EC reports
/// as selectable are offered, so a board without hybrid output never shows it as
/// a dead button.
fn overview_mux_card(s: &AppState, t: AppTheme) -> El {
    let modes = [
        (GpuMuxMode::IntegratedOnly, "ov-mux-igpu", "集显"),
        (GpuMuxMode::DiscreteOnly, "ov-mux-dgpu", "独显"),
        (GpuMuxMode::MsHybrid, "ov-mux-hybrid", "混合"),
        (GpuMuxMode::Dynamic, "ov-mux-dynamic", "动态"),
    ];
    let selected = s.gpu_mux_pending.or(s.gpu_mux.current);
    let mut chips: Vec<El> = Vec::with_capacity(4);
    for (mode, key, label) in modes {
        if !s.gpu_mux.supports(mode) {
            continue;
        }
        chips.push(chip(
            key,
            label,
            selected == Some(mode),
            t,
            move |s: &mut AppState| s.set_gpu_mux(mode),
        ));
    }
    let status = match (s.gpu_mux_pending, s.gpu_mux.current) {
        (Some(pending), Some(current)) => {
            format!(
                "已提交「{}」，重启后生效（当前「{}」）",
                pending.label(),
                current.label()
            )
        }
        (Some(pending), None) => format!("已提交「{}」，重启后生效", pending.label()),
        (None, Some(current)) => format!("当前「{}」，切换后需重启生效", current.label()),
        (None, None) => "切换后需重启生效".to_string(),
    };
    card(t)
        .padding(CARD_PAD)
        .gap(8.0)
        .child(row().w_full().gap(6.0).flex_wrap().children(chips))
        .child(
            text(status)
                .font(FONT_CAPTION)
                .color(if s.gpu_mux_pending.is_some() {
                    t.warning
                } else {
                    t.text_muted
                })
                .truncate(),
        )
}

fn mode_card(s: &AppState, mode: PowerMode, t: AppTheme) -> El {
    let active = s.power_mode == mode;
    let idx = PowerMode::ALL
        .iter()
        .position(|m| *m == mode)
        .unwrap_or(0)
        .min(MODE_KEYS.len() - 1);
    row()
        .key(MODE_KEYS[idx])
        .role("button")
        .label(mode.label())
        .focusable(true)
        .grow(1.0)
        .min_w(0.0)
        .padding(CARD_PAD)
        .gap(8.0)
        .radius(6.0)
        .center_y()
        .fill(if active { t.accent_soft } else { t.control })
        .border(1.0, if active { t.accent } else { t.border })
        .hover(t.control_hover)
        .press_scale(0.98)
        .motion(Spring::from_motion(0.26, 0.14))
        .on_press(move |s: &mut AppState| s.set_power_mode(mode))
        .child(mode_icon(
            mode,
            if active { t.accent } else { t.text_muted },
        ))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(text(mode.label()).font(FONT_BODY_STRONG).color(if active {
                    t.accent_text
                } else {
                    t.text
                }))
                .child(text(mode_hint(mode)).font(FONT_CAPTION).color(t.text_muted)),
        )
}

fn mode_icon(mode: PowerMode, color: Color) -> El {
    match mode {
        PowerMode::Quiet => icon_quiet(color, 15.0),
        PowerMode::PowerSaving => icon_leaf(color, 15.0),
        PowerMode::Performance => icon_bolt(color, 15.0),
        PowerMode::Entertainment => icon_balance(color, 15.0),
    }
}

fn performance_view(s: &AppState, t: AppTheme) -> El {
    let fan_ctl = s.capabilities.supports_fan_control;
    let mut body = vec![section_row("性能模式", t), power_mode_row(s, t)];
    if fan_ctl {
        body.push(section_row("风扇策略", t));
        body.push(fan_mode_card(s, t));
        body.push(rows_card(
            vec![
                switch_row(
                    "强冷模式",
                    "四风扇满转，退出前请手动关闭",
                    switch(
                        "perf-turbo",
                        "强冷模式",
                        s.turbo_fan,
                        t,
                        |s: &mut AppState| s.toggle_turbo(),
                    ),
                    t,
                ),
                switch_row(
                    "高温熔断",
                    "CPU≥94°C 或 GPU≥86°C 连续 4 秒自动强冷",
                    switch(
                        "perf-guard",
                        "高温熔断",
                        s.emergency_cooling_enabled,
                        t,
                        |s: &mut AppState| s.toggle_emergency_cooling(),
                    ),
                    t,
                ),
            ],
            t,
        ));
    }
    body.push(section_row("处理器频率上限", t));
    body.push(cpu_limit_card(s, t));
    body.push(cpu_tuning_card(s, t));
    body.push(perf_link_card(s, t));
    body.push(power_wall_card(s, t));
    body.push(note_card(
        "档位说明",
        if fan_ctl {
            "性能模式与风扇策略由 EC 独立保存，切换后立即生效；强冷会覆盖风扇策略，关闭后回到所选策略。"
        } else {
            "本机型风扇由 EC 自行调度，不支持手动策略；性能模式仍然可用。"
        },
        t,
    ));
    col().w_full().gap(8.0).children(body)
}

/// 处理器状态上下限：Windows 处理器电源管理里的「最大处理器状态」就是原厂
/// XTU 页里「频率限制」的直接对应物，改它立刻影响频率与功耗。
fn cpu_limit_card(s: &AppState, t: AppTheme) -> El {
    let Some(limits) = s.cpu_limits else {
        return note_card(
            "处理器状态",
            "这台机器的电源方案里没有「处理器状态」设置，无法调整频率上限。",
            t,
        );
    };
    let reset = chip(
        "cpu-limit-reset",
        "恢复不限制",
        false,
        t,
        |s: &mut AppState| s.reset_cpu_limits(),
    );
    card(t)
        .padding(CARD_PAD)
        .gap(8.0)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(8.0)
                .child(
                    text(format!("上限 {}%", limits.max_pct))
                        .font(FONT_BODY_STRONG)
                        .color(t.text),
                )
                .child(el().grow(1.0).min_w(0.0))
                .child(reset),
        )
        .child(
            row()
                .w_full()
                .center_y()
                .gap(6.0)
                .child(
                    text("最高频率")
                        .font(FONT_CAPTION)
                        .color(t.text_muted)
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(stepper(
                    "cpu-max-dec",
                    "cpu-max-inc",
                    format!("{}%", limits.max_pct),
                    t,
                    |s: &mut AppState| s.step_cpu_limit(true, -5),
                    |s: &mut AppState| s.step_cpu_limit(true, 5),
                )),
        )
        .child(
            row()
                .w_full()
                .center_y()
                .gap(6.0)
                .child(
                    text("最低频率")
                        .font(FONT_CAPTION)
                        .color(t.text_muted)
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(stepper(
                    "cpu-min-dec",
                    "cpu-min-inc",
                    format!("{}%", limits.min_pct),
                    t,
                    |s: &mut AppState| s.step_cpu_limit(false, -5),
                    |s: &mut AppState| s.step_cpu_limit(false, 5),
                )),
        )
        .child(
            text(if limits.max_pct >= 100 {
                "当前不限制：处理器可以跑到标称最高频率。"
            } else {
                "上限即频率上限，降低后 CPU 频率与功耗同时下降，立即生效。"
            })
            .font(FONT_CAPTION)
            .color(t.text_muted)
            .wrap(),
        )
}

/// 睿频档位 + 能效偏好。原厂「动态加速 / TurboMax」这两个开关的真正落点是
/// Windows 的 `PERFBOOSTMODE` 与 `PERFEPP`：关掉睿频就是最硬的功耗墙。
fn perf_link_card(s: &AppState, t: AppTheme) -> El {
    rows_card(
        vec![switch_row(
            "性能模式联动电源策略",
            "原厂的四档模式背后各是一套 Windows 策略。开启后切模式会一起下发：安静 节能方案·上限 65%·高效率睿频；省电 节能方案·上限 50%·关睿频；娱乐 平衡方案·不限·开启睿频；性能 高性能方案·不限·高性能睿频。",
            switch(
                "perf-link",
                "性能模式联动电源策略",
                s.perf_profile_link,
                t,
                |s: &mut AppState| s.toggle_perf_profile_link(),
            ),
            t,
        )],
        t,
    )
}

/// 固件功耗墙（只读）。EC 按当前档位自己换墙，面板只显示，不假装能改。
fn power_wall_card(s: &AppState, t: AppTheme) -> El {
    let Some(limits) = s.power_limits else {
        return note_card(
            "固件功耗墙",
            "这台机器的 EC 没有上报 PL1/PL2，无法显示固件正在强制的功耗墙。",
            t,
        );
    };
    let wall = |mw: u32| {
        let w = mw as f32 / 1000.0;
        if (w - w.round()).abs() < 0.05 {
            format!("{} W", w.round() as u32)
        } else {
            format!("{w:.1} W")
        }
    };
    let detail = if limits.pl2_mw > 0 {
        format!(
            "长时墙 {} · 短时墙 {}。墙由固件按当前档位决定，面板只读；想压低功耗请关睿频或降处理器上限。",
            wall(limits.pl1_mw),
            wall(limits.pl2_mw)
        )
    } else {
        format!(
            "长时墙 {}。墙由固件按当前档位决定，面板只读。",
            wall(limits.pl1_mw)
        )
    };
    card(t)
        .padding(CARD_PAD)
        .gap(6.0)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(
                    text("固件功耗墙")
                        .font(FONT_CARD_TITLE)
                        .color(t.text)
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(badge(limits.label(), t.accent, t)),
        )
        .child(text(detail).font(FONT_CAPTION).color(t.text_muted).wrap())
}

fn cpu_tuning_card(s: &AppState, t: AppTheme) -> El {
    let Some(tuning) = s.cpu_tuning else {
        return note_card(
            "睿频与能效偏好",
            "这台机器的电源方案没有暴露「处理器性能提升模式」，无法从面板调整睿频。",
            t,
        );
    };
    let mut boost_chips: Vec<El> = Vec::with_capacity(clevo_core::BoostMode::UI.len());
    for (i, mode) in clevo_core::BoostMode::UI.iter().copied().enumerate() {
        boost_chips.push(chip(
            BOOST_KEYS[i],
            mode.label(),
            tuning.boost == mode,
            t,
            move |s: &mut AppState| s.set_boost_mode(mode),
        ));
    }
    let mut epp_chips: Vec<El> = Vec::with_capacity(clevo_core::EPP_CHOICES.len());
    for (i, pct) in clevo_core::EPP_CHOICES.iter().copied().enumerate() {
        epp_chips.push(chip(
            EPP_KEYS[i],
            clevo_core::epp_label(pct),
            tuning.epp == pct,
            t,
            move |s: &mut AppState| s.set_cpu_epp(pct),
        ));
    }
    card(t)
        .padding(CARD_PAD)
        .gap(8.0)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(8.0)
                .child(
                    text(format!("睿频：{}", tuning.boost.label()))
                        .font(FONT_BODY_STRONG)
                        .color(if tuning.boost.limits_turbo() {
                            t.warning
                        } else {
                            t.text
                        }),
                )
                .child(el().grow(1.0).min_w(0.0))
                .child(badge(
                    if tuning.boost.limits_turbo() {
                        "已限制".to_string()
                    } else {
                        "未限制".to_string()
                    },
                    if tuning.boost.limits_turbo() {
                        t.warning
                    } else {
                        t.success
                    },
                    t,
                )),
        )
        .child(row().w_full().gap(4.0).flex_wrap().children(boost_chips))
        .child(divider(t))
        .child(
            row()
                .w_full()
                .center_y()
                .gap(8.0)
                .child(
                    text("能效偏好")
                        .font(FONT_CAPTION)
                        .color(t.text_muted)
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(
                    text(format!("{}%", tuning.epp))
                        .font(FONT_MONO_VAL)
                        .color(t.text),
                ),
        )
        .child(row().w_full().gap(4.0).flex_wrap().children(epp_chips))
        .child(
            text(if tuning.boost.limits_turbo() {
                "睿频关闭后 CPU 只能跑到基准频率：功耗与温度明显下降，重载性能也明显下降。"
            } else {
                "关掉睿频是最硬的功耗墙；能效偏好决定调度器多愿意往上冲，0% 最偏性能、100% 最偏省电。"
            })
            .font(FONT_CAPTION)
            .color(t.text_muted)
            .wrap(),
        )
}

fn fan_mode_card(s: &AppState, t: AppTheme) -> El {
    let mut chips: Vec<El> = Vec::with_capacity(FAN_KEYS.len());
    for (i, mode) in FanMode::UI_MODES.iter().copied().enumerate() {
        let active = s.fan_mode == mode;
        chips.push(chip(
            FAN_KEYS[i],
            mode.label(),
            active,
            t,
            move |s: &mut AppState| s.set_fan_mode(mode),
        ));
    }
    card(t)
        .padding(CARD_PAD)
        .gap(8.0)
        .child(row().w_full().gap(6.0).flex_wrap().children(chips))
        .child(
            text(if s.turbo_fan {
                "当前强冷中，风扇策略暂被忽略"
            } else {
                "自动跟随温度；最大/静音为固定曲线；无噪优先压低转速。"
            })
            .font(FONT_CAPTION)
            .color(if s.turbo_fan { t.warning } else { t.text_muted })
            .wrap(),
        )
}

/// OEM 的可拖点风扇曲线。曲线点直接来自 `AppState::fan_curve`，拖动改的就是
/// tick 线程每秒拿去查表的那组点，所以看到的就是生效的。
fn fan_curve_card(s: &AppState, t: AppTheme) -> El {
    let temp = s.fan_curve_temp();
    let target = s.fan_curve_target();
    let reading = match (temp, target) {
        (Some(temp), Some(duty)) => format!("{temp}°C → {duty}%"),
        _ => "等待温度采样".to_string(),
    };
    let note = if !s.fan_curve_enabled {
        "曲线未接管：打开下面开关后，面板每秒按最热核心查表并下发占空比。"
    } else if s.turbo_fan || s.anti_dust_active || s.emergency_active {
        "强冷／除尘／熔断正在进行，曲线暂时让路，结束后自动接管。"
    } else {
        "拖动圆点：横向调温度、纵向调占空比；松手即写入并记住。"
    };
    card(t)
        .padding(CARD_PAD)
        .gap(8.0)
        .child(
            row()
                .w_full()
                .center_y()
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(1.0)
                        .child(text("风扇曲线").font(FONT_BODY_STRONG).color(t.text))
                        .child(
                            text("曲线控制下，偏移通道由面板独占")
                                .font(FONT_CAPTION)
                                .color(t.text_muted),
                        ),
                )
                .child(badge(
                    reading,
                    if s.fan_curve_enabled {
                        t.accent
                    } else {
                        t.text_muted
                    },
                    t,
                )),
        )
        .child(fan_curve_canvas(&s.fan_curve, temp, target, t))
        .child(
            row()
                .w_full()
                .child(text("20°C").font(FONT_CAPTION).color(t.text_muted))
                .child(el().grow(1.0))
                .child(text("60°C").font(FONT_CAPTION).color(t.text_muted))
                .child(el().grow(1.0))
                .child(text("100°C").font(FONT_CAPTION).color(t.text_muted)),
        )
        .child(switch_row(
            "曲线接管风扇",
            note,
            switch(
                "cool-curve",
                "曲线接管风扇",
                s.fan_curve_enabled,
                t,
                |s: &mut AppState| s.toggle_fan_curve(),
            ),
            t,
        ))
        .child(row().w_full().gap(6.0).child(chip(
            "curve-reset",
            "恢复默认曲线",
            false,
            t,
            |s: &mut AppState| s.reset_fan_curve(),
        )))
}

fn cooling_view(s: &AppState, t: AppTheme) -> El {
    let fan_ctl = s.capabilities.supports_fan_control;
    let fan_off = fan_ctl && s.capabilities.supports_fan_offset;

    let mut body: Vec<El> = vec![metrics_card(s, t)];

    if s.emergency_active {
        body.push(
            card(t)
                .padding(CARD_PAD)
                .gap(3.0)
                .fill(t.danger_soft)
                .border(1.0, t.danger.alpha(0.32))
                .child(
                    row()
                        .gap(6.0)
                        .center_y()
                        .child(icon_shield(t.danger, 14.0))
                        .child(
                            text("高温熔断已触发")
                                .font(FONT_BODY_STRONG)
                                .color(t.danger),
                        ),
                )
                .child(
                    text("风扇正在强制满转，温度回落 3 秒后自动恢复。")
                        .font(FONT_CAPTION)
                        .color(t.text_muted),
                ),
        );
    }

    if !fan_ctl {
        body.push(note_card(
            "风扇不可控",
            "本机型未提供 EC 风扇接口，风扇策略与偏移已隐藏，只保留温度监视。",
            t,
        ));
        body.push(temp_trend_chart(&s.temp_history, t));
        return col().w_full().gap(8.0).children(body);
    }

    body.push(section_row("风扇策略", t));
    body.push(fan_mode_card(s, t));

    if fan_off {
        body.push(section_row("风扇偏移", t));
        body.push(
            card(t)
                .padding(CARD_PAD)
                .gap(8.0)
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .child(
                            col()
                                .grow(1.0)
                                .min_w(0.0)
                                .gap(1.0)
                                .child(text("转速加成").font(FONT_BODY_STRONG).color(t.text))
                                .child(
                                    text("在 EC 曲线基础上整体上移")
                                        .font(FONT_CAPTION)
                                        .color(t.text_muted),
                                ),
                        )
                        .child(stepper(
                            "offset-dec",
                            "offset-inc",
                            format!("{}%", s.fan_offset),
                            t,
                            |s: &mut AppState| s.step_fan_offset(-10),
                            |s: &mut AppState| s.step_fan_offset(10),
                        )),
                )
                .child(row().w_full().gap(6.0).child(chip(
                    "offset-reset",
                    "恢复出厂",
                    s.fan_offset == 0,
                    t,
                    |s: &mut AppState| s.step_fan_offset(-(s.fan_offset as i16)),
                ))),
        );
        body.push(section_row("自定义风扇曲线", t));
        body.push(fan_curve_card(s, t));
        if !s.ec_fan_table {
            // 原厂把自定义风扇表写进 EC，再读回来逐点校验。这台机器的 EC 对
            // `4/40` 只回全 0 —— 写进去的表读不回来，就没法保证「写完能还原」，
            // 所以面板不提供固件风扇表，用软件曲线在同一批点上等效实现。
            body.push(note_card(
            "固件风扇表",
            "本机 EC 不返回风扇表（读回全 0），写入无法校验，因此不写固件表；上面的「风扇曲线」用同一批温度点做软件查表，效果等价且可随时关掉。",
            t,
        ));
        }
    }

    body.push(section_row("一键动作", t));
    body.push(rows_card(
        vec![
            dust_row(s, t),
            switch_row(
                "熔断保护",
                "CPU≥94°C 或 GPU≥86°C 连续 4 秒自动强冷，回落 3 秒后恢复",
                switch(
                    "cool-guard",
                    "熔断保护",
                    s.emergency_cooling_enabled,
                    t,
                    |s: &mut AppState| s.toggle_emergency_cooling(),
                ),
                t,
            ),
            switch_row(
                "强冷模式",
                "四风扇满转，随时可关闭",
                switch(
                    "cool-turbo",
                    "强冷模式",
                    s.turbo_fan,
                    t,
                    |s: &mut AppState| s.toggle_turbo(),
                ),
                t,
            ),
            switch_row(
                "开机自动除尘",
                "登录后自动跑一次除尘（原厂的「防尘风扇调动程序」）",
                switch(
                    "cool-dust-boot",
                    "开机自动除尘",
                    s.anti_dust_on_boot,
                    t,
                    |s: &mut AppState| s.toggle_anti_dust_on_boot(),
                ),
                t,
            ),
        ],
        t,
    ));
    body.push(temp_trend_chart(&s.temp_history, t));
    col().w_full().gap(8.0).children(body)
}

/// Dust cleaning row: start when idle, stop (with the remaining time) while
/// running. The routine also stops itself after `ANTI_DUST_SECONDS`.
fn dust_row(s: &AppState, t: AppTheme) -> El {
    let running = s.anti_dust_active;
    let trailing = if running {
        row()
            .gap(6.0)
            .center_y()
            .child(badge(
                format!("运行中 {}s", s.anti_dust_remaining()),
                t.accent,
                t,
            ))
            .child(danger_button(
                "antidust-btn",
                "停止",
                t,
                |s: &mut AppState| s.stop_anti_dust(),
            ))
    } else {
        secondary_button("antidust-btn", "开始除尘", t, |s: &mut AppState| {
            s.toggle_anti_dust()
        })
    };
    switch_row(
        "风扇除尘",
        if running {
            "风扇正在高速反转除尘，可随时停止"
        } else {
            "约 60 秒高速反转清理积灰，到时自动结束"
        },
        trailing,
        t,
    )
}

fn lighting_view(s: &AppState, t: AppTheme) -> El {
    let backlight = s.capabilities.has_keyboard_backlight;
    let rgb = backlight && s.capabilities.supports_rgb_keyboard;
    let keycap = if s.kb_switch_on() {
        s.kb.left_color
    } else {
        RgbColor::new(20, 20, 24)
    };

    if !backlight {
        return col().w_full().gap(8.0).child(note_card(
            "无背光键盘",
            "本机型未检测到键盘背光，灯效相关设置已隐藏。",
            t,
        ));
    }

    let mut body: Vec<El> = vec![
        card(t)
            .padding(CARD_PAD)
            .gap(10.0)
            .child(
                row()
                    .w_full()
                    .center_y()
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(1.0)
                            .child(text("键盘背光").font(FONT_BODY_STRONG).color(t.text))
                            .child(
                                text("关闭后灯光立即熄灭，随时可再打开")
                                    .font(FONT_CAPTION)
                                    .color(t.text_muted),
                            ),
                    )
                    .child(switch(
                        "kb-power",
                        "键盘背光",
                        s.kb_switch_on(),
                        t,
                        |s: &mut AppState| s.toggle_kb_power(),
                    )),
            )
            .child(keyboard_preview(
                s.kb.is_powered,
                s.kb.brightness,
                keycap,
                t,
            ))
            .child(
                row()
                    .w_full()
                    .center_y()
                    .child(text("亮度").font(FONT_BODY).color(t.text))
                    .child(el().grow(1.0))
                    .child(stepper(
                        "kb-bright-dec",
                        "kb-bright-inc",
                        format!("{}/4", s.kb.brightness),
                        t,
                        |s: &mut AppState| s.step_kb_brightness(-1),
                        |s: &mut AppState| s.step_kb_brightness(1),
                    )),
            ),
    ];

    if rgb {
        let mut effect_chips: Vec<El> = Vec::with_capacity(EFFECT_KEYS.len());
        for (i, mode) in RgbEffectMode::UI_MODES.iter().copied().enumerate() {
            let active = s.kb.mode == mode;
            effect_chips.push(chip(
                EFFECT_KEYS[i],
                mode.label(),
                active,
                t,
                move |s: &mut AppState| s.set_kb_effect(mode),
            ));
        }
        body.push(section_row("灯效模式", t));
        body.push(
            card(t)
                .padding(CARD_PAD)
                .gap(8.0)
                .child(row().w_full().gap(6.0).flex_wrap().children(effect_chips))
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .child(text("速度").font(FONT_BODY).color(t.text))
                        .child(el().grow(1.0))
                        .child(stepper(
                            "kb-speed-dec",
                            "kb-speed-inc",
                            format!("{}/10", s.kb.speed),
                            t,
                            |s: &mut AppState| s.step_kb_speed(-1),
                            |s: &mut AppState| s.step_kb_speed(1),
                        )),
                ),
        );

        let mut zone_chips: Vec<El> = Vec::with_capacity(ZONE_KEYS.len());
        for (i, zone) in ZONES.iter().copied().enumerate() {
            let active = s.kb_zone == zone;
            zone_chips.push(chip(
                ZONE_KEYS[i],
                crate::state::zone_label(zone),
                active,
                t,
                move |s: &mut AppState| s.set_kb_zone(zone),
            ));
        }
        body.push(section_row("分区", t));
        body.push(
            card(t)
                .padding(CARD_PAD)
                .gap(8.0)
                .child(row().w_full().gap(6.0).flex_wrap().children(zone_chips))
                .child(
                    text("色板写入当前选中的分区；光条与标志灯只在本机装配时有效。")
                        .font(FONT_CAPTION)
                        .color(t.text_muted)
                        .wrap(),
                ),
        );

        let zone_color = match s.kb_zone {
            KeyboardZone::Mid => s.kb.middle_color,
            KeyboardZone::Right => s.kb.right_color,
            _ => s.kb.left_color,
        };
        let mut swatches: Vec<El> = Vec::with_capacity(SWATCH_KEYS.len());
        for (i, color) in SWATCHES.iter().copied().enumerate() {
            let active = zone_color == color;
            swatches.push(swatch(SWATCH_KEYS[i], color, active, t));
        }
        body.push(section_row("颜色", t));
        body.push(
            card(t)
                .padding(CARD_PAD)
                .gap(8.0)
                .child(row().w_full().gap(6.0).flex_wrap().children(swatches)),
        );

        body.push(section_row("开机灯效", t));
        body.push(rows_card(
            vec![switch_row(
                "引导灯效覆盖",
                "开启后开机自检阶段也显示当前灯效，而不是固件自带的引导动画",
                switch(
                    "kb-boot-effect",
                    "引导灯效覆盖",
                    s.boot_effect_override,
                    t,
                    |s: &mut AppState| s.toggle_boot_effect_override(),
                ),
                t,
            )],
            t,
        ));
    }

    let mut sleep_chips: Vec<El> = Vec::with_capacity(SLEEP_KEYS.len());
    for (i, secs) in SLEEP_VALUES.iter().copied().enumerate() {
        let active = s.kb.sleep_timeout_seconds == secs;
        let label = if secs == 0 {
            "常亮".to_string()
        } else if secs < 60 {
            format!("{secs}s")
        } else {
            format!("{}min", secs / 60)
        };
        sleep_chips.push(chip(
            SLEEP_KEYS[i],
            label,
            active,
            t,
            move |s: &mut AppState| s.set_kb_sleep_timeout(secs),
        ));
    }
    body.push(section_row("空闲休眠", t));
    body.push(
        card(t)
            .padding(CARD_PAD)
            .gap(8.0)
            .child(row().w_full().gap(6.0).flex_wrap().children(sleep_chips))
            .child(
                text("键盘无操作后自动熄灭背光，任意按键立即恢复。")
                    .font(FONT_CAPTION)
                    .color(t.text_muted),
            ),
    );
    col().w_full().gap(8.0).children(body)
}

fn devices_view(s: &AppState, t: AppTheme) -> El {
    let mut body: Vec<El> = Vec::new();

    let mut key_rows: Vec<El> = vec![switch_row(
        "触控板",
        "禁用后可避免打字误触",
        switch(
            "touchpad-switch",
            "触控板",
            s.touchpad_enabled,
            t,
            |s: &mut AppState| s.toggle_touchpad(),
        ),
        t,
    )];
    key_rows.push(switch_row(
        "摄像头",
        "关闭后应用拿不到画面，重新打开相机才生效",
        switch(
            "camera-switch",
            "摄像头",
            s.camera_allowed.unwrap_or(true),
            t,
            |s: &mut AppState| s.toggle_camera(),
        ),
        t,
    ));
    if s.kb_hw.fn_lock_supported {
        key_rows.push(switch_row(
            "Fn 锁定",
            "锁定后 F 区直接输出 F1-F12",
            switch(
                "kb-fn-lock",
                "Fn 锁定",
                s.kb_hw.fn_lock,
                t,
                |s: &mut AppState| s.toggle_fn_lock(),
            ),
            t,
        ));
    }
    if s.kb_hw.win_disable_supported {
        key_rows.push(switch_row(
            "禁用 Win 键",
            "游戏时避免误触弹出开始菜单",
            switch(
                "kb-win-disable",
                "禁用 Win 键",
                s.kb_hw.win_disabled,
                t,
                |s: &mut AppState| s.toggle_win_disable(),
            ),
            t,
        ));
    }
    if s.kb_hw.win_fn_swap_supported {
        key_rows.push(switch_row(
            "互换 Win / Fn",
            "交换左下角两颗功能键的位置",
            switch(
                "kb-win-swap",
                "互换 Win / Fn",
                s.kb_hw.win_fn_swapped,
                t,
                |s: &mut AppState| s.toggle_win_fn_swap(),
            ),
            t,
        ));
    }
    body.push(section_row("输入设备", t));
    body.push(rows_card(key_rows, t));

    if s.battery_limit.supported {
        body.push(section_row("电池", t));
        body.push(battery_card(s, t));
    }

    let multi_rate = s.available_refresh_rates.len() >= 2;
    let mut screen_card = card(t).padding(CARD_PAD).gap(8.0).child(
        row()
            .w_full()
            .center_y()
            .gap(6.0)
            .child(text("屏幕").font(FONT_BODY_STRONG).color(t.text))
            .child(el().grow(1.0))
            .child(badge(format!("{} Hz", s.refresh_hz), t.accent, t)),
    );
    if multi_rate {
        let mut rate_chips: Vec<El> = Vec::with_capacity(s.available_refresh_rates.len());
        for hz in s.available_refresh_rates.iter().copied() {
            rate_chips.push(chip(
                rate_key(hz),
                format!("{hz}"),
                s.refresh_hz == hz,
                t,
                move |s: &mut AppState| s.set_display_refresh_rate(hz),
            ));
        }
        screen_card = screen_card.child(row().w_full().gap(6.0).flex_wrap().children(rate_chips));
    }
    let mut blue_chips: Vec<El> = Vec::with_capacity(BLUE_KEYS.len());
    for (i, label) in ["关", "低", "中", "高"].iter().enumerate() {
        let level = i as u8;
        blue_chips.push(chip(
            BLUE_KEYS[i],
            *label,
            s.blue_light_level == level,
            t,
            move |s: &mut AppState| s.set_blue_light(level),
        ));
    }
    screen_card = screen_card.child(
        row()
            .w_full()
            .center_y()
            .gap(6.0)
            .child(text("护眼滤镜").font(FONT_BODY).color(t.text))
            .child(el().grow(1.0))
            .child(row().gap(6.0).children(blue_chips)),
    );
    body.push(section_row("显示", t));
    body.push(screen_card);

    body.push(section_row("色彩与系统外观", t));
    body.push(colour_card(s, t));

    body.push(section_row("电源计划", t));
    body.push(power_plan_card(s, t));

    body.push(section_row("内存", t));
    body.push(memory_card(s, t));

    body.push(section_row("处理器与显卡", t));
    body.push(silicon_card(s, t));

    body.push(section_row("存储", t));
    body.push(storage_card(s, t));

    if s.gpu_mux.supported_mask != 0 {
        body.push(section_row("显卡模式", t));
        body.push(mux_card(s, t));
    }

    body.push(section_row("硬件能力", t));
    body.push(capabilities_card(s, t));
    col().w_full().gap(8.0).children(body)
}

/// 两行式信息条目：上行标题（超长省略），下行数值。
/// 内存条这类「槽位名 + 厂商 + 料号」太长，塞进左右两列会把右侧数值挤爆。
fn stacked_row(title: &str, value: String, t: AppTheme) -> El {
    col()
        .w_full()
        .gap(2.0)
        .padding(CARD_PAD)
        .child(
            text(title.to_string())
                .font(FONT_CAPTION)
                .color(t.text_muted)
                .truncate(),
        )
        .child(text(value).font(FONT_BODY).color(t.text))
}

/// 原厂「内存资讯」页：条数、频率、有没有跑满。
fn memory_card(s: &AppState, t: AppTheme) -> El {
    let mut rows: Vec<El> = Vec::new();
    if s.memory_modules.is_empty() {
        rows.push(info_row(
            "内存",
            "没有读到内存信息（WMI 查询失败或机型不支持）".to_string(),
            t,
        ));
    } else {
        let total: f64 = s.memory_modules.iter().map(|m| m.capacity_gb()).sum();
        let count_label = format!("合计 · {} 条", s.memory_modules.len());
        rows.push(info_row(&count_label, format!("{total:.0} GB"), t));
        for module in &s.memory_modules {
            let mut title = module.slot_label();
            if !module.manufacturer.is_empty() {
                title.push_str(" · ");
                title.push_str(&module.manufacturer);
            }
            let mut value = module.describe();
            if !module.part_number.is_empty() {
                value.push_str(" · ");
                value.push_str(&module.part_number);
            }
            rows.push(stacked_row(&title, value, t));
        }
    }
    rows.push(
        row()
            .w_full()
            .padding(CARD_PAD)
            .gap(6.0)
            .child(secondary_button(
                "memory-refresh-btn",
                "重新读取",
                t,
                |s: &mut AppState| s.refresh_memory_modules(),
            )),
    );
    rows_card(rows, t)
}

/// 原厂「CPU 频率 / 时序」与「GPU 资讯」：只读展示，方便确认降频、驱动版本。
/// 存储行：左边标题 + 说明，右边一个数字（和 `switch_row` 同样的几何，不带交互）。
fn storage_row(title: String, detail: String, trailing: El, t: AppTheme) -> El {
    let mut left = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(text(title).font(FONT_BODY_STRONG).color(t.text).wrap());
    if !detail.is_empty() {
        left = left.child(text(detail).font(FONT_CAPTION).color(t.text_muted).wrap());
    }
    row()
        .w_full()
        .padding(CARD_PAD)
        .gap(10.0)
        .center_y()
        .child(left)
        .child(trailing)
}

/// 原厂「系统监控」页的硬盘一栏：物理磁盘 + 本地卷。
fn storage_card(s: &AppState, t: AppTheme) -> El {
    let mut body: Vec<El> = Vec::new();

    if s.volumes.is_empty() && s.disks.is_empty() {
        body.push(storage_row(
            "还没有读到存储信息".to_string(),
            "点下面的「重新读取」再查一次（存储服务首次唤醒约 0.6 秒）。".to_string(),
            el().h(0.0),
            t,
        ));
    }

    for volume in &s.volumes {
        let used = (volume.used_percent() * 100.0).round() as u32;
        // 卷满 85% 以上标黄，让人一眼看到该清盘了；这是原厂那栏没有的提示。
        let tint = if used >= 85 { t.warning } else { t.text_muted };
        body.push(storage_row(
            volume.title(),
            volume.usage_label(),
            text(format!("{used}%"))
                .font(FONT_MONO_VAL)
                .color(tint)
                .nowrap(),
            t,
        ));
    }

    for (index, disk) in s.disks.iter().enumerate() {
        if index == 0 && !s.volumes.is_empty() {
            body.push(divider(t));
        }
        let detail = if disk.kind_label().is_empty() {
            disk.model.clone()
        } else {
            format!("{} · {}", disk.model, disk.kind_label())
        };
        body.push(storage_row(
            detail,
            String::new(),
            text(disk.size_label())
                .font(FONT_MONO_VAL)
                .color(t.text_muted)
                .nowrap(),
            t,
        ));
    }

    card(t)
        .child(
            row()
                .w_full()
                .padding(CARD_PAD)
                .center_y()
                .gap(6.0)
                .child(
                    text("容量与占用")
                        .font(FONT_CARD_TITLE)
                        .color(t.text)
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate(),
                )
                .child(secondary_button(
                    "storage-refresh-btn",
                    "重新读取",
                    t,
                    |s: &mut AppState| {
                        s.request_storage();
                        s.set_status_toast("正在读取磁盘与卷…");
                    },
                )),
        )
        .child(rows_card(body, t))
}

fn silicon_card(s: &AppState, t: AppTheme) -> El {
    let mut rows: Vec<El> = Vec::new();
    match &s.cpu_info {
        Some(cpu) => {
            rows.push(stacked_row("处理器", cpu.name.clone(), t));
            let core_label = cpu.core_label();
            if !core_label.is_empty() {
                rows.push(info_row("核心", core_label, t));
            }
            let clock = cpu.clock_label();
            if !clock.is_empty() {
                rows.push(info_row("频率", clock, t));
            }
            let cache = cpu.cache_label();
            if !cache.is_empty() {
                rows.push(info_row("缓存", cache, t));
            }
        }
        None => rows.push(info_row("处理器", "没有读到处理器信息".to_string(), t)),
    }
    // 独显排最前；远程控制软件塞进来的虚拟显示适配器没有显存读数，
    // 单独计数、不占版面（否则面板里会挂三四行「虚拟显示适配器」）。
    let real: Vec<&clevo_core::GpuInfo> = s
        .gpus
        .iter()
        .filter(|g| g.vram_bytes > 0 || g.current_refresh_hz > 0)
        .collect();
    let shown = if real.is_empty() { 2 } else { 3 };
    for gpu in real.iter().take(shown) {
        let mut title = gpu.name.clone();
        if !gpu.driver_version.is_empty() {
            title.push_str(" · 驱动 ");
            title.push_str(&gpu.driver_version);
        }
        let mut value = gpu.vram_label();
        if gpu.current_refresh_hz > 0 {
            if !value.is_empty() {
                value.push_str(" · ");
            }
            value.push_str(&format!("{} Hz", gpu.current_refresh_hz));
        }
        if value.is_empty() {
            value = "显示适配器".to_string();
        }
        rows.push(stacked_row(&title, value, t));
    }
    // 原厂监控页的「GPU 使用率 / 显存占用」：性能计数器给的是实时值，
    // 放在显存资讯下面，和上面的静态规格分开。
    if let Some(load) = s.gpu_load {
        rows.push(info_row("GPU 负载", load.usage_label(), t));
        if load.dedicated_used_bytes > 0 {
            rows.push(info_row("显存已用", load.memory_label(), t));
        }
    }
    // 独显频率与功耗走 nvidia-smi，跟 GPU 采样同一趟取回。
    if let Some(status) = s.gpu_status {
        if !status.clock_label().is_empty() {
            rows.push(info_row("显卡频率", status.clock_label(), t));
        }
        if !status.power_label().is_empty() {
            rows.push(info_row("显卡功耗", status.power_label(), t));
        }
    }
    let hidden = s.gpus.len().saturating_sub(real.len().min(shown));
    if hidden > 0 {
        rows.push(info_row(
            "其它适配器",
            format!("另有 {hidden} 个虚拟或辅助显示适配器"),
            t,
        ));
    }
    rows.push(
        row()
            .w_full()
            .padding(CARD_PAD)
            .gap(6.0)
            .child(secondary_button(
                "silicon-refresh-btn",
                "重新读取",
                t,
                |s: &mut AppState| {
                    s.refresh_silicon();
                    s.request_gpu_load();
                    s.request_storage();
                },
            )),
    );
    rows_card(rows, t)
}

/// Windows power scheme switch plus the battery report the OEM panel shows.
fn power_plan_card(s: &AppState, t: AppTheme) -> El {
    let mut chips: Vec<El> = Vec::with_capacity(PowerPlan::ALL.len());
    for (i, plan) in PowerPlan::ALL.into_iter().enumerate() {
        let active = s.power_plan == Some(plan);
        chips.push(chip(
            PLAN_KEYS[i],
            plan.label(),
            active,
            t,
            move |s: &mut AppState| s.set_power_plan(plan),
        ));
    }
    let mut rows: Vec<El> = vec![switch_row(
        "Windows 电源计划",
        "与系统「电源选项」联动，切换后任务栏电池图标同步变化",
        row()
            .gap(6.0)
            .center_y()
            .child(badge(
                s.power_plan.map_or("未知", |p| p.label()).to_string(),
                t.accent,
                t,
            ))
            .child(el().w(0.0).h(1.0)),
        t,
    )];
    rows.push(
        col()
            .w_full()
            .padding(CARD_PAD)
            .gap(8.0)
            .child(row().w_full().gap(6.0).flex_wrap().children(chips)),
    );
    if let Some(draw) = s.battery_draw {
        rows.push(info_row("实时功率", draw.describe(), t));
        if draw.remaining_mwh > 0 {
            rows.push(info_row(
                "电池余量",
                format!("{:.1} Wh", draw.remaining_mwh as f64 / 1000.0),
                t,
            ));
        }
        if draw.voltage_mv > 0 {
            rows.push(info_row(
                "电池电压",
                format!("{:.1} V", draw.voltage_mv as f64 / 1000.0),
                t,
            ));
        }
    } else {
        rows.push(info_row("实时功率", "读取中…".to_string(), t));
    }
    if let Some(health) = s.battery_health.filter(|h| h.is_meaningful()) {
        rows.push(info_row(
            "设计容量",
            format!("{:.1} Wh", f64::from(health.design_mwh) / 1000.0),
            t,
        ));
        rows.push(info_row(
            "当前满充容量",
            format!("{:.1} Wh", f64::from(health.full_mwh) / 1000.0),
            t,
        ));
        rows.push(info_row(
            "电池健康度",
            format!("{}%", health.health_percent()),
            t,
        ));
        if let Some(cycles) = health.cycle_count {
            rows.push(info_row("循环次数", format!("{cycles} 次"), t));
        }
    } else {
        rows.push(info_row(
            "电池报告",
            "点击刷新读取（约 1 秒）".to_string(),
            t,
        ));
    }
    rows.push(
        row()
            .w_full()
            .padding(CARD_PAD)
            .gap(6.0)
            .child(secondary_button(
                "battery-refresh-btn",
                "刷新电池报告",
                t,
                |s: &mut AppState| s.request_battery_health_refresh(),
            )),
    );
    rows.push(battery_refresh_block(s, t));
    rows.push(battery_history_block(s, t));
    rows_card(rows, t)
}

/// 原厂「Battery」页的历史部分：每日使用柱状图 + 满充容量趋势。
/// 数据来自 `powercfg /batteryreport /xml`，点一次读一次。
fn battery_history_block(s: &AppState, t: AppTheme) -> El {
    let Some(history) = &s.battery_history else {
        return col().w_full().gap(6.0).child(divider(t)).child(
            col().w_full().padding(CARD_PAD).gap(6.0).child(
                row()
                    .w_full()
                    .gap(8.0)
                    .center_y()
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(text("电池历史").font(FONT_BODY_STRONG).color(t.text))
                            .child(
                                text("还没有读到历史：点「刷新电池报告」读一次（约 1 秒）。")
                                    .font(FONT_CAPTION)
                                    .color(t.text_muted)
                                    .wrap(),
                            ),
                    )
                    .child(secondary_button(
                        "battery-history-btn",
                        "读取历史",
                        t,
                        |s: &mut AppState| s.request_battery_history(),
                    )),
            ),
        );
    };

    let wh = |mwh: u32| format!("{:.1} Wh", f64::from(mwh) / 1000.0);
    let trend = match history.capacity_trend() {
        Some((oldest, newest)) if oldest != newest => format!(
            "满充容量 {} → {}（{} 天记录，设计 {}）",
            wh(oldest),
            wh(newest),
            history.days.len(),
            wh(history.design_mwh)
        ),
        Some((only, _)) => format!(
            "满充容量 {}（{} 天记录，设计 {}）",
            wh(only),
            history.days.len(),
            wh(history.design_mwh)
        ),
        None => "还没有可比较的满充容量记录".to_string(),
    };

    col().w_full().gap(6.0).child(divider(t)).child(
        col()
            .w_full()
            .padding(CARD_PAD)
            .gap(6.0)
            .child(
                row()
                    .w_full()
                    .gap(8.0)
                    .center_y()
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(text("电池历史").font(FONT_BODY_STRONG).color(t.text))
                            .child(text(trend).font(FONT_CAPTION).color(t.text_muted).wrap()),
                    )
                    .child(secondary_button(
                        "battery-history-btn",
                        "重新读取",
                        t,
                        |s: &mut AppState| s.request_battery_history(),
                    )),
            )
            .child(crate::widgets::battery_days_chart(&history.days, t)),
    )
}

/// 原厂「电池放电诊断（Battery Refresh）」：不是一键生效的功能，
/// 而是一段要用户配合拔电源的流程，所以做成「开始 / 结束 + 已运行时长」。
fn battery_refresh_block(s: &AppState, t: AppTheme) -> El {
    let running = s.battery_refresh_started.is_some();
    let status = match s.battery_refresh_elapsed() {
        Some(seconds) => format!("已运行 {}", crate::state::human_duration(seconds)),
        None => "未开始".to_string(),
    };
    let button = if running {
        secondary_button(
            "battery-refresh-stop",
            "结束诊断",
            t,
            |s: &mut AppState| s.stop_battery_refresh(),
        )
    } else {
        secondary_button(
            "battery-refresh-start",
            "开始放电诊断",
            t,
            |s: &mut AppState| s.start_battery_refresh(),
        )
    };
    let note = if running {
        "请拔掉电源让电量放到 5% 以下，再接回电源充满，然后点「结束诊断」重新读取电池报告。"
    } else {
        "原厂要求至少 24 小时：放空一次再充满，电量计重新标定后健康度才准。"
    };
    col()
        .w_full()
        .gap(6.0)
        .child(divider(t))
        .child(
            col().w_full().padding(CARD_PAD).gap(6.0).child(
                row()
                    .w_full()
                    .gap(8.0)
                    .center_y()
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(
                                text("放电诊断（Battery Refresh）")
                                    .font(FONT_BODY_STRONG)
                                    .color(t.text),
                            )
                            .child(text(status).font(FONT_CAPTION).color(if running {
                                t.accent_text
                            } else {
                                t.text_muted
                            })),
                    )
                    .child(button),
            ),
        )
        .child(
            col().w_full().padding(CARD_PAD).child(
                text(note.to_string())
                    .font(FONT_CAPTION)
                    .color(t.text_muted)
                    .wrap(),
            ),
        )
}

/// Colour temperature, screen-off timer and the Windows dark-mode switch —
/// the OEM panel's「色彩」与「OLED 保养」页里我们做得了的那几项。
fn colour_card(s: &AppState, t: AppTheme) -> El {
    let mut temp_chips: Vec<El> = Vec::with_capacity(TEMP_KEYS.len());
    for (i, kelvin) in TEMPS.iter().copied().enumerate() {
        temp_chips.push(chip(
            TEMP_KEYS[i],
            format!("{kelvin}K"),
            s.color_temp == kelvin,
            t,
            move |s: &mut AppState| s.set_color_temp(kelvin),
        ));
    }
    let mut timeout_chips: Vec<El> = Vec::with_capacity(TIMEOUT_KEYS.len());
    for (i, minutes) in TIMEOUTS.iter().copied().enumerate() {
        timeout_chips.push(chip(
            TIMEOUT_KEYS[i],
            if minutes == 0 {
                "从不".to_string()
            } else {
                format!("{minutes} 分")
            },
            s.monitor_timeout_min == minutes,
            t,
            move |s: &mut AppState| s.set_monitor_timeout_minutes(minutes),
        ));
    }
    let brightness = match s.display_brightness {
        Some(pct) => format!("{pct}%"),
        None => "未知".to_string(),
    };
    rows_card(
        vec![
            storage_row(
                "屏幕亮度".to_string(),
                "直接调内置屏背光，与系统设置里的亮度是同一个值".to_string(),
                stepper(
                    "bright-dec",
                    "bright-inc",
                    brightness,
                    t,
                    |s: &mut AppState| s.step_display_brightness(-1),
                    |s: &mut AppState| s.step_display_brightness(1),
                ),
                t,
            ),
            divider(t),
            col()
                .w_full()
                .padding(CARD_PAD)
                .gap(8.0)
                .child(text("色温").font(FONT_BODY).color(t.text))
                .child(row().w_full().gap(6.0).flex_wrap().children(temp_chips))
                .child(
                    text("6500K 为中性白，数值越低画面越暖，越低越护眼但会偏黄。")
                        .font(FONT_CAPTION)
                        .color(t.text_muted)
                        .wrap(),
                ),
            divider(t),
            col()
                .w_full()
                .padding(CARD_PAD)
                .gap(8.0)
                .child(text("空闲后关闭屏幕").font(FONT_BODY).color(t.text))
                .child(row().w_full().gap(6.0).flex_wrap().children(timeout_chips)),
            switch_row(
                "Windows 深色模式",
                "同时切换应用与系统界面配色，与「个性化」设置联动",
                switch(
                    "system-dark",
                    "Windows 深色模式",
                    s.system_dark.unwrap_or(false),
                    t,
                    |s: &mut AppState| s.toggle_system_dark(),
                ),
                t,
            ),
            divider(t),
            icc_card(s, t),
        ],
        t,
    )
}

/// 原厂「色彩配置文件」：列出系统色彩目录里的 ICC/ICM，一键切到主显示器。
fn icc_card(s: &AppState, t: AppTheme) -> El {
    let current = s.icc_current.clone().unwrap_or_else(|| "未知".to_string());
    // 徽标也走短名：`sRGB Color Space Profile.icm` 全名要 174px，而右徽标只有
    // 152px，字形会压出卡片。芯片和徽标用同一个缩法，读起来也对得上号。
    let current_label = short_profile_name(&current);
    let mut body = col().w_full().gap(8.0).child(
        row()
            .w_full()
            .gap(6.0)
            .center_y()
            .child(
                text("色彩配置文件")
                    .font(FONT_BODY)
                    .color(t.text)
                    .grow(1.0)
                    .min_w(0.0),
            )
            .child(badge(current_label, t.accent, t)),
    );
    if s.icc_profiles.is_empty() {
        body = body.child(
            text("系统色彩目录里没有 ICC/ICM 文件，可先用「颜色管理」导入一份。".to_string())
                .font(FONT_CAPTION)
                .color(t.text_muted)
                .wrap(),
        );
    } else {
        let mut chips: Vec<El> = Vec::new();
        for (i, name) in s.icc_profiles.iter().take(ICC_KEYS.len()).enumerate() {
            let active = s.icc_current.as_deref() == Some(name.as_str());
            chips.push(chip(
                ICC_KEYS[i],
                short_profile_name(name),
                active,
                t,
                move |s: &mut AppState| s.apply_icc(i),
            ));
        }
        body = body.child(row().w_full().gap(6.0).flex_wrap().children(chips));
        body = body.child(row().w_full().gap(6.0).child(secondary_button(
            "icc-refresh-btn",
            "重新扫描",
            t,
            |s: &mut AppState| s.refresh_icc_profiles(),
        )));
        body = body.child(
            text("切换立即写入显示设备；支持色彩管理的应用（如照片、设计软件）会按新配置渲染，桌面整体配色需重新登录才完全跟上。".to_string())
                .font(FONT_CAPTION)
                .color(t.text_muted)
                .wrap(),
        );
    }
    col().w_full().padding(CARD_PAD).gap(8.0).child(body)
}

/// `sRGB Color Space Profile.icm` → `sRGB Color Space Profile`；太长就截断，
/// 免得一个文件名的宽度把整行 chip 撑出卡片。
fn short_profile_name(name: &str) -> String {
    let stem = name.rsplit_once('.').map(|(stem, _)| stem).unwrap_or(name);
    if stem.chars().count() > 18 {
        let head: String = stem.chars().take(17).collect();
        format!("{head}…")
    } else {
        stem.to_string()
    }
}

fn battery_card(s: &AppState, t: AppTheme) -> El {
    let bl = &s.battery_limit;
    let mut presets: Vec<El> = vec![chip(
        BATTERY_KEYS[0],
        "充满",
        !bl.enabled,
        t,
        |s: &mut AppState| s.set_battery_limit_preset(false, s.battery_limit.start_pct, 100),
    )];
    for (i, stop) in [80u8, 90, 100].iter().copied().enumerate() {
        presets.push(chip(
            BATTERY_KEYS[i + 1],
            format!("{stop}%"),
            bl.enabled && bl.stop_pct == stop,
            t,
            move |s: &mut AppState| {
                let start = if stop == 80 {
                    60
                } else {
                    s.battery_limit.start_pct
                };
                s.set_battery_limit_preset(true, start, stop)
            },
        ));
    }
    let mut c = card(t)
        .padding(CARD_PAD)
        .gap(8.0)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(6.0)
                .child(
                    text(if bl.enabled {
                        format!("充电区间 {}%–{}%", bl.start_pct, bl.stop_pct)
                    } else {
                        "未限制充电".to_string()
                    })
                    .font(FONT_BODY_STRONG)
                    .color(t.text),
                )
                .child(el().grow(1.0))
                .child(badge(
                    s.battery_percent
                        .map(|p| format!("{p}%"))
                        .unwrap_or_else(|| "--".to_string()),
                    t.accent,
                    t,
                )),
        )
        .child(row().w_full().gap(6.0).flex_wrap().children(presets));
    if bl.enabled {
        c = c.child(
            row()
                .w_full()
                .center_y()
                .child(text("起始充电阈值").font(FONT_BODY).color(t.text))
                .child(el().grow(1.0))
                .child(stepper(
                    "bat-start-dec",
                    "bat-start-inc",
                    format!("{}%", bl.start_pct),
                    t,
                    |s: &mut AppState| s.adjust_battery_start_pct(-5),
                    |s: &mut AppState| s.adjust_battery_start_pct(5),
                )),
        );
    }
    c
}

fn mux_card(s: &AppState, t: AppTheme) -> El {
    let modes = [
        (GpuMuxMode::IntegratedOnly, MUX_KEYS[0], "集显"),
        (GpuMuxMode::DiscreteOnly, MUX_KEYS[1], "独显"),
        (GpuMuxMode::MsHybrid, MUX_KEYS[2], "混合"),
        (GpuMuxMode::Dynamic, MUX_KEYS[3], "动态"),
    ];
    let mut chips_vec: Vec<El> = Vec::with_capacity(4);
    let selected = s.gpu_mux_pending.or(s.gpu_mux.current);
    for (mode, key, label) in modes {
        let supported = s.gpu_mux.supports(mode);
        if !supported {
            continue;
        }
        chips_vec.push(chip(
            key,
            label,
            selected == Some(mode),
            t,
            move |s: &mut AppState| s.set_gpu_mux(mode),
        ));
    }
    let caution = if s.gpu_mux.supports(GpuMuxMode::IntegratedOnly) {
        "；集显模式在部分机型上会关闭内置屏"
    } else {
        ""
    };
    let hint = match (s.gpu_mux_pending, s.gpu_mux.current) {
        (Some(pending), Some(current)) => format!(
            "已提交「{}」，重启后生效；当前运行在「{}」{}。",
            pending.label(),
            current.label(),
            caution
        ),
        (Some(pending), None) => format!("已提交「{}」，重启后生效{}。", pending.label(), caution),
        (None, Some(current)) => format!(
            "当前运行在「{}」；切换写入 BIOS 变量，重启后生效{}。",
            current.label(),
            caution
        ),
        (None, None) => format!("切换写入 BIOS 变量，重启后生效{}。", caution),
    };
    card(t)
        .padding(CARD_PAD)
        .gap(8.0)
        .child(row().w_full().gap(6.0).flex_wrap().children(chips_vec))
        .child(
            text(hint)
                .font(FONT_CAPTION)
                .color(if s.gpu_mux_pending.is_some() {
                    t.warning
                } else {
                    t.text_muted
                })
                .wrap(),
        )
}

fn capabilities_card(s: &AppState, t: AppTheme) -> El {
    let caps = &s.capabilities;
    let chips = vec![
        cap_chip("背光键盘", caps.has_keyboard_backlight, t),
        cap_chip("RGB", caps.supports_rgb_keyboard, t),
        cap_chip("单键 RGB", caps.supports_per_key_rgb, t),
        cap_chip("风扇控制", caps.supports_fan_control, t),
        cap_chip("风扇偏移", caps.supports_fan_offset, t),
        cap_chip("无风扇机型", !caps.is_fanless, t),
    ];
    card(t)
        .padding(CARD_PAD)
        .gap(6.0)
        .child(row().w_full().gap(6.0).flex_wrap().children(chips))
        .child(
            text(format!(
                "键盘类型 0x{:02X} · {}",
                caps.keyboard_type,
                s.diagnostics.transport.badge_label()
            ))
            .font(FONT_CAPTION)
            .color(t.text_muted),
        )
}

fn settings_view(s: &AppState, t: AppTheme) -> El {
    let mut accent_dots: Vec<El> = Vec::with_capacity(ACCENTS.len());
    for (i, palette) in ACCENTS.iter().enumerate() {
        let color = if s.dark { palette.dark } else { palette.light };
        let active = s.accent_idx == i;
        accent_dots.push(
            el().key(ACCENT_KEYS[i])
                .role("button")
                .label(palette.name)
                .focusable(true)
                .size(22.0, 22.0)
                .radius(11.0)
                .fill(color)
                .border(
                    if active { 2.0 } else { 1.0 },
                    if active { t.text } else { t.border },
                )
                .hover(t.control_hover)
                .press_scale(0.9)
                .motion(Spring::from_motion(0.24, 0.14))
                .on_press(move |s: &mut AppState| {
                    s.accent_idx = i;
                    s.persist_config();
                }),
        );
    }

    let mut startup_rows: Vec<El> = vec![
        switch_row(
            "开机自动启动",
            "登录后静默驻留托盘，不弹出窗口",
            switch(
                "autostart-switch",
                "开机自动启动",
                s.auto_start,
                t,
                |s: &mut AppState| s.toggle_auto_start(),
            ),
            t,
        ),
        switch_row(
            "关闭时隐藏到托盘",
            "关闭按钮只隐藏窗口，热键随时唤回",
            switch(
                "tray-close-switch",
                "关闭时隐藏到托盘",
                s.minimize_to_tray,
                t,
                |s: &mut AppState| {
                    s.minimize_to_tray = !s.minimize_to_tray;
                    s.persist_config();
                },
            ),
            t,
        ),
        switch_row(
            "屏幕提示条（OSD）",
            "换模式、风扇、背光、除尘、电池上限、刷新率、显卡模式时，在屏幕下方弹一条提示",
            switch(
                "osd-switch",
                "屏幕提示条",
                s.osd_enabled,
                t,
                |s: &mut AppState| s.toggle_osd(),
            ),
            t,
        ),
    ];
    if s.oem_installed {
        startup_rows.push(switch_row(
            "原厂服务",
            if s.oem_running {
                "已挂起，EC 通道独占于本工具"
            } else {
                "原厂服务会与本工具争用 EC 通道"
            },
            switch(
                "oem-toggle",
                "原厂服务",
                s.oem_running,
                t,
                |s: &mut AppState| s.toggle_oem_service(),
            ),
            t,
        ));
    }

    col()
        .w_full()
        .gap(8.0)
        .child(section_row("外观", t))
        .child(
            card(t)
                .padding(CARD_PAD)
                .gap(9.0)
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .child(text("主题").font(FONT_BODY).color(t.text))
                        .child(el().grow(1.0))
                        .child(
                            row()
                                .gap(6.0)
                                .child(chip_tx(
                                    "theme-light",
                                    "浅色",
                                    !s.dark,
                                    t,
                                    |s: &mut AppState, tx: &mut Tx| {
                                        s.dark = false;
                                        s.persist_config();
                                        // Mica 材质与窗口边框跟随系统配色，不通知就还是旧色。
                                        tx.set_color_scheme(ColorScheme::Light);
                                    },
                                ))
                                .child(chip_tx(
                                    "theme-dark",
                                    "深色",
                                    s.dark,
                                    t,
                                    |s: &mut AppState, tx: &mut Tx| {
                                        s.dark = true;
                                        s.persist_config();
                                        tx.set_color_scheme(ColorScheme::Dark);
                                    },
                                )),
                        ),
                )
                .child(divider(t))
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .gap(6.0)
                        .child(text("强调色").font(FONT_BODY).color(t.text))
                        .child(el().grow(1.0))
                        .child(row().gap(6.0).children(accent_dots)),
                ),
        )
        .child(section_row("启动与后台", t))
        .child(rows_card(startup_rows, t))
        .child(section_row("全局热键", t))
        .child(hotkey_card(s, t))
        .child(section_row("关于", t))
        .child(
            card(t)
                .padding(CARD_PAD)
                .gap(3.0)
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .gap(8.0)
                        // 名字和版本拆两行：一行写「Clevo Helper 2.0.1」要 119px，
                        // 右侧退出按钮吃掉宽度后只剩 107px，字形会压出卡片。
                        .child(
                            col()
                                .grow(1.0)
                                .min_w(0.0)
                                .gap(1.0)
                                .child(
                                    text("Clevo Helper".to_string())
                                        .font(FONT_BODY_STRONG)
                                        .color(t.text)
                                        .truncate(),
                                )
                                .child(
                                    text(format!("版本 {}", env!("CARGO_PKG_VERSION")))
                                        .font(FONT_CAPTION)
                                        .color(t.text_muted)
                                        .truncate(),
                                ),
                        )
                        .child(secondary_button_tx(
                            "quit-app-btn",
                            "退出程序",
                            t,
                            |s: &mut AppState, tx| {
                                s.quitting = true;
                                tx.quit()
                            },
                        )),
                )
                .child(
                    text("Rust · Rune · EC 直通。退出请用托盘菜单，或关闭托盘常驻后点关闭按钮。")
                        .font(FONT_CAPTION)
                        .color(t.text_muted)
                        .wrap(),
                ),
        )
}

fn hotkey_card(s: &AppState, t: AppTheme) -> El {
    card(t)
        .padding(CARD_PAD)
        .gap(8.0)
        .child(
            row()
                .w_full()
                .center_y()
                .child(
                    row()
                        .gap(6.0)
                        .center_y()
                        .child(icon_command(t.text_muted, 14.0))
                        .child(
                            text(if s.recording_hotkey {
                                "请按下组合键…"
                            } else {
                                "唤起窗口"
                            })
                            .font(FONT_BODY)
                            .color(t.text),
                        ),
                )
                .child(el().grow(1.0))
                .child(badge(s.hotkey.display_label(), t.accent, t)),
        )
        .child(
            row()
                .w_full()
                .gap(6.0)
                .flex_wrap()
                .child(secondary_button(
                    "hotkey-record-btn",
                    if s.recording_hotkey {
                        "取消录制"
                    } else {
                        "录制"
                    },
                    t,
                    |s: &mut AppState| {
                        if s.recording_hotkey {
                            s.cancel_hotkey_recording();
                        } else {
                            s.start_hotkey_recording();
                        }
                    },
                ))
                .child(preset_button("hotkey-preset-cq", "Ctrl+Q", t))
                .child(preset_button("hotkey-preset-cac", "Ctrl+Alt+C", t))
                .child(preset_button("hotkey-preset-f12", "F12", t)),
        )
}

fn preset_button(key: &'static str, label: &'static str, t: AppTheme) -> El {
    let binding = match label {
        "Ctrl+Alt+C" => crate::hotkey::HotkeyBinding::ctrl_alt_c(),
        "F12" => crate::hotkey::HotkeyBinding::f12(),
        _ => crate::hotkey::HotkeyBinding::ctrl_q(),
    };
    secondary_button(key, label, t, move |s: &mut AppState| {
        s.apply_recorded_hotkey(binding.clone())
    })
}

// ────────────────────────────── primitives ──────────────────────────────

fn section_row(title: &str, t: AppTheme) -> El {
    row()
        .w_full()
        // No inset: section titles share the cards' left edge (x = page padding).
        // The fixed height keeps a little air above and below the label.
        .h(22.0)
        .center_y()
        .child(text(title).font(FONT_CAPTION).color(t.text_muted))
}

fn card(t: AppTheme) -> El {
    let (sx, sy, sc) = t.card_shadow();
    col()
        .w_full()
        .radius(8.0)
        .fill(t.surface)
        .border(1.0, t.border)
        .shadow(sx, sy, sc)
        .motion(Spring::smooth(0.4, 0.0))
}

fn rows_card(rows: Vec<El>, t: AppTheme) -> El {
    let mut out: Vec<El> = Vec::with_capacity(rows.len() * 2);
    for (i, r) in rows.into_iter().enumerate() {
        if i > 0 {
            out.push(divider(t));
        }
        out.push(r);
    }
    card(t).children(out)
}

fn divider(t: AppTheme) -> El {
    el().w_full().h(1.0).fill(t.divider)
}

/// Title + optional hint on the left, control on the right.
fn switch_row(title: &str, desc: &str, trailing: El, t: AppTheme) -> El {
    row()
        .w_full()
        .padding(CARD_PAD)
        .gap(10.0)
        .center_y()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text(title).font(FONT_BODY_STRONG).color(t.text).wrap())
                .child(text(desc).font(FONT_CAPTION).color(t.text_muted).wrap()),
        )
        .child(trailing)
}

fn info_row(label: &str, value: String, t: AppTheme) -> El {
    row()
        .w_full()
        .padding(CARD_PAD)
        .gap(10.0)
        .center_y()
        .child(
            text(label)
                .font(FONT_CAPTION)
                .color(t.text_muted)
                .truncate(),
        )
        .child(el().grow(1.0))
        .child(text(value).font(FONT_MONO_VAL).color(t.text).truncate())
}

fn note_card(title: &str, body: &str, t: AppTheme) -> El {
    card(t)
        .padding(CARD_PAD)
        .gap(4.0)
        .fill(t.surface_alt)
        .child(
            // 标题不挂图标：图标会把标题推到正文右侧，同一张卡里出现两条左缘。
            text(title).font(FONT_BODY_STRONG).color(t.text).wrap(),
        )
        .child(text(body).font(FONT_CAPTION).color(t.text_muted).wrap())
}

fn badge(label: impl Into<String>, tint: Color, t: AppTheme) -> El {
    // Badge text sits on a 10–16 % tint of its own colour, so accent/success
    // tints need the darker text token to clear 4.5:1 in the light theme.
    let fg = if same_rgb(tint, t.accent) {
        t.accent_text
    } else if same_rgb(tint, t.success) {
        t.success_text
    } else {
        tint
    };
    row()
        .padding(3.0)
        .gap(3.0)
        .radius(4.0)
        .center_y()
        .fill(tint.alpha(if t.dark { 0.16 } else { 0.1 }))
        .border(1.0, tint.alpha(0.28))
        .child(text(label.into()).font(FONT_CAPTION).color(fg).nowrap())
}

/// Compares two colours ignoring alpha (token identity check for badges).
fn same_rgb(a: Color, b: Color) -> bool {
    (a.r - b.r).abs() < 1e-6 && (a.g - b.g).abs() < 1e-6 && (a.b - b.b).abs() < 1e-6
}

fn cap_chip(label: &str, supported: bool, t: AppTheme) -> El {
    row()
        .padding(8.0)
        .gap(4.0)
        .radius(4.0)
        .center_y()
        .fill(if supported { t.success_soft } else { t.control })
        .border(
            1.0,
            if supported {
                t.success.alpha(0.35)
            } else {
                t.border
            },
        )
        .child(
            text(if supported { "✓" } else { "–" })
                .font(FONT_CAPTION)
                .color(if supported {
                    t.success_text
                } else {
                    t.text_muted
                }),
        )
        .child(
            text(label)
                .font(FONT_CAPTION)
                .color(if supported { t.text } else { t.text_muted }),
        )
}

fn chip(
    key: &'static str,
    label: impl Into<String>,
    active: bool,
    t: AppTheme,
    on_press: impl Fn(&mut AppState) + 'static,
) -> El {
    let value = label.into();
    row()
        .key(key)
        .role("button")
        .label(value.clone())
        .focusable(true)
        .padding(8.0)
        .radius(4.0)
        .center_y()
        .fill(if active { t.accent_soft } else { t.control })
        .border(1.0, if active { t.accent } else { t.border })
        .hover(t.control_hover)
        .press_scale(0.97)
        .motion(Spring::from_motion(0.26, 0.12))
        .on_press(on_press)
        .child(
            text(value)
                .font(if active { FONT_BODY_STRONG } else { FONT_BODY })
                .color(if active { t.accent_text } else { t.text }),
        )
}

fn swatch(key: &'static str, color: RgbColor, active: bool, t: AppTheme) -> El {
    let rgb = Color {
        r: f32::from(color.r) / 255.0,
        g: f32::from(color.g) / 255.0,
        b: f32::from(color.b) / 255.0,
        a: 1.0,
    };
    el().key(key)
        .role("button")
        .label(format!("#{:02X}{:02X}{:02X}", color.r, color.g, color.b))
        .focusable(true)
        .size(26.0, 26.0)
        .radius(4.0)
        .fill(rgb)
        .border(2.0, if active { t.accent } else { t.border })
        .hover(t.control_hover)
        .press_scale(0.92)
        .motion(Spring::from_motion(0.26, 0.14))
        .on_press(move |s: &mut AppState| s.set_kb_color(color))
}

fn chip_tx(
    key: &'static str,
    label: impl Into<String>,
    active: bool,
    t: AppTheme,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let value = label.into();
    row()
        .key(key)
        .role("button")
        .label(value.clone())
        .focusable(true)
        .padding(8.0)
        .radius(4.0)
        .center_y()
        .fill(if active { t.accent_soft } else { t.control })
        .border(1.0, if active { t.accent } else { t.border })
        .hover(t.control_hover)
        .press_scale(0.97)
        .motion(Spring::from_motion(0.26, 0.12))
        .on_press_tx(on_press)
        .child(
            text(value)
                .font(if active { FONT_BODY_STRONG } else { FONT_BODY })
                .color(if active { t.accent_text } else { t.text }),
        )
}

fn switch(
    key: &'static str,
    label: &'static str,
    checked: bool,
    t: AppTheme,
    on_press: impl Fn(&mut AppState) + 'static,
) -> El {
    // Win11 switch metrics: 40x20 track, 12 px thumb with a 4 px inset. The
    // previous 39x19 box fell just under the 20 px minimum hit target.
    let knob = el()
        .size(12.0, 12.0)
        .radius(6.0)
        .fill(if checked { t.on_accent } else { t.text_muted })
        .motion(Spring::from_motion(0.24, 0.16))
        .absolute(if checked { 24.0 } else { 4.0 }, 4.0);
    el().key(key)
        .role("switch")
        .label(label)
        .checked(checked)
        .focusable(true)
        .size(40.0, 20.0)
        .radius(10.0)
        .fill(if checked { t.accent } else { TRANSPARENT })
        .border(1.0, if checked { t.accent } else { t.text_muted })
        .hover(t.nav_hover)
        .press_scale(0.95)
        .motion(Spring::from_motion(0.24, 0.14))
        .on_press(on_press)
        .child(knob)
}

fn stepper(
    key_dec: &'static str,
    key_inc: &'static str,
    value: String,
    t: AppTheme,
    on_dec: impl Fn(&mut AppState) + 'static,
    on_inc: impl Fn(&mut AppState) + 'static,
) -> El {
    row()
        .gap(3.0)
        .center_y()
        .child(step_button(key_dec, "−", t, on_dec))
        .child(
            el().min_w(48.0)
                .center()
                .child(text(value).font(FONT_MONO_VAL).color(t.text)),
        )
        .child(step_button(key_inc, "+", t, on_inc))
}

fn step_button(
    key: &'static str,
    glyph: &'static str,
    t: AppTheme,
    on_press: impl Fn(&mut AppState) + 'static,
) -> El {
    el().key(key)
        .role("button")
        .label(glyph)
        .focusable(true)
        .size(28.0, 24.0)
        .radius(4.0)
        .fill(t.control)
        .border(1.0, t.border)
        .hover(t.control_hover)
        .press_scale(0.94)
        .motion(Spring::from_motion(0.24, 0.12))
        .center()
        .on_press(on_press)
        .child(text(glyph).font(FONT_BODY_STRONG).color(t.text))
}

fn secondary_button(
    key: &'static str,
    label: impl Into<String>,
    t: AppTheme,
    on_press: impl Fn(&mut AppState) + 'static,
) -> El {
    let label = label.into();
    row()
        .key(key)
        .role("button")
        .label(label.clone())
        .focusable(true)
        .padding(8.0)
        .radius(4.0)
        .fill(t.control)
        .border(1.0, t.border_strong)
        .hover(t.control_hover)
        .press_scale(0.97)
        .motion(Spring::from_motion(0.26, 0.12))
        .on_press(on_press)
        .child(text(label).font(FONT_BODY).color(t.text))
}

/// Same look as [`secondary_button`], but the handler also gets the window
/// handle so it can close the app or the window instead of only mutating state.
fn secondary_button_tx(
    key: &'static str,
    label: impl Into<String>,
    t: AppTheme,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let label = label.into();
    row()
        .key(key)
        .role("button")
        .label(label.clone())
        .focusable(true)
        .padding(8.0)
        .radius(4.0)
        .fill(t.control)
        .border(1.0, t.border_strong)
        .hover(t.control_hover)
        .press_scale(0.97)
        .motion(Spring::from_motion(0.26, 0.12))
        .on_press_tx(on_press)
        .child(text(label).font(FONT_BODY).color(t.text))
}

fn danger_button(
    key: &'static str,
    label: impl Into<String>,
    t: AppTheme,
    on_press: impl Fn(&mut AppState) + 'static,
) -> El {
    let label = label.into();
    row()
        .key(key)
        .role("button")
        .label(label.clone())
        .focusable(true)
        .padding(7.0)
        .radius(4.0)
        .fill(t.danger_soft)
        .border(1.0, t.danger.alpha(0.4))
        .hover(t.control_hover)
        .press_scale(0.97)
        .motion(Spring::from_motion(0.26, 0.12))
        .on_press(on_press)
        .child(text(label).font(FONT_BODY_STRONG).color(t.danger))
}

fn mode_hint(mode: PowerMode) -> &'static str {
    match mode {
        PowerMode::Quiet => "低噪优先",
        PowerMode::PowerSaving => "续航优先",
        PowerMode::Performance => "性能优先",
        PowerMode::Entertainment => "均衡",
    }
}

fn rate_key(hz: u32) -> &'static str {
    match hz {
        30 => "hz-30",
        48 => "hz-48",
        60 => "hz-60",
        120 => "hz-120",
        144 => "hz-144",
        165 => "hz-165",
        240 => "hz-240",
        300 => "hz-300",
        _ => "hz-other",
    }
}
