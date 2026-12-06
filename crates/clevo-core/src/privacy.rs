//! Windows 隐私开关（摄像头）：读写 `ConsentStore\webcam` 的授权值。
//!
//! 原厂 Control Center 的摄像头开关走厂商 HID/EC，本机没有可验证的那条命令，
//! 因此这里接管 Windows 侧的摄像头授权——效果等价（应用拿不到摄像头就相当于
//! 关掉了），并且随时可以改回来，符合「开了必须能关」的要求。
//!
//! 写入只影响**之后**打开摄像头的应用；已经在用的应用不会被强制断开，这一点
//! 由 `set_camera_allowed` 的返回值让界面如实说明。

use crate::models::HwError;

const WEBCAM_KEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\webcam";

#[cfg(windows)]
mod imp {
    use super::{HwError, WEBCAM_KEY};
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_SZ, RegCloseKey, RegOpenKeyExW,
        RegQueryValueExW, RegSetKeyValueW, RegSetValueExW,
    };

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// `Allow` / `Deny` / `Prompt` 原样回传；键不存在时返回 `None`
    /// （Windows 的默认是「询问」，所以这不是错误）。
    pub fn camera_allowed() -> Option<bool> {
        unsafe {
            let sub = wide(WEBCAM_KEY);
            let mut key: *mut core::ffi::c_void = std::ptr::null_mut();
            if RegOpenKeyExW(HKEY_CURRENT_USER, sub.as_ptr(), 0, KEY_READ, &mut key)
                != ERROR_SUCCESS
            {
                return None;
            }
            let name = wide("Value");
            let mut buf = [0u16; 64];
            let mut len = (buf.len() * 2) as u32;
            let mut kind = 0u32;
            let rc = RegQueryValueExW(
                key,
                name.as_ptr(),
                std::ptr::null_mut(),
                &mut kind,
                buf.as_mut_ptr() as *mut u8,
                &mut len,
            );
            RegCloseKey(key);
            if rc != ERROR_SUCCESS || kind != REG_SZ {
                return None;
            }
            let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            let text = String::from_utf16_lossy(&buf[..end]);
            match text.as_str() {
                "Allow" => Some(true),
                // Deny 是关，Prompt 是「还没决定」，两者都按「现在拍不了」对待。
                "Deny" | "Prompt" => Some(false),
                _ => None,
            }
        }
    }

    pub fn set_camera_allowed(allowed: bool) -> Result<(), HwError> {
        let value: &str = if allowed { "Allow" } else { "Deny" };
        unsafe {
            let sub = wide(WEBCAM_KEY);
            let name = wide("Value");
            let data = wide(value);
            let bytes = (data.len() * 2) as u32;
            // 键不一定存在（从没用过摄像头的新装机），先按需创建再写。
            let rc = RegSetKeyValueW(
                HKEY_CURRENT_USER,
                sub.as_ptr(),
                name.as_ptr(),
                REG_SZ,
                data.as_ptr() as *const core::ffi::c_void,
                bytes,
            );
            if rc == ERROR_SUCCESS {
                return Ok(());
            }
            // 退一步：手工建键 + 写值。
            use windows_sys::Win32::System::Registry::{REG_OPTION_NON_VOLATILE, RegCreateKeyExW};
            let mut key: *mut core::ffi::c_void = std::ptr::null_mut();
            let mut disposition = 0u32;
            let rc = RegCreateKeyExW(
                HKEY_CURRENT_USER,
                sub.as_ptr(),
                0,
                std::ptr::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                std::ptr::null(),
                &mut key,
                &mut disposition,
            );
            if rc != ERROR_SUCCESS {
                return Err(HwError::new(format!(
                    "无法写入摄像头授权（注册表错误 {rc}）：请以管理员身份运行"
                )));
            }
            let rc = RegSetValueExW(
                key,
                name.as_ptr(),
                0,
                REG_SZ,
                data.as_ptr() as *const u8,
                bytes,
            );
            RegCloseKey(key);
            if rc != ERROR_SUCCESS {
                return Err(HwError::new(format!(
                    "写入摄像头授权被拒绝（注册表错误 {rc}）"
                )));
            }
            Ok(())
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::HwError;

    pub fn camera_allowed() -> Option<bool> {
        None
    }

    pub fn set_camera_allowed(_allowed: bool) -> Result<(), HwError> {
        Err(HwError::new("摄像头授权只在 Windows 上可用"))
    }
}

pub use imp::{camera_allowed, set_camera_allowed};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_consent_key_is_the_one_windows_uses() {
        // 拼错一个字符就会静默读不到值，所以把常量钉在测试里。
        assert!(WEBCAM_KEY.ends_with(r"CapabilityAccessManager\ConsentStore\webcam"));
        assert!(WEBCAM_KEY.starts_with(r"Software\Microsoft\Windows\CurrentVersion"));
    }
}
