//! Bounded GitHub requests. Keep the system's TLS and proxy settings.
//! The caller only invokes this on a short-lived worker.
use std::io::{self, Read};
use std::process::{Command, Stdio};

const LIMIT: u64 = 512 * 1024;

#[cfg(target_os = "windows")]
fn system_tool(name: &str) -> Command {
    use std::os::windows::process::CommandExt;
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let mut command = Command::new(std::path::PathBuf::from(root).join("System32").join(name));
    command.creation_flags(0x08000000); // CREATE_NO_WINDOW
    command
}

fn curl() -> Command {
    #[cfg(target_os = "windows")]
    let mut curl = system_tool("curl.exe");
    #[cfg(target_os = "macos")]
    let mut curl = Command::new("/usr/bin/curl");
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let mut curl = Command::new("curl");

    // -q must be first. Ignore curlrc and opt into redirects only for downloads.
    curl.args([
        "-q",
        "--silent",
        "--proto",
        "=https",
        "--connect-timeout",
        "4",
        "--suppress-connect-headers",
        "--user-agent",
        "Open-360-Link",
    ]);
    curl
}

pub(super) fn fetch(etag: Option<&str>) -> io::Result<Vec<u8>> {
    let mut curl = curl();
    curl.args([
        "--max-time",
        "10",
        "--include",
        "--header",
        "Accept: application/json",
    ]);
    if let Some(value) = etag.filter(|s| valid_etag(s)) {
        curl.arg("--header").arg(format!("If-None-Match: {value}"));
    }
    read_response(curl.arg(format!("{}/latest.json", super::PAGES)), LIMIT)
}

#[cfg(any(target_os = "linux", windows))]
pub(super) fn download(url: &str, limit: u64) -> Result<Vec<u8>, &'static str> {
    // Capture only the final HTTP status, never redirect headers in package data.
    let mut command = curl();
    if url.ends_with(".json") {
        command.args(["--max-time", "12"]);
    } else {
        command.args([
            "--location",
            "--proto-redir",
            "=https",
            "--max-redirs",
            "5",
            "--max-time",
            "120",
        ]);
    }
    let mut bytes = read_response(
        command.args(["--write-out", "%{http_code}", url]),
        limit + 3,
    )
    .map_err(|_| "network")?;
    let len = bytes.len().checked_sub(3).ok_or("network")?;
    match &bytes[len..] {
        b"200" => {
            bytes.truncate(len);
            Ok(bytes)
        }
        b"429" => Err("limited"),
        _ => Err("network"),
    }
}

fn read_response(curl: &mut Command, limit: u64) -> io::Result<Vec<u8>> {
    let mut child = curl
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut raw = Vec::new();
    let result = child
        .stdout
        .take()
        .unwrap()
        .take(limit + 1)
        .read_to_end(&mut raw);
    if result.is_err() || raw.len() as u64 > limit {
        let _ = child.kill();
        let _ = child.wait();
        result?;
        return Err(io::Error::other("Release response too large"));
    }
    if !child.wait()?.success() {
        return Err(io::Error::other("Release request failed"));
    }
    Ok(raw)
}

fn valid_etag(value: &str) -> bool {
    let quoted = value.strip_prefix("W/").unwrap_or(value);
    (2..=256).contains(&quoted.len())
        && quoted.starts_with('"')
        && quoted.ends_with('"')
        && quoted.bytes().all(|b| b.is_ascii_graphic())
}

pub(super) struct Response<'a> {
    pub code: u16,
    pub etag: Option<String>,
    pub retry_at: u64,
    pub body: &'a str,
}

pub(super) fn parse(raw: &[u8], now: u64) -> Option<Response<'_>> {
    let (headers, body) = std::str::from_utf8(raw).ok()?.split_once("\r\n\r\n")?;
    let mut lines = headers.lines();
    let status = lines.next()?.strip_prefix("HTTP/")?;
    let code = status.split_ascii_whitespace().nth(1)?.parse().ok()?;
    let mut etag = None;
    let mut retry_at = 0;
    for (name, value) in lines.filter_map(|line| line.split_once(':')) {
        let value = value.trim();
        if name.eq_ignore_ascii_case("etag") && valid_etag(value) {
            etag = Some(value.to_owned());
        } else if name.eq_ignore_ascii_case("retry-after") {
            if let Ok(seconds) = value.parse::<u64>() {
                retry_at = now.saturating_add(seconds);
            }
        } else if name.eq_ignore_ascii_case("x-ratelimit-reset") && retry_at == 0 {
            retry_at = value.parse().unwrap_or(0);
        }
    }
    Some(Response {
        code,
        etag,
        retry_at,
        body,
    })
}

pub(super) fn open(url: &str) -> bool {
    #[cfg(target_os = "macos")]
    let mut opener = Command::new("/usr/bin/open");
    #[cfg(target_os = "windows")]
    let mut opener = system_tool("rundll32.exe");
    #[cfg(target_os = "windows")]
    opener.arg("url.dll,FileProtocolHandler");
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let mut opener = Command::new("xdg-open");
    opener
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}
