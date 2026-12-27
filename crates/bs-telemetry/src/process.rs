use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use sysinfo::{ProcessesToUpdate, System};
use windows::core::PWSTR;
use windows::Win32::Foundation::{CloseHandle, RECT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::Storage::FileSystem::GetDriveTypeW;
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForegroundInfo {
    pub pid: u32,
    pub process_name: String,
    pub exe_path: String,
    pub window_title: String,
    pub is_fullscreen: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunningProcess {
    pub pid: u32,
    pub name: String,
    pub exe_path: String,
    pub is_foreground: bool,
    pub is_fullscreen: bool,
    pub window_title: String,
}

pub fn get_foreground_info() -> Option<ForegroundInfo> {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() {
            return None;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return None;
        }

        let mut title_buf = [0u16; 512];
        let title_len = GetWindowTextW(hwnd, &mut title_buf);
        let window_title = if title_len > 0 {
            String::from_utf16_lossy(&title_buf[..title_len as usize])
        } else {
            String::new()
        };

        let mut exe_path = String::new();
        if let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            let mut path_buf = [0u16; 1024];
            let mut size = path_buf.len() as u32;
            if QueryFullProcessImageNameW(
                handle,
                PROCESS_NAME_WIN32,
                PWSTR(path_buf.as_mut_ptr()),
                &mut size,
            )
            .is_ok()
            {
                exe_path = String::from_utf16_lossy(&path_buf[..size as usize]);
            }
            let _ = CloseHandle(handle);
        }

        let process_name = PathBuf::from(&exe_path)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();

        // Check fullscreen by comparing window rect against its monitor bounds.
        let mut is_fullscreen = false;
        let mut win_rect = RECT::default();
        if GetWindowRect(hwnd, &mut win_rect).is_ok() {
            let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY);
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(hmon, &mut mi).as_bool() {
                let mr = mi.rcMonitor;
                let covers = win_rect.left <= mr.left
                    && win_rect.top <= mr.top
                    && win_rect.right >= mr.right
                    && win_rect.bottom >= mr.bottom;
                // Exclude desktop shell/lock/start windows from fullscreen game detection
                let lower = process_name.to_ascii_lowercase();
                if covers
                    && lower != "explorer.exe"
                    && lower != "shellexperiencehost.exe"
                    && lower != "lockapp.exe"
                    && lower != "searchhost.exe"
                    && lower != "startmenuexperiencehost.exe"
                {
                    is_fullscreen = true;
                }
            }
        }

        Some(ForegroundInfo {
            pid,
            process_name,
            exe_path,
            window_title,
            is_fullscreen,
        })
    }
}

pub struct ProcessMonitor {
    sys: System,
}

impl Default for ProcessMonitor {
    fn default() -> Self {
        Self::new()
    }
}

impl ProcessMonitor {
    pub fn new() -> Self {
        Self { sys: System::new() }
    }

    pub fn snapshot(&mut self) -> (Option<ForegroundInfo>, Vec<RunningProcess>) {
        self.sys.refresh_processes(ProcessesToUpdate::All, true);
        let fg = get_foreground_info();
        let fg_pid = fg.as_ref().map(|f| f.pid);
        let mut list = Vec::new();

        for (pid, p) in self.sys.processes() {
            let pid_u = pid.as_u32();
            let name = p.name().to_string_lossy().to_string();
            let exe_path = p
                .exe()
                .map(|e| e.to_string_lossy().to_string())
                .unwrap_or_default();
            let is_fg = fg_pid == Some(pid_u);
            let (is_fullscreen, window_title) = if is_fg {
                if let Some(ref f) = fg {
                    (f.is_fullscreen, f.window_title.clone())
                } else {
                    (false, String::new())
                }
            } else {
                (false, String::new())
            };
            list.push(RunningProcess {
                pid: pid_u,
                name,
                exe_path,
                is_foreground: is_fg,
                is_fullscreen,
                window_title,
            });
        }

        // Sort foreground first, then alphabetically for clean UI picker
        list.sort_by(|a, b| {
            b.is_foreground
                .cmp(&a.is_foreground)
                .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
        });
        (fg, list)
    }
}

/// Detects existing common game library directories across mounted Windows drives.
pub fn scan_game_directories() -> Vec<String> {
    let relative_candidates = [
        r"Program Files (x86)\Steam\steamapps\common",
        r"Steam\steamapps\common",
        r"SteamLibrary\steamapps\common",
        r"Games",
        r"XboxGames",
        r"WeGameApps",
        r"Program Files\Epic Games",
        r"Epic Games",
        r"Riot Games",
    ];
    let mut found = Vec::new();
    for letter in b'C'..=b'Z' {
        let drive = format!("{}:\\", letter as char);
        let wide: Vec<u16> = drive.encode_utf16().chain(std::iter::once(0)).collect();
        // Skip network/disconnected/optical drives so scanning never hangs on dead mapped shares.
        // DRIVE_REMOVABLE = 2, DRIVE_FIXED = 3
        let dt = unsafe { GetDriveTypeW(windows::core::PCWSTR(wide.as_ptr())) };
        if dt != 2 && dt != 3 {
            continue;
        }
        if !std::path::Path::new(&drive).exists() {
            continue;
        }
        for rel in relative_candidates {
            let p = PathBuf::from(&drive).join(rel);
            if p.is_dir() {
                found.push(format!("{}\\**", p.to_string_lossy()));
            }
        }
    }
    found.sort();
    found.dedup();
    found
}
