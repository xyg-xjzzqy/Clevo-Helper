//! Segoe-Fluent-style stroked glyphs, drawn as vector paths on a 24x24 grid.
//!
//! This is a small icon library: a few glyphs (battery, wind, ...) are kept
//! ready for callers even when the current screens do not reference them.
#![allow(dead_code)]

use rune::{Color, El, LineCap, Path, Shape, canvas};

fn icon_canvas(shape: Shape, size: f32) -> El {
    canvas(shape.view_box(24.0, 24.0)).size(size, size)
}

/// Brand blue ring-C badge for the integrated top bar.
pub fn brand_badge(size: f32) -> El {
    let mut pts = Vec::with_capacity(28);
    for i in 0..=26 {
        let deg = 38.0 + (284.0 * i as f32 / 26.0);
        let rad = deg.to_radians();
        pts.push([12.0 + rad.cos() * 6.5, 12.0 + rad.sin() * 6.5]);
    }
    let bg_pts: Vec<[f32; 2]> = (0..32)
        .map(|i| {
            let a = i as f32 * std::f32::consts::TAU / 32.0;
            [12.0 + a.cos() * 11.0, 12.0 + a.sin() * 11.0]
        })
        .collect();
    let shape = Shape::new()
        .fill(
            bg_pts,
            Color {
                r: 0.014,
                g: 0.13,
                b: 0.76,
                a: 1.0,
            },
        )
        .stroke(
            pts,
            2.8,
            Color {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 1.0,
            },
        );
    icon_canvas(shape, size)
}

/// Lightning / gauge icon for Performance tab & mode.
pub fn icon_bolt(color: Color, size: f32) -> El {
    let p = Path::new()
        .move_to([13.5, 3.0])
        .line_to([6.0, 13.5])
        .line_to([11.5, 13.5])
        .line_to([10.5, 21.0])
        .line_to([18.0, 10.5])
        .line_to([12.5, 10.5])
        .close();
    icon_canvas(
        Shape::new().stroke_path(&p, 1.9, LineCap::Round, color),
        size,
    )
}

/// Fan / wind blades icon for Cooling tab & Maximum mode.
pub fn icon_fan(color: Color, size: f32) -> El {
    let mut s = Shape::new();
    for k in 0..4 {
        let a = k as f32 * std::f32::consts::FRAC_PI_2;
        let p = Path::new().move_to([12.0, 12.0]).quad_to(
            [12.0 + (a + 0.55).cos() * 8.5, 12.0 + (a + 0.55).sin() * 8.5],
            [12.0 + a.cos() * 9.0, 12.0 + a.sin() * 9.0],
        );
        s = s.stroke_path(&p, 2.0, LineCap::Round, color);
    }
    let hub: Vec<[f32; 2]> = (0..12)
        .map(|i| {
            let a = i as f32 * std::f32::consts::TAU / 12.0;
            [12.0 + a.cos() * 2.2, 12.0 + a.sin() * 2.2]
        })
        .collect();
    icon_canvas(s.fill(hub, color), size)
}

/// Keyboard icon for Lighting tab.
pub fn icon_keyboard(color: Color, size: f32) -> El {
    let frame = Path::new()
        .move_to([3.5, 7.0])
        .line_to([20.5, 7.0])
        .line_to([20.5, 17.5])
        .line_to([3.5, 17.5])
        .close();
    let s = Shape::new()
        .stroke_path(&frame, 1.8, LineCap::Round, color)
        .line([6.5, 10.5], [8.5, 10.5], 1.8, LineCap::Round, color)
        .line([11.0, 10.5], [13.0, 10.5], 1.8, LineCap::Round, color)
        .line([15.5, 10.5], [17.5, 10.5], 1.8, LineCap::Round, color)
        .line([8.0, 14.0], [16.0, 14.0], 1.8, LineCap::Round, color);
    icon_canvas(s, size)
}

/// Laptop / hardware device icon for Devices tab.
pub fn icon_devices(color: Color, size: f32) -> El {
    let screen = Path::new()
        .move_to([5.0, 5.5])
        .line_to([19.0, 5.5])
        .line_to([19.0, 15.5])
        .line_to([5.0, 15.5])
        .close();
    let base = Path::new().move_to([3.0, 18.5]).line_to([21.0, 18.5]);
    let s = Shape::new()
        .stroke_path(&screen, 1.8, LineCap::Round, color)
        .stroke_path(&base, 2.0, LineCap::Round, color);
    icon_canvas(s, size)
}

/// Sliders icon for Settings tab.
pub fn icon_sliders(color: Color, size: f32) -> El {
    let s = Shape::new()
        .line([4.0, 6.0], [20.0, 6.0], 1.8, LineCap::Round, color)
        .line([4.0, 12.0], [20.0, 12.0], 1.8, LineCap::Round, color)
        .line([4.0, 18.0], [20.0, 18.0], 1.8, LineCap::Round, color)
        .line([8.5, 4.2], [8.5, 7.8], 2.2, LineCap::Round, color)
        .line([15.5, 10.2], [15.5, 13.8], 2.2, LineCap::Round, color)
        .line([10.5, 16.2], [10.5, 19.8], 2.2, LineCap::Round, color);
    icon_canvas(s, size)
}

/// Crescent moon icon for Quiet mode / Dark theme / Sleep timer.
pub fn icon_quiet(color: Color, size: f32) -> El {
    let p = Path::new()
        .move_to([16.5, 14.5])
        .quad_to([10.0, 15.5], [9.5, 9.0])
        .quad_to([9.2, 6.2], [11.5, 4.5])
        .quad_to([5.5, 5.5], [5.5, 12.0])
        .quad_to([5.5, 18.5], [12.5, 18.5])
        .quad_to([16.5, 18.5], [18.5, 15.5])
        .close();
    icon_canvas(
        Shape::new().stroke_path(&p, 1.8, LineCap::Round, color),
        size,
    )
}

/// Leaf / eco icon for Power Saving mode.
pub fn icon_leaf(color: Color, size: f32) -> El {
    let p = Path::new()
        .move_to([6.0, 18.0])
        .quad_to([6.0, 6.5], [18.5, 5.5])
        .quad_to([17.5, 18.0], [6.0, 18.0])
        .close();
    let s = Shape::new()
        .stroke_path(&p, 1.8, LineCap::Round, color)
        .line([5.0, 19.0], [13.5, 10.5], 1.6, LineCap::Round, color);
    icon_canvas(s, size)
}

/// Balanced pulse icon for Entertainment mode & Auto fan.
pub fn icon_balance(color: Color, size: f32) -> El {
    let s = Shape::new()
        .line([12.0, 4.0], [12.0, 20.0], 1.8, LineCap::Round, color)
        .line([4.0, 12.0], [20.0, 12.0], 1.8, LineCap::Round, color)
        .line([6.8, 6.8], [17.2, 17.2], 1.6, LineCap::Round, color)
        .line([17.2, 6.8], [6.8, 17.2], 1.6, LineCap::Round, color);
    icon_canvas(s, size)
}

/// Gentle wind waves for Silent / Noiseless fan.
pub fn icon_wind(color: Color, size: f32) -> El {
    let p1 = Path::new()
        .move_to([4.0, 9.0])
        .line_to([15.5, 9.0])
        .quad_to([19.0, 9.0], [18.5, 6.2]);
    let p2 = Path::new()
        .move_to([4.0, 13.0])
        .line_to([18.0, 13.0])
        .quad_to([20.5, 13.0], [20.0, 15.8]);
    let s = Shape::new()
        .stroke_path(&p1, 1.8, LineCap::Round, color)
        .stroke_path(&p2, 1.8, LineCap::Round, color)
        .line([4.0, 17.0], [12.5, 17.0], 1.8, LineCap::Round, color);
    icon_canvas(s, size)
}

/// Sun icon for Light theme & Keyboard brightness.
pub fn icon_sun(color: Color, size: f32) -> El {
    let ring: Vec<[f32; 2]> = (0..18)
        .map(|i| {
            let a = i as f32 * std::f32::consts::TAU / 17.0;
            [12.0 + a.cos() * 4.2, 12.0 + a.sin() * 4.2]
        })
        .collect();
    let mut s = Shape::new().stroke(ring, 1.8, color);
    for k in 0..8 {
        let a = k as f32 * std::f32::consts::FRAC_PI_4;
        s = s.line(
            [12.0 + a.cos() * 7.0, 12.0 + a.sin() * 7.0],
            [12.0 + a.cos() * 9.2, 12.0 + a.sin() * 9.2],
            1.8,
            LineCap::Round,
            color,
        );
    }
    icon_canvas(s, size)
}

/// Anti-dust circular reverse sweep icon.
pub fn icon_anti_dust(color: Color, size: f32) -> El {
    let mut arc = Vec::with_capacity(20);
    for i in 0..=18 {
        let deg = -30.0 + (290.0 * i as f32 / 18.0);
        let rad = deg.to_radians();
        arc.push([12.0 + rad.cos() * 7.5, 12.0 + rad.sin() * 7.5]);
    }
    let s = Shape::new()
        .stroke(arc, 1.9, color)
        .line([17.5, 5.0], [18.5, 8.8], 1.9, LineCap::Round, color)
        .line([14.8, 8.5], [18.5, 8.8], 1.9, LineCap::Round, color);
    icon_canvas(s, size)
}

/// Touchpad icon (rectangle with lower button divider).
pub fn icon_touchpad(color: Color, size: f32) -> El {
    let outer = Path::new()
        .move_to([3.5, 5.5])
        .line_to([20.5, 5.5])
        .line_to([20.5, 18.5])
        .line_to([3.5, 18.5])
        .close();
    let s = Shape::new()
        .stroke_path(&outer, 1.8, LineCap::Round, color)
        .line([3.5, 14.0], [20.5, 14.0], 1.5, LineCap::Round, color)
        .line([12.0, 14.0], [12.0, 18.5], 1.5, LineCap::Round, color);
    icon_canvas(s, size)
}

/// Battery conservation icon (battery outline + inner bar).
pub fn icon_battery(color: Color, size: f32) -> El {
    let body = Path::new()
        .move_to([3.5, 7.5])
        .line_to([18.5, 7.5])
        .line_to([18.5, 16.5])
        .line_to([3.5, 16.5])
        .close();
    let s = Shape::new()
        .stroke_path(&body, 1.8, LineCap::Round, color)
        .line([20.5, 10.2], [20.5, 13.8], 2.2, LineCap::Round, color)
        .line([6.5, 12.0], [14.0, 12.0], 2.6, LineCap::Round, color);
    icon_canvas(s, size)
}

/// GPU / Chip icon for MUX switch.
pub fn icon_chip(color: Color, size: f32) -> El {
    let box_p = Path::new()
        .move_to([6.5, 6.5])
        .line_to([17.5, 6.5])
        .line_to([17.5, 17.5])
        .line_to([6.5, 17.5])
        .close();
    let inner = Path::new()
        .move_to([10.0, 10.0])
        .line_to([14.0, 10.0])
        .line_to([14.0, 14.0])
        .line_to([10.0, 14.0])
        .close();
    let s = Shape::new()
        .stroke_path(&box_p, 1.8, LineCap::Round, color)
        .stroke_path(&inner, 1.6, LineCap::Round, color)
        .line([9.5, 3.8], [9.5, 6.5], 1.6, LineCap::Round, color)
        .line([14.5, 3.8], [14.5, 6.5], 1.6, LineCap::Round, color)
        .line([9.5, 17.5], [9.5, 20.2], 1.6, LineCap::Round, color)
        .line([14.5, 17.5], [14.5, 20.2], 1.6, LineCap::Round, color)
        .line([3.8, 9.5], [6.5, 9.5], 1.6, LineCap::Round, color)
        .line([3.8, 14.5], [6.5, 14.5], 1.6, LineCap::Round, color)
        .line([17.5, 9.5], [20.2, 9.5], 1.6, LineCap::Round, color)
        .line([17.5, 14.5], [20.2, 14.5], 1.6, LineCap::Round, color);
    icon_canvas(s, size)
}

/// Padlock icon for Fn Lock / Win Disable.
pub fn icon_lock(color: Color, size: f32) -> El {
    let body = Path::new()
        .move_to([5.5, 11.0])
        .line_to([18.5, 11.0])
        .line_to([18.5, 19.5])
        .line_to([5.5, 19.5])
        .close();
    let shackle = Path::new()
        .move_to([8.5, 11.0])
        .line_to([8.5, 8.0])
        .quad_to([12.0, 4.5], [15.5, 8.0])
        .line_to([15.5, 11.0]);
    let s = Shape::new()
        .stroke_path(&body, 1.8, LineCap::Round, color)
        .stroke_path(&shackle, 1.8, LineCap::Round, color);
    icon_canvas(s, size)
}

/// Power / Quit icon.
pub fn icon_power(color: Color, size: f32) -> El {
    let mut arc = Vec::with_capacity(20);
    for i in 0..=18 {
        let deg = -55.0 + (290.0 * i as f32 / 18.0);
        let rad = deg.to_radians();
        arc.push([12.0 + rad.cos() * 7.2, 12.5 + rad.sin() * 7.2]);
    }
    let s = Shape::new().stroke(arc, 1.9, color).line(
        [12.0, 4.0],
        [12.0, 11.5],
        2.0,
        LineCap::Round,
        color,
    );
    icon_canvas(s, size)
}

/// Hotkey / Command badge icon.
pub fn icon_command(color: Color, size: f32) -> El {
    let frame = Path::new()
        .move_to([8.5, 8.5])
        .line_to([15.5, 8.5])
        .line_to([15.5, 15.5])
        .line_to([8.5, 15.5])
        .close();
    let tl = Path::new()
        .move_to([8.5, 8.5])
        .line_to([5.5, 8.5])
        .line_to([5.5, 5.5])
        .line_to([8.5, 5.5])
        .close();
    let tr = Path::new()
        .move_to([15.5, 8.5])
        .line_to([18.5, 8.5])
        .line_to([18.5, 5.5])
        .line_to([15.5, 5.5])
        .close();
    let bl = Path::new()
        .move_to([8.5, 15.5])
        .line_to([5.5, 15.5])
        .line_to([5.5, 18.5])
        .line_to([8.5, 18.5])
        .close();
    let br = Path::new()
        .move_to([15.5, 15.5])
        .line_to([18.5, 15.5])
        .line_to([18.5, 18.5])
        .line_to([15.5, 18.5])
        .close();
    let s = Shape::new()
        .stroke_path(&frame, 1.6, LineCap::Round, color)
        .stroke_path(&tl, 1.6, LineCap::Round, color)
        .stroke_path(&tr, 1.6, LineCap::Round, color)
        .stroke_path(&bl, 1.6, LineCap::Round, color)
        .stroke_path(&br, 1.6, LineCap::Round, color);
    icon_canvas(s, size)
}

/// Shield icon for Emergency Thermal Protection.
pub fn icon_shield(color: Color, size: f32) -> El {
    let p = Path::new()
        .move_to([12.0, 3.8])
        .line_to([19.0, 6.5])
        .line_to([19.0, 12.0])
        .quad_to([18.5, 17.5], [12.0, 20.5])
        .quad_to([5.5, 17.5], [5.0, 12.0])
        .line_to([5.0, 6.5])
        .close();
    icon_canvas(
        Shape::new().stroke_path(&p, 1.8, LineCap::Round, color),
        size,
    )
}

/// Palette icon for Appearance / RGB colors.
pub fn icon_palette(color: Color, size: f32) -> El {
    let ring: Vec<[f32; 2]> = (0..22)
        .map(|i| {
            let a = i as f32 * std::f32::consts::TAU / 21.0;
            [12.0 + a.cos() * 8.2, 12.0 + a.sin() * 8.2]
        })
        .collect();
    let dot = |cx: f32, cy: f32| -> Vec<[f32; 2]> {
        (0..10)
            .map(|i| {
                let a = i as f32 * std::f32::consts::TAU / 10.0;
                [cx + a.cos() * 1.5, cy + a.sin() * 1.5]
            })
            .collect()
    };
    let s = Shape::new()
        .stroke(ring, 1.8, color)
        .fill(dot(9.0, 9.0), color)
        .fill(dot(15.0, 9.0), color)
        .fill(dot(8.5, 14.5), color)
        .fill(dot(15.0, 14.8), color);
    icon_canvas(s, size)
}

/// Tray / Window minimize icon.
pub fn icon_tray(color: Color, size: f32) -> El {
    let box_p = Path::new()
        .move_to([4.0, 5.0])
        .line_to([20.0, 5.0])
        .line_to([20.0, 19.0])
        .line_to([4.0, 19.0])
        .close();
    let s = Shape::new()
        .stroke_path(&box_p, 1.8, LineCap::Round, color)
        .line([4.0, 14.0], [20.0, 14.0], 1.6, LineCap::Round, color)
        .line([12.0, 8.0], [12.0, 12.0], 1.8, LineCap::Round, color)
        .line([9.8, 10.2], [12.0, 12.2], 1.8, LineCap::Round, color)
        .line([14.2, 10.2], [12.0, 12.2], 1.8, LineCap::Round, color);
    icon_canvas(s, size)
}

/// Speedometer dial — overview / live telemetry.
pub fn icon_gauge(color: Color, size: f32) -> El {
    let mut dial = Vec::with_capacity(23);
    for i in 0..=22 {
        let deg = 145.0 + (250.0 * i as f32 / 22.0);
        let rad = deg.to_radians();
        dial.push([12.0 + rad.cos() * 8.4, 12.0 + rad.sin() * 8.4]);
    }
    let mut hub = Vec::with_capacity(10);
    for i in 0..10 {
        let a = i as f32 * std::f32::consts::TAU / 10.0;
        hub.push([12.0 + a.cos() * 1.5, 12.0 + a.sin() * 1.5]);
    }
    let s = Shape::new()
        .stroke(dial, 1.8, color)
        .line([12.0, 12.0], [16.2, 8.6], 1.8, LineCap::Round, color)
        .fill(hub, color);
    icon_canvas(s, size)
}

/// Monitor panel — display / refresh rate section.
pub fn icon_monitor(color: Color, size: f32) -> El {
    let mut frame = Path::new().move_to([3.0, 5.0]);
    frame = frame
        .line_to([21.0, 5.0])
        .line_to([21.0, 16.0])
        .line_to([3.0, 16.0])
        .close();
    let s = Shape::new()
        .stroke_path(&frame, 1.8, LineCap::Round, color)
        .line([12.0, 16.0], [12.0, 19.5], 1.8, LineCap::Round, color)
        .line([8.5, 19.5], [15.5, 19.5], 1.8, LineCap::Round, color);
    icon_canvas(s, size)
}

/// Caption-bar minimise glyph: one horizontal stroke.
pub fn icon_minimize(color: Color, size: f32) -> El {
    let s = Shape::new().line([6.0, 12.0], [18.0, 12.0], 1.8, LineCap::Round, color);
    icon_canvas(s, size)
}

/// Caption-bar close glyph: a diagonal cross.
pub fn icon_close(color: Color, size: f32) -> El {
    let s = Shape::new()
        .line([6.5, 6.5], [17.5, 17.5], 1.8, LineCap::Round, color)
        .line([17.5, 6.5], [6.5, 17.5], 1.8, LineCap::Round, color);
    icon_canvas(s, size)
}

/// Small chevron used by compact "more" affordances.
pub fn icon_chevron(color: Color, size: f32) -> El {
    let p = Path::new()
        .move_to([8.0, 10.0])
        .line_to([12.0, 14.0])
        .line_to([16.0, 10.0]);
    let s = Shape::new().stroke_path(&p, 1.8, LineCap::Round, color);
    icon_canvas(s, size)
}
