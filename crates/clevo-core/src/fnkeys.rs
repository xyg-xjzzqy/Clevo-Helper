//! Fn 热键事件通道（ACPI 桥 `CLV0001` 的 Arg001 事件接口）。
//!
//! 原厂 FnKey 用这条通道把「模式循环、风扇档、键盘灯、触摸板、摄像头、Fn 锁、
//! 电源插拔」等事件推给控制中心。这里做了同一件事：打开 ACPI 桥设备，注册一个
//! 手工重置事件，然后在后台线程里等它被点亮，再取回 8 字节通知值：
//! `ev = val & 0xFF`、`data = val >> 8`。
//!
//! 只读：本模块从不往 EC 写任何东西，事件的具体处理留给调用方。

use serde::{Deserialize, Serialize};

/// 一条 Fn 事件。`raw` 保留原始 64 位值，方便日志里对照原厂格式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FnEvent {
    /// 事件号（`raw & 0xFF`），见 [`FnEventId`]。
    pub id: u8,
    /// 附带数据（`raw >> 8`），多数事件不用。
    pub data: u32,
    pub raw: u64,
}

impl FnEvent {
    pub fn new(raw: u64) -> Self {
        Self {
            id: (raw & 0xFF) as u8,
            // 原厂只用到 32 位，高位是驱动填充。
            data: ((raw >> 8) & 0xFFFF_FFFF) as u32,
            raw,
        }
    }

    /// 给日志与调试面板用的一句话描述。
    pub fn describe(&self) -> String {
        format!("ev={} data={} raw=0x{:016X}", self.id, self.data, self.raw)
    }
}

/// 原厂 FnKey 的事件号（`Oem.cs` 的 `Dispatch`，与我们实测到的桥一致）。
pub mod id {
    /// 模式循环（Fn+Esc）。
    pub const MODE_CYCLE: u8 = 89;
    /// 自定义风扇档。
    pub const FAN_CUSTOM: u8 = 107;
    /// 自动风扇。
    pub const FAN_AUTO: u8 = 112;
    /// 最大风扇。
    pub const FAN_MAX: u8 = 143;
    /// 强冷（EC 自己开，我们只提示）。
    pub const FAN_TURBO: u8 = 58;
    /// 键盘灯调暗 / 调亮。
    pub const KB_DIM: u8 = 129;
    pub const KB_BRIGHT: u8 = 130;
    /// 键盘灯开关（三个不同键位都发这一组）。
    pub const KB_TOGGLE: [u8; 3] = [63, 158, 159];
    /// 键盘灯换色。
    pub const KB_NEXT_COLOR: u8 = 57;
    /// 打开面板的键盘灯页。
    pub const KB_PAGE: u8 = 131;
    /// 触摸板开关。
    pub const TOUCHPAD: [u8; 2] = [252, 253];
    /// 摄像头关 / 开。
    pub const CAMERA_OFF: u8 = 246;
    pub const CAMERA_ON: u8 = 247;
    /// 飞行模式开关。
    pub const AIRPLANE: u8 = 133;
    /// Fn 锁：切换 / 关 / 开。
    pub const FN_LOCK_TOGGLE: u8 = 37;
    pub const FN_LOCK_OFF: u8 = 72;
    pub const FN_LOCK_ON: u8 = 73;
    /// 麦克风静音。
    pub const MIC_MUTE: u8 = 38;
    /// 锁键提示（Num/Caps/Scroll）。
    pub const LOCKS: [u8; 6] = [199, 200, 201, 202, 203, 204];
    /// 已接电源 / 已断开电源。
    pub const AC_IN: u8 = 59;
    pub const AC_OUT: u8 = 60;
    /// 打开控制面板（Fn+Esc 长按等）。
    pub const OPEN_PANEL: u8 = 149;
}

/// 事件通道的当前状态，供界面显示「Fn 事件是否在监听」。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ListenerState {
    /// 还没启动过。
    #[default]
    Idle,
    /// 正在监听。
    Listening,
    /// 打不开设备：原厂 FnKey 独占，或驱动不存在。
    Unavailable,
    /// 打开过但中途断了，正在重试。
    Retrying,
}

impl ListenerState {
    pub fn label(self) -> &'static str {
        match self {
            ListenerState::Idle => "未启动",
            ListenerState::Listening => "监听中",
            ListenerState::Unavailable => "不可用",
            ListenerState::Retrying => "重连中",
        }
    }
}

#[cfg(windows)]
mod imp {
    use super::{FnEvent, ListenerState};
    use std::sync::atomic::{AtomicU8, Ordering};
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows_sys::Win32::System::IO::DeviceIoControl;
    use windows_sys::Win32::System::Threading::{
        CreateEventW, ResetEvent, WaitForSingleObject,
    };

    /// `\\?\ACPI#CLV0001#1#{86994c74-ad43-4812-b7e7-0c420b5c5fd7}` —— 与原厂一致。
    const DEVICE_PATH: &str = r"\\?\ACPI#CLV0001#1#{86994c74-ad43-4812-b7e7-0c420b5c5fd7}";
    const IOCTL_REGISTER_EVENT: u32 = 3_286_020;
    const IOCTL_GET_NOTIFY: u32 = 3_286_024;
    const GENERIC_READ_WRITE: u32 = 0xC000_0000;
    const WAIT_TIMEOUT_MS: u32 = 500;
    const RETRY_MS: u64 = 10_000;

    static STATE: AtomicU8 = AtomicU8::new(0);

    fn to_state(raw: u8) -> ListenerState {
        match raw {
            1 => ListenerState::Listening,
            2 => ListenerState::Unavailable,
            3 => ListenerState::Retrying,
            _ => ListenerState::Idle,
        }
    }

    /// 监听线程是否还活着（界面用）。
    pub fn state() -> ListenerState {
        to_state(STATE.load(Ordering::Relaxed))
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    struct Device(HANDLE);

    impl Drop for Device {
        fn drop(&mut self) {
            if self.0 != INVALID_HANDLE_VALUE && !self.0.is_null() {
                unsafe { CloseHandle(self.0) };
            }
        }
    }

    unsafe fn open_device() -> Option<Device> {
        let path = wide(DEVICE_PATH);
        let handle = unsafe {
            CreateFileW(
                path.as_ptr(),
                GENERIC_READ_WRITE,
                // 原厂用独占打开；共享会让两次注册互相干扰。
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                std::ptr::null(),
                OPEN_EXISTING,
                0,
                std::ptr::null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE || handle.is_null() {
            return None;
        }
        Some(Device(handle))
    }

    /// 一个手工重置事件，注册给驱动用。
    struct WaitEvent(HANDLE);

    impl Drop for WaitEvent {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { CloseHandle(self.0) };
            }
        }
    }

    unsafe fn create_event() -> Option<WaitEvent> {
        let handle = unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
        (!handle.is_null()).then_some(WaitEvent(handle))
    }

    unsafe fn register(device: &Device, event: &WaitEvent) -> bool {
        // HSA_WAIT_EVENT 只有一个成员：事件句柄。
        let mut input = event.0 as usize;
        let mut returned: u32 = 0;
        let mut out = [0u8; 256];
        let ok = unsafe {
            DeviceIoControl(
                device.0,
                IOCTL_REGISTER_EVENT,
                &mut input as *mut usize as *mut core::ffi::c_void,
                std::mem::size_of::<usize>() as u32,
                out.as_mut_ptr() as *mut core::ffi::c_void,
                out.len() as u32,
                &mut returned,
                std::ptr::null_mut(),
            )
        };
        ok != 0
    }

    unsafe fn take_notification(device: &Device) -> Option<u64> {
        let mut value: u64 = 0;
        let mut returned: u32 = 0;
        let ok = unsafe {
            DeviceIoControl(
                device.0,
                IOCTL_GET_NOTIFY,
                std::ptr::null_mut(),
                0,
                &mut value as *mut u64 as *mut core::ffi::c_void,
                std::mem::size_of::<u64>() as u32,
                &mut returned,
                std::ptr::null_mut(),
            )
        };
        (ok != 0).then_some(value)
    }

    /// 后台线程：连上桥、等事件、把每条事件交给 `handler`。
    ///
    /// 打开失败（原厂 FnKey 独占设备）时每 10 秒重试一次；断线后同样重连，
    /// 这样装完原厂软件又卸载的情况不需要重启面板。
    pub fn spawn(handler: impl Fn(FnEvent) + Send + 'static) -> bool {
        std::thread::Builder::new()
            .name("clevo-fnkeys".to_string())
            .spawn(move || {
                loop {
                    let Some(device) = (unsafe { open_device() }) else {
                        STATE.store(2, Ordering::Relaxed);
                        std::thread::sleep(std::time::Duration::from_millis(RETRY_MS));
                        continue;
                    };
                    let Some(event) = (unsafe { create_event() }) else {
                        STATE.store(3, Ordering::Relaxed);
                        std::thread::sleep(std::time::Duration::from_millis(RETRY_MS));
                        continue;
                    };
                    if !unsafe { register(&device, &event) } {
                        STATE.store(2, Ordering::Relaxed);
                        std::thread::sleep(std::time::Duration::from_millis(RETRY_MS));
                        continue;
                    }
                    STATE.store(1, Ordering::Relaxed);
                    crate::log_line("fnkeys: listening on ACPI bridge");
                    loop {
                        let waited =
                            unsafe { WaitForSingleObject(event.0, WAIT_TIMEOUT_MS) };
                        if waited != 0 {
                            // 超时：继续等，顺便让线程有机会被回收。
                            continue;
                        }
                        unsafe { ResetEvent(event.0) };
                        match unsafe { take_notification(&device) } {
                            Some(raw) => {
                                let event = FnEvent::new(raw);
                                crate::log_line(&format!("fnkeys: {}", event.describe()));
                                handler(event);
                            }
                            None => {
                                STATE.store(3, Ordering::Relaxed);
                                crate::log_line("fnkeys: notification read failed, reconnecting");
                                break;
                            }
                        }
                    }
                    std::thread::sleep(std::time::Duration::from_millis(3_000));
                }
            })
            .is_ok()
    }
}

#[cfg(windows)]
pub use imp::{spawn, state};

#[cfg(not(windows))]
pub fn state() -> ListenerState {
    ListenerState::Unavailable
}

#[cfg(not(windows))]
pub fn spawn(_handler: impl Fn(FnEvent) + Send + 'static) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_event_splits_into_id_and_data() {
        // 原厂把 ev 放在低字节、data 放在高字节。
        let event = FnEvent::new(0x0000_0000_0000_0159);
        assert_eq!(event.id, id::MODE_CYCLE);
        assert_eq!(event.data, 1);
        assert!(event.describe().contains("ev=89"));
    }

    #[test]
    fn listener_states_have_chinese_labels() {
        assert_eq!(ListenerState::Listening.label(), "监听中");
        assert_eq!(ListenerState::Unavailable.label(), "不可用");
    }
}