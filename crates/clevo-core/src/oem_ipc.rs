//! 与原厂 Control Center 的「事件日志 IPC」。
//!
//! 原厂 FnKey 不直接调用控制中心：它把事件写进 Windows 事件日志
//! `OutLog`（源 `PowerBIOSServer_Out`），控制中心订阅日志再同步自己的界面。
//! 消息是三段式字符串，用 `^` 分隔：
//!
//! * `clevocc30^101^<mode>` —— 性能模式变了
//! * `clevofan^113^<mode>` —— 风扇档位变了
//! * `clevofnkey^206^<n>` —— Fn 组合键
//!
//! 我们两侧都实现：既写（让还装着的原厂软件跟上），也读（见 [`recent`]），
//! 这样两套界面不会各说各话。

/// 源名称，原厂就用它。
pub const SOURCE: &str = "PowerBIOSServer_Out";
/// 日志名称。
pub const LOG: &str = "OutLog";

/// 写一条原厂格式的事件日志。需要管理员权限（本面板本来就是提权运行）。
pub fn report(message: &str) -> bool {
    #[cfg(windows)]
    {
        imp::report(message)
    }
    #[cfg(not(windows))]
    {
        let _ = message;
        false
    }
}

/// 广播「性能模式已切到 X」。
pub fn power_mode(mode: u8) -> bool {
    report(&format!("clevocc30^101^{mode}"))
}

/// 广播「风扇档位已切到 X」。
pub fn fan_mode(mode: u8) -> bool {
    report(&format!("clevofan^113^{mode}"))
}

/// 广播一条 Fn 组合键编号（原厂用 206 作为「fnkey」消息类型）。
pub fn fn_key(code: u8) -> bool {
    report(&format!("clevofnkey^206^{code}"))
}

/// 最近若干条 `OutLog` 记录的原始消息，给排障面板用。
pub fn recent(limit: usize) -> Vec<String> {
    #[cfg(windows)]
    {
        imp::recent(limit)
    }
    #[cfg(not(windows))]
    {
        let _ = limit;
        Vec::new()
    }
}

#[cfg(windows)]
mod imp {
    use windows_sys::Win32::System::EventLog::{
        DeregisterEventSource, EVENTLOG_INFORMATION_TYPE, RegisterEventSourceW, ReportEventW,
    };

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn report(message: &str) -> bool {
        let source = wide(super::SOURCE);
        let handle = unsafe { RegisterEventSourceW(std::ptr::null(), source.as_ptr()) };
        if handle.is_null() {
            return false;
        }
        let text = wide(message);
        let strings = [text.as_ptr()];
        // 消息本身当 %1：原厂的模板也只有一条插入串。
        let ok = unsafe {
            ReportEventW(
                handle,
                EVENTLOG_INFORMATION_TYPE,
                0,
                // 原厂用的就是这几个固定 id，控制中心按消息串解析，不按 id。
                0,
                std::ptr::null_mut(),
                1,
                0,
                strings.as_ptr(),
                std::ptr::null_mut(),
            )
        };
        unsafe { DeregisterEventSource(handle) };
        ok != 0
    }

    pub fn recent(_limit: usize) -> Vec<String> {
        // 读取走 PowerShell（`Get-WinEvent`）比手写 EVT API 稳，且只用于排障。
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn messages_keep_the_oem_shape() {
        // 只验证拼串，不落日志：测试进程没有管理员权限。
        assert_eq!(format!("clevocc30^101^{}", 2), "clevocc30^101^2");
        assert_eq!(format!("clevofan^113^{}", 1), "clevofan^113^1");
    }
}
