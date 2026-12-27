use std::ffi::c_void;

use serde::{Deserialize, Serialize};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WinHttpSetTimeouts, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
    WINHTTP_FLAG_SECURE, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
};

const GITHUB_API_HOST: &str = "api.github.com";
const GITHUB_RELEASE_PATH: &str = "/repos/NexusNeo9527/sharkbox-rs/releases/latest";
const GITHUB_ALLOWED_PREFIX: &str = "https://github.com/";
const MAX_RESPONSE_BYTES: usize = 2 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateCheckResult {
    pub current_version: String,
    pub latest_version: String,
    pub has_update: bool,
    pub release_url: String,
    pub release_notes: String,
    pub msi_download_url: Option<String>,
    pub nsis_download_url: Option<String>,
    pub published_at: Option<String>,
}

fn parse_semver(s: &str) -> Option<(u64, u64, u64, Option<String>)> {
    let trimmed = s.trim().trim_start_matches(['v', 'V']);
    let without_build = trimmed.split('+').next()?;
    let (core, pre) = match without_build.split_once('-') {
        Some((c, p)) => (c, (!p.trim().is_empty()).then(|| p.trim().to_string())),
        None => (without_build, None),
    };
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    Some((major, minor, patch, pre))
}

/// Returns `true` if `latest` represents a strictly higher version than `current`,
/// treating stable releases as newer than pre-releases of the same `(major, minor, patch)`.
pub fn is_newer_version(current: &str, latest: &str) -> bool {
    match (parse_semver(current), parse_semver(latest)) {
        (Some((cmaj, cmin, cpat, cpre)), Some((lmaj, lmin, lpat, lpre))) => {
            (lmaj, lmin, lpat, lpre.is_none(), lpre) > (cmaj, cmin, cpat, cpre.is_none(), cpre)
        }
        _ => false,
    }
}

struct WinHttpHandle(*mut c_void);

impl Drop for WinHttpHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

fn fetch_latest_release_json(user_agent: &str) -> Result<String, String> {
    unsafe {
        let ua = HSTRING::from(user_agent);
        let mut session = WinHttpOpen(
            PCWSTR(ua.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if session.is_null() {
            session = WinHttpOpen(
                PCWSTR(ua.as_ptr()),
                WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            );
        }
        if session.is_null() {
            return Err("WinHttpOpen failed".into());
        }
        let session = WinHttpHandle(session);

        // 8-second timeouts for resolve / connect / send / receive
        let _ = WinHttpSetTimeouts(session.0, 8000, 8000, 8000, 8000);

        let host = HSTRING::from(GITHUB_API_HOST);
        let connect = WinHttpConnect(session.0, PCWSTR(host.as_ptr()), 443, 0);
        if connect.is_null() {
            return Err("WinHttpConnect(api.github.com) failed".into());
        }
        let connect = WinHttpHandle(connect);

        let path = HSTRING::from(GITHUB_RELEASE_PATH);
        let request = WinHttpOpenRequest(
            connect.0,
            w!("GET"),
            PCWSTR(path.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        );
        if request.is_null() {
            return Err("WinHttpOpenRequest failed".into());
        }
        let request = WinHttpHandle(request);

        let headers = w!("Accept: application/vnd.github+json\r\n");
        WinHttpSendRequest(request.0, Some(headers.as_wide()), None, 0, 0, 0)
            .map_err(|e| format!("WinHttpSendRequest failed: {e}"))?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut())
            .map_err(|e| format!("WinHttpReceiveResponse failed: {e}"))?;

        let mut status_code: u32 = 0;
        let mut status_len = std::mem::size_of::<u32>() as u32;
        if WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut status_code as *mut _ as *mut c_void),
            &mut status_len,
            std::ptr::null_mut(),
        )
        .is_ok()
            && !(200..300).contains(&status_code)
        {
            return Err(format!("GitHub HTTP {status_code}"));
        }

        let mut body = Vec::new();
        loop {
            let mut avail = 0u32;
            WinHttpQueryDataAvailable(request.0, &mut avail)
                .map_err(|e| format!("WinHttpQueryDataAvailable failed: {e}"))?;
            if avail == 0 {
                break;
            }
            let mut chunk = vec![0u8; avail.min(65536) as usize];
            let mut read = 0u32;
            WinHttpReadData(
                request.0,
                chunk.as_mut_ptr() as *mut c_void,
                chunk.len() as u32,
                &mut read,
            )
            .map_err(|e| format!("WinHttpReadData failed: {e}"))?;
            if read == 0 {
                break;
            }
            if body.len().saturating_add(read as usize) > MAX_RESPONSE_BYTES {
                return Err("GitHub response exceeded maximum allowed size".into());
            }
            body.extend_from_slice(&chunk[..read as usize]);
        }

        String::from_utf8(body).map_err(|e| format!("invalid UTF-8 in GitHub response: {e}"))
    }
}

/// Checks GitHub Releases for the latest version of SharkBox RS using native WinHTTP.
pub async fn check_github_latest_release(
    current_version: &str,
) -> Result<UpdateCheckResult, String> {
    let cur = current_version.trim_start_matches(['v', 'V']).to_string();
    let ua = format!("SharkBox-RS/{cur}");
    let raw = tokio::task::spawn_blocking(move || fetch_latest_release_json(&ua))
        .await
        .map_err(|e| e.to_string())??;

    let json: serde_json::Value =
        serde_json::from_str(&raw).map_err(|e| format!("GitHub JSON parse error: {e}"))?;

    if let Some(msg) = json.get("message").and_then(|v| v.as_str()) {
        if json.get("tag_name").is_none() {
            return Err(format!("GitHub API error: {msg}"));
        }
    }

    let tag = json
        .get("tag_name")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "GitHub release response missing tag_name".to_string())?;
    let latest_clean = tag.trim_start_matches(['v', 'V']).to_string();
    let release_url = json
        .get("html_url")
        .and_then(|v| v.as_str())
        .filter(|u| u.starts_with(GITHUB_ALLOWED_PREFIX))
        .unwrap_or("https://github.com/NexusNeo9527/sharkbox-rs/releases")
        .to_string();
    let release_notes = json
        .get("body")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let published_at = json
        .get("published_at")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    let mut msi_download_url = None;
    let mut nsis_download_url = None;
    if let Some(assets) = json.get("assets").and_then(|v| v.as_array()) {
        for asset in assets {
            let name = asset
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let dl = asset
                .get("browser_download_url")
                .and_then(|v| v.as_str())
                .filter(|u| u.starts_with(GITHUB_ALLOWED_PREFIX))
                .map(|s| s.to_string());
            if name.ends_with(".msi") {
                msi_download_url = dl;
            } else if name.ends_with("-setup.exe") {
                nsis_download_url = dl;
            }
        }
    }

    let has_update = is_newer_version(&cur, &latest_clean);
    Ok(UpdateCheckResult {
        current_version: cur,
        latest_version: latest_clean,
        has_update,
        release_url,
        release_notes,
        msi_download_url,
        nsis_download_url,
        published_at,
    })
}

/// Pure-Rust standard Base64 decoder (ignores ASCII whitespace).
pub fn decode_base64(input: &str) -> Result<Vec<u8>, String> {
    fn val(b: u8) -> Result<Option<u8>, String> {
        match b {
            b'A'..=b'Z' => Ok(Some(b - b'A')),
            b'a'..=b'z' => Ok(Some(b - b'a' + 26)),
            b'0'..=b'9' => Ok(Some(b - b'0' + 52)),
            b'+' => Ok(Some(62)),
            b'/' => Ok(Some(63)),
            b'=' => Ok(None),
            _ => Err(format!("invalid base64 byte: 0x{b:02X}")),
        }
    }

    let bytes: Vec<u8> = input
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    if bytes.is_empty() {
        return Ok(Vec::new());
    }
    if bytes.len() % 4 != 0 {
        return Err("invalid base64 length".into());
    }

    let mut out = Vec::with_capacity((bytes.len() / 4) * 3);
    for quad in bytes.chunks_exact(4) {
        let a = val(quad[0])?.ok_or_else(|| "unexpected '=' padding".to_string())?;
        let b = val(quad[1])?.ok_or_else(|| "unexpected '=' padding".to_string())?;
        let c = val(quad[2])?;
        let d = val(quad[3])?;
        out.push((a << 2) | (b >> 4));
        if let Some(cv) = c {
            out.push(((b & 0x0F) << 4) | (cv >> 2));
            if let Some(dv) = d {
                out.push(((cv & 0x03) << 6) | dv);
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison() {
        assert!(is_newer_version("0.1.0", "0.2.0"));
        assert!(is_newer_version("0.1.0", "v0.1.1"));
        assert!(is_newer_version("0.9.9", "1.0.0"));
        assert!(is_newer_version("0.2.6-beta.1", "0.2.6"));
        assert!(is_newer_version("0.2.6", "0.2.7-alpha.1"));
        assert!(!is_newer_version("0.2.6", "0.2.6-beta.1"));
        assert!(!is_newer_version("0.2.0", "0.2.0"));
        assert!(!is_newer_version("0.2.0", "0.1.9"));
        assert!(!is_newer_version("0.2.0", "invalid"));
    }

    #[test]
    fn base64_decoder() {
        assert_eq!(decode_base64("").unwrap(), b"");
        assert_eq!(decode_base64("Zg==").unwrap(), b"f");
        assert_eq!(decode_base64("Zm8=").unwrap(), b"fo");
        assert_eq!(decode_base64("Zm9v").unwrap(), b"foo");
        assert_eq!(decode_base64("U2hhcmtCb3g=").unwrap(), b"SharkBox");
        assert!(decode_base64("abc").is_err());
    }
}
