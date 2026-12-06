use crate::state::{AppState, Preset, TraySig};
use clevo_core::{FanMode, PowerMode};
use rune::{AppHandle, Tray, TrayEvent, TrayIcon, TrayItem, TraySpec};
use std::sync::Arc;

fn render_blue_c_rgba(size: usize) -> Vec<u8> {
    let mut rgba = vec![0u8; size * size * 4];
    let center = (size as f32 - 1.0) * 0.5;
    let outer_r = size as f32 * 0.455;
    let ring_in = size as f32 * 0.225;
    let ring_out = size as f32 * 0.320;
    let gap_x = size as f32 * 0.06;
    let gap_y = size as f32 * 0.14;

    for y in 0..size {
        for x in 0..size {
            let idx = (y * size + x) * 4;
            let dx = x as f32 - center;
            let dy = y as f32 - center;
            let dist = (dx * dx + dy * dy).sqrt();
            if dist <= outer_r + 0.8 {
                let edge_alpha = ((outer_r + 0.5 - dist).clamp(0.0, 1.0) * 255.0) as u8;
                let on_ring =
                    (ring_in..=ring_out).contains(&dist) && !(dx > gap_x && dy.abs() < gap_y);
                if on_ring {
                    rgba[idx] = 255;
                    rgba[idx + 1] = 255;
                    rgba[idx + 2] = 255;
                    rgba[idx + 3] = edge_alpha;
                } else {
                    rgba[idx] = 28;
                    rgba[idx + 1] = 100;
                    rgba[idx + 2] = 225;
                    rgba[idx + 3] = edge_alpha;
                }
            }
        }
    }
    rgba
}

pub fn build_tray_icon() -> TrayIcon {
    let size = 32usize;
    TrayIcon::rgba(size as u32, size as u32, render_blue_c_rgba(size))
}

pub fn build_app_icon_png() -> Vec<u8> {
    let size = 128u32;
    let rgba = render_blue_c_rgba(size as usize);
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, size, size);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        if let Ok(mut writer) = encoder.write_header() {
            let _ = writer.write_image_data(&rgba);
        }
    }
    out
}

/// 托盘菜单：G-Helper 那种「不打开面板也能一把梭」的常用动作。
///
/// 档位放在最上面，因为它才是最常用的入口；下面是原厂那四档模式和风扇策略，
/// 方便单独微调。菜单项都带勾选态，重建由 `AppState::sync_tray` 的签名负责。
pub fn build_tray_menu(sig: TraySig) -> Vec<TrayItem> {
    let power_mode = sig.power_mode;
    let mut items = vec![
        TrayItem::action("show", "打开控制面板"),
        TrayItem::Separator,
        TrayItem::check("preset_quiet", "静音档", sig.preset == Some(Preset::Quiet)),
        TrayItem::check(
            "preset_balanced",
            "平衡档",
            sig.preset == Some(Preset::Balanced),
        ),
        TrayItem::check("preset_turbo", "狂暴档", sig.preset == Some(Preset::Turbo)),
        TrayItem::Separator,
        TrayItem::check("mode_quiet", "安静模式", power_mode == PowerMode::Quiet),
        TrayItem::check(
            "mode_saving",
            "省电模式",
            power_mode == PowerMode::PowerSaving,
        ),
        TrayItem::check(
            "mode_entertainment",
            "娱乐模式",
            power_mode == PowerMode::Entertainment,
        ),
        TrayItem::check(
            "mode_performance",
            "性能模式",
            power_mode == PowerMode::Performance,
        ),
    ];

    // 风扇相关的项只在这台机器真的能控风扇时出现：无风扇机型上点「风扇：静音」
    // 只会弹一条错误，留着就是误导。
    if sig.fan_control {
        items.push(TrayItem::Separator);
        items.push(TrayItem::check(
            "fan_auto",
            "风扇：自动",
            sig.fan_mode == FanMode::Auto,
        ));
        items.push(TrayItem::check(
            "fan_maximum",
            "风扇：最大",
            sig.fan_mode == FanMode::Maximum,
        ));
        items.push(TrayItem::check(
            "fan_silent",
            "风扇：静音",
            sig.fan_mode == FanMode::Silent,
        ));
        items.push(TrayItem::Separator);
        items.push(TrayItem::check("turbo", "Turbo 强冷", sig.turbo_fan));
        items.push(TrayItem::check("antidust", "风扇除尘", sig.anti_dust));
    }

    // 背光与护眼是两种最常用的「随手开一下」，放进托盘省得每次开面板。
    if sig.backlight {
        items.push(TrayItem::Separator);
        items.push(TrayItem::check("kb_power", "键盘背光", sig.kb_on));
    }
    items.push(TrayItem::Separator);
    items.push(TrayItem::check(
        "blue_light",
        "护眼滤镜",
        sig.blue_light > 0,
    ));
    items.push(TrayItem::Separator);
    items.push(TrayItem::check("osd", "屏幕提示条", sig.osd_enabled));
    items.push(TrayItem::Separator);
    items.push(TrayItem::action("quit", "退出程序"));
    items
}

/// Keep the panel anchored to the bottom-right corner of the work area.
fn dock(handle: &AppHandle<AppState>) {
    crate::dock_bottom_right(handle);
}

pub fn create_tray(handle: AppHandle<AppState>) -> Option<Arc<Tray>> {
    let icon = build_tray_icon();
    let spec = TraySpec::new("com.clevo.controlpanel", "Clevo Helper", icon)
        .tooltip("Clevo Helper · 点击打开面板")
        .menu(build_tray_menu(TraySig::default()));

    let h = handle.clone();
    Tray::new(spec, move |ev| match ev {
        TrayEvent::Activate { .. } => {
            // One click opens the panel at the bottom-right, a second click
            // puts it away again — the panel is a pop-over, not a window the
            // user has to hunt for in the taskbar.
            if h.is_visible() {
                h.hide();
                return;
            }
            // Re-dock bottom-right and show: `dock` is what makes the window
            // visible, so the panel never flashes at a default position first
            // (the user may also have moved it or changed displays since the
            // last time it was on screen).
            dock(&h);
        }
        TrayEvent::Menu(id) => match id.as_str() {
            "show" => dock(&h),
            "mode_quiet" => h.update(|s, _| s.set_power_mode(PowerMode::Quiet)),
            "mode_saving" => h.update(|s, _| s.set_power_mode(PowerMode::PowerSaving)),
            "mode_entertainment" => h.update(|s, _| s.set_power_mode(PowerMode::Entertainment)),
            "mode_performance" => h.update(|s, _| s.set_power_mode(PowerMode::Performance)),
            "preset_quiet" => h.update(|s, _| s.apply_preset(Preset::Quiet)),
            "preset_balanced" => h.update(|s, _| s.apply_preset(Preset::Balanced)),
            "preset_turbo" => h.update(|s, _| s.apply_preset(Preset::Turbo)),
            "fan_auto" => h.update(|s, _| s.set_fan_mode(FanMode::Auto)),
            "fan_maximum" => h.update(|s, _| s.set_fan_mode(FanMode::Maximum)),
            "fan_silent" => h.update(|s, _| s.set_fan_mode(FanMode::Silent)),
            "turbo" => h.update(|s, _| s.toggle_turbo()),
            "antidust" => h.update(|s, _| s.toggle_anti_dust()),
            "osd" => h.update(|s, _| s.toggle_osd()),
            "kb_power" => h.update(|s, _| s.toggle_kb_power()),
            "blue_light" => h.update(|s, _| s.toggle_blue_light()),
            "quit" => {
                h.update(|s, _| s.quitting = true);
                h.quit()
            }
            _ => {}
        },
        _ => {}
    })
    .ok()
    .map(Arc::new)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn checked_ids(items: &[TrayItem]) -> Vec<(&str, bool)> {
        items
            .iter()
            .filter_map(|item| match item {
                TrayItem::Check { id, checked, .. } => Some((id.as_str(), *checked)),
                _ => None,
            })
            .collect()
    }

    fn action_ids(items: &[TrayItem]) -> Vec<&str> {
        items
            .iter()
            .filter_map(|item| match item {
                TrayItem::Action { id, .. } => Some(id.as_str()),
                _ => None,
            })
            .collect()
    }

    /// 菜单里每个 id 都必须有对应的处理分支，否则点了没反应——这是托盘最容易漏的地方。
    #[test]
    fn the_tray_menu_lists_every_quick_action() {
        let items = build_tray_menu(TraySig::default());
        let actions = action_ids(&items);
        assert_eq!(actions, vec!["show", "quit"]);

        let ids: Vec<&str> = checked_ids(&items).into_iter().map(|(id, _)| id).collect();
        for expected in [
            "preset_quiet",
            "preset_balanced",
            "preset_turbo",
            "mode_quiet",
            "mode_saving",
            "mode_entertainment",
            "mode_performance",
            "fan_auto",
            "fan_maximum",
            "fan_silent",
            "turbo",
            "antidust",
            "blue_light",
            "osd",
        ] {
            assert!(ids.contains(&expected), "菜单缺少 {expected}");
        }
    }

    /// 无风扇机型：菜单里不能出现任何风扇项，否则点了只会得到一条错误提示。
    #[test]
    fn a_fanless_machine_hides_every_fan_item_from_the_tray() {
        let sig = TraySig {
            fan_control: false,
            ..TraySig::default()
        };
        let items = build_tray_menu(sig);
        let ids: Vec<&str> = checked_ids(&items).into_iter().map(|(id, _)| id).collect();
        for absent in ["fan_auto", "fan_maximum", "fan_silent", "turbo", "antidust"] {
            assert!(!ids.contains(&absent), "无风扇机型不该出现 {absent}");
        }
        assert!(ids.contains(&"osd"), "OSD 与风扇无关，必须保留");
        assert!(ids.contains(&"blue_light"), "护眼与风扇无关，必须保留");
    }

    /// 背光项必须按「意图」显示：EC 读回慢一帧时不能把勾选态画错。
    #[test]
    fn the_tray_menu_follows_the_backlight_intent_and_hides_it_when_absent() {
        let lit = build_tray_menu(TraySig {
            kb_on: true,
            backlight: true,
            ..TraySig::default()
        });
        let checked = checked_ids(&lit);
        assert!(checked.iter().any(|(id, on)| *id == "kb_power" && *on));

        let unlit = build_tray_menu(TraySig {
            kb_on: false,
            backlight: true,
            ..TraySig::default()
        });
        let checked = checked_ids(&unlit);
        assert!(checked.iter().any(|(id, on)| *id == "kb_power" && !*on));

        let fanless_kb = build_tray_menu(TraySig {
            backlight: false,
            ..TraySig::default()
        });
        assert!(
            !checked_ids(&fanless_kb)
                .iter()
                .any(|(id, _)| *id == "kb_power"),
            "无背光键盘不该出现背光项"
        );
    }

    #[test]
    fn the_tray_menu_checks_exactly_the_current_state() {
        let sig = TraySig {
            power_mode: PowerMode::Quiet,
            fan_mode: FanMode::Silent,
            preset: Some(Preset::Quiet),
            turbo_fan: true,
            anti_dust: true,
            osd_enabled: false,
            fan_control: true,
            kb_on: true,
            backlight: true,
            blue_light: 2,
        };
        let items = build_tray_menu(sig);
        let checked = checked_ids(&items);
        let look = |id: &str| {
            checked
                .iter()
                .find(|(key, _)| *key == id)
                .map(|(_, on)| *on)
                .unwrap_or(false)
        };

        assert!(look("preset_quiet"));
        assert!(!look("preset_balanced"));
        assert!(!look("preset_turbo"));
        assert!(look("mode_quiet"));
        assert!(!look("mode_performance"));
        assert!(look("fan_silent"));
        assert!(!look("fan_auto"));
        assert!(look("turbo"));
        assert!(look("antidust"));
        assert!(!look("osd"), "关掉的提示条不应该显示成勾选");
    }

    /// 手动凑出来的组合不该在托盘里谎报某个档位。
    #[test]
    fn a_manual_combo_checks_one_mode_and_one_fan_but_no_preset() {
        let sig = TraySig {
            power_mode: PowerMode::Performance,
            fan_mode: FanMode::Auto,
            preset: None,
            // 提示条默认是开的，这里关掉它，好让断言只关心模式与风扇。
            osd_enabled: false,
            ..TraySig::default()
        };
        let items = build_tray_menu(sig);
        let checked = checked_ids(&items);
        let on: Vec<&str> = checked
            .iter()
            .filter(|(_, on)| *on)
            .map(|(id, _)| *id)
            .collect();

        assert_eq!(on, vec!["mode_performance", "fan_auto"]);
    }
}
