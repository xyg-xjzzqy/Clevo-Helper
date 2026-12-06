//! Data visualisation widgets: fan curve, temperature trend, keyboard preview.
//!
//! All three return a self-contained Fluent card so pages only have to place
//! them; they share the theme tokens with the rest of the shell.

use crate::theme::{AppTheme, FONT_CAPTION, FONT_CARD_TITLE, FONT_MONO_VAL};
use clevo_core::RgbColor;
use rune::tok::motion;
use rune::{Color, El, LineCap, Shape, canvas, col, el, row, text};

fn panel(t: AppTheme) -> El {
    let (sx, sy, sc) = t.card_shadow();
    col()
        .w_full()
        .radius(8.0)
        .fill(t.surface)
        .border(1.0, t.border)
        .shadow(sx, sy, sc)
        .motion(motion::CALM)
}

fn legend_chip(label: &str, dot_color: Color, t: AppTheme) -> El {
    row()
        .gap(5.0)
        .center_y()
        .child(el().size(10.0, 3.0).radius(1.5).fill(dot_color))
        .child(text(label).font(FONT_CAPTION).color(t.text_muted))
}

/// Editable fan curve: the OEM's draggable points, drawn from the panel's own
/// curve so what you see is what the tick thread applies.
///
/// Dragging reads pointer coordinates in element points (`Drag::x/y/w`), so the
/// hit test scales with the real width instead of assuming the design width.
pub fn fan_curve_canvas(
    points: &[(u8, u8)],
    live_temp: Option<u8>,
    live_duty: Option<u8>,
    t: AppTheme,
) -> El {
    let w = 340.0_f32;
    let h = 146.0_f32;
    let mut shape = Shape::new().view_box(w, h);

    // Grid: 25% duty rows, 20°C columns.
    for step in 0..=4 {
        let y = h * step as f32 / 4.0;
        shape = shape.line([0.0, y], [w, y], 1.0, LineCap::Butt, t.divider);
    }
    for step in 0..=4 {
        let x = w * step as f32 / 4.0;
        shape = shape.line([x, 0.0], [x, h], 1.0, LineCap::Butt, t.divider);
    }

    let sorted: Vec<(u8, u8)> = clevo_core::normalize_fan_curve(points);
    let to_x = |temp: u8| (f32::from(temp.clamp(20, 100)) - 20.0) / 80.0 * w;
    let to_y = |duty: u8| h - f32::from(duty.min(100)) / 100.0 * h;

    // Filled area under the curve, then the curve itself.
    if let (Some(first), Some(last)) = (sorted.first(), sorted.last()) {
        let mut area = vec![[to_x(first.0), h]];
        for &(temp, duty) in &sorted {
            area.push([to_x(temp), to_y(duty)]);
        }
        area.push([to_x(last.0), h]);
        shape = shape.fill(area, t.accent.alpha(0.10));
    }
    let line: Vec<[f32; 2]> = sorted
        .iter()
        .map(|&(temp, duty)| [to_x(temp), to_y(duty)])
        .collect();
    if line.len() >= 2 {
        shape = shape.stroke(line, 2.2, t.accent);
    }

    // Live markers: where the panel is right now against what it wants.
    if let Some(duty) = live_duty {
        let y = to_y(duty);
        shape = shape.line([0.0, y], [w, y], 1.0, LineCap::Butt, t.accent.alpha(0.45));
    }
    if let Some(temp) = live_temp {
        let x = to_x(temp);
        shape = shape.line([x, 0.0], [x, h], 1.0, LineCap::Butt, t.warning.alpha(0.55));
    }

    // Grips last so they sit on top of the curve.
    for &(temp, duty) in &sorted {
        let (x, y) = (to_x(temp), to_y(duty));
        shape = shape
            .rounded_rect([x - 4.5, y - 4.5, 9.0, 9.0], 4.5, t.surface)
            .rounded_rect([x - 3.0, y - 3.0, 6.0, 6.0], 3.0, t.accent);
    }

    canvas(shape).key("fan-curve-canvas").w_full().h(h).on_drag(
        move |s: &mut crate::state::AppState, d: &mut rune::Drag, _tx: &mut rune::Tx| {
            let width = d.w.max(1.0);
            let to_temp = |x: f32| (20.0 + (x / width).clamp(0.0, 1.0) * 80.0).round() as u8;
            let to_duty = |y: f32| ((1.0 - (y / h).clamp(0.0, 1.0)) * 100.0).round() as u8;
            match d.phase {
                rune::Phase::Down => {
                    let mut best: Option<(f32, usize)> = None;
                    for (index, &(temp, _)) in s.fan_curve.iter().enumerate() {
                        let px = (f32::from(temp.clamp(20, 100)) - 20.0) / 80.0 * width;
                        let distance = (px - d.x).abs();
                        if best.is_none_or(|(seen, _)| distance < seen) {
                            best = Some((distance, index));
                        }
                    }
                    s.fan_curve_grab = best
                        .filter(|(distance, _)| *distance <= 26.0)
                        .map(|(_, i)| i);
                    if let Some(index) = s.fan_curve_grab {
                        s.drag_fan_point(index, to_temp(d.x), to_duty(d.y));
                    }
                }
                rune::Phase::Move => {
                    if let Some(index) = s.fan_curve_grab {
                        s.drag_fan_point(index, to_temp(d.x), to_duty(d.y));
                    }
                }
                rune::Phase::Up => s.end_fan_curve_drag(),
            }
        },
    )
}
/// Rolling CPU / GPU temperature history (1 Hz samples, up to 45 points).
pub fn temp_trend_chart(history: &[(u8, u8)], t: AppTheme) -> El {
    let w = 340.0_f32;
    let h = 118.0_f32;
    let pad_l = 10.0_f32;
    let pad_r = 10.0_f32;
    let pad_t = 8.0_f32;
    let pad_b = 6.0_f32;
    let pw = w - pad_l - pad_r;
    let ph = h - pad_t - pad_b;

    let mut shape = Shape::new().view_box(w, h);
    for frac in [0.0_f32, 0.5, 1.0] {
        let y = pad_t + frac * ph;
        shape = shape.line([pad_l, y], [w - pad_r, y], 1.0, LineCap::Butt, t.divider);
    }

    let n = history.len().max(2);
    let map_y = |temp: u8| -> f32 {
        let ny = ((f32::from(temp) - 30.0) / 70.0).clamp(0.0, 1.0);
        pad_t + (1.0 - ny) * ph
    };
    let map_x = |i: usize| -> f32 { pad_l + (i as f32 / (n - 1) as f32) * pw };

    let cpu_pts: Vec<[f32; 2]> = history
        .iter()
        .enumerate()
        .map(|(i, &(cpu, _))| [map_x(i), map_y(cpu)])
        .collect();

    if cpu_pts.len() >= 2 {
        let mut area = cpu_pts.clone();
        area.push([pad_l + pw, pad_t + ph]);
        area.push([pad_l, pad_t + ph]);
        shape = shape
            .fill(area, t.accent.alpha(0.10))
            .stroke(cpu_pts, 1.8, t.accent);
    }

    let gpu_pts: Vec<[f32; 2]> = history
        .iter()
        .enumerate()
        .map(|(i, &(_, gpu))| [map_x(i), map_y(gpu.max(30))])
        .collect();

    if gpu_pts.len() >= 2 && history.iter().any(|&(_, g)| g > 0) {
        shape = shape.stroke(gpu_pts, 1.6, t.success);
    }

    let latest = history.last().copied().unwrap_or((0, 0));

    panel(t)
        .padding(12.0)
        .gap(8.0)
        .child(
            row()
                .w_full()
                .center_y()
                .child(text("温度趋势").font(FONT_CARD_TITLE).color(t.text))
                .child(el().grow(1.0))
                .child(
                    row()
                        .gap(12.0)
                        .center_y()
                        .child(legend_chip(&format!("CPU {}°C", latest.0), t.accent, t))
                        .child(legend_chip(
                            &if latest.1 > 0 {
                                format!("GPU {}°C", latest.1)
                            } else {
                                "GPU 休眠".to_string()
                            },
                            t.success,
                            t,
                        )),
                ),
        )
        .child(canvas(shape).w_full().h(h))
}

/// Flat Fluent keycap silhouette tinted by the active backlight colour.
pub fn keyboard_preview(powered: bool, brightness: u8, color: RgbColor, t: AppTheme) -> El {
    let lit = powered && brightness > 0;
    let strength = if lit {
        0.10 + (f32::from(brightness.min(4)) / 4.0) * 0.34
    } else {
        0.0
    };
    let tint = Color {
        r: f32::from(color.r) / 255.0,
        g: f32::from(color.g) / 255.0,
        b: f32::from(color.b) / 255.0,
        a: strength,
    };
    let deck = if lit { tint } else { t.surface_alt };
    let cap = if lit {
        Color {
            a: 0.86,
            ..Color::WHITE
        }
    } else {
        t.control
    };
    let edge = if lit {
        Color {
            r: f32::from(color.r) / 255.0,
            g: f32::from(color.g) / 255.0,
            b: f32::from(color.b) / 255.0,
            a: (strength + 0.3).min(1.0),
        }
    } else {
        t.border_strong
    };

    let key_row = |counts: &[f32]| {
        let mut r = row().w_full().gap(4.0);
        for &grow in counts {
            r = r.child(el().grow(grow).h(9.0).radius(2.0).fill(cap));
        }
        r
    };

    col()
        .w_full()
        .gap(10.0)
        .child(
            col()
                .w_full()
                .padding(10.0)
                .gap(5.0)
                .radius(6.0)
                .fill(deck)
                .border(1.0, edge)
                .motion(motion::CALM)
                .child(key_row(&[1.0; 14]))
                .child(key_row(&[
                    1.4, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.6,
                ]))
                .child(key_row(&[
                    1.8, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 2.2,
                ]))
                .child(key_row(&[1.2, 1.2, 1.2, 5.2, 1.2, 1.2, 1.2, 1.2])),
        )
        .child(
            row()
                .w_full()
                .center_y()
                .child(
                    text(if lit {
                        "键盘已点亮"
                    } else {
                        "键盘背光关闭"
                    })
                    .font(FONT_CAPTION)
                    .color(t.text_muted),
                )
                .child(el().grow(1.0))
                .child(
                    text(format!("亮度 {brightness}/4"))
                        .font(FONT_MONO_VAL)
                        // 未点亮时这行仍是信息（数值可读），不能用 disabled 灰。
                        .color(if lit { t.accent_text } else { t.text_muted }),
                ),
        )
}

/// 电池历史：每天一根堆叠柱（下=用电池，上=插电），按总时长归一。
///
/// `days` 是「最新在前」的列表；这里反着画，左边最旧、右边最新，和报告一致。
pub fn battery_days_chart(days: &[clevo_core::BatteryDay], t: AppTheme) -> El {
    let w = 340.0_f32;
    let h = 96.0_f32;
    let pad_l = 6.0_f32;
    let pad_r = 6.0_f32;
    let pad_t = 6.0_f32;
    let pad_b = 6.0_f32;
    let pw = w - pad_l - pad_r;
    let ph = h - pad_t - pad_b;

    let shown: Vec<&clevo_core::BatteryDay> = days.iter().take(14).rev().collect();
    let max_total = shown
        .iter()
        .map(|d| d.on_battery_minutes.saturating_add(d.plugged_minutes))
        .max()
        .unwrap_or(0)
        .max(60);

    let mut shape = Shape::new().view_box(w, h);
    shape = shape.line(
        [pad_l, pad_t + ph],
        [w - pad_r, pad_t + ph],
        1.0,
        LineCap::Butt,
        t.divider,
    );

    let slot = pw / shown.len().max(1) as f32;
    let bar_w = (slot * 0.58).clamp(4.0, 18.0);
    for (i, day) in shown.iter().enumerate() {
        let cx = pad_l + slot * (i as f32 + 0.5);
        let x = cx - bar_w / 2.0;
        let total = day.on_battery_minutes.saturating_add(day.plugged_minutes);
        if total == 0 {
            continue;
        }
        let full_h = ph * (total as f32 / max_total as f32);
        let battery_h = ph * (day.on_battery_minutes as f32 / max_total as f32);
        let plugged_h = full_h - battery_h;
        let base = pad_t + ph;
        if battery_h > 0.5 {
            shape = shape.rounded_rect(
                [x, base - battery_h, bar_w, battery_h],
                1.5,
                t.accent.alpha(0.85),
            );
        }
        if plugged_h > 0.5 {
            shape = shape.rounded_rect(
                [x, base - full_h, bar_w, plugged_h],
                1.5,
                t.accent.alpha(0.28),
            );
        }
    }

    let oldest = shown.first().map(|d| d.date.clone()).unwrap_or_default();
    let newest = shown.last().map(|d| d.date.clone()).unwrap_or_default();

    panel(t)
        .padding(12.0)
        .gap(6.0)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(
                    text("每日使用")
                        .font(FONT_CARD_TITLE)
                        .color(t.text)
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(legend_chip("插电", t.accent.alpha(0.28), t))
                .child(legend_chip("用电池", t.accent, t)),
        )
        .child(canvas(shape).w_full().h(h))
        .child(
            row()
                .w_full()
                .center_y()
                .child(text(oldest).font(FONT_CAPTION).color(t.text_muted))
                .child(el().grow(1.0))
                .child(text(newest).font(FONT_CAPTION).color(t.text_muted)),
        )
}
