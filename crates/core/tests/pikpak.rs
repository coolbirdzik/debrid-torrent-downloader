//! PikPak through a fake CLI runner: the JSON shapes come from the PikPak CLI skill document (`-F json` / `--raw`).

use async_trait::async_trait;
use rdbatch_core::error::{Error, Result};
use rdbatch_core::provider::pikpak::{self, CliOutput, PikPakRunner};
use rdbatch_core::provider::{Debrid, PikPak};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct FakeCli {
    answers: HashMap<String, std::result::Result<Value, Value>>,
    stderr: String,
    calls: Mutex<Vec<(String, bool)>>,
}

impl FakeCli {
    fn answer(mut self, args: &str, json: Value) -> Self {
        self.answers.insert(args.into(), Ok(json));
        self
    }
    fn fail(mut self, args: &str, error: Value) -> Self {
        self.answers.insert(args.into(), Err(error));
        self
    }
    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().iter().map(|(args, _)| args.clone()).collect()
    }
}

#[async_trait]
impl PikPakRunner for FakeCli {
    async fn run(&self, args: Vec<String>, verbose: bool) -> Result<CliOutput> {
        let key = args.join(" ");
        self.calls.lock().unwrap().push((key.clone(), verbose));
        match self.answers.get(&key) {
            Some(Ok(json)) => Ok(CliOutput { json: json.clone(), stderr: if verbose { self.stderr.clone() } else { String::new() } }),
            Some(Err(error)) => Err(pikpak::map_error(error)),
            None => panic!("unexpected CLI call: {key}"),
        }
    }
}

fn api(cli: FakeCli) -> (Arc<FakeCli>, PikPak) {
    let cli = Arc::new(cli);
    (cli.clone(), PikPak::new(cli))
}

#[tokio::test]
async fn a_finished_task_lists_every_file_of_its_folder_tree_across_pages() {
    let (cli, api) = api(FakeCli::default()
        .answer("task get T1", json!({"id": "T1", "name": "Show", "status": "Complete", "progress": 100, "file_id": "F0", "file_name": "Show", "file_size": "3 GB"}))
        .answer("get F0 --raw", json!({"id": "F0", "kind": "drive#folder", "name": "Show", "size": "0"}))
        .answer("ls F0 --raw -l 500", json!({"files": [
            {"id": "S1", "kind": "drive#folder", "name": "Season 1"},
            {"id": "N1", "kind": "drive#file", "name": "notes.txt", "size": "12"}
        ], "next_page_token": "p2"}))
        .answer("ls F0 --raw -l 500 -t p2", json!({"files": [{"id": "E2", "kind": "drive#file", "name": "b.mkv", "size": "200"}], "next_page_token": ""}))
        .answer("ls S1 --raw -l 500", json!({"files": [{"id": "E1", "kind": "drive#file", "name": "a.mkv", "size": "100"}]})));
    let info = api.info("T1").await.unwrap();
    assert_eq!(info.status, "downloaded");
    let paths: Vec<_> = info.files.iter().map(|f| (f.path.as_str(), f.bytes)).collect();
    assert_eq!(paths, [("/Season 1/a.mkv", 100), ("/b.mkv", 200), ("/notes.txt", 12)]);
    assert_eq!(info.links, ["pikpak:E1", "pikpak:E2", "pikpak:N1"]);
    assert_eq!(info.bytes, 312);
    assert!(info.files.iter().all(|f| f.selected == 1 && f.id > 0));
    // Reading the same task again gives the same file numbers (the Library keeps marks by number).
    let again = api.info("T1").await.unwrap();
    assert_eq!(info.files, again.files);
    assert_eq!(cli.calls().len(), 10);
}

#[tokio::test]
async fn a_running_task_has_no_files_yet_and_a_single_file_task_has_one() {
    let (_, running) = api(FakeCli::default().answer("task get T2", json!({"id": "T2", "name": "Movie", "status": "Running", "progress": 35, "file_id": "M1"})));
    let info = running.info("T2").await.unwrap();
    assert_eq!((info.status.as_str(), info.progress, info.files.len()), ("downloading", 35.0, 0));

    let (_, done) = api(FakeCli::default()
        .answer("task get T3", json!({"id": "T3", "status": "Complete", "progress": 100, "file_id": "M1", "file_name": "Movie.mkv"}))
        .answer("get M1 --raw", json!({"id": "M1", "kind": "drive#file", "name": "Movie.mkv", "size": "4096"})));
    let info = done.info("T3").await.unwrap();
    assert_eq!(info.files.len(), 1);
    assert_eq!((info.files[0].path.as_str(), info.files[0].bytes), ("/Movie.mkv", 4096));
    assert_eq!(info.links, ["pikpak:M1"]);
}

#[tokio::test]
async fn download_links_come_from_the_raw_file_and_bad_references_are_refused() {
    let (cli, api) = api(FakeCli::default()
        .answer("get E1 --raw", json!({"id": "E1", "name": "a.mkv", "size": "100", "web_content_link": "https://dl.example/a.mkv?expire=1"}))
        .answer("get E2 --raw", json!({"id": "E2", "name": "b.mkv", "size": "5", "web_content_link": "", "medias": [
            {"is_origin": false, "link": {"url": "https://dl.example/b-720.mkv"}},
            {"is_origin": true, "link": {"url": "https://dl.example/b.mkv"}}
        ]})));
    let link = api.unrestrict("pikpak:E1").await.unwrap();
    assert_eq!((link.filename.as_str(), link.filesize, link.download.as_str()), ("a.mkv", 100, "https://dl.example/a.mkv?expire=1"));
    assert_eq!(api.unrestrict("pikpak:E2").await.unwrap().download, "https://dl.example/b.mkv");
    for bad in ["torbox:1:2", "pikpak:", "pikpak:E1 --raw", "pikpak:-v", "pikpak:--url-type"] {
        assert!(api.unrestrict(bad).await.is_err(), "{bad}");
    }
    assert_eq!(cli.calls().len(), 2);
}

#[tokio::test]
async fn magnets_and_torrent_files_become_cloud_download_tasks() {
    let (cli, api) = api(FakeCli::default()
        .answer("task add magnet:?xt=urn:btih:ABC", json!({"task_id": "T9", "file_name": "x"})));
    assert_eq!(api.add_magnet("magnet:?xt=urn:btih:ABC").await.unwrap(), "T9");
    assert!(api.add_torrent(b"garbage".to_vec()).await.is_err());
    assert!(api.add_magnet("--force").await.is_err());
    assert_eq!(cli.calls(), ["task add magnet:?xt=urn:btih:ABC"]);
}

#[tokio::test]
async fn the_task_list_follows_pages_and_deletion_also_trashes_the_files() {
    let (cli, api) = api(FakeCli::default()
        .answer("task ls -l 100", json!({"tasks": [{"id": "T1", "name": "One", "status": "Complete", "progress": 100, "size": "1 GB", "updated": "2026-12-01 10:30"}], "next_page_token": "n"}))
        .answer("task ls -l 100 --token n", json!({"tasks": [{"id": "T2", "name": "Two", "status": "Running", "progress": 10, "size": "-"}]}))
        .answer("task rm T1 --delete-files", Value::Null)); // the real CLI prints plain text here, so no JSON
    let list = api.list().await.unwrap();
    assert_eq!(list.iter().map(|t| (t.id.as_str(), t.status.as_str(), t.bytes)).collect::<Vec<_>>(), [("T1", "downloaded", 1 << 30), ("T2", "downloading", 0)]);
    assert!(list[0].added.is_some());
    api.delete("T1").await.unwrap();
    assert_eq!(cli.calls().last().unwrap(), "task rm T1 --delete-files");

    // A command that must return data is not satisfied by "no JSON".
    let empty = PikPak::new(Arc::new(FakeCli::default().answer("task ls -l 100", Value::Null)));
    assert!(empty.list().await.is_err());
}

#[tokio::test]
async fn sign_in_state_and_errors_keep_the_app_semantics() {
    let (_, signed_out) = api(FakeCli::default().answer("auth status", json!({"logged_in": false})));
    assert!(matches!(signed_out.user().await, Err(Error::Api { status: 401, .. })));

    let (_, gone) = api(FakeCli::default().fail("task get T1", json!({"code": "FILE_NOT_FOUND", "reason": "File does not exist"})));
    assert!(gone.info("T1").await.unwrap_err().is_gone());

    let (_, user) = api(FakeCli::default().answer("auth status", json!({
        "logged_in": true, "user_id": "u1", "name": "Tan", "email": "me@example.com",
        "vip": {"type": "platinum", "status": "ok", "expire_time": "2027-01-01T00:00:00+08:00"}
    })));
    let user = user.user().await.unwrap();
    assert_eq!((user.username.as_str(), user.kind.as_str(), user.premium), ("me@example.com", "PikPak · Premium", 1));
}

#[tokio::test]
async fn the_account_panel_reads_storage_limits_and_connected_apps_quota_headers() {
    let mut cli = FakeCli::default().answer("auth status", json!({
        "logged_in": true, "user_id": "u1", "name": "Tan", "email": "",
        "vip": {"type": "novip", "status": "invalid"},
        "storage": {"total": "6442450944", "used": "1073741824", "in_trash": "0", "is_unlimited": false},
        "additional_quotas": {"upload_flow": {"used": 0, "limit": 1099511627776u64}, "trash_duration": 7}
    }));
    cli.stderr = "~~~ RESPONSE ~~~\nHEADERS      :\n\tRateLimit-Quota-Limit-Downstream: 1099511627776\n\tRateLimit-Quota-Used-Downstream: 1048576\n\tAuthorization: Bearer secret\n".into();
    let (cli, api) = api(cli);
    let account = api.pikpak_account().await.unwrap();
    assert_eq!((account.account.as_str(), account.plan.as_str(), account.premium), ("Tan", "Free", false));
    assert_eq!((account.storage_used_bytes, account.storage_limit_bytes), (Some(1 << 30), Some(6 << 30)));
    assert_eq!(account.quotas.len(), 1);
    assert_eq!((account.quotas[0].used_bytes, account.quotas[0].limit_bytes), (Some(1 << 20), Some(1 << 40)));
    assert!(account.limits.iter().any(|l| l.key == "upload_flow" && l.limit.as_deref() == Some("1 TB")));
    assert!(account.limits.iter().any(|l| l.key == "trash_duration" && l.limit.as_deref() == Some("7")));
    // The verbose log is used for the quota headers only and never reaches the result.
    assert!(!format!("{account:?}").contains("secret"));
    assert_eq!(cli.calls.lock().unwrap()[0], ("auth status".to_string(), true));
}

#[tokio::test]
async fn device_sign_in_returns_a_ready_activation_link_and_polls_until_confirmed() {
    let (cli, _) = api(FakeCli::default()
        .answer("auth login -m device --force -l DebridDock --scope pan,user,offline,files:read,files:write,files:manage,cloud_download,account", json!({
            "flow": "device", "device_code": "dc", "user_code": "AB-12", "expires_in": 300, "interval": 2,
            "verification_uri": "https://mypikpak.com/drive/activate?client_id=x&scope=a"
        }))
        // A pending poll exits 0 with this body (checked against PikPak CLI v0.6.0).
        .answer("auth login --continue dc", json!({"status": "pending"})));
    let login = pikpak::start_login(cli.as_ref()).await.unwrap();
    assert_eq!(login.verification_uri, "https://mypikpak.com/drive/activate?client_id=x&scope=a&user_code=AB%2D12");
    assert_eq!((login.expires_in, login.interval), (300, 2));
    assert!(!pikpak::poll_login(cli.as_ref(), "dc").await.unwrap());

    let (done, _) = api(FakeCli::default().answer("auth login --continue dc", json!({"status": "success"})));
    assert!(pikpak::poll_login(done.as_ref(), "dc").await.unwrap());
    let (expired, _) = api(FakeCli::default().fail("auth login --continue dc", json!({"code": "DEVICE_CODE_EXPIRED"})));
    assert!(matches!(pikpak::poll_login(expired.as_ref(), "dc").await, Err(Error::Operation(_))));
}

#[tokio::test]
async fn the_recycle_bin_follows_pages_and_restores_in_batches() {
    let (cli, bin) = api(FakeCli::default()
        .answer("trash ls -l 500", json!({"files": [
            {"id": "D1", "parent_id": "P", "name": "Show", "kind": "folder", "size": "-", "delete_time": "2026-12-26T00:08:35.102+08:00"},
            {"id": "F1", "parent_id": "P", "name": "a.mkv", "kind": "file", "size": "1.5 GB", "delete_time": ""}
        ], "next_page_token": "p2"}))
        .answer("trash ls -l 500 --token p2", json!({"files": [
            {"id": "F1", "name": "a.mkv", "kind": "file", "size": "1.5 GB"},
            {"id": "F2", "name": "b.txt", "kind": "drive#file", "size": "12"}
        ], "next_page_token": "p2"})));
    let items = bin.pikpak_trash().await.unwrap();
    let summary: Vec<_> = items.iter().map(|i| (i.id.as_str(), i.folder, i.bytes)).collect();
    assert_eq!(summary, [("D1", true, None), ("F1", false, Some(1_610_612_736)), ("F2", false, Some(12))]);
    assert_eq!(items[0].purge_at.as_deref(), Some("2026-12-26T00:08:35.102+08:00"));
    assert_eq!(items[1].purge_at, None);
    // A repeated page token ends the listing instead of looping.
    assert_eq!(cli.calls().len(), 2);

    let ids: Vec<String> = (0..150).map(|n| format!("T{n}")).collect();
    let first = ids[..100].join(" ");
    let second = ids[100..].join(" ");
    let (cli, bin) = api(FakeCli::default().answer(&format!("trash restore {first}"), Value::Null).answer(&format!("trash restore {second}"), Value::Null));
    bin.pikpak_restore(&ids).await.unwrap();
    assert_eq!(cli.calls().len(), 2);

    let (cli, bin) = api(FakeCli::default());
    assert!(bin.pikpak_restore(&["F1".into(), "--all".into()]).await.is_err());
    assert!(cli.calls().is_empty());
}

/// Against the real CLI: `PIKPAK_CLI=<path to pikpak> PIKPAK_TEST_DIR=<empty folder> cargo test -p rdbatch-core --test pikpak -- --ignored`.
/// With a signed-in session in PIKPAK_TEST_DIR it also reads the account panel and the task list.
#[tokio::test]
#[ignore]
async fn real_cli_smoke_test() {
    let exe = std::env::var_os("PIKPAK_CLI").map(std::path::PathBuf::from).expect("PIKPAK_CLI");
    let home = std::env::var_os("PIKPAK_TEST_DIR").map(std::path::PathBuf::from).expect("PIKPAK_TEST_DIR");
    let cli = Arc::new(pikpak::PikPakCli::new(Some(exe), Some(home), None));
    let version = pikpak::version(cli.as_ref()).await.unwrap();
    assert!(version.starts_with('v'), "{version}");
    let api = PikPak::new(cli.clone());
    if !pikpak::signed_in(cli.as_ref()).await.unwrap() {
        assert!(matches!(api.user().await, Err(Error::Api { status: 401, .. })));
        assert!(matches!(api.list().await, Err(Error::Api { status: 401, .. })));
        return;
    }
    let user = api.user().await.unwrap();
    println!("user: {} ({})", user.username, user.kind);
    let account = api.pikpak_account().await.unwrap();
    println!("plan {} · storage {:?}/{:?} · quotas {:?} · limits {:?}", account.plan, account.storage_used_bytes, account.storage_limit_bytes, account.quotas, account.limits);
    let tasks = api.list().await.unwrap();
    println!("{} tasks", tasks.len());
    let trash = api.pikpak_trash().await.unwrap();
    println!("{} items in the recycle bin, first {:?}", trash.len(), trash.first());
    if let Some(task) = tasks.iter().find(|t| t.status == "downloaded") {
        let info = api.info(&task.id).await.unwrap();
        println!("{}: {} files", info.filename, info.files.len());
        if let Some(link) = info.links.first() {
            let file = api.unrestrict(link).await.unwrap();
            println!("{} · {} bytes · link ok", file.filename, file.filesize);
        }
    }
}
