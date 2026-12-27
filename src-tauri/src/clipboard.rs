//! Read the system clipboard outside the webview, including while minimized. Dropping the
//! handle stops the worker. Only validated torrent links leave this module.
use rdbatch_core::parser::{ParsedSource, clipboard_sources};
use std::sync::mpsc;

#[cfg(windows)]
pub type Stop = clipboard_win::monitor::Shutdown;
#[cfg(not(windows))]
pub type Stop = mpsc::Sender<()>;

pub fn start(add: impl Fn(Vec<ParsedSource>) + Send + 'static) -> Option<Stop> {
    let (ready, handle) = mpsc::channel();
    std::thread::Builder::new().name("clipboard".into()).spawn(move || {
        watch(ready, |text| {
            let sources = clipboard_sources(text);
            if !sources.is_empty() {
                add(sources);
            }
        });
    }).ok()?;
    handle.recv().ok()
}

#[cfg(windows)]
fn watch(ready: mpsc::Sender<Stop>, changed: impl Fn(&str)) {
    let Ok(mut monitor) = clipboard_win::Monitor::new() else { return };
    if ready.send(monitor.shutdown_channel()).is_err() { return; }
    // WM_CLIPBOARDUPDATE only fires for new copies, so enabling never imports old contents.
    while let Ok(true) = monitor.recv() {
        if let Ok(text) = clipboard_win::get_clipboard_string() {
            changed(&text);
        }
    }
}

#[cfg(not(windows))]
fn watch(ready: mpsc::Sender<Stop>, changed: impl Fn(&str)) {
    use sha2::{Digest, Sha256};
    use std::time::Duration;

    let Ok(mut clipboard) = arboard::Clipboard::new() else { return };
    let (stop, stopped) = mpsc::channel();
    if ready.send(stop).is_err() { return; }
    let mut previous = None;
    loop {
        // The first successful read is only a baseline. Keep a digest, never the last text.
        match clipboard.get_text() {
            Ok(text) => {
                let digest = Sha256::digest(text.as_bytes());
                if previous.replace(Some(digest)).is_some_and(|old| old != Some(digest)) {
                    changed(&text);
                }
            }
            Err(arboard::Error::ContentNotAvailable) => previous = Some(None),
            Err(_) => {}
        }
        if !matches!(stopped.recv_timeout(Duration::from_millis(450)), Err(mpsc::RecvTimeoutError::Timeout)) {
            break;
        }
    }
}
