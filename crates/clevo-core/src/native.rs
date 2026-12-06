use crate::constants::{self, app_settings};
use libloading::{Library, Symbol};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

type FnGetDchuDataInteger = unsafe extern "system" fn(i32, *mut i32) -> i32;
type FnGetDchuDataBuffer = unsafe extern "system" fn(i32, *mut u8) -> i32;
type FnSetDchuData = unsafe extern "system" fn(i32, *const u8, i32) -> i32;
type FnSetDchuDataEx = unsafe extern "system" fn(i32, *const u8, i32, *mut u8) -> i32;
type FnReadAppSettings = unsafe extern "system" fn(i32, i32, i32, *mut u8) -> i32;
type FnWriteAppSettings = unsafe extern "system" fn(i32, i32, i32, *const u8) -> i32;

/// Abstraction over DCHU/EC transport for live hardware and unit tests.
pub trait DchuTransport: Send + Sync {
    fn probe(&self) -> bool;
    fn read_telemetry(&self, buffer: &mut [u8]) -> i32;
    fn try_read_wmi(&self, command: i32) -> Option<i32>;
    fn try_read_wmi_buffer(&self, command: i32, buffer: &mut [u8]) -> bool;
    fn try_read_settings(&self, key: i32, length: usize) -> Option<Vec<u8>>;
    fn try_write_settings(&self, key: i32, data: &[u8]) -> bool;
    fn try_send_command(&self, command: i32, payload: &[u8]) -> bool;
    fn try_send_command_ex(&self, _command: i32, _payload: &[u8], _out_buf: &mut [u8]) -> bool {
        false
    }
    fn last_error_detail(&self) -> Option<String> {
        None
    }
}

struct LoadedDchu {
    path: PathBuf,
    _lib: Library,
    get_int: FnGetDchuDataInteger,
    get_buf: FnGetDchuDataBuffer,
    set_data: FnSetDchuData,
    set_data_ex: Option<FnSetDchuDataEx>,
    read_settings: FnReadAppSettings,
    write_settings: FnWriteAppSettings,
}

// SAFETY: Every call through LoadedDchu is serialized behind DchuNative::lock.
unsafe impl Send for LoadedDchu {}
unsafe impl Sync for LoadedDchu {}

impl LoadedDchu {
    fn open(path: &Path) -> Option<Self> {
        // SAFETY: Loading OEM InsydeDCHU.dll from known local or OEM paths.
        let lib = unsafe { Library::new(path) }.ok()?;
        unsafe {
            let get_int: Symbol<FnGetDchuDataInteger> =
                lib.get(b"GetDCHU_Data_Integer\0").ok()?;
            let get_buf: Symbol<FnGetDchuDataBuffer> =
                lib.get(b"GetDCHU_Data_Buffer\0").ok()?;
            let set_data: Symbol<FnSetDchuData> = lib.get(b"SetDCHU_Data\0").ok()?;
            let set_data_ex = lib
                .get::<FnSetDchuDataEx>(b"SetDCHU_DataEx\0")
                .ok()
                .map(|s| *s);
            let read_settings: Symbol<FnReadAppSettings> =
                lib.get(b"ReadAppSettings\0").ok()?;
            let write_settings: Symbol<FnWriteAppSettings> =
                lib.get(b"WriteAppSettings\0").ok()?;

            Some(Self {
                path: path.to_path_buf(),
                get_int: *get_int,
                get_buf: *get_buf,
                set_data: *set_data,
                set_data_ex,
                read_settings: *read_settings,
                write_settings: *write_settings,
                _lib: lib,
            })
        }
    }

    /// Higher is better. `SetDCHU_DataEx` is what carries the request/response
    /// commands (GPU output mode, battery charge limit, Fn lock), so a dll copy
    /// that exports it is strictly more useful than one that does not.
    fn capability_score(&self) -> u8 {
        if self.set_data_ex.is_some() { 2 } else { 1 }
    }

    fn try_load() -> Option<Self> {
        let mut best: Option<Self> = None;
        for path in candidate_dll_paths() {
            if !path.exists() {
                continue;
            }
            let Some(dchu) = Self::open(&path) else {
                continue;
            };
            let better = best
                .as_ref()
                .is_none_or(|b| dchu.capability_score() > b.capability_score());
            if better {
                best = Some(dchu);
            }
            if best.as_ref().is_some_and(|b| b.capability_score() == 2) {
                break;
            }
        }
        best
    }
}

fn candidate_dll_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    // 1. OEM / driver-installed InsydeDCHU.dll. The copy shipped with the OEM
    //    Control Center is listed first: on P15-23 class boards the DriverStore
    //    copy only exports SetDCHU_Data, while the Control Center copy also
    //    exports SetDCHU_DataEx -- the entry point that carries the request /
    //    response commands (GPU output mode, charge limit, Fn lock).
    paths.push(PathBuf::from(
        r"C:\Program Files (x86)\ControlCenter\DCHU\InsydeDCHU.dll",
    ));
    paths.push(PathBuf::from(
        r"C:\Program Files\ControlCenter\DCHU\InsydeDCHU.dll",
    ));
    paths.push(PathBuf::from(
        r"C:\Program Files (x86)\ControlCenter\InsydeDCHU.dll",
    ));
    paths.push(PathBuf::from(
        r"C:\Program Files\ControlCenter\InsydeDCHU.dll",
    ));
    paths.push(PathBuf::from(r"C:\Windows\System32\InsydeDCHU.dll"));
    if let Ok(entries) = std::fs::read_dir(r"C:\Windows\System32\DriverStore\FileRepository") {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if name.contains("dchu")
                || name.contains("clevo")
                || name.contains("insyde")
                || name.contains("acpibridge")
            {
                let candidate = entry.path().join("InsydeDCHU.dll");
                if candidate.exists() {
                    paths.push(candidate);
                }
            }
        }
    }

    // 2. Fall back to bundled DLL beside the executable or workspace.
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        paths.push(dir.join("InsydeDCHU.dll"));
        // Also check workspace `dist/InsydeDCHU.dll` when running from `target/{debug,release}`
        if let Some(target_dir) = dir.parent()
            && let Some(root_dir) = target_dir.parent()
        {
            paths.push(root_dir.join("dist").join("InsydeDCHU.dll"));
            paths.push(root_dir.join("InsydeDCHU.dll"));
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        paths.push(cwd.join("InsydeDCHU.dll"));
        paths.push(cwd.join("dist").join("InsydeDCHU.dll"));
    }
    paths
}

/// Production transport for InsydeDCHU.dll. Serializes every native call so the
/// ACPI bridge is never entered concurrently.
pub struct DchuNative {
    lock: Mutex<()>,
    lib: OnceLock<Option<LoadedDchu>>,
}

impl DchuNative {
    pub fn global() -> &'static Self {
        static INSTANCE: OnceLock<DchuNative> = OnceLock::new();
        INSTANCE.get_or_init(|| Self {
            lock: Mutex::new(()),
            lib: OnceLock::new(),
        })
    }

    fn loaded(&self) -> Option<&LoadedDchu> {
        self.lib.get_or_init(LoadedDchu::try_load).as_ref()
    }

    pub fn detected_dll_path(&self) -> Option<String> {
        self.loaded().map(|d| d.path.display().to_string())
    }
}

impl DchuTransport for DchuNative {
    fn probe(&self) -> bool {
        let Some(dchu) = self.loaded() else {
            return false;
        };
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        // 驱动按自己的块大小写，不看调用方缓冲有多长；探测也要给足冗余，
        // 否则这里是栈缓冲被写穿（和 try_read_wmi_buffer 修的是同一类问题）。
        let mut scratch = vec![0u8; constants::DRIVER_SCRATCH_SIZE];
        // SAFETY: `scratch` has DRIVER_SCRATCH_SIZE writable bytes.
        let status = unsafe { (dchu.get_buf)(constants::CMD_FAN_TELEMETRY, scratch.as_mut_ptr()) };
        if status != 0 {
            return true;
        }
        let mut feature = 0i32;
        // SAFETY: `feature` is a valid aligned i32 pointer.
        unsafe { (dchu.get_int)(constants::CMD_GET_SUPPORT_FEATURE, &mut feature) != 0 }
    }

    fn read_telemetry(&self, buffer: &mut [u8]) -> i32 {
        if buffer.len() < constants::BUFFER_SIZE_256 {
            return 0;
        }
        let Some(dchu) = self.loaded() else {
            return 0;
        };
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        // 遥测每秒读一次，是整条链路里最热的一条：这里同样先读到 4096 字节的
        // scratch 再拷回，别把调用方的 256 字节缓冲直接交给驱动。
        let mut scratch = vec![0u8; constants::DRIVER_SCRATCH_SIZE];
        // SAFETY: `scratch` has DRIVER_SCRATCH_SIZE writable bytes.
        let rc = unsafe { (dchu.get_buf)(constants::CMD_FAN_TELEMETRY, scratch.as_mut_ptr()) };
        if rc != 0 {
            let n = buffer.len().min(scratch.len());
            buffer[..n].copy_from_slice(&scratch[..n]);
        }
        rc
    }

    fn try_read_wmi(&self, command: i32) -> Option<i32> {
        let dchu = self.loaded()?;
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut value = 0i32;
        // SAFETY: `value` is a valid i32 pointer.
        let ok = unsafe { (dchu.get_int)(command, &mut value) != 0 };
        ok.then_some(value)
    }

    fn try_read_wmi_buffer(&self, command: i32, buffer: &mut [u8]) -> bool {
        if buffer.len() < constants::BUFFER_SIZE_256 {
            return false;
        }
        let Some(dchu) = self.loaded() else {
            return false;
        };
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        // 驱动不看调用方给的长度，自己按内部块大小整块写：实测 256 字节的缓冲
        // 也会被写穿，堆被踩坏后几百毫秒在别处炸成 0xC0000005。
        // 这里给足冗余，再把调用方要的那部分拷回去。
        let mut scratch = vec![0u8; constants::DRIVER_SCRATCH_SIZE];
        // SAFETY: `scratch` has DRIVER_SCRATCH_SIZE writable bytes.
        let ok = unsafe { (dchu.get_buf)(command, scratch.as_mut_ptr()) != 0 };
        if ok {
            let n = buffer.len().min(scratch.len());
            buffer[..n].copy_from_slice(&scratch[..n]);
        }
        ok
    }

    fn try_read_settings(&self, key: i32, length: usize) -> Option<Vec<u8>> {
        if key < 0 || length == 0 || length > 256 {
            return None;
        }
        let dchu = self.loaded()?;
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        // 驱动不管请求多少字节都会按页写满一整块（实测 256 字节），
        // 所以这里必须给足 256 —— 之前按 `length` 分配（例如 1 字节）会被写穿，
        // 表现为「启动后几百毫秒毫无预兆地 0xC0000005」。
        let mut out = vec![0u8; constants::DRIVER_SCRATCH_SIZE];
        let page = app_settings::page(key);
        let offset = app_settings::offset(key);
        // SAFETY: `out` has 256 writable bytes, which is what the driver writes.
        let ok = unsafe {
            (dchu.read_settings)(page, offset, length as i32, out.as_mut_ptr()) != 0
        };
        if !ok {
            return None;
        }
        out.truncate(length.min(out.len()));
        Some(out)
    }

    fn try_write_settings(&self, key: i32, data: &[u8]) -> bool {
        if key < 0 || data.is_empty() || data.len() > 256 {
            return false;
        }
        let Some(dchu) = self.loaded() else {
            return false;
        };
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let page = app_settings::page(key);
        let offset = app_settings::offset(key);
        // SAFETY: `data` has `data.len()` readable bytes.
        unsafe {
            (dchu.write_settings)(page, offset, data.len() as i32, data.as_ptr()) != 0
        }
    }

    fn try_send_command(&self, command: i32, payload: &[u8]) -> bool {
        if payload.is_empty() {
            return false;
        }
        let Some(dchu) = self.loaded() else {
            return false;
        };
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        // SAFETY: `payload` has `payload.len()` readable bytes.
        unsafe { (dchu.set_data)(command, payload.as_ptr(), payload.len() as i32) != 0 }
    }

    fn try_send_command_ex(&self, command: i32, payload: &[u8], out_buf: &mut [u8]) -> bool {
        if payload.is_empty() || out_buf.len() < constants::BUFFER_SIZE_256 {
            return false;
        }
        let Some(dchu) = self.loaded() else {
            return false;
        };
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(set_data_ex) = dchu.set_data_ex {
            let mut req = vec![0u8; payload.len().max(4096)];
            req[..payload.len()].copy_from_slice(payload);
            let mut resp = vec![0u8; 4096];
            // SAFETY: `req` and `resp` are 4096-byte zeroed buffers so larger EC replies cannot overflow.
            let rc = unsafe {
                set_data_ex(
                    command,
                    req.as_ptr(),
                    payload.len() as i32,
                    resp.as_mut_ptr(),
                )
            };
            let copy_len = out_buf.len().min(resp.len());
            out_buf[..copy_len].copy_from_slice(&resp[..copy_len]);
            return rc != 0;
        }
        // Older dlls (the DriverStore copy on some boards) only export
        // SetDCHU_Data. That entry point is a fire-and-forget write channel: on
        // P15-23 class boards `SetDCHU_Data(4, [30, 0, 0, 0])` does not read the
        // charge limit, it *disables* it. Never emulate a request/response
        // command through it -- report the command as unsupported instead, so
        // the UI hides the control rather than silently changing hardware state.
        false
    }
}
