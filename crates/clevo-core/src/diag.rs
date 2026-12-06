use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum TransportKind {
    InsydeDchu,
    WmiClevoGet,
    #[default]
    Mock,
}

impl TransportKind {
    pub fn badge_label(self) -> &'static str {
        match self {
            Self::InsydeDchu => "EC",
            Self::WmiClevoGet => "WMI",
            Self::Mock => "模拟",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::InsydeDchu => "InsydeDCHU + AcpiBridge",
            Self::WmiClevoGet => "WMI (CLEVO_GET)",
            Self::Mock => "模拟模式（未连接硬件）",
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HardwareDiagnostics {
    pub system_manufacturer: String,
    pub system_product: String,
    pub baseboard_product: String,
    pub acpi_clv0001_present: bool,
    pub acpi_bridge_bound: bool,
    pub dchu_dll_loaded: bool,
    pub dchu_probe_ok: bool,
    pub wmi_clevo_ok: bool,
    pub transport: TransportKind,
}

impl HardwareDiagnostics {
    pub fn machine_label(&self) -> String {
        let clean = |s: &str| -> String {
            let trimmed = s.trim();
            if trimmed.contains('\\') || trimmed.contains('/') || trimmed.ends_with(".dll") {
                String::new()
            } else {
                trimmed.to_string()
            }
        };
        let m = clean(&self.system_manufacturer);
        let p = clean(&self.system_product);
        let b = clean(&self.baseboard_product);
        match (m.is_empty(), p.is_empty(), b.is_empty()) {
            (false, false, _) => format!("{m} {p}"),
            (_, false, _) => p,
            (_, _, false) => b,
            _ => "未知机型".to_string(),
        }
    }

    pub fn summary(&self) -> String {
        match self.transport {
            TransportKind::InsydeDchu => "已通过 InsydeDCHU + AcpiBridge 连接 EC".to_string(),
            TransportKind::WmiClevoGet => "已通过 WMI (CLEVO_GET) 兼容通道连接 EC".to_string(),
            TransportKind::Mock => {
                if self.acpi_clv0001_present && !self.acpi_bridge_bound {
                    "检测到 ACPI\\CLV0001，但缺少 AcpiBridge 驱动，请安装原厂驱动".to_string()
                } else if self.acpi_clv0001_present && !self.dchu_dll_loaded {
                    "未找到 InsydeDCHU.dll，请将其放在程序同级目录".to_string()
                } else if self.acpi_clv0001_present && !self.dchu_probe_ok {
                    "AcpiBridge 探测未通过，请尝试以管理员身份运行或检查原厂服务".to_string()
                } else {
                    "未检测到蓝天 ACPI/WMI 控制接口（可能为非蓝天模具）".to_string()
                }
            }
        }
    }
}

#[cfg(windows)]
pub fn collect_system_board_info() -> (String, String, String, bool, bool) {
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_LOCAL_MACHINE, KEY_READ, REG_SZ, RegCloseKey, RegEnumKeyExW, RegOpenKeyExW,
        RegQueryValueExW,
    };

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn read_reg_str(subkey: &str, value_name: &str) -> String {
        let mut hkey: HKEY = std::ptr::null_mut();
        let sub_w = wide(subkey);
        let rc =
            unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, sub_w.as_ptr(), 0, KEY_READ, &mut hkey) };
        if rc != 0 || hkey.is_null() {
            return String::new();
        }
        let val_w = wide(value_name);
        let mut typ = 0u32;
        let mut buf = [0u16; 256];
        let mut bytes = (buf.len() * 2) as u32;
        let qrc = unsafe {
            RegQueryValueExW(
                hkey,
                val_w.as_ptr(),
                std::ptr::null(),
                &mut typ,
                buf.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        unsafe { RegCloseKey(hkey) };
        if qrc != 0 || typ != REG_SZ {
            return String::new();
        }
        let len = (bytes as usize / 2).min(buf.len());
        let s = String::from_utf16_lossy(&buf[..len]);
        s.trim_end_matches('\0').trim().to_string()
    }

    fn check_clv0001() -> (bool, bool) {
        let mut hkey: HKEY = std::ptr::null_mut();
        let sub_w = wide(r"SYSTEM\CurrentControlSet\Enum\ACPI\CLV0001");
        let rc =
            unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, sub_w.as_ptr(), 0, KEY_READ, &mut hkey) };
        if rc != 0 || hkey.is_null() {
            return (false, false);
        }
        let mut present = false;
        let mut bound = false;
        let mut idx = 0u32;
        loop {
            let mut name_buf = [0u16; 128];
            let mut name_len = name_buf.len() as u32;
            let erc = unsafe {
                RegEnumKeyExW(
                    hkey,
                    idx,
                    name_buf.as_mut_ptr(),
                    &mut name_len,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                )
            };
            if erc != 0 {
                break;
            }
            present = true;
            let instance = String::from_utf16_lossy(&name_buf[..name_len as usize]);
            let inst_path = format!(r"SYSTEM\CurrentControlSet\Enum\ACPI\CLV0001\{instance}");
            let svc = read_reg_str(&inst_path, "Service");
            if !svc.is_empty() {
                bound = true;
            }
            idx += 1;
        }
        unsafe { RegCloseKey(hkey) };
        (present, bound)
    }

    let mfg = read_reg_str(r"HARDWARE\DESCRIPTION\System\BIOS", "SystemManufacturer");
    let prod = read_reg_str(r"HARDWARE\DESCRIPTION\System\BIOS", "SystemProductName");
    let board = read_reg_str(r"HARDWARE\DESCRIPTION\System\BIOS", "BaseBoardProduct");
    let (clv_present, clv_bound) = check_clv0001();
    (mfg, prod, board, clv_present, clv_bound)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn machine_label_never_contains_paths() {
        let diag = HardwareDiagnostics {
            system_manufacturer: "COLORFUL".to_string(),
            system_product: "P15 24".to_string(),
            baseboard_product: "P15 24".to_string(),
            ..Default::default()
        };
        assert_eq!(diag.machine_label(), "COLORFUL P15 24");
        let info = collect_system_board_info();
        eprintln!("BOARD_INFO={info:?}");
        assert!(
            !info.1.contains("InsydeDCHU"),
            "unexpected product: {:?}",
            info
        );
        let (_svc, live_diag) = crate::hw::create_hw_service_with_diag();
        eprintln!("LIVE_DIAG={live_diag:?}");
        assert!(!live_diag.machine_label().contains("InsydeDCHU"));
    }
}

#[cfg(not(windows))]
pub fn collect_system_board_info() -> (String, String, String, bool, bool) {
    (
        "Clevo".to_string(),
        "MockLaptop".to_string(),
        "MockBoard".to_string(),
        false,
        false,
    )
}
