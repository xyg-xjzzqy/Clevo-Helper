use crate::constants;
use crate::native::DchuTransport;

#[cfg(windows)]
mod imp {
    use super::*;
    use std::sync::Mutex;
    use windows::Win32::Foundation::{RPC_E_CHANGED_MODE, S_FALSE, S_OK};
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
        CoSetProxyBlanket, CoUninitialize, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL,
        RPC_C_IMP_LEVEL_IMPERSONATE,
    };
    use windows::Win32::System::Variant::VARIANT;
    use windows::Win32::System::Wmi::{
        IWbemClassObject, IWbemLocator, IWbemServices, WBEM_FLAG_FORWARD_ONLY,
        WBEM_FLAG_RETURN_IMMEDIATELY, WbemLocator,
    };
    use windows::core::{BSTR, PCWSTR};

    const RPC_C_AUTHN_WINNT: u32 = 10;
    const RPC_C_AUTHZ_NONE: u32 = 0;

    /// COM 套间的“只借用不永久占用”守卫。
    ///
    /// rune 在 UI 线程创建窗口/overlay 时会调 `OleInitialize`，而 `OleInitialize`
    /// 内部是 `CoInitializeEx(STA | DISABLE_OLE1DDE)`；只要该线程已经被任何方式
    /// 初始化过 COM（不论 STA 还是 MTA），这次调用都会返回 `RPC_E_CHANGED_MODE`，
    /// winit 直接 panic。
    ///
    /// 因此我们的 WMI 查询只在需要时临时初始化：线程原本没初始化过，就在作用域
    /// 结束时 `CoUninitialize`，把线程还原成“干净”状态；线程已经初始化过（例如
    /// 窗口已建好），就只借用，绝不 uninit。
    struct ComGuard {
        owned: bool,
    }

    impl ComGuard {
        fn enter() -> Option<Self> {
            unsafe {
                let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                if hr == S_OK {
                    Some(Self { owned: true })
                } else if hr == S_FALSE || hr == RPC_E_CHANGED_MODE {
                    Some(Self { owned: false })
                } else {
                    None
                }
            }
        }
    }

    impl Drop for ComGuard {
        fn drop(&mut self) {
            if self.owned {
                unsafe {
                    CoUninitialize();
                }
            }
        }
    }

    fn exec_clevo_get_res(method: &str, arg: Option<u32>) -> Result<u32, String> {
        unsafe {
            let _com = ComGuard::enter().ok_or("CoInit failed")?;
            let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| format!("Locator:0x{:08X}", e.code().0 as u32))?;
            let ns = BSTR::from(r"root\WMI");
            let services: IWbemServices = locator
                .ConnectServer(
                    &ns,
                    &BSTR::new(),
                    &BSTR::new(),
                    &BSTR::new(),
                    0,
                    &BSTR::new(),
                    None,
                )
                .map_err(|e| format!("Connect:0x{:08X}", e.code().0 as u32))?;
            let _ = CoSetProxyBlanket(
                &services,
                RPC_C_AUTHN_WINNT,
                RPC_C_AUTHZ_NONE,
                PCWSTR::null(),
                RPC_C_AUTHN_LEVEL_CALL,
                RPC_C_IMP_LEVEL_IMPERSONATE,
                None,
                EOAC_NONE,
            );

            // Find first CLEVO_GET instance dynamically (usually ACPI\PNP0C14\0_0)
            let wql = BSTR::from("WQL");
            let query = BSTR::from("SELECT __PATH FROM CLEVO_GET");
            let enumerator = services
                .ExecQuery(
                    &wql,
                    &query,
                    WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                    None,
                )
                .map_err(|e| format!("Query:0x{:08X}", e.code().0 as u32))?;

            let mut objs: [Option<IWbemClassObject>; 1] = [None];
            let mut returned = 0u32;
            let _ = enumerator.Next(2000, &mut objs, &mut returned);
            let inst = objs[0].take().ok_or_else(|| "NoInst".to_string())?;
            let mut path_var = VARIANT::default();
            inst.Get(windows::core::w!("__PATH"), 0, &mut path_var, None, None)
                .map_err(|e| format!("Path:0x{:08X}", e.code().0 as u32))?;
            let inst_path = {
                use windows::Win32::System::Variant::VT_BSTR;
                if path_var.Anonymous.Anonymous.vt == VT_BSTR {
                    path_var.Anonymous.Anonymous.Anonymous.bstrVal.to_string()
                } else {
                    String::new()
                }
            };
            if inst_path.is_empty() {
                return Err("EmptyPath".to_string());
            }

            let class_name = BSTR::from("CLEVO_GET");
            let mut class_obj: Option<IWbemClassObject> = None;
            services
                .GetObject(
                    &class_name,
                    Default::default(),
                    None,
                    Some(&mut class_obj),
                    None,
                )
                .map_err(|e| format!("GetObj:0x{:08X}", e.code().0 as u32))?;
            let class_obj = class_obj.ok_or_else(|| "NoClass".to_string())?;

            let method_bstr = BSTR::from(method);
            let mut in_sig: Option<IWbemClassObject> = None;
            let in_inst = if let Some(val) = arg {
                class_obj
                    .GetMethod(&method_bstr, 0, &mut in_sig, std::ptr::null_mut())
                    .map_err(|e| format!("GetM({method}):0x{:08X}", e.code().0 as u32))?;
                let sig = in_sig.ok_or_else(|| format!("NoSig({method})"))?;
                let spawned = sig
                    .SpawnInstance(0)
                    .map_err(|e| format!("Spawn:0x{:08X}", e.code().0 as u32))?;
                let v = VARIANT::from(val);
                spawned
                    .Put(windows::core::w!("Data"), 0, &v, 0)
                    .map_err(|e| format!("PutData:0x{:08X}", e.code().0 as u32))?;
                Some(spawned)
            } else {
                None
            };

            let inst_bstr = BSTR::from(inst_path.as_str());
            let mut out_params: Option<IWbemClassObject> = None;
            services
                .ExecMethod(
                    &inst_bstr,
                    &method_bstr,
                    Default::default(),
                    None,
                    in_inst.as_ref(),
                    Some(&mut out_params),
                    None,
                )
                .map_err(|e| format!("Exec({method}):0x{:08X}", e.code().0 as u32))?;

            let Some(out) = out_params else {
                // Void WMI write methods (SystemControlFunction / SetPowerMode / SetKBLED) have no out_params on S_OK.
                return Ok(0);
            };
            let mut ret_var = VARIANT::default();
            if out
                .Get(windows::core::w!("Data"), 0, &mut ret_var, None, None)
                .is_ok()
            {
                u32::try_from(&ret_var)
                    .ok()
                    .or_else(|| i32::try_from(&ret_var).ok().map(|v| v as u32))
                    .ok_or_else(|| "BadRet".to_string())
            } else {
                Ok(0)
            }
        }
    }

    fn exec_clevo_get(method: &str, arg: Option<u32>) -> Option<u32> {
        exec_clevo_get_res(method, arg).ok()
    }

    pub struct WmiClevoTransport {
        lock: Mutex<()>,
        last_err: Mutex<String>,
    }

    impl WmiClevoTransport {
        pub fn try_connect() -> Option<Self> {
            exec_clevo_get("BiosSpecialFeature", None)
                .or_else(|| exec_clevo_get("Fan1Info", None))?;
            Some(Self {
                lock: Mutex::new(()),
                last_err: Mutex::new(String::new()),
            })
        }

        pub fn last_error(&self) -> String {
            self.last_err.lock().map(|g| g.clone()).unwrap_or_default()
        }
    }

    impl DchuTransport for WmiClevoTransport {
        fn probe(&self) -> bool {
            let _g = self.lock.lock().unwrap_or_else(|e| e.into_inner());
            exec_clevo_get("Fan1Info", None).is_some()
        }

        fn read_telemetry(&self, buffer: &mut [u8]) -> i32 {
            let _g = self.lock.lock().unwrap_or_else(|e| e.into_inner());
            if buffer.len() < 16 {
                return -1;
            }
            let Some(f1) = exec_clevo_get("Fan1Info", None) else {
                return -1;
            };
            let f2 = exec_clevo_get("Fan2Info", None).unwrap_or(0);
            let rpms = exec_clevo_get("GetFan12RPM", None).unwrap_or(0);

            buffer.fill(0);
            // CLEVO_GET Fan1Info: byte0=duty(0..255), byte2=cpu_temp
            let d1 = ((f1 & 0xFF) * 100 / 255).min(100) as u8;
            let d2 = ((f2 & 0xFF) * 100 / 255).min(100) as u8;
            let cpu_t = ((f1 >> 16) & 0xFF) as u8;
            let gpu_t = ((f2 >> 16) & 0xFF) as u8;

            let raw1 = (rpms & 0xFFFF) as u16;
            let raw2 = ((rpms >> 16) & 0xFFFF) as u16;
            let rpm1 = if raw1 > 0 {
                (2_156_220u32 / u32::from(raw1)).min(9999) as u16
            } else {
                0
            };
            let rpm2 = if raw2 > 0 {
                (2_156_220u32 / u32::from(raw2)).min(9999) as u16
            } else {
                0
            };

            buffer[0] = d1;
            buffer[1] = d2;
            buffer[2] = cpu_t;
            buffer[3] = gpu_t;
            buffer[6..8].copy_from_slice(&rpm1.to_le_bytes());
            buffer[8..10].copy_from_slice(&rpm2.to_le_bytes());
            0
        }

        fn try_read_wmi(&self, command: i32) -> Option<i32> {
            let _g = self.lock.lock().unwrap_or_else(|e| e.into_inner());
            let method = match command {
                constants::CMD_BIOS_SPECIAL_FEATURE => "BiosSpecialFeature",
                99 => "Fan1Info",
                100 => "Fan2Info",
                _ => return None,
            };
            exec_clevo_get(method, None).map(|v| v as i32)
        }

        fn try_read_wmi_buffer(&self, _command: i32, _buffer: &mut [u8]) -> bool {
            false
        }

        fn try_read_settings(&self, _key: i32, _length: usize) -> Option<Vec<u8>> {
            None
        }

        fn try_write_settings(&self, _key: i32, _data: &[u8]) -> bool {
            false
        }

        fn try_send_command(&self, command: i32, payload: &[u8]) -> bool {
            let _g = self.lock.lock().unwrap_or_else(|e| e.into_inner());
            if payload.len() < 4 {
                return false;
            }
            let arg = u32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]]);
            if command == constants::CMD_SYS_CONTROL {
                match exec_clevo_get_res("SystemControlFunction", Some(arg)) {
                    Ok(_) => return true,
                    Err(e1) => {
                        // Fallback for 9th-gen / older Clevo CLEVO_GET WMI BIOSes (e.g., NH5x_7xRCx,RDx)
                        if payload[3] == constants::SUB_POWER_MODE {
                            match exec_clevo_get_res("SetPowerMode", Some(u32::from(payload[0]))) {
                                Ok(_) => return true,
                                Err(e2) => {
                                    if let Ok(mut g) = self.last_err.lock() {
                                        *g = format!("{e1} | {e2}");
                                    }
                                    return false;
                                }
                            }
                        }
                        if let Ok(mut g) = self.last_err.lock() {
                            *g = e1;
                        }
                        return false;
                    }
                }
            }
            if command == constants::CMD_KB_LED {
                match exec_clevo_get_res("SetKBLED", Some(arg)) {
                    Ok(_) => return true,
                    Err(e) => {
                        if let Ok(mut g) = self.last_err.lock() {
                            *g = e;
                        }
                        return false;
                    }
                }
            }
            false
        }

        fn try_send_command_ex(&self, _command: i32, _payload: &[u8], _out_buf: &mut [u8]) -> bool {
            false
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;

    pub struct WmiClevoTransport;

    impl WmiClevoTransport {
        pub fn try_connect() -> Option<Self> {
            None
        }
        pub fn last_error(&self) -> String {
            String::new()
        }
    }

    impl DchuTransport for WmiClevoTransport {
        fn probe(&self) -> bool {
            false
        }
        fn read_telemetry(&self, _buffer: &mut [u8]) -> i32 {
            -1
        }
        fn try_read_wmi(&self, _command: i32) -> Option<i32> {
            None
        }
        fn try_read_wmi_buffer(&self, _command: i32, _buffer: &mut [u8]) -> bool {
            false
        }
        fn try_read_settings(&self, _key: i32, _length: usize) -> Option<Vec<u8>> {
            None
        }
        fn try_write_settings(&self, _key: i32, _data: &[u8]) -> bool {
            false
        }
        fn try_send_command(&self, _command: i32, _payload: &[u8]) -> bool {
            false
        }
        fn try_send_command_ex(&self, _command: i32, _payload: &[u8], _out_buf: &mut [u8]) -> bool {
            false
        }
    }
}

pub use imp::WmiClevoTransport;
