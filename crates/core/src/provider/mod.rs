//! Provider adapters normalize each service's metadata and restricted-file references so the engine and the local
//! downloader are shared. Base URLs and pacing are injectable so every adapter can be tested against a mock server.

mod alldebrid;
mod http;
pub mod pikpak;
mod realdebrid;
mod torbox;

pub use alldebrid::AllDebrid;
pub use pikpak::PikPak;
pub use realdebrid::RealDebrid;
pub use torbox::TorBox;

use crate::error::Result;
use crate::models::{CloudKind, PikPakAccount, PikPakTrashItem, Provider, RemoteTorrent, TorBoxAccount, TorrentInfo, Unrestricted, User};
use async_trait::async_trait;
use std::sync::Arc;
use std::time::Duration;

/// Pacing and polling intervals. Production values stay well below each service's rate limit.
#[derive(Clone, Copy, Debug)]
pub struct Timing {
    pub gate_realdebrid: Duration,
    pub gate_other: Duration,
    /// Base wait before replaying a rate-limited or flaky safe read.
    pub retry_base: Duration,
    /// Poll interval while a torrent is being prepared remotely.
    pub poll: Duration,
    /// Poll interval while inspecting metadata.
    pub inspect_poll: Duration,
    /// Base wait before retrying a broken file transfer (multiplied by the attempt number).
    pub transfer_retry: Duration,
    /// First wait before a job that failed on a connection problem runs again on its own (doubles each time).
    pub job_retry: Duration,
    /// How often a torrent held in the service's own waiting list is checked again.
    pub queued_poll: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Timing {
            gate_realdebrid: Duration::from_millis(700),
            gate_other: Duration::from_millis(500),
            retry_base: Duration::from_secs(5),
            poll: Duration::from_secs(8),
            inspect_poll: Duration::from_secs(2),
            transfer_retry: Duration::from_secs(3),
            job_retry: Duration::from_secs(10),
            queued_poll: Duration::from_secs(300),
        }
    }
}

impl Timing {
    /// Near-zero waits for tests.
    pub fn fast() -> Self {
        let tick = Duration::from_millis(5);
        Timing { gate_realdebrid: tick, gate_other: tick, retry_base: tick, poll: tick, inspect_poll: tick, transfer_retry: tick, job_retry: tick, queued_poll: tick }
    }
}

/// Where a torrent the service queued (`Error::Queued`) is now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QueuedState {
    /// The service started it: this is its torrent ID.
    Started(String),
    /// Still in the service's waiting list.
    Waiting,
    /// Neither waiting nor started: add it again.
    Missing,
}

#[async_trait]
pub trait Debrid: Send + Sync {
    fn provider(&self) -> Provider;
    async fn user(&self) -> Result<User>;
    async fn add_magnet(&self, magnet: &str) -> Result<String>;
    async fn add_torrent(&self, bytes: Vec<u8>) -> Result<String>;
    async fn info(&self, id: &str) -> Result<TorrentInfo>;
    async fn list(&self) -> Result<Vec<RemoteTorrent>>;
    async fn select_all(&self, id: &str) -> Result<()>;
    async fn select_files(&self, id: &str, file_ids: &[i32]) -> Result<()>;
    async fn unrestrict(&self, link: &str) -> Result<Unrestricted>;
    async fn delete(&self, id: &str) -> Result<()>;
    async fn cloud_info(&self, kind: CloudKind, id: &str) -> Result<TorrentInfo> {
        if kind == CloudKind::Torrent { self.info(id).await }
        else { Err(crate::error::Error::invalid("Unsupported cloud download type.")) }
    }
    async fn cloud_list(&self, kind: CloudKind) -> Result<Vec<RemoteTorrent>> {
        if kind == CloudKind::Torrent { self.list().await }
        else { Err(crate::error::Error::invalid("Unsupported cloud download type.")) }
    }
    async fn cloud_delete(&self, kind: CloudKind, id: &str) -> Result<()> {
        if kind == CloudKind::Torrent { self.delete(id).await }
        else { Err(crate::error::Error::invalid("Unsupported cloud download type.")) }
    }
    /// Look up a torrent the service queued, by its info hash (hex, any case). Read-only: never adds anything.
    async fn queued_state(&self, _hash: &str) -> Result<QueuedState> {
        Ok(QueuedState::Missing)
    }
    async fn torbox_account(&self) -> Result<TorBoxAccount> {
        Err(crate::error::Error::invalid("TorBox account information is unavailable for this provider."))
    }
    async fn pikpak_account(&self) -> Result<PikPakAccount> {
        Err(crate::error::Error::invalid("PikPak account information is unavailable for this provider."))
    }
    async fn pikpak_trash(&self) -> Result<Vec<PikPakTrashItem>> {
        Err(crate::error::Error::invalid("The recycle bin is unavailable for this provider."))
    }
    async fn pikpak_restore(&self, _ids: &[String]) -> Result<()> {
        Err(crate::error::Error::invalid("The recycle bin is unavailable for this provider."))
    }
}

pub fn create(provider: Provider, http: reqwest::Client, token: &str, base_url: Option<&str>, timing: Timing) -> Arc<dyn Debrid> {
    match provider {
        Provider::RealDebrid => Arc::new(RealDebrid::new(http, token, base_url, timing)),
        Provider::TorBox => Arc::new(TorBox::new(http, token, base_url, timing)),
        Provider::AllDebrid => Arc::new(AllDebrid::new(http, token, base_url, timing)),
        // PikPak runs through its CLI, never over HTTP; the app passes its own session folder through `pikpak_client`.
        Provider::PikPak => pikpak_client(None, None, token),
    }
}

/// A PikPak client that runs the CLI at `exe` (or the one found on this machine) with its session in `home`.
pub fn pikpak_client(exe: Option<std::path::PathBuf>, home: Option<std::path::PathBuf>, token: &str) -> Arc<dyn Debrid> {
    let exe = exe.or_else(|| pikpak::PikPakCli::locate(None));
    Arc::new(PikPak::new(Arc::new(pikpak::PikPakCli::new(exe, home, Some(token.to_string())))))
}
