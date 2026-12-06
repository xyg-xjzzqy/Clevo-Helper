use crate::models::HwError;

#[cfg(windows)]
mod imp {
    use super::HwError;
    use std::collections::BTreeSet;
    use std::ptr::null_mut;
    use windows_sys::Win32::Graphics::Gdi::{
        CDS_UPDATEREGISTRY, ChangeDisplaySettingsW, DEVMODEW, DISP_CHANGE_SUCCESSFUL,
        DM_DISPLAYFREQUENCY, ENUM_CURRENT_SETTINGS, EnumDisplaySettingsW, GetDC, ReleaseDC,
    };

    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn SetDeviceGammaRamp(
            hdc: *mut core::ffi::c_void,
            lp_ramp: *const core::ffi::c_void,
        ) -> i32;
    }

    pub fn query_refresh_rates() -> (u32, Vec<u32>) {
        unsafe {
            let mut cur: DEVMODEW = std::mem::zeroed();
            cur.dmSize = std::mem::size_of::<DEVMODEW>() as u16;
            if EnumDisplaySettingsW(std::ptr::null(), ENUM_CURRENT_SETTINGS, &mut cur) == 0 {
                return (60, vec![60]);
            }
            let current_hz = cur.dmDisplayFrequency;
            let w = cur.dmPelsWidth;
            let h = cur.dmPelsHeight;
            let bpp = cur.dmBitsPerPel;

            let mut rates = BTreeSet::new();
            rates.insert(current_hz);

            let mut idx = 0u32;
            loop {
                let mut mode: DEVMODEW = std::mem::zeroed();
                mode.dmSize = std::mem::size_of::<DEVMODEW>() as u16;
                if EnumDisplaySettingsW(std::ptr::null(), idx, &mut mode) == 0 {
                    break;
                }
                if mode.dmPelsWidth == w
                    && mode.dmPelsHeight == h
                    && mode.dmBitsPerPel == bpp
                    && mode.dmDisplayFrequency >= 30
                {
                    rates.insert(mode.dmDisplayFrequency);
                }
                idx += 1;
            }
            (current_hz, rates.into_iter().collect())
        }
    }

    pub fn set_refresh_rate(hz: u32) -> Result<(), HwError> {
        unsafe {
            let mut mode: DEVMODEW = std::mem::zeroed();
            mode.dmSize = std::mem::size_of::<DEVMODEW>() as u16;
            if EnumDisplaySettingsW(std::ptr::null(), ENUM_CURRENT_SETTINGS, &mut mode) == 0 {
                return Err(HwError::new("无法读取当前显示模式"));
            }
            mode.dmDisplayFrequency = hz;
            mode.dmFields |= DM_DISPLAYFREQUENCY;
            let rc = ChangeDisplaySettingsW(&mut mode, CDS_UPDATEREGISTRY);
            if rc == DISP_CHANGE_SUCCESSFUL {
                Ok(())
            } else {
                Err(HwError::new(format!(
                    "切换刷新率 {}Hz 失败 (code {})",
                    hz, rc
                )))
            }
        }
    }

    pub fn set_blue_light_filter(level: u8) -> Result<(), HwError> {
        apply_gamma(6500, level)
    }

    /// Per-channel scaling for a blackbody temperature, normalised so 6500 K is
    /// neutral. Warm values pull blue down, cool values pull red down; the OEM
    /// panel exposes the same range as its「色温」slider.
    fn kelvin_scale(kelvin: u32) -> (f64, f64, f64) {
        let t = kelvin.clamp(2500, 12000) as f64 / 100.0;
        let (r, g, b) = if t <= 66.0 {
            (
                255.0,
                99.470_802_586_1 * t.ln() - 161.119_568_166_1,
                if t <= 19.0 {
                    0.0
                } else {
                    138.517_731_223_1 * (t - 10.0).ln() - 305.044_792_730_7
                },
            )
        } else {
            (
                329.698_727_446 * (t - 60.0).powf(-0.133_204_759_2),
                288.122_169_528_3 * (t - 60.0).powf(-0.075_514_849_2),
                255.0,
            )
        };
        let norm = |v: f64| (v.clamp(0.0, 255.0) / 255.0).max(0.05);
        (norm(r), norm(g), norm(b))
    }

    /// Applies the colour temperature and the blue-light level in one ramp —
    /// a single `SetDeviceGammaRamp` call, because two calls would overwrite
    /// each other instead of combining.
    pub fn apply_gamma(kelvin: u32, blue_level: u8) -> Result<(), HwError> {
        let (kr, kg, kb) = kelvin_scale(kelvin);
        let (g_scale, b_scale) = match blue_level {
            0 => (1.0_f64, 1.0_f64),
            1 => (0.95, 0.84),
            2 => (0.90, 0.70),
            _ => (0.84, 0.56),
        };
        #[repr(C)]
        struct Ramp {
            r: [u16; 256],
            g: [u16; 256],
            b: [u16; 256],
        }
        let mut ramp = Ramp {
            r: [0; 256],
            g: [0; 256],
            b: [0; 256],
        };
        for i in 0..256 {
            let base = (i * 256) as f64;
            ramp.r[i] = (base * kr).min(65535.0) as u16;
            ramp.g[i] = (base * kg * g_scale).min(65535.0) as u16;
            ramp.b[i] = (base * kb * b_scale).min(65535.0) as u16;
        }
        unsafe {
            let hdc = GetDC(null_mut());
            if hdc.is_null() {
                return Err(HwError::new("无法获取屏幕 DC"));
            }
            let ok = SetDeviceGammaRamp(hdc, (&mut ramp as *mut Ramp).cast());
            ReleaseDC(null_mut(), hdc);
            if ok != 0 {
                Ok(())
            } else {
                Err(HwError::new("系统或 HDR 模式禁止修改屏幕 Gamma 滤镜"))
            }
        }
    }

    /// `powercfg /change monitor-timeout-ac|dc <minutes>`; 0 means "never".
    pub fn set_monitor_timeout(minutes: u32) -> Result<(), HwError> {
        use std::os::windows::process::CommandExt;
        let value = minutes.to_string();
        let mut failed = Vec::new();
        for flag in ["monitor-timeout-ac", "monitor-timeout-dc"] {
            let status = std::process::Command::new("powercfg")
                .args(["/change", flag, &value])
                .creation_flags(0x0800_0000)
                .status()
                .map_err(|e| HwError::new(format!("无法调用 powercfg：{e}")))?;
            if !status.success() {
                failed.push(flag);
            }
        }
        if failed.is_empty() {
            Ok(())
        } else {
            Err(HwError::new("关闭屏幕的时间未能写入电源设置"))
        }
    }

    /// Flips the Windows app/system dark mode and tells running apps to repaint.
    pub fn set_system_dark_mode(dark: bool) -> Result<(), HwError> {
        use windows_sys::Win32::System::Registry::{
            HKEY_CURRENT_USER, KEY_SET_VALUE, REG_DWORD, RegCloseKey, RegOpenKeyExW, RegSetValueExW,
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE,
        };

        let sub = wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
        let mut hkey = std::ptr::null_mut();
        let rc =
            unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, sub.as_ptr(), 0, KEY_SET_VALUE, &mut hkey) };
        if rc != 0 || hkey.is_null() {
            return Err(HwError::new("无法打开个性化设置注册表"));
        }
        let value: u32 = u32::from(!dark);
        let mut ok = true;
        for name in ["AppsUseLightTheme", "SystemUsesLightTheme"] {
            let n = wide(name);
            let bytes = value.to_le_bytes();
            let wrc = unsafe {
                RegSetValueExW(
                    hkey,
                    n.as_ptr(),
                    0,
                    REG_DWORD,
                    bytes.as_ptr(),
                    bytes.len() as u32,
                )
            };
            ok &= wrc == 0;
        }
        unsafe { RegCloseKey(hkey) };
        if !ok {
            return Err(HwError::new("写入深色模式失败"));
        }
        // Runs the same broadcast Explorer does, so open windows repaint now
        // instead of after the next sign-in.
        let msg = wide("ImmersiveColorSet");
        unsafe {
            SendMessageTimeoutW(
                HWND_BROADCAST,
                WM_SETTINGCHANGE,
                0,
                msg.as_ptr() as isize,
                SMTO_ABORTIFHUNG,
                200,
                std::ptr::null_mut(),
            );
        }
        Ok(())
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn read_dword(root: *mut core::ffi::c_void, sub: &str, name: &str) -> Option<u32> {
        use windows_sys::Win32::System::Registry::{
            HKEY, KEY_READ, RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
        };
        let mut hkey: HKEY = std::ptr::null_mut();
        let sub_w = wide(sub);
        let rc = unsafe { RegOpenKeyExW(root, sub_w.as_ptr(), 0, KEY_READ, &mut hkey) };
        if rc != 0 || hkey.is_null() {
            return None;
        }
        let name_w = wide(name);
        let mut value: u32 = 0;
        let mut bytes = 4u32;
        let mut kind = 0u32;
        let qrc = unsafe {
            RegQueryValueExW(
                hkey,
                name_w.as_ptr(),
                std::ptr::null(),
                &mut kind,
                (&mut value as *mut u32).cast(),
                &mut bytes,
            )
        };
        unsafe { RegCloseKey(hkey) };
        (qrc == 0).then_some(value)
    }

    /// Minutes until the screen turns off, straight from the active scheme's
    /// VIDEOIDLE setting (the same number the Settings app shows).
    pub fn monitor_timeout_minutes() -> u32 {
        use windows_sys::Win32::System::Registry::HKEY_LOCAL_MACHINE;
        const SUB_VIDEO: &str = "7516b95f-f776-4464-8c53-06167f40cc99";
        const VIDEOIDLE: &str = "3c0bc021-c8a8-4e07-a973-6b14cbcb2b7e";
        let Some(scheme) = active_scheme_guid_for_settings().map(|g| g.to_ascii_uppercase()) else {
            return 10;
        };
        let sub = format!(
            r"SYSTEM\CurrentControlSet\Control\Power\User\PowerSchemes\{scheme}\{SUB_VIDEO}\{VIDEOIDLE}"
        );
        read_dword(HKEY_LOCAL_MACHINE, &sub, "ACSettingIndex")
            .map(|secs| secs / 60)
            .unwrap_or(10)
    }

    /// Current Windows app dark mode. Absent value means light.
    pub fn system_dark_mode() -> Option<bool> {
        use windows_sys::Win32::System::Registry::HKEY_CURRENT_USER;
        read_dword(
            HKEY_CURRENT_USER,
            r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
            "AppsUseLightTheme",
        )
        .map(|light| light == 0)
    }

    pub(super) fn active_scheme_guid_for_settings() -> Option<String> {
        use windows_sys::Win32::System::Registry::{
            HKEY, HKEY_LOCAL_MACHINE, KEY_READ, RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
        };
        let mut hkey: HKEY = std::ptr::null_mut();
        let sub = wide(r"SYSTEM\CurrentControlSet\Control\Power\User\PowerSchemes");
        let rc = unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, sub.as_ptr(), 0, KEY_READ, &mut hkey) };
        if rc != 0 || hkey.is_null() {
            return None;
        }
        let name = wide("ActivePowerScheme");
        let mut buf = [0u16; 128];
        let mut bytes = (buf.len() * 2) as u32;
        let mut kind = 0u32;
        let qrc = unsafe {
            RegQueryValueExW(
                hkey,
                name.as_ptr(),
                std::ptr::null(),
                &mut kind,
                buf.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        unsafe { RegCloseKey(hkey) };
        if qrc != 0 {
            return None;
        }
        let len = (bytes as usize / 2).min(buf.len());
        Some(
            String::from_utf16_lossy(&buf[..len])
                .trim_end_matches('\0')
                .to_string(),
        )
    }
}

#[cfg(not(windows))]
mod imp {
    use super::HwError;

    pub fn query_refresh_rates() -> (u32, Vec<u32>) {
        (165, vec![60, 165])
    }

    pub fn set_refresh_rate(_hz: u32) -> Result<(), HwError> {
        Ok(())
    }

    pub fn set_blue_light_filter(_level: u8) -> Result<(), HwError> {
        Ok(())
    }

    pub fn apply_gamma(_kelvin: u32, _blue_level: u8) -> Result<(), HwError> {
        Ok(())
    }

    pub fn set_monitor_timeout(_minutes: u32) -> Result<(), HwError> {
        Ok(())
    }

    pub fn set_system_dark_mode(_dark: bool) -> Result<(), HwError> {
        Ok(())
    }

    pub fn monitor_timeout_minutes() -> u32 {
        10
    }

    pub fn system_dark_mode() -> Option<bool> {
        None
    }
}

pub use imp::{
    apply_gamma, monitor_timeout_minutes, query_refresh_rates, set_blue_light_filter,
    set_monitor_timeout, set_refresh_rate, set_system_dark_mode, system_dark_mode,
};
