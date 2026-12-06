//! Fluent (Windows 11) design tokens.
//!
//! The control panel follows the same visual language as the Windows 11
//! Settings app: a single flat surface, Mica-tinted background, white / #2B2B2B
//! cards with a 1px hairline border, 8px corner radius and Segoe UI Variable
//! typography. No gradients, no specular highlights, no liquid glass.
//!
//! Colours are authored as the 8-bit sRGB values that Windows publishes and are
//! converted to the linear working space the renderer expects by [`sc`].

use rune::Color;
use rune::tok::{Family, TextStyle};

/// 8-bit sRGB components to a linear-space colour (alpha = 1).
const fn sc(r: u8, g: u8, b: u8) -> Color {
    Color {
        r: SRGB_TO_LIN[r as usize],
        g: SRGB_TO_LIN[g as usize],
        b: SRGB_TO_LIN[b as usize],
        a: 1.0,
    }
}

/// 8-bit sRGB components plus an alpha channel.
const fn sca(r: u8, g: u8, b: u8, a: f32) -> Color {
    Color {
        r: SRGB_TO_LIN[r as usize],
        g: SRGB_TO_LIN[g as usize],
        b: SRGB_TO_LIN[b as usize],
        a,
    }
}

/// Opaque black expressed in the linear space (used for tint alphas).
const BLACK: Color = Color {
    r: 0.0,
    g: 0.0,
    b: 0.0,
    a: 1.0,
};

/// Opaque white expressed in the linear space (used for tint alphas).
const WHITE: Color = Color {
    r: 1.0,
    g: 1.0,
    b: 1.0,
    a: 1.0,
};

const UI_FONT: Family = Family::Named("Segoe UI Variable Text, Microsoft YaHei UI, Segoe UI");
const DISPLAY_FONT: Family = Family::Named("Segoe UI Variable Display, Microsoft YaHei UI, Segoe UI");

/// 28px page headline, like Settings' "Home" title.
#[allow(dead_code)] // Token kept for full-size surfaces; the compact panel skips it.
pub const FONT_PAGE_TITLE: TextStyle = TextStyle::new(26.0, 600.0).family(DISPLAY_FONT);
/// 18px section headline.
#[allow(dead_code)] // Token kept for full-size surfaces; the compact panel skips it.
pub const FONT_SECTION_TITLE: TextStyle = TextStyle::new(16.0, 600.0).family(UI_FONT);
/// 14px card / row title.
pub const FONT_CARD_TITLE: TextStyle = TextStyle::new(14.0, 600.0).family(UI_FONT);
pub const FONT_BODY: TextStyle = TextStyle::new(13.0, 400.0).family(UI_FONT);
pub const FONT_BODY_STRONG: TextStyle = TextStyle::new(13.0, 600.0).family(UI_FONT);
pub const FONT_CAPTION: TextStyle = TextStyle::new(12.0, 400.0).family(UI_FONT);
/// Big telemetry number (temperature, RPM).
pub const FONT_METRIC: TextStyle = TextStyle::new(22.0, 600.0)
    .family(DISPLAY_FONT)
    .features("tnum");
pub const FONT_MONO_VAL: TextStyle = TextStyle::new(12.0, 600.0)
    .family(UI_FONT)
    .features("tnum");

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AccentPalette {
    pub name: &'static str,
    pub light: Color,
    pub dark: Color,
}

/// Windows 11 accent palette (light / dark variants).
pub const ACCENTS: [AccentPalette; 6] = [
    AccentPalette {
        name: "系统蓝",
        light: sc(0x00, 0x67, 0xC0),
        dark: sc(0x60, 0xCD, 0xFF),
    },
    AccentPalette {
        name: "石板灰",
        light: sc(0x5F, 0x67, 0x70),
        dark: sc(0xB3, 0xBA, 0xC3),
    },
    AccentPalette {
        name: "青碧",
        light: sc(0x03, 0x83, 0x87),
        dark: sc(0x40, 0xBD, 0xCB),
    },
    AccentPalette {
        name: "紫罗兰",
        light: sc(0x87, 0x64, 0xB8),
        dark: sc(0xB3, 0x96, 0xE8),
    },
    AccentPalette {
        name: "日落橙",
        light: sc(0xCA, 0x50, 0x10),
        dark: sc(0xF0, 0xA9, 0x4B),
    },
    AccentPalette {
        name: "森绿",
        light: sc(0x10, 0x7C, 0x10),
        dark: sc(0x6C, 0xCB, 0x5F),
    },
];

#[derive(Debug, Clone, Copy)]
pub struct AppTheme {
    pub dark: bool,
    /// Window background (Mica-tinted page surface).
    pub bg: Color,
    /// Card background.
    pub surface: Color,
    /// Secondary card / inset background.
    pub surface_alt: Color,
    /// Input / control fill (dropdowns, steppers, segmented pills).
    pub control: Color,
    pub control_hover: Color,
    /// Navigation list: hover and selected fills.
    pub nav_hover: Color,
    /// Selected-item fill for list-style navigation.
    #[allow(dead_code)] // The compact tab strip paints its own pill instead.
    pub nav_selected: Color,
    /// Hairline border (cards, controls).
    pub border: Color,
    pub border_strong: Color,
    pub divider: Color,
    /// Progress track fill.
    pub track: Color,
    pub text: Color,
    pub text_muted: Color,
    /// Disabled-label grey. Kept as a token for future genuinely-disabled
    /// controls: it fails contrast by design, so informative text uses
    /// `text_muted` instead (the strict audit flags any misuse).
    #[allow(dead_code)]
    pub text_disabled: Color,
    pub accent: Color,
    /// Hover tint for accent-filled buttons.
    #[allow(dead_code)] // Accent fills are flat in the compact panel.
    pub accent_hover: Color,
    pub accent_soft: Color,
    /// Accent colour tuned for text on `accent_soft` fills: the fill accent
    /// (#0067C0) only reaches 4.44:1 on the 10 % tint, just under WCAG AA, so
    /// labels use this slightly darker variant while fills keep `accent`.
    pub accent_text: Color,
    pub on_accent: Color,

    pub danger: Color,
    pub danger_soft: Color,
    pub warning: Color,
    pub success: Color,
    /// Success colour tuned for text on `success_soft` fills (the fill accent
    /// #0F7B0F only reaches 4.28:1 there, under WCAG AA).
    pub success_text: Color,
    pub success_soft: Color,
    pub shadow: Color,
}

impl AppTheme {
    /// `mica` mirrors the Win11 "transparency effects" setting: when the window
    /// backdrop is available the page surface turns slightly translucent, but
    /// cards always stay opaque so content remains crisp.
    pub fn build(dark: bool, accent_idx: usize, mica: bool) -> Self {
        let pal = ACCENTS[accent_idx.min(ACCENTS.len() - 1)];
        let accent = if dark { pal.dark } else { pal.light };
        let accent_hover = if dark {
            lighten(accent, 0.12)
        } else {
            darken(accent, 0.10)
        };

        if dark {
            Self {
                dark: true,
                bg: if mica {
                    sca(0x20, 0x20, 0x20, 0.88)
                } else {
                    sc(0x20, 0x20, 0x20)
                },
                surface: sc(0x2B, 0x2B, 0x2B),
                surface_alt: sc(0x27, 0x27, 0x27),
                control: sc(0x2D, 0x2D, 0x2D),
                control_hover: sc(0x33, 0x33, 0x33),
                nav_hover: WHITE.alpha(0.055),
                nav_selected: WHITE.alpha(0.09),
                border: WHITE.alpha(0.084),
                border_strong: WHITE.alpha(0.16),
                divider: WHITE.alpha(0.1),
                track: WHITE.alpha(0.14),
                text: WHITE,
                text_muted: sc(0xA8, 0xA8, 0xA8),
                text_disabled: WHITE.alpha(0.36),
                accent,
                accent_hover,
                accent_soft: accent.alpha(0.18),
                // 深色下 60CDFF 在 18% 底上已有 7.9:1，文字直接用 accent 即可。
                accent_text: accent,
                on_accent: BLACK,

                danger: sc(0xFF, 0x99, 0xA4),
                danger_soft: sc(0xFF, 0x99, 0xA4).alpha(0.16),
                warning: sc(0xFC, 0xE1, 0x00),
                success: sc(0x6C, 0xCB, 0x5F),
                success_text: sc(0x6C, 0xCB, 0x5F),
                success_soft: sc(0x6C, 0xCB, 0x5F).alpha(0.16),
                shadow: BLACK.alpha(0.4),
            }
        } else {
            Self {
                dark: false,
                bg: if mica {
                    sca(0xF3, 0xF3, 0xF3, 0.86)
                } else {
                    sc(0xF3, 0xF3, 0xF3)
                },
                surface: sc(0xFF, 0xFF, 0xFF),
                surface_alt: sc(0xF8, 0xF8, 0xF8),
                control: sc(0xFF, 0xFF, 0xFF),
                control_hover: sc(0xF5, 0xF5, 0xF5),
                nav_hover: BLACK.alpha(0.037),
                nav_selected: BLACK.alpha(0.061),
                border: BLACK.alpha(0.058),
                border_strong: BLACK.alpha(0.11),
                divider: BLACK.alpha(0.08),
                track: BLACK.alpha(0.09),
                text: sc(0x1B, 0x1B, 0x1B),
                text_muted: sc(0x5F, 0x5F, 0x5F),
                text_disabled: BLACK.alpha(0.36),
                accent,
                accent_hover,
                accent_soft: accent.alpha(0.1),
                // 文字用暗一档，保证 accent 在 10% 底上达到 4.5:1。
                accent_text: darken(accent, 0.14),
                on_accent: WHITE,

                danger: sc(0xC4, 0x2B, 0x1C),
                danger_soft: sc(0xC4, 0x2B, 0x1C).alpha(0.1),
                warning: sc(0x8A, 0x4B, 0x00),
                success: sc(0x0F, 0x7B, 0x0F),
                success_text: darken(sc(0x0F, 0x7B, 0x0F), 0.12),
                success_soft: sc(0x0F, 0x7B, 0x0F).alpha(0.1),
                shadow: BLACK.alpha(0.07),
            }
        }
    }

    /// Card shadow: Fluent "surface" elevation is a very soft 1-2px drop.
    pub fn card_shadow(&self) -> (f32, f32, Color) {
        if self.dark {
            (0.0, 2.0, self.shadow)
        } else {
            (0.0, 1.0, self.shadow)
        }
    }
}

/// Move a linear colour toward black by `amount` (0..=1).
fn darken(c: Color, amount: f32) -> Color {
    Color {
        r: c.r * (1.0 - amount),
        g: c.g * (1.0 - amount),
        b: c.b * (1.0 - amount),
        a: c.a,
    }
}

/// Move a linear colour toward white by `amount` (0..=1).
fn lighten(c: Color, amount: f32) -> Color {
    Color {
        r: c.r + (1.0 - c.r) * amount,
        g: c.g + (1.0 - c.g) * amount,
        b: c.b + (1.0 - c.b) * amount,
        a: c.a,
    }
}
/// sRGB (0-255) to linear-light transfer, per ITU-R BT.709 / IEC 61966-2-1.
const SRGB_TO_LIN: [f32; 256] = [
    0.000000, 0.000304, 0.000607, 0.000911, 0.001214, 0.001518, 0.001821, 0.002125,
    0.002428, 0.002732, 0.003035, 0.003347, 0.003677, 0.004025, 0.004391, 0.004777,
    0.005182, 0.005605, 0.006049, 0.006512, 0.006995, 0.007499, 0.008023, 0.008568,
    0.009134, 0.009721, 0.010330, 0.010960, 0.011612, 0.012286, 0.012983, 0.013702,
    0.014444, 0.015209, 0.015996, 0.016807, 0.017642, 0.018500, 0.019382, 0.020289,
    0.021219, 0.022174, 0.023153, 0.024158, 0.025187, 0.026241, 0.027321, 0.028426,
    0.029557, 0.030713, 0.031896, 0.033105, 0.034340, 0.035601, 0.036889, 0.038204,
    0.039546, 0.040915, 0.042311, 0.043735, 0.045186, 0.046665, 0.048172, 0.049707,
    0.051269, 0.052861, 0.054480, 0.056128, 0.057805, 0.059511, 0.061246, 0.063010,
    0.064803, 0.066626, 0.068478, 0.070360, 0.072272, 0.074214, 0.076185, 0.078187,
    0.080220, 0.082283, 0.084376, 0.086500, 0.088656, 0.090842, 0.093059, 0.095307,
    0.097587, 0.099899, 0.102242, 0.104616, 0.107023, 0.109462, 0.111932, 0.114435,
    0.116971, 0.119538, 0.122139, 0.124772, 0.127438, 0.130136, 0.132868, 0.135633,
    0.138432, 0.141263, 0.144128, 0.147027, 0.149960, 0.152926, 0.155926, 0.158961,
    0.162029, 0.165132, 0.168269, 0.171441, 0.174647, 0.177888, 0.181164, 0.184475,
    0.187821, 0.191202, 0.194618, 0.198069, 0.201556, 0.205079, 0.208637, 0.212231,
    0.215861, 0.219526, 0.223228, 0.226966, 0.230740, 0.234551, 0.238398, 0.242281,
    0.246201, 0.250158, 0.254152, 0.258183, 0.262251, 0.266356, 0.270498, 0.274677,
    0.278894, 0.283149, 0.287441, 0.291771, 0.296138, 0.300544, 0.304987, 0.309469,
    0.313989, 0.318547, 0.323143, 0.327778, 0.332452, 0.337164, 0.341914, 0.346704,
    0.351533, 0.356400, 0.361307, 0.366253, 0.371238, 0.376262, 0.381326, 0.386429,
    0.391572, 0.396755, 0.401978, 0.407240, 0.412543, 0.417885, 0.423268, 0.428690,
    0.434154, 0.439657, 0.445201, 0.450786, 0.456411, 0.462077, 0.467784, 0.473531,
    0.479320, 0.485150, 0.491021, 0.496933, 0.502886, 0.508881, 0.514918, 0.520996,
    0.527115, 0.533276, 0.539479, 0.545724, 0.552011, 0.558340, 0.564712, 0.571125,
    0.577580, 0.584078, 0.590619, 0.597202, 0.603827, 0.610496, 0.617207, 0.623960,
    0.630757, 0.637597, 0.644480, 0.651406, 0.658375, 0.665387, 0.672443, 0.679542,
    0.686685, 0.693872, 0.701102, 0.708376, 0.715694, 0.723055, 0.730461, 0.737910,
    0.745404, 0.752942, 0.760525, 0.768151, 0.775822, 0.783538, 0.791298, 0.799103,
    0.806952, 0.814847, 0.822786, 0.830770, 0.838799, 0.846873, 0.854993, 0.863157,
    0.871367, 0.879622, 0.887923, 0.896269, 0.904661, 0.913099, 0.921582, 0.930111,
    0.938686, 0.947307, 0.955973, 0.964686, 0.973445, 0.982251, 0.991102, 1.000000,
];
