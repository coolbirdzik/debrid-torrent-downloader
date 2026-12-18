//! PikPak through the official PikPak CLI (`pikpak`, https://mypikpak.com/en-US/cli).
//!
//! The app never talks to PikPak's API itself: every call runs the CLI with `-F json`, so the CLI owns sign-in
//! (device flow, shown as a Connected App in the user's PikPak account) and token refresh. The CLI keeps its session in
//! a folder the app chooses (`PIKPAK_DIR`), so the app's session is separate from one the user made in a terminal.
//!
//! Calls are serialized across the whole process: parallel CLI processes refreshing one rotating token could invalidate
//! the session.

use super::http::{prop, str_of};
use super::Debrid;
use crate::error::{Error, Result};
use crate::models::{format_bytes, Msg, PikPakAccount, PikPakLimit, PikPakQuota, PikPakTrashItem, Provider, RemoteTorrent, TorrentFile, TorrentInfo, Unrestricted, User};
use async_trait::async_trait;
use chrono::{DateTime, FixedOffset, Local, NaiveDateTime, TimeZone};
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

/// Stands for "use the CLI's own signed-in session" where the app expects a token.
pub const SESSION: &str = "pikpak-cli-session";
/// What the app needs: read and organize files, create Cloud Download tasks and read the account panel. `pan`, `user`
/// and `offline` are the base scopes PikPak grants by default (`offline` keeps a refresh token); purge, invite and
/// share are left out.
pub const SCOPES: &str = "pan,user,offline,files:read,files:write,files:manage,cloud_download,account";
/// How the session is named in PikPak's Connected Apps list.
pub const SESSION_LABEL: &str = "DebridDock";
const LINK_PREFIX: &str = "pikpak:";
const MAX_FILES: usize = 20_000;
const MAX_DEPTH: usize = 32;

/// One finished CLI run: stdout parsed as JSON, plus stderr (warnings, and the HTTP log in verbose mode).
#[derive(Clone, Debug, Default)]
pub struct CliOutput {
    pub json: Value,
    pub stderr: String,
}

/// A command's JSON, for callers that need data: `Null` means the CLI printed no JSON.
async fn data(cli: &dyn PikPakRunner, args: Vec<String>, verbose: bool) -> Result<CliOutput> {
    let output = cli.run(args, verbose).await?;
    if output.json.is_null() {
        return Err(Error::invalid("PikPak CLI: invalid JSON output."));
    }
    Ok(output)
}

/// Runs `pikpak <args> -F json`. A trait so tests can answer with canned output.
#[async_trait]
pub trait PikPakRunner: Send + Sync {
    async fn run(&self, args: Vec<String>, verbose: bool) -> Result<CliOutput>;
}

/// The real runner: one process per call, no console window, killed when the call is dropped or times out.
pub struct PikPakCli {
    exe: Option<PathBuf>,
    home: Option<PathBuf>,
    token: Option<String>,
    timeout: Duration,
}

static GATE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

impl PikPakCli {
    /// `token` is a Personal Access Token; `None` uses the session saved in `home` by `auth login`.
    pub fn new(exe: Option<PathBuf>, home: Option<PathBuf>, token: Option<String>) -> Self {
        PikPakCli { exe, home, token: token.filter(|t| !t.trim().is_empty() && t != SESSION), timeout: Duration::from_secs(120) }
    }

    /// The CLI executable: the configured path, else PATH, else the official installers' folders.
    pub fn locate(custom: Option<&Path>) -> Option<PathBuf> {
        if let Some(path) = custom.filter(|p| !p.as_os_str().is_empty()) {
            return path.is_file().then(|| path.to_path_buf());
        }
        let name = if cfg!(windows) { "pikpak.exe" } else { "pikpak" };
        let mut candidates: Vec<PathBuf> = Vec::new();
        if let Some(dir) = std::env::var_os("PIKPAK_INSTALL_DIR") {
            candidates.push(PathBuf::from(dir).join(name));
        }
        if let Some(paths) = std::env::var_os("PATH") {
            candidates.extend(std::env::split_paths(&paths).map(|dir| dir.join(name)));
        }
        let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
        if let Some(home) = home {
            candidates.push(home.join(".pikpak").join(name));
            candidates.push(home.join(".local").join("bin").join(name));
        }
        if !cfg!(windows) {
            candidates.push(PathBuf::from("/opt/homebrew/bin/pikpak"));
            candidates.push(PathBuf::from("/usr/local/bin/pikpak"));
        }
        candidates.into_iter().find(|path| path.is_file())
    }
}

/// PikPak's official installers. They put the CLI where [`PikPakCli::locate`] looks (`~/.pikpak` on Windows,
/// `~/.local/bin` elsewhere) and add that folder to the user's PATH.
#[cfg(windows)]
const INSTALL_PS1: &str = "https://download.mypikpak.com/cli/install.ps1";
#[cfg(not(windows))]
const INSTALL_SH: &str = "https://download.mypikpak.com/cli/install.sh";

static INSTALLING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Installs (or updates) the PikPak CLI by running the official install script, the same command the PikPak site shows.
pub async fn install_cli() -> Result<()> {
    let Ok(_running) = INSTALLING.try_lock() else {
        return Err(Error::operation("PikPak CLI đang được cài, chờ một chút.", &[]));
    };
    #[cfg(windows)]
    let mut command = {
        let system = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        let powershell = system.join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
        let mut command = tokio::process::Command::new(if powershell.is_file() { powershell } else { PathBuf::from("powershell.exe") });
        // TLS 1.2 and UTF-8 output for Windows PowerShell 5.1, which a hidden window would otherwise give the OEM code page.
        let script = format!("try {{ [Console]::OutputEncoding = [Text.Encoding]::UTF8 }} catch {{}}; [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor 3072; irm -UseBasicParsing {INSTALL_PS1} | iex");
        command.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &script]);
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        command
    };
    #[cfg(not(windows))]
    let mut command = {
        let mut command = tokio::process::Command::new("bash");
        command.args(["-c", &format!("set -o pipefail; curl -fsSL {INSTALL_SH} | bash")]);
        command
    };
    command
        .env_remove("PIKPAK_AFFILIATE")
        .env_remove("PIKPAK_VERSION")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let output = match tokio::time::timeout(Duration::from_secs(300), command.output()).await {
        Err(_) => return Err(Error::Timeout),
        Ok(Err(error)) => return Err(Error::operation("Không chạy được trình cài PikPak CLI: {0}", &[&error])),
        Ok(Ok(output)) => output,
    };
    if output.status.success() {
        return Ok(());
    }
    let text = format!("{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    match install_error(&text) {
        Some(reason) => Err(Error::operation("Cài PikPak CLI không thành công: {0}", &[&reason])),
        None => Err(Error::operation("Cài PikPak CLI không thành công (mã thoát {0}).", &[&output.status.code().map(|c| c.to_string()).unwrap_or_else(|| "?".into())])),
    }
}

/// The reason an install script printed before failing: its `error:` line (colors removed), else the last line.
fn install_error(output: &str) -> Option<String> {
    let mut plain = String::with_capacity(output.len());
    let mut chars = output.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            if chars.peek() == Some(&'[') {
                chars.next();
                while let Some(c) = chars.next() {
                    if c.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
            continue;
        }
        plain.push(c);
    }
    let lines: Vec<&str> = plain.split(['\n', '\r']).map(str::trim).filter(|line| !line.is_empty()).collect();
    let reason = match lines.iter().position(|line| line.to_ascii_lowercase().starts_with("error:")) {
        Some(at) => lines[at..].iter().take(3).copied().collect::<Vec<_>>().join(" ")["error:".len()..].trim().to_string(),
        None => lines.last()?.to_string(),
    };
    Some(reason.chars().take(400).collect())
}

#[async_trait]
impl PikPakRunner for PikPakCli {
    async fn run(&self, args: Vec<String>, verbose: bool) -> Result<CliOutput> {
        let exe = self.exe.as_ref().ok_or_else(|| Error::operation("Chưa tìm thấy PikPak CLI. Cài PikPak CLI hoặc chọn đường dẫn tới file pikpak trong Cài đặt.", &[]))?;
        let mut command = tokio::process::Command::new(exe);
        command.args(&args).args(["-F", "json"]);
        if verbose {
            command.arg("-v");
        }
        command
            .env("PIKPAK_NO_UPDATE_NOTIFIER", "1")
            .env("PIKPAK_NO_SKILL_SYNC", "1")
            .env("PIKPAK_NO_LOG", "1")
            .env_remove("PIKPAK_TOKEN")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        if let Some(home) = &self.home {
            let _ = std::fs::create_dir_all(home);
            command.env("PIKPAK_DIR", home).env_remove("PIKPAK_CREDENTIALS").env_remove("PIKPAK_PAT_PATH");
        }
        if let Some(token) = &self.token {
            command.env("PIKPAK_TOKEN", token);
        }
        #[cfg(windows)]
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        let _gate = GATE.lock().await;
        let output = match tokio::time::timeout(self.timeout, command.output()).await {
            Err(_) => return Err(Error::Timeout),
            Ok(Err(error)) => return Err(Error::operation("Không chạy được PikPak CLI: {0}", &[&error])),
            Ok(Ok(output)) => output,
        };
        let stdout = String::from_utf8_lossy(&output.stdout).to_string();
        let stderr = String::from_utf8_lossy(&output.stderr).to_string();
        if !output.status.success() {
            // Verbose stderr is an HTTP log: only its final JSON error is ever read, never shown.
            return Err(cli_failure(&stderr, &stdout, output.status.code(), !verbose));
        }
        // `task rm` prints a plain-text confirmation ("Successfully deleted 1 tasks") instead of JSON, so no JSON is `Null`:
        // callers that need data go through `data`, which rejects it.
        let json = first_json(&stdout).unwrap_or(Value::Null);
        Ok(CliOutput { json, stderr })
    }
}

/// The first JSON value that starts a line (verbose mode prints "Verbose mode enabled" before it).
fn first_json(text: &str) -> Option<Value> {
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        if line.starts_with('{') || line.starts_with('[') {
            if let Some(Ok(value)) = serde_json::Deserializer::from_str(&text[offset..]).into_iter::<Value>().next() {
                return Some(value);
            }
        }
        offset += line.len();
    }
    None
}

/// The last JSON value that starts a line: the CLI's error envelope comes after any HTTP log.
fn last_json(text: &str) -> Option<Value> {
    let mut starts = Vec::new();
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        if line.starts_with('{') {
            starts.push(offset);
        }
        offset += line.len();
    }
    starts.into_iter().rev().find_map(|start| serde_json::Deserializer::from_str(&text[start..]).into_iter::<Value>().next()?.ok())
}

fn cli_failure(stderr: &str, stdout: &str, code: Option<i32>, show_text: bool) -> Error {
    for text in [stderr, stdout] {
        if let Some(root) = last_json(text) {
            if let Some(error) = root.get("error").filter(|e| e.is_object()) {
                return map_error(error);
            }
        }
    }
    let first = stderr.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or_default();
    if show_text && !first.is_empty() {
        let text: String = first.chars().take(200).collect();
        return Error::operation("PikPak CLI báo lỗi: {0}", &[&text]);
    }
    Error::operation("PikPak CLI báo lỗi (mã thoát {0}).", &[&code.map(|c| c.to_string()).unwrap_or_else(|| "?".into())])
}

/// The CLI's error envelope (`{code, message, reason, status, hint}`) as an app error.
pub fn map_error(error: &Value) -> Error {
    let code = str_of(error, "code").to_ascii_uppercase();
    let reason = [str_of(error, "reason"), str_of(error, "message")].into_iter().find(|t| !t.trim().is_empty()).unwrap_or_default();
    match code.as_str() {
        "TIMEOUT" => return Error::Timeout,
        "NETWORK_ERROR" | "REQUEST_FAILED" => return Error::Network(format!("PikPak: {reason}")),
        "CONNECTED_APPS_QUOTA_EXCEEDED" => {
            return Error::operation("PikPak: Connected Apps đã dùng hết hạn mức (25% Transfer Quota của tháng, hoặc 5 GB/ngày với tài khoản Free). Chờ hạn mức đặt lại hoặc mua thêm quota.", &[]);
        }
        "TRANSFER_QUOTA_EXCEEDED" => return Error::operation("PikPak: tài khoản đã hết Transfer Quota của tháng.", &[]),
        "TASK_DAILY_CREATE_LIMIT" | "TASK_DAILY_CREATE_LIMIT_VIP" | "DAILY_CREATE_LIMIT_FREE" => {
            return Error::operation("PikPak: đã đạt giới hạn tạo Cloud Download trong ngày. Thử lại vào ngày mai hoặc nâng cấp Premium.", &[]);
        }
        "FILE_SPACE_NOT_ENOUGH" => return Error::operation("PikPak: không đủ dung lượng trên cloud. Dọn bớt file rồi thử lại.", &[]),
        _ => {}
    }
    let status = match code.as_str() {
        "UNAUTHENTICATED" | "UNAUTHORIZED" | "TOKEN_EXPIRED" | "TOKEN_REFRESH_FAILED" | "CREDENTIALS_ERROR" | "ACCESS_DENIED" => 401,
        "FILE_NOT_FOUND" | "INVALID_FILE_ID" | "TASK_NOT_FOUND" | "NOT_FOUND" => 404,
        _ => u16::try_from(error.get("status").and_then(Value::as_u64).unwrap_or(400)).unwrap_or(400),
    };
    let code = if code.is_empty() { "COMMAND_FAILED".to_string() } else { code };
    Error::Api { provider: Provider::PikPak, status, message: format!("PikPak: {code} · {reason}"), code, error_code: None }
}

// ---- sign-in -------------------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DeviceLogin {
    pub device_code: String,
    pub user_code: String,
    /// The activation page with the code already filled in.
    pub verification_uri: String,
    pub expires_in: u64,
    pub interval: u64,
}

/// Start the device flow: the user opens the page, checks the code and confirms the requested permissions.
pub async fn start_login(cli: &dyn PikPakRunner) -> Result<DeviceLogin> {
    let args = ["auth", "login", "-m", "device", "--force", "-l", SESSION_LABEL, "--scope", SCOPES];
    let json = data(cli, args.iter().map(|s| s.to_string()).collect(), false).await?.json;
    let device_code = str_of(&json, "device_code");
    let user_code = str_of(&json, "user_code");
    let mut uri = str_of(&json, "verification_uri");
    if uri.is_empty() {
        uri = str_of(&json, "verification_url");
    }
    if device_code.is_empty() || uri.is_empty() {
        return Err(Error::invalid("PikPak CLI: missing device code."));
    }
    if !user_code.is_empty() && !uri.contains("user_code=") {
        uri.push(if uri.contains('?') { '&' } else { '?' });
        uri.push_str("user_code=");
        uri.push_str(&percent_encoding::utf8_percent_encode(&user_code, percent_encoding::NON_ALPHANUMERIC).to_string());
    }
    let number = |key: &str, default: u64| json.get(key).and_then(Value::as_u64).filter(|n| *n > 0).unwrap_or(default);
    Ok(DeviceLogin { device_code, user_code, verification_uri: uri, expires_in: number("expires_in", 300), interval: number("interval", 2).clamp(1, 30) })
}

/// Check the device flow once. `Ok(true)` once signed in, `Ok(false)` while the user has not confirmed yet.
pub async fn poll_login(cli: &dyn PikPakRunner, device_code: &str) -> Result<bool> {
    let args = vec!["auth".into(), "login".into(), "--continue".into(), device_code.to_string()];
    match data(cli, args, false).await {
        Ok(output) => {
            let status = str_of(&output.json, "status").to_ascii_lowercase();
            Ok(status == "success" || output.json.get("logged_in").and_then(Value::as_bool) == Some(true))
        }
        Err(Error::Api { code, .. }) if code.contains("PENDING") || code.contains("SLOW_DOWN") => Ok(false),
        Err(Error::Api { code, .. }) if code.contains("EXPIRED") && code.contains("DEVICE") => {
            Err(Error::operation("Mã đăng nhập PikPak đã hết hạn. Bấm Đăng nhập để lấy mã mới.", &[]))
        }
        Err(Error::Api { code, .. }) if code.contains("DENIED") => Err(Error::operation("Yêu cầu đăng nhập PikPak đã bị từ chối.", &[])),
        Err(error) => Err(error),
    }
}

pub async fn logout(cli: &dyn PikPakRunner) -> Result<()> {
    cli.run(vec!["auth".into(), "logout".into()], false).await.map(|_| ())
}

pub async fn version(cli: &dyn PikPakRunner) -> Result<String> {
    Ok(str_of(&data(cli, vec!["version".into()], false).await?.json, "version"))
}

/// Whether the CLI has a usable session (`auth status`), without failing when it has none.
pub async fn signed_in(cli: &dyn PikPakRunner) -> Result<bool> {
    let json = data(cli, vec!["auth".into(), "status".into()], false).await?.json;
    Ok(json.get("logged_in").and_then(Value::as_bool).unwrap_or(false))
}

// ---- value helpers -------------------------------------------------------------------------------------------------

/// Bytes from a number, a numeric string, or a display size such as "1.2 GB" (the CLI formats sizes outside `--raw`).
pub fn parse_size(value: &Value) -> Option<u64> {
    match value {
        Value::Number(n) => n.as_u64().or_else(|| n.as_f64().filter(|f| *f >= 0.0).map(|f| f as u64)),
        Value::String(text) => parse_size_text(text),
        _ => None,
    }
}

fn parse_size_text(text: &str) -> Option<u64> {
    let text = text.trim();
    if let Ok(n) = text.parse::<u64>() {
        return Some(n);
    }
    let split = text.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ','))?;
    let number: f64 = text[..split].replace(',', "").trim().parse().ok()?;
    let unit = text[split..].trim().to_ascii_uppercase();
    let power = match unit.trim_end_matches("IB").trim_end_matches('B') {
        "" => 0,
        "K" => 1,
        "M" => 2,
        "G" => 3,
        "T" => 4,
        "P" => 5,
        _ => return None,
    };
    Some((number * 1024f64.powi(power)).round() as u64)
}

fn progress_of(value: &Value) -> f64 {
    let number = match value {
        Value::Number(n) => n.as_f64().unwrap_or(0.0),
        Value::String(text) => text.trim().trim_end_matches('%').trim().parse().unwrap_or(0.0),
        _ => 0.0,
    };
    number.clamp(0.0, 100.0)
}

/// Local "YYYY-MM-DD HH:MM[:SS]" text (the CLI's display form) or RFC 3339.
fn local_date(text: &str) -> Option<DateTime<FixedOffset>> {
    let text = text.trim();
    if let Ok(date) = DateTime::parse_from_rfc3339(text) {
        return Some(date);
    }
    ["%Y-%m-%d %H:%M:%S", "%Y-%m-%d %H:%M"]
        .iter()
        .find_map(|format| NaiveDateTime::parse_from_str(text, format).ok())
        .and_then(|naive| Local.from_local_datetime(&naive).single())
        .map(|date| date.fixed_offset())
}

/// Task phase in the app's status vocabulary.
fn task_state(status: &str, progress: f64) -> &'static str {
    let status = status.to_ascii_lowercase();
    if status.contains("complete") || status.contains("success") {
        "downloaded"
    } else if status.contains("error") || status.contains("fail") {
        "error"
    } else if status.contains("pending") {
        "queued"
    } else if progress <= 0.0 {
        "magnet_conversion"
    } else {
        "downloading"
    }
}

/// A stable positive file number from PikPak's file ID: the Library keeps selections and downloaded marks by number,
/// so it must not change when other files of the task are deleted on the web.
fn file_number(id: &str) -> i32 {
    let mut hash: u32 = 0x811c_9dc5;
    for byte in id.bytes() {
        hash ^= u32::from(byte);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    let number = (hash & 0x7fff_ffff) as i32;
    if number == 0 { 1 } else { number }
}

/// A PikPak task or file ID, checked before it becomes a CLI argument (it must never read as a flag).
fn id_arg(id: &str) -> Result<&str> {
    let ok = !id.is_empty() && !id.starts_with('-') && id.len() <= 128 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if ok { Ok(id) } else { Err(Error::invalid("PikPak: invalid ID.")) }
}

fn is_folder(item: &Value) -> bool {
    let kind = str_of(item, "kind");
    kind.ends_with("folder") || str_of(item, "type") == "folder"
}

// ---- .torrent to magnet --------------------------------------------------------------------------------------------

/// The end of the bencoded value that starts at `at`.
fn bencode_end(data: &[u8], at: usize, depth: usize) -> Option<usize> {
    if depth > 64 {
        return None;
    }
    match *data.get(at)? {
        b'i' => Some(at + data[at..].iter().position(|&b| b == b'e')? + 1),
        b'l' | b'd' => {
            let mut index = at + 1;
            while *data.get(index)? != b'e' {
                index = bencode_end(data, index, depth + 1)?;
            }
            Some(index + 1)
        }
        b'0'..=b'9' => {
            let (start, end) = bencode_string(data, at)?;
            let _ = start;
            Some(end)
        }
        _ => None,
    }
}

/// The byte range of the string that starts at `at`, and where it ends.
fn bencode_string(data: &[u8], at: usize) -> Option<(usize, usize)> {
    let colon = at + data.get(at..)?.iter().position(|&b| b == b':')?;
    let length: usize = std::str::from_utf8(&data[at..colon]).ok()?.parse().ok()?;
    let end = colon.checked_add(1)?.checked_add(length)?;
    (end <= data.len()).then_some((colon + 1, end))
}

/// Key → value range of the dictionary that starts at `at`.
fn bencode_dict(data: &[u8], at: usize) -> Option<Vec<(&[u8], (usize, usize))>> {
    if *data.get(at)? != b'd' {
        return None;
    }
    let mut entries = Vec::new();
    let mut index = at + 1;
    while *data.get(index)? != b'e' {
        let (key_start, key_end) = bencode_string(data, index)?;
        let value_end = bencode_end(data, key_end, 1)?;
        entries.push((&data[key_start..key_end], (key_end, value_end)));
        index = value_end;
    }
    Some(entries)
}

fn bencode_text(data: &[u8], range: (usize, usize)) -> Option<String> {
    let (start, end) = bencode_string(data, range.0)?;
    (end == range.1).then(|| String::from_utf8_lossy(&data[start..end]).to_string())
}

/// PikPak adds links only, so a .torrent file is sent as its magnet (info hash, name and up to 20 trackers).
pub fn torrent_to_magnet(bytes: &[u8]) -> Result<String> {
    use sha1::{Digest, Sha1};
    let invalid = || Error::invalid("PikPak: invalid .torrent file.");
    let root = bencode_dict(bytes, 0).ok_or_else(invalid)?;
    let (_, info) = root.iter().find(|(key, _)| *key == b"info").ok_or_else(invalid)?;
    let hash: String = Sha1::digest(&bytes[info.0..info.1]).iter().map(|b| format!("{b:02x}")).collect();
    let encode = |text: &str| percent_encoding::utf8_percent_encode(text, percent_encoding::NON_ALPHANUMERIC).to_string();
    let mut magnet = format!("magnet:?xt=urn:btih:{hash}");
    let name = bencode_dict(bytes, info.0).and_then(|entries| {
        entries.iter().find(|(key, _)| *key == b"name.utf-8").or_else(|| entries.iter().find(|(key, _)| *key == b"name")).and_then(|(_, range)| bencode_text(bytes, *range))
    });
    if let Some(name) = name.filter(|n| !n.trim().is_empty()) {
        magnet.push_str(&format!("&dn={}", encode(&name)));
    }
    let mut trackers: Vec<String> = Vec::new();
    for (key, range) in &root {
        if *key == b"announce" {
            trackers.extend(bencode_text(bytes, *range));
        } else if *key == b"announce-list" && bytes.get(range.0) == Some(&b'l') {
            let mut tier = range.0 + 1;
            while tier < range.1 - 1 && bytes.get(tier) == Some(&b'l') {
                let tier_end = bencode_end(bytes, tier, 1).ok_or_else(invalid)?;
                let mut item = tier + 1;
                while item < tier_end - 1 {
                    let item_end = bencode_end(bytes, item, 2).ok_or_else(invalid)?;
                    trackers.extend(bencode_text(bytes, (item, item_end)));
                    item = item_end;
                }
                tier = tier_end;
            }
        }
    }
    let mut seen = HashSet::new();
    for tracker in trackers.into_iter().filter(|t| t.starts_with("http") || t.starts_with("udp")).filter(|t| seen.insert(t.clone())).take(20) {
        magnet.push_str(&format!("&tr={}", encode(&tracker)));
    }
    Ok(magnet)
}

// ---- the provider --------------------------------------------------------------------------------------------------

pub struct PikPak {
    cli: Arc<dyn PikPakRunner>,
}

impl PikPak {
    pub fn new(cli: Arc<dyn PikPakRunner>) -> Self {
        PikPak { cli }
    }

    /// Runs a command that returns data: its output must be JSON.
    async fn json(&self, args: &[&str]) -> Result<Value> {
        Ok(data(self.cli.as_ref(), args.iter().map(|s| s.to_string()).collect(), false).await?.json)
    }

    /// Runs a command that only acts: success is the exit code, whatever it prints.
    async fn act(&self, args: &[&str]) -> Result<()> {
        self.cli.run(args.iter().map(|s| s.to_string()).collect(), false).await.map(|_| ())
    }

    /// Every file under a task's result (a single file or a folder tree), with paths relative to it.
    async fn collect(&self, root: &Value) -> Result<Vec<(String, String, u64)>> {
        if !is_folder(root) {
            let name = str_of(root, "name");
            return Ok(vec![(str_of(root, "id"), format!("/{name}"), parse_size(prop(root, "size")).unwrap_or(0))]);
        }
        let mut files = Vec::new();
        let mut folders = vec![(str_of(root, "id"), String::new(), 0usize)];
        while let Some((folder, prefix, depth)) = folders.pop() {
            let mut token = String::new();
            loop {
                let mut args = vec!["ls", id_arg(&folder)?, "--raw", "-l", "500"];
                if !token.is_empty() {
                    args.extend(["-t", token.as_str()]);
                }
                let page = self.json(&args).await?;
                for item in page.get("files").and_then(Value::as_array).into_iter().flatten() {
                    let name = str_of(item, "name");
                    let path = format!("{prefix}/{name}");
                    if is_folder(item) {
                        if depth + 1 < MAX_DEPTH {
                            folders.push((str_of(item, "id"), path, depth + 1));
                        }
                    } else {
                        files.push((str_of(item, "id"), path, parse_size(prop(item, "size")).unwrap_or(0)));
                    }
                    if files.len() > MAX_FILES {
                        return Err(Error::invalid("PikPak: too many files in the folder."));
                    }
                }
                token = str_of(&page, "next_page_token");
                if token.is_empty() {
                    break;
                }
            }
        }
        Ok(files)
    }

    fn info_from_task(id: &str, task: &Value) -> TorrentInfo {
        let progress = progress_of(prop(task, "progress"));
        let status = task_state(&str_of(task, "status"), progress);
        let mut filename = str_of(task, "file_name");
        if filename.is_empty() {
            filename = str_of(task, "name");
        }
        TorrentInfo {
            id: id.to_string(),
            filename,
            status: status.to_string(),
            progress: if status == "downloaded" { 100.0 } else { progress },
            bytes: parse_size(prop(task, "file_size")).or_else(|| parse_size(prop(task, "size"))).unwrap_or(0),
            ..TorrentInfo::default()
        }
    }
}

/// `RateLimit-Quota-{Limit,Used,Reset}-<dimension>` headers from the CLI's verbose HTTP log; the last value wins.
pub fn quota_headers(log: &str) -> Vec<PikPakQuota> {
    let mut found: BTreeMap<String, PikPakQuota> = BTreeMap::new();
    for line in log.lines() {
        let Some((name, value)) = line.trim().split_once(':') else { continue };
        let name = name.trim().to_ascii_lowercase();
        let Some(rest) = name.strip_prefix("ratelimit-quota-") else { continue };
        let Some((field, dimension)) = rest.split_once('-') else { continue };
        let value = value.trim();
        if dimension.is_empty() || value.is_empty() {
            continue;
        }
        let entry = found.entry(dimension.to_string()).or_insert_with(|| PikPakQuota { dimension: dimension.to_string(), ..Default::default() });
        match field {
            "limit" => entry.limit_bytes = parse_size_text(value),
            "used" => entry.used_bytes = parse_size_text(value),
            "reset" => entry.reset = Some(value.to_string()),
            _ => {}
        }
    }
    found.into_values().collect()
}

fn plan_name(vip: &Value) -> (String, bool) {
    let kind = str_of(vip, "type").to_ascii_lowercase();
    let status = str_of(vip, "status").to_ascii_lowercase();
    let premium = !kind.is_empty() && kind != "novip" && (status.is_empty() || status == "ok" || status == "valid" || status == "active");
    let name = match kind.as_str() {
        "" | "novip" => "Free".to_string(),
        "platinum" | "vip" => "Premium".to_string(),
        other => {
            let mut chars = other.chars();
            chars.next().map(|c| c.to_uppercase().collect::<String>() + chars.as_str()).unwrap_or_default()
        }
    };
    (if premium || kind.is_empty() || kind == "novip" { name } else { format!("{name} ({status})") }, premium)
}

fn identity(json: &Value) -> String {
    ["email", "name", "user_id"].iter().map(|key| str_of(json, key)).find(|text| !text.trim().is_empty()).unwrap_or_default()
}

fn signed_out() -> Error {
    Error::Api { provider: Provider::PikPak, status: 401, code: "UNAUTHENTICATED".into(), message: "PikPak: UNAUTHENTICATED".into(), error_code: None }
}

fn limit_text(key: &str, value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::String(text) if text.trim().is_empty() => None,
        Value::String(text) => Some(text.clone()),
        Value::Number(_) if key.contains("duration") => Some(value.to_string()),
        Value::Number(_) if key.contains("flow") || key.contains("size") => parse_size(value).map(|n| format_bytes(n as f64)),
        other => Some(other.to_string().trim_matches('"').to_string()),
    }
}

/// `additional_quotas` entries: either `{used/usage, limit/total}` objects or a single value.
fn limits(json: &Value) -> Vec<PikPakLimit> {
    let Some(map) = json.get("additional_quotas").and_then(Value::as_object) else { return Vec::new() };
    map.iter()
        .map(|(key, value)| {
            if value.is_object() {
                let pick = |names: &[&str]| names.iter().find_map(|name| limit_text(key, prop(value, name)));
                PikPakLimit { key: key.clone(), used: pick(&["used", "usage"]), limit: pick(&["limit", "total"]) }
            } else {
                PikPakLimit { key: key.clone(), used: None, limit: limit_text(key, value) }
            }
        })
        .filter(|limit| limit.used.is_some() || limit.limit.is_some())
        .collect()
}

#[async_trait]
impl Debrid for PikPak {
    fn provider(&self) -> Provider {
        Provider::PikPak
    }

    async fn user(&self) -> Result<User> {
        let json = self.json(&["auth", "status"]).await?;
        if json.get("logged_in").and_then(Value::as_bool) != Some(true) {
            return Err(signed_out());
        }
        let username = identity(&json);
        if username.is_empty() {
            return Err(Error::invalid("PikPak: missing account identity."));
        }
        let vip = prop(&json, "vip");
        let (plan, premium) = plan_name(vip);
        let email = str_of(&json, "email");
        let expires = str_of(vip, "expire_time");
        Ok(User {
            username,
            kind: format!("PikPak · {plan}"),
            premium: i64::from(premium),
            allows_downloads: true,
            email: (!email.is_empty()).then_some(email),
            expiration: (!expires.is_empty()).then_some(expires),
            points: None,
        })
    }

    async fn add_magnet(&self, magnet: &str) -> Result<String> {
        let lower = magnet.trim().to_ascii_lowercase();
        if !(lower.starts_with("magnet:?") || lower.starts_with("https://") || lower.starts_with("http://")) {
            return Err(Error::invalid("PikPak: only magnet and HTTP(S) links can be added."));
        }
        let json = self.json(&["task", "add", magnet.trim()]).await?;
        let id = [str_of(&json, "task_id"), str_of(&json, "id")].into_iter().find(|id| !id.is_empty()).unwrap_or_default();
        if id.is_empty() {
            return Err(Error::invalid("PikPak: missing Cloud Download task ID."));
        }
        Ok(id)
    }

    async fn add_torrent(&self, bytes: Vec<u8>) -> Result<String> {
        let magnet = torrent_to_magnet(&bytes)?;
        self.add_magnet(&magnet).await
    }

    async fn info(&self, id: &str) -> Result<TorrentInfo> {
        let task = self.json(&["task", "get", id_arg(id)?]).await?;
        let mut info = Self::info_from_task(id, &task);
        let file_id = str_of(&task, "file_id");
        if info.status != "downloaded" || file_id.is_empty() {
            return Ok(info);
        }
        let root = self.json(&["get", id_arg(&file_id)?, "--raw"]).await?;
        let mut files = self.collect(&root).await?;
        files.sort_by(|a, b| a.1.cmp(&b.1));
        let mut numbers = HashSet::new();
        for (file_id, _, _) in &files {
            if !numbers.insert(file_number(file_id)) {
                return Err(Error::invalid("PikPak: duplicate file IDs."));
            }
        }
        info.files = files.iter().map(|(id, path, bytes)| TorrentFile { id: file_number(id), path: path.clone(), bytes: *bytes, selected: 1 }).collect();
        info.links = files.iter().map(|(id, _, _)| format!("{LINK_PREFIX}{id}")).collect();
        let total: u64 = files.iter().map(|f| f.2).sum();
        if total > 0 {
            info.bytes = total;
        }
        if info.filename.is_empty() {
            info.filename = str_of(&root, "name");
        }
        Ok(info)
    }

    async fn list(&self) -> Result<Vec<RemoteTorrent>> {
        let mut all = Vec::new();
        let mut token = String::new();
        for _ in 0..100 {
            let mut args = vec!["task", "ls", "-l", "100"];
            if !token.is_empty() {
                args.extend(["--token", token.as_str()]);
            }
            let page = self.json(&args).await?;
            for task in page.get("tasks").and_then(Value::as_array).into_iter().flatten() {
                let progress = progress_of(prop(task, "progress"));
                let status = task_state(&str_of(task, "status"), progress);
                all.push(RemoteTorrent {
                    id: str_of(task, "id"),
                    filename: str_of(task, "name"),
                    bytes: parse_size(prop(task, "size")).unwrap_or(0),
                    progress: if status == "downloaded" { 100.0 } else { progress },
                    status: status.to_string(),
                    added: local_date(&str_of(task, "created")).or_else(|| local_date(&str_of(task, "updated"))),
                    speed: None,
                    seeders: None,
                });
            }
            token = str_of(&page, "next_page_token");
            if token.is_empty() {
                break;
            }
        }
        let mut seen = HashSet::new();
        all.retain(|task| !task.id.is_empty() && seen.insert(task.id.clone()));
        Ok(all)
    }

    async fn select_all(&self, _id: &str) -> Result<()> {
        Ok(())
    }

    async fn select_files(&self, _id: &str, _file_ids: &[i32]) -> Result<()> {
        Ok(())
    }

    async fn unrestrict(&self, link: &str) -> Result<Unrestricted> {
        let Some(id) = link.strip_prefix(LINK_PREFIX).and_then(|id| id_arg(id).ok()) else {
            return Err(Error::invalid("PikPak: invalid file reference."));
        };
        let file = self.json(&["get", id, "--raw"]).await?;
        let mut url = str_of(&file, "web_content_link");
        if url.is_empty() {
            let medias: Vec<&Value> = file.get("medias").and_then(Value::as_array).map(|m| m.iter().collect()).unwrap_or_default();
            let origin = medias.iter().find(|m| prop(m, "is_origin").as_bool() == Some(true)).or_else(|| medias.first());
            url = origin.map(|m| str_of(prop(m, "link"), "url")).unwrap_or_default();
        }
        match url::Url::parse(&url) {
            Ok(parsed) if parsed.scheme() == "https" => {}
            _ => return Err(Error::invalid("PikPak: no download link for this file.")),
        }
        Ok(Unrestricted { filename: str_of(&file, "name"), filesize: parse_size(prop(&file, "size")).unwrap_or(0), download: url })
    }

    /// Removes the Cloud Download task and moves its files to the recycle bin (PikPak keeps them there for a while).
    async fn delete(&self, id: &str) -> Result<()> {
        self.act(&["task", "rm", id_arg(id)?, "--delete-files"]).await
    }

    async fn pikpak_account(&self) -> Result<PikPakAccount> {
        // Verbose mode prints the HTTP log to stderr; it is parsed here for the quota headers and then dropped.
        let output = data(self.cli.as_ref(), vec!["auth".into(), "status".into()], true).await?;
        let json = output.json;
        if json.get("logged_in").and_then(Value::as_bool) != Some(true) {
            return Err(signed_out());
        }
        let vip = prop(&json, "vip");
        let (plan, premium) = plan_name(vip);
        let storage = prop(&json, "storage");
        let text = |value: String| (!value.trim().is_empty()).then_some(value);
        Ok(PikPakAccount {
            account: identity(&json),
            name: text(str_of(&json, "name")),
            email: text(str_of(&json, "email")),
            plan,
            premium,
            expires_at: text(str_of(vip, "expire_time")),
            storage_used_bytes: parse_size(prop(storage, "used")),
            storage_limit_bytes: parse_size(prop(storage, "total")),
            storage_trash_bytes: parse_size(prop(storage, "in_trash")),
            storage_unlimited: prop(storage, "is_unlimited").as_bool().unwrap_or(false),
            quotas: quota_headers(&output.stderr),
            limits: limits(&json),
            warning: output.stderr.contains("quota has been exhausted").then(|| {
                Msg::plain("PikPak: Connected Apps đã dùng hết hạn mức (25% Transfer Quota của tháng, hoặc 5 GB/ngày với tài khoản Free). Chờ hạn mức đặt lại hoặc mua thêm quota.")
            }),
        })
    }

    /// The whole recycle bin, page by page. The CLI can list and restore it; it cannot delete for good or empty it.
    async fn pikpak_trash(&self) -> Result<Vec<PikPakTrashItem>> {
        let mut items = Vec::new();
        let mut seen_tokens = HashSet::new();
        let mut token = String::new();
        for _ in 0..TRASH_PAGES {
            let mut args = vec!["trash", "ls", "-l", "500"];
            if !token.is_empty() {
                args.extend(["--token", token.as_str()]);
            }
            let page = self.json(&args).await?;
            for item in page.get("files").and_then(Value::as_array).into_iter().flatten() {
                let id = str_of(item, "id");
                if id.is_empty() {
                    continue;
                }
                let folder = is_folder(item);
                let purge_at = str_of(item, "delete_time");
                items.push(PikPakTrashItem {
                    id,
                    name: str_of(item, "name"),
                    folder,
                    bytes: if folder { None } else { parse_size(prop(item, "size")) },
                    purge_at: (!purge_at.trim().is_empty()).then_some(purge_at),
                });
            }
            token = str_of(&page, "next_page_token");
            if token.is_empty() || !seen_tokens.insert(token.clone()) {
                break;
            }
        }
        let mut seen = HashSet::new();
        items.retain(|item| seen.insert(item.id.clone()));
        Ok(items)
    }

    /// Asks PikPak to put items back where they were; success means the request was accepted, not that it finished.
    async fn pikpak_restore(&self, ids: &[String]) -> Result<()> {
        let ids = ids.iter().map(|id| id_arg(id)).collect::<Result<Vec<_>>>()?;
        // Batches keep the command line well under Windows' length limit.
        for batch in ids.chunks(RESTORE_BATCH) {
            let mut args = vec!["trash", "restore"];
            args.extend(batch);
            self.act(&args).await?;
        }
        Ok(())
    }
}

const TRASH_PAGES: usize = 100;
const RESTORE_BATCH: usize = 100;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn display_sizes_and_numbers_become_bytes() {
        assert_eq!(parse_size(&json!("392927574")), Some(392_927_574));
        assert_eq!(parse_size(&json!(1024)), Some(1024));
        assert_eq!(parse_size(&json!("375 MB")), Some(375 * 1024 * 1024));
        assert_eq!(parse_size(&json!("1.5 GB")), Some(1_610_612_736));
        assert_eq!(parse_size(&json!("-")), None);
        assert_eq!(parse_size(&json!(null)), None);
    }

    #[test]
    fn task_phases_map_to_the_app_status_words() {
        assert_eq!(task_state("Complete", 100.0), "downloaded");
        assert_eq!(task_state("PHASE_TYPE_ERROR", 3.0), "error");
        assert_eq!(task_state("Pending", 0.0), "queued");
        assert_eq!(task_state("Running", 0.0), "magnet_conversion");
        assert_eq!(task_state("Running", 42.0), "downloading");
    }

    #[test]
    fn json_is_found_after_the_verbose_banner_and_errors_after_the_http_log() {
        assert_eq!(first_json("Verbose mode enabled\n{\n  \"a\": 1\n}\n"), Some(json!({"a": 1})));
        let log = "HTTP DEBUG:\nBODY   :\n{\n   \"client_id\": \"x\"\n}\n====\n{\n  \"error\": {\"code\": \"FILE_NOT_FOUND\", \"reason\": \"gone\"}\n}\n";
        assert!(matches!(cli_failure(log, "", Some(1), false), Error::Api { status: 404, .. }));
    }

    #[test]
    fn errors_map_to_retry_and_sign_in_semantics() {
        assert!(matches!(map_error(&json!({"code": "UNAUTHENTICATED"})), Error::Api { provider: Provider::PikPak, status: 401, .. }));
        assert!(map_error(&json!({"code": "NETWORK_ERROR"})).is_transient());
        assert!(matches!(map_error(&json!({"code": "connected_apps_quota_exceeded"})), Error::Operation(_)));
        assert!(!map_error(&json!({"code": "TRANSFER_QUOTA_EXCEEDED"})).is_transient());
    }

    #[test]
    fn quota_headers_are_read_per_dimension() {
        let log = "HEADERS      :\n\tRateLimit-Quota-Limit-Downstream: 1099511627776\n\tRateLimit-Quota-Used-Downstream: 5368709120\n\tRateLimit-Quota-Reset-Downstream: 2027-01-01T00:00:00Z\n\tratelimit-quota-used-upload: 10\n\tX-Request-Id: abc\n";
        let quotas = quota_headers(log);
        assert_eq!(quotas.len(), 2);
        assert_eq!(quotas[0], PikPakQuota { dimension: "downstream".into(), used_bytes: Some(5_368_709_120), limit_bytes: Some(1_099_511_627_776), reset: Some("2027-01-01T00:00:00Z".into()) });
        assert_eq!(quotas[1].dimension, "upload");
        assert_eq!(quotas[1].limit_bytes, None);
    }

    #[test]
    fn file_numbers_are_stable_and_positive() {
        assert_eq!(file_number("VNabc123"), file_number("VNabc123"));
        assert!(file_number("VNabc123") > 0);
        assert_ne!(file_number("VNabc123"), file_number("VNabc124"));
    }

    #[test]
    fn a_torrent_file_becomes_a_magnet_with_its_info_hash() {
        use sha1::{Digest, Sha1};
        let info = b"d6:lengthi5e4:name8:demo.txt12:piece lengthi16384e6:pieces20:aaaaaaaaaaaaaaaaaaaae";
        let mut torrent = b"d8:announce30:udp://tracker.example.org:13377:comment2:hi4:info".to_vec();
        torrent.extend_from_slice(info);
        torrent.push(b'e');
        let hash: String = Sha1::digest(info).iter().map(|b| format!("{b:02x}")).collect();
        let magnet = torrent_to_magnet(&torrent).unwrap();
        assert!(magnet.starts_with(&format!("magnet:?xt=urn:btih:{hash}&dn=demo%2Etxt")), "{magnet}");
        assert!(magnet.contains("&tr=udp%3A%2F%2Ftracker%2Eexample%2Eorg%3A1337"), "{magnet}");
        assert!(torrent_to_magnet(b"not bencode").is_err());
    }

    #[test]
    fn an_install_failure_keeps_the_scripts_error_line() {
        let sh = "\x1b[0;34minfo:\x1b[0m Downloading pikpak-cli...\n\x1b[0;31merror:\x1b[0m No binary available for platform: x\n";
        assert_eq!(install_error(sh).as_deref(), Some("No binary available for platform: x"));
        let ps = "info: Downloading pikpak-cli...\r  [####]  40%   \r\nerror: Failed to download: https://x\nError: timeout\n";
        assert_eq!(install_error(ps).as_deref(), Some("Failed to download: https://x Error: timeout"));
        assert_eq!(install_error("curl: (6) Could not resolve host\n").as_deref(), Some("curl: (6) Could not resolve host"));
        assert_eq!(install_error("\n \n"), None);
    }
}
