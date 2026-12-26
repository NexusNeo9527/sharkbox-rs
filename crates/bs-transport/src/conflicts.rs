use serde::{Deserialize, Serialize};
use sysinfo::{ProcessesToUpdate, System};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const CONFLICT_TARGETS: &[&str] = &[
    "BlackSharkEquipmentBox.exe",
    "BlackSharkService.exe",
    "Brb02Service.exe",
    "Brb03Service.exe",
    "BluetoothCommAgent.exe",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConflictingProcess {
    pub pid: u32,
    pub name: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StopResult {
    pub pid: u32,
    pub name: String,
    pub stopped: bool,
    pub error: Option<String>,
}

/// Detects running official Black Shark processes that can hold an exclusive BLE lock.
pub fn detect_official_conflicts() -> Vec<ConflictingProcess> {
    let mut sys = System::new();
    sys.refresh_processes(ProcessesToUpdate::All, true);
    let mut found = Vec::new();

    for (pid, proc_) in sys.processes() {
        let name = proc_.name().to_string_lossy().to_string();
        if let Some(target) = CONFLICT_TARGETS
            .iter()
            .find(|t| t.eq_ignore_ascii_case(&name))
        {
            let reason = if target.eq_ignore_ascii_case("Brb02Service.exe") {
                "独占占用 BRB02 BLE GATT AE30 通道".to_string()
            } else if target.eq_ignore_ascii_case("BlackSharkEquipmentBox.exe") {
                "官方主程序，可能抢占散热器蓝牙连接".to_string()
            } else if target.eq_ignore_ascii_case("BlackSharkService.exe") {
                "官方守护服务（可能会自动拉起 Brb02Service）".to_string()
            } else if target.eq_ignore_ascii_case("Brb03Service.exe") {
                "官方 BRB03 后台服务".to_string()
            } else {
                "官方蓝牙代理进程".to_string()
            };
            found.push(ConflictingProcess {
                pid: pid.as_u32(),
                name,
                reason,
            });
        }
    }

    found.sort_by_key(|c| c.pid);
    found
}

/// Attempts to terminate user-session official Black Shark processes cleanly.
/// For `BlackSharkService.exe`, attempts `sc.exe stop BlackSharkService` first.
pub fn stop_official_conflicts() -> Vec<StopResult> {
    let conflicts = detect_official_conflicts();
    let mut results = Vec::new();

    for c in conflicts {
        if c.name.eq_ignore_ascii_case("BlackSharkService.exe") {
            use std::os::windows::process::CommandExt;
            let sc_ok = std::process::Command::new("sc.exe")
                .args(["stop", "BlackSharkService"])
                .creation_flags(CREATE_NO_WINDOW)
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false);
            if sc_ok {
                results.push(StopResult {
                    pid: c.pid,
                    name: c.name,
                    stopped: true,
                    error: None,
                });
                continue;
            }
        }
        let res = unsafe {
            match OpenProcess(PROCESS_TERMINATE, false, c.pid) {
                Ok(handle) => {
                    let ok = TerminateProcess(handle, 0);
                    let _ = CloseHandle(handle);
                    ok.map_err(|e| e.to_string())
                }
                Err(e) => Err(e.to_string()),
            }
        };
        match res {
            Ok(()) => results.push(StopResult {
                pid: c.pid,
                name: c.name,
                stopped: true,
                error: None,
            }),
            Err(err) => {
                let msg = if c.name.eq_ignore_ascii_case("BlackSharkService.exe") {
                    "需要管理员权限停止 BlackSharkService 系统服务".to_string()
                } else {
                    err
                };
                results.push(StopResult {
                    pid: c.pid,
                    name: c.name,
                    stopped: false,
                    error: Some(msg),
                });
            }
        }
    }

    results
}
