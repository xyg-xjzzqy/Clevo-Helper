//! 显示器色彩配置文件（ICC/ICM）——原厂 Control Center 的「色彩配置文件」页。
//!
//! 只做三件事：列出系统色彩目录里的配置文件、读当前显示器绑定的那份、换成另一份。
//! 全部走 GDI 的 `GetICMProfileW` / `SetICMProfileW`：前者返回显示设备当前绑定的
//! 路径，后者把新路径写回该设备的 ICM 关联（需要管理员，写完后 `GetICMProfileW`
//! 立刻能读回来，所以「设置成功」是可验证的，不靠猜）。

#[cfg(windows)]
mod imp {
    use crate::models::HwError;
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::path::{Path, PathBuf};

    use windows_sys::Win32::Graphics::Gdi::{GetDC, ReleaseDC};
    use windows_sys::Win32::UI::ColorSystem::{
        CPST_RGB_WORKING_SPACE, CPST_STANDARD_DISPLAY_COLOR_MODE, CPT_ICC, WCS_PROFILE_MANAGEMENT_SCOPE_CURRENT_USER,
        WcsGetDefaultColorProfile, WcsGetDefaultColorProfileSize, WcsSetDefaultColorProfile,
    };

    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn GetICMProfileW(hdc: *mut core::ffi::c_void, size: *mut u32, name: *mut u16) -> i32;
        fn SetICMProfileW(hdc: *mut core::ffi::c_void, name: *const u16) -> i32;
    }

    /// Windows 存放色彩配置文件的固定目录。
    pub fn color_dir() -> PathBuf {
        PathBuf::from(r"C:\Windows\System32\spool\drivers\color")
    }

    fn wide(text: &str) -> Vec<u16> {
        OsStr::new(text).encode_wide().chain(Some(0)).collect()
    }

    /// 目录里所有 `.icc` / `.icm`，按名字排序（下拉框顺序稳定，不会每次刷新都跳）。
    pub fn available_profiles() -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        let Ok(entries) = std::fs::read_dir(color_dir()) else {
            return names;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let is_profile = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("icc") || e.eq_ignore_ascii_case("icm"))
                .unwrap_or(false);
            if !is_profile {
                continue;
            }
            if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                names.push(name.to_string());
            }
        }
        names.sort_by_key(|n| n.to_lowercase());
        names
    }

    /// 当前主显示器绑定的配置文件名（只回文件名，界面里放得下）。
    pub fn current_profile() -> Option<String> {
        for subtype in [CPST_STANDARD_DISPLAY_COLOR_MODE, CPST_RGB_WORKING_SPACE] {
            if let Some(full) = wcs_default_profile(subtype) {
                return Some(file_name_of(&full));
            }
        }
        // SAFETY: GetDC(NULL) 取屏幕 DC，用完立刻 ReleaseDC；缓冲区 520 个 wchar
        // 是 MAX_PATH*2，GetICMProfileW 要求至少 MAX_PATH 且会写回实际长度。
        unsafe {
            let hdc = GetDC(std::ptr::null_mut());
            if hdc.is_null() {
                return None;
            }
            let mut buffer = vec![0u16; 520];
            let mut size = buffer.len() as u32;
            let ok = GetICMProfileW(hdc, &mut size, buffer.as_mut_ptr());
            ReleaseDC(std::ptr::null_mut(), hdc);
            if ok == 0 {
                return None;
            }
            let path = String::from_utf16_lossy(&buffer);
            let path = path.trim_end_matches('\0');
            Path::new(path)
                .file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.to_string())
        }
    }

    /// WCS（mscms）里的默认显示配置文件全路径。Win10 起这条才是生效的关联，
    /// `GetICMProfileW` 只是兼容性回退。
    ///
    /// `subtype` 要按顺序试：显卡驱动支持「标准显示色彩模式」时用 7，
    /// 否则退到 5（RGB 工作空间）——本机实测 7 直接返回 E_INVALIDARG，5 可读写。
    fn wcs_default_profile(subtype: i32) -> Option<String> {
        // SAFETY: 两次调用都是「先问长度、再取内容」，缓冲区按系统给的长度分配；
        // pDeviceName 传 null 表示默认显示设备，profile id 传 0。
        unsafe {
            let mut size: u32 = 0;
            let ok = WcsGetDefaultColorProfileSize(
                WCS_PROFILE_MANAGEMENT_SCOPE_CURRENT_USER,
                std::ptr::null(),
                CPT_ICC,
                subtype,
                0,
                &mut size,
            );
            if ok == 0 || size == 0 {
                return None;
            }
            let mut buffer = vec![0u16; size as usize];
            let ok = WcsGetDefaultColorProfile(
                WCS_PROFILE_MANAGEMENT_SCOPE_CURRENT_USER,
                std::ptr::null(),
                CPT_ICC,
                subtype,
                0,
                size,
                buffer.as_mut_ptr(),
            );
            if ok == 0 {
                return None;
            }
            let path = String::from_utf16_lossy(&buffer);
            let path = path.trim_end_matches('\0');
            if path.is_empty() {
                None
            } else {
                Some(path.to_string())
            }
        }
    }

    fn wcs_set(subtype: i32, wide_path: &[u16]) -> bool {
        // SAFETY: wide_path 以 NUL 结尾且在整个调用期间存活，系统只读它。
        unsafe {
            WcsSetDefaultColorProfile(
                WCS_PROFILE_MANAGEMENT_SCOPE_CURRENT_USER,
                std::ptr::null(),
                CPT_ICC,
                subtype,
                0,
                wide_path.as_ptr(),
            ) != 0
        }
    }

    fn file_name_of(full: &str) -> String {
        Path::new(full)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(full)
            .to_string()
    }

    /// 把显示器换成指定配置文件，并读回确认。返回读回的文件名。
    ///
    /// 先走 WCS（Win10+ 真正生效的那条路径，`SetICMProfileW` 在新系统上会返回失败）：
    /// 依次试「标准显示色彩模式」和「RGB 工作空间」两个子类型，哪个读回来是目标文件
    /// 就算成功；都不行再退回 GDI 的老接口。
    pub fn set_profile(name: &str) -> Result<String, HwError> {
        let path = color_dir().join(name);
        if !path.is_file() {
            return Err(HwError::new(format!("找不到色彩配置文件 {name}")));
        }
        let Some(path_str) = path.to_str() else {
            return Err(HwError::new("色彩配置文件路径包含非法字符"));
        };
        let wide_path = wide(path_str);
        for subtype in [
            CPST_STANDARD_DISPLAY_COLOR_MODE,
            CPST_RGB_WORKING_SPACE,
        ] {
            if !wcs_set(subtype, &wide_path) {
                continue;
            }
            if let Some(full) = wcs_default_profile(subtype) {
                let read_back = file_name_of(&full);
                if read_back.eq_ignore_ascii_case(name) {
                    return Ok(read_back);
                }
            }
        }
        // SAFETY: 同上，DC 用完即释放。
        unsafe {
            let hdc = GetDC(std::ptr::null_mut());
            if hdc.is_null() {
                return Err(HwError::new("拿不到屏幕设备上下文"));
            }
            let ok = SetICMProfileW(hdc, wide_path.as_ptr());
            ReleaseDC(std::ptr::null_mut(), hdc);
            if ok == 0 {
                return Err(HwError::new("色彩配置文件写入被系统拒绝（需要管理员权限）"));
            }
        }
        let read_back = current_profile().unwrap_or_default();
        if read_back.eq_ignore_ascii_case(name) {
            Ok(read_back)
        } else {
            Err(HwError::new(format!(
                "系统没有接受该配置文件（当前仍是 {read_back}）"
            )))
        }
    }
}

#[cfg(windows)]
pub use imp::{available_profiles, color_dir, current_profile, set_profile};

#[cfg(not(windows))]
mod imp {
    use crate::models::HwError;
    use std::path::PathBuf;

    pub fn color_dir() -> PathBuf {
        PathBuf::new()
    }
    pub fn available_profiles() -> Vec<String> {
        Vec::new()
    }
    pub fn current_profile() -> Option<String> {
        None
    }
    pub fn set_profile(_name: &str) -> Result<String, HwError> {
        Err(HwError::new("色彩配置文件只在 Windows 上可用"))
    }
}

#[cfg(not(windows))]
pub use imp::{available_profiles, color_dir, current_profile, set_profile};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_profile_list_only_contains_icc_or_icm() {
        for name in available_profiles() {
            let lower = name.to_lowercase();
            assert!(
                lower.ends_with(".icc") || lower.ends_with(".icm"),
                "{name} 不是色彩配置文件"
            );
        }
    }

    #[test]
    fn the_color_directory_is_the_one_windows_uses() {
        assert!(color_dir().ends_with("spool/drivers/color") || cfg!(not(windows)));
    }
}