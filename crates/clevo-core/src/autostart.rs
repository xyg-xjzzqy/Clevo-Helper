//! 开机自启。
//!
//! 面板带 `requireAdministrator` 清单（要直接读写 EC），因此**不能用注册表 Run 项**：
//! 登录时由 explorer 以普通权限拉起会触发提权流程，用户不在场时就会静默失败——
//! 现象是「重启后程序根本没启动」。改用「登录触发的计划任务 + 最高权限」：
//! 任务由 Task Scheduler 以完整管理员令牌在用户会话里启动，不弹 UAC，也不会被启动项节流。
//!
//! 任务延迟 20 秒：登录瞬间 DWM / 显卡驱动 / 通知区域都还没就绪，早了窗口会白屏或被吞掉。

/// 计划任务名（与安装脚本、诊断脚本保持一致）。
pub const TASK_NAME: &str = "Clevo Helper";

/// 旧版本写在 `HKCU\...\Run` 里的值名，仅用于清理与迁移。
const LEGACY_RUN_VALUE: &str = "ClevoControlPanel";

/// 登录时传给面板的参数：窗口不创建，只在托盘/热键里待着。
///
/// 面板是常驻工具而不是登录必备程序，开机弹一个 400×640 的面板抢焦点很烦；
/// 用户点托盘图标或按 Ctrl+Q 时才真正建窗（`App::windowless` 的语义正是
/// 「先不建窗，`open()` 再建」）。
pub const START_ARGUMENTS: &str = "--minimized";

#[cfg(windows)]
mod win_impl {
    use super::{LEGACY_RUN_VALUE, START_ARGUMENTS, TASK_NAME};
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Output};
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, RegCloseKey, RegDeleteValueW, RegOpenKeyExW,
    };

    /// 不要给 `schtasks` 弹一个控制台窗口。
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

    fn schtasks(args: &[&str]) -> Result<Output, String> {
        Command::new("schtasks")
            .args(args)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| format!("调用 schtasks 失败：{e}"))
    }

    fn stderr_of(out: &Output) -> String {
        let raw = String::from_utf8_lossy(&out.stderr);
        raw.trim().to_string()
    }

    /// 任务是否存在（`schtasks /Query` 的退出码就是答案）。
    pub fn is_enabled() -> bool {
        matches!(schtasks(&["/Query", "/TN", TASK_NAME]), Ok(o) if o.status.success())
    }

    pub fn set_enabled(enabled: bool) -> Result<(), String> {
        // 无论开还是关，先把旧版本留下的 Run 项清掉，避免每次登录多弹一次提权。
        remove_legacy_run_entry();

        if enabled {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            // 登录后**只在托盘/热键里待着**，不弹面板：开机就抢焦点比不启动更烦。
            // XML 里 Command 是独立元素，路径带空格不需要引号；参数写进 Arguments。
            let action = exe.display().to_string();
            let xml = task_xml(&action, &current_user());
            // 自己写 XML 而不是用 `/SC ONLOGON /RL HIGHEST`：命令行走不到
            // 「电池供电时不阻止启动」和「不限执行时长」这两项，笔记本上会直接不启动。
            let xml_path = std::env::temp_dir().join("clevo-helper-autostart.xml");
            // 任务计划程序**只认带 BOM 的 UTF-16**：写 UTF-8 会得到
            // `错误: 任务 XML 格式错误 … (1,40)::错误: 无法切换编码`。
            std::fs::write(&xml_path, utf16le_with_bom(&xml))
                .map_err(|e| format!("写入任务定义失败：{e}"))?;
            let xml_arg = xml_path.to_string_lossy().to_string();
            let out = schtasks(&["/Create", "/TN", TASK_NAME, "/XML", &xml_arg, "/F"]);
            let _ = std::fs::remove_file(&xml_path);
            let out = out?;
            if out.status.success() {
                Ok(())
            } else {
                Err(format!("创建开机任务失败：{}", stderr_of(&out)))
            }
        } else {
            let out = schtasks(&["/Delete", "/TN", TASK_NAME, "/F"])?;
            if out.status.success() {
                return Ok(());
            }
            let msg = stderr_of(&out);
            // 任务本来就不存在，视为已经关闭。
            if msg.contains("找不到") || msg.to_lowercase().contains("cannot find") {
                Ok(())
            } else {
                Err(format!("删除开机任务失败：{msg}"))
            }
        }
    }

    /// UTF-16LE + BOM。`schtasks /XML` 不接受 UTF-8。
    pub(super) fn utf16le_with_bom(text: &str) -> Vec<u8> {
        let mut out = Vec::with_capacity(text.len() * 2 + 2);
        out.extend_from_slice(&[0xFF, 0xFE]);
        for unit in text.encode_utf16() {
            out.extend_from_slice(&unit.to_le_bytes());
        }
        out
    }

    /// 任务定义里的路径/用户名按 XML 规则转义（`&` 在路径里合法，不转义会让 XML 解析失败）。
    fn escape_xml(raw: &str) -> String {
        let mut out = String::with_capacity(raw.len());
        for ch in raw.chars() {
            match ch {
                '&' => out.push_str("&amp;"),
                '<' => out.push_str("&lt;"),
                '>' => out.push_str("&gt;"),
                '"' => out.push_str("&quot;"),
                '\'' => out.push_str("&apos;"),
                other => out.push(other),
            }
        }
        out
    }

    /// `DOMAIN\user`，计划任务的 `UserId` 需要带域（本地账户就是 `COMPUTERNAME\user`）。
    fn current_user() -> String {
        let user = std::env::var("USERNAME").unwrap_or_default();
        match std::env::var("USERDOMAIN") {
            Ok(domain) if !domain.is_empty() => format!("{domain}\\{user}"),
            _ => user,
        }
    }

    /// 登录任务定义。
    /// 三个非默认项是有原因的：
    /// - `RunLevel HighestAvailable`：面板要直写 EC，普通权限会被拦；任务方式不会弹 UAC。
    /// - `DisallowStartIfOnBatteries/StopIfGoingOnBatteries = false`：默认 true，
    ///   笔记本用电池开机时任务会被直接跳过——这正是"重启后没启动"的一半原因。
    /// - `ExecutionTimeLimit PT0S`：常驻程序不能被 3 天后自动结束。
    pub(super) fn task_xml(action: &str, user: &str) -> String {
        let action = escape_xml(action);
        let user = escape_xml(user);
        let arguments = escape_xml(START_ARGUMENTS);
        format!(
            r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>Clevo Helper 面板：登录后启动，右下角常驻。</Description>
  </RegistrationInfo>
  <Triggers>
    <LogonTrigger>
      <Enabled>true</Enabled>
      <UserId>{user}</UserId>
      <Delay>PT20S</Delay>
    </LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <UserId>{user}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>HighestAvailable</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>true</AllowHardTerminate>
    <StartWhenAvailable>true</StartWhenAvailable>
    <RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable>
    <IdleSettings>
      <StopOnIdleEnd>false</StopOnIdleEnd>
      <RestartOnIdle>false</RestartOnIdle>
    </IdleSettings>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <Enabled>true</Enabled>
    <Hidden>false</Hidden>
    <RunOnlyIfIdle>false</RunOnlyIfIdle>
    <WakeToRun>false</WakeToRun>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>7</Priority>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>{action}</Command>
      <Arguments>{arguments}</Arguments>
    </Exec>
  </Actions>
</Task>
"#
        )
    }

    fn to_wide(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(Some(0)).collect()
    }

    fn remove_legacy_run_entry() {
        let subkey = to_wide(RUN_SUBKEY);
        let name = to_wide(LEGACY_RUN_VALUE);
        let mut hkey: HKEY = std::ptr::null_mut();
        let status = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                subkey.as_ptr(),
                0,
                KEY_SET_VALUE,
                &mut hkey,
            )
        };
        if status != ERROR_SUCCESS {
            return;
        }
        unsafe {
            RegDeleteValueW(hkey, name.as_ptr());
            RegCloseKey(hkey);
        }
    }
}

pub fn is_auto_start_enabled() -> bool {
    #[cfg(windows)]
    {
        win_impl::is_enabled()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

pub fn set_auto_start_enabled(enabled: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        win_impl::set_enabled(enabled)
    }
    #[cfg(not(windows))]
    {
        let _ = enabled;
        Ok(())
    }
}

#[cfg(windows)]
mod tests {
    #[test]
    fn task_name_matches_the_installer_scripts() {
        // 安装/诊断脚本里写死了同一个名字，改名字必须两边一起改。
        assert_eq!(super::TASK_NAME, "Clevo Helper");
    }

    #[test]
    fn task_xml_keeps_the_settings_a_laptop_needs() {
        let xml = super::win_impl::task_xml(
            r"C:\Program Files\ClevoControlPanel-v2.0.1\clevo-app.exe",
            r"DESKTOP\X",
        );
        // 电池供电不阻止、切电池不停止：笔记本上这两项是"开机没启动"的直接原因。
        assert!(xml.contains("<DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>"));
        assert!(xml.contains("<StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>"));
        // 常驻程序不能有执行时长上限，且必须以最高权限在交互会话里跑。
        assert!(xml.contains("<ExecutionTimeLimit>PT0S</ExecutionTimeLimit>"));
        assert!(xml.contains("<RunLevel>HighestAvailable</RunLevel>"));
        assert!(xml.contains("<LogonType>InteractiveToken</LogonType>"));
        assert!(xml.contains("<Delay>PT20S</Delay>"));
        assert!(xml.contains(
            r"<Command>C:\Program Files\ClevoControlPanel-v2.0.1\clevo-app.exe</Command>"
        ));
        // 登录后只在托盘里待着：任务必须带 --minimized，否则开机就弹面板抢焦点。
        assert!(xml.contains(r"<Arguments>--minimized</Arguments>"));
        assert!(xml.contains(r"<UserId>DESKTOP\X</UserId>"));
    }

    #[test]
    fn task_xml_escapes_ampersands_in_paths() {
        let xml = super::win_impl::task_xml(r"C:\A&B\clevo.exe", "PC\\user");
        assert!(xml.contains(r"<Command>C:\A&amp;B\clevo.exe</Command>"));
        assert!(!xml.contains("A&B"));
    }

    #[test]
    fn task_xml_round_trips_as_utf16_with_bom() {
        let xml = super::win_impl::task_xml(r"C:\clevo.exe", r"PC\user");
        let bytes = super::win_impl::utf16le_with_bom(&xml);
        // schtasks 只认 UTF-16：BOM 必须是 FF FE，声明也要写 UTF-16。
        assert_eq!(&bytes[..2], &[0xFF, 0xFE]);
        assert!(xml.contains(r#"encoding="UTF-16""#));
        let decoded: Vec<u16> = bytes[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        assert_eq!(String::from_utf16(&decoded).unwrap(), xml);
    }
}
