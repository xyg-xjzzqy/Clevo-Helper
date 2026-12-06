use std::process::Command;

pub const OEM_SERVICE_NAME: &str = "CCDCHUService";

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn run_sc(args: &[&str]) -> Result<String, String> {
    let mut cmd = Command::new("sc.exe");
    cmd.args(args);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let output = cmd.output().map_err(|e| e.to_string())?;
    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    if output.status.success() {
        Ok(stdout)
    } else {
        Err(format!("{stdout}{stderr}").trim().to_string())
    }
}

pub fn is_oem_service_installed() -> bool {
    match run_sc(&["query", OEM_SERVICE_NAME]) {
        Ok(out) => !out.contains("FAILED 1060"),
        Err(err) => !err.contains("1060"),
    }
}

pub fn is_oem_service_running() -> bool {
    match run_sc(&["query", OEM_SERVICE_NAME]) {
        Ok(out) => out.contains("STATE") && out.contains("RUNNING"),
        Err(_) => false,
    }
}

pub fn stop_oem_service() -> Result<(), String> {
    run_sc(&["stop", OEM_SERVICE_NAME]).map(|_| ())
}

pub fn start_oem_service() -> Result<(), String> {
    run_sc(&["start", OEM_SERVICE_NAME]).map(|_| ())
}
