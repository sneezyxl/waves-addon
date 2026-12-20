//! Waves Dev: in-app updates from the newest main build.
//!
//! Every successful main build refreshes the public `dev` prerelease with Waves-Dev.exe and
//! build.json (commit, commit time, SHA-256, size). A worker checks it at launch and every
//! few hours, downloads a newer player next to this one and checks its hash. Nothing changes
//! until the person picks Restart. Restart keeps this build as `<name>.previous.exe`, starts
//! the new one and exits only once it shows its player. If it doesn't, the files go back and
//! this build carries on. Playback is never touched.
//!
//! Updates are on by default only for a player named Waves-Dev*.exe (the one from the dev
//! page). Settings can turn them on or off for any copy. Local builds have no commit and
//! never update.
use crate::Action;
use serde_json::Value;
use std::{
    ffi::c_void,
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    sync::mpsc::{self, RecvTimeoutError, Sender},
    time::{Duration, Instant},
};
use tao::event_loop::EventLoopProxy;
use windows_sys::Win32::Networking::WinHttp::*;

pub const COMMIT: &str = env!("WAVES_COMMIT");
const TIME: &str = env!("WAVES_COMMIT_TIME");
const DEV: &str = "/sneezyxl/waves-addon/releases/download/dev/";
const EVERY: Duration = Duration::from_secs(3 * 60 * 60);
const MAX_SIZE: u64 = 100 * 1024 * 1024;
// A first WebView2 start on a slow PC can take a while.
const STARTUP: Duration = Duration::from_secs(45);

#[derive(Clone, Debug, PartialEq)]
pub struct Build {
    pub commit: String,
    time: u64,
    sha256: String,
    size: u64,
}

pub fn parse(text: &[u8]) -> Option<Build> {
    let v: Value = serde_json::from_slice(text).ok()?;
    let hex = |s: &str, n: usize| s.len() == n && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    let commit = v["commit"].as_str().filter(|s| hex(s, 40))?.to_owned();
    let sha256 = v["sha256"].as_str().filter(|s| hex(s, 64))?.to_owned();
    let size = v["size"].as_u64().filter(|n| (1..=MAX_SIZE).contains(n))?;
    Some(Build { commit, time: v["time"].as_u64()?, sha256, size })
}

/// Offer a build only when it is a different, later main commit that isn't set aside.
pub fn newer(build: &Build, commit: &str, time: &str, skip: Option<&str>) -> bool {
    let Ok(own) = time.parse::<u64>() else { return false };
    !commit.is_empty() && build.commit != commit && build.time > own && skip != Some(build.commit.as_str())
}

pub fn short(commit: &str) -> &str { commit.get(..7).unwrap_or("local") }

/// On by default for the copy downloaded from the Waves Dev page, unless Settings says otherwise.
pub fn default_on(saved: Option<bool>, exe: &Path) -> bool {
    saved.unwrap_or_else(|| exe.file_stem().and_then(|s| s.to_str())
        .is_some_and(|s| s.to_ascii_lowercase().starts_with("waves-dev")))
}

// %APPDATA%\Waves\update.json: {"enabled": bool, "skip": "<commit>"}
#[derive(Default)]
pub struct Prefs { pub enabled: Option<bool>, pub skip: Option<String> }

fn prefs_path() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join("Waves").join("update.json"))
}

impl Prefs {
    pub fn load() -> Prefs {
        let v: Value = prefs_path().and_then(|p| std::fs::read(p).ok())
            .and_then(|t| serde_json::from_slice(&t).ok()).unwrap_or_default();
        Prefs { enabled: v["enabled"].as_bool(), skip: v["skip"].as_str().map(str::to_owned) }
    }
    pub fn save(&self) {
        let Some(path) = prefs_path() else { return };
        if let Some(dir) = path.parent() { let _ = std::fs::create_dir_all(dir); }
        let _ = std::fs::write(path, serde_json::json!({"enabled": self.enabled, "skip": self.skip}).to_string());
    }
}

/// Files next to the running player: itself, a verified download, and the build before.
pub struct Files { pub current: PathBuf, pub staged: PathBuf, pub previous: PathBuf, swap: PathBuf }

impl Files {
    pub fn here() -> Option<Files> {
        let current = std::env::current_exe().ok()?;
        let stem = current.file_stem()?.to_str()?.to_owned();
        let at = |suffix: &str| current.with_file_name(format!("{stem}.{suffix}.exe"));
        Some(Files { staged: at("update"), previous: at("previous"), swap: at("swap"), current })
    }

    /// Put `candidate` in place of the running player and keep the running one as previous.
    pub fn swap_in(&self, candidate: &Path) -> std::io::Result<()> {
        std::fs::rename(&self.current, &self.swap)?;
        if let Err(e) = std::fs::rename(candidate, &self.current) {
            let _ = std::fs::rename(&self.swap, &self.current);
            return Err(e);
        }
        std::fs::rename(&self.swap, &self.previous)
    }

    /// Undo swap_in after the candidate failed to start: it goes back to where it was.
    pub fn swap_back(&self, candidate: &Path) -> std::io::Result<()> {
        std::fs::rename(&self.current, candidate)?;
        std::fs::rename(&self.previous, &self.current)
    }
}

pub enum Status {
    /// A newer build is downloaded and checked, ready for Restart.
    Ready(Build),
    UpToDate,
    Failed(&'static str),
}

pub enum Job { Check, Stop }

pub fn start(proxy: EventLoopProxy<Action>, check_now: bool) -> Sender<Job> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut wait = if check_now { Duration::ZERO } else { EVERY };
        loop {
            match rx.recv_timeout(wait) {
                Ok(Job::Stop) | Err(RecvTimeoutError::Disconnected) => break,
                Ok(Job::Check) | Err(RecvTimeoutError::Timeout) => {}
            }
            wait = EVERY;
            let skip = Prefs::load().skip;
            if proxy.send_event(Action::Update(check(skip.as_deref()))).is_err() { break; }
        }
    });
    tx
}

fn check(skip: Option<&str>) -> Status {
    let Some(files) = Files::here() else { return Status::Failed("Cannot find Waves on disk") };
    let Ok(text) = get("build.json", 64 * 1024) else { return Status::Failed("Can't reach the Waves Dev page") };
    let Some(build) = parse(&text) else { return Status::Failed("Waves Dev page is updating. Try again soon") };
    if !newer(&build, COMMIT, TIME, skip) { return Status::UpToDate; }
    // Already downloaded on an earlier check.
    if std::fs::read(&files.staged).ok().is_some_and(|b| sha256(&b).as_deref() == Some(build.sha256.as_str())) {
        return Status::Ready(build);
    }
    let Ok(exe) = get("Waves-Dev.exe", MAX_SIZE) else { return Status::Failed("Download failed. Try again later") };
    if exe.len() as u64 != build.size || sha256(&exe).as_deref() != Some(build.sha256.as_str()) {
        return Status::Failed("Download didn't match its build. Try again soon");
    }
    if std::fs::write(&files.staged, &exe).is_err() {
        let _ = std::fs::remove_file(&files.staged);
        return Status::Failed("Can't save the update next to Waves. Check disk space");
    }
    Status::Ready(build)
}

/// Check the staged file still is the build that was verified.
pub fn still_valid(path: &Path, build: &Build) -> bool {
    std::fs::read(path).ok().is_some_and(|b| sha256(&b).as_deref() == Some(build.sha256.as_str()))
}

/// Start the swapped-in player and wait until it shows its UI. On failure it is stopped.
pub fn launch(exe: PathBuf, proxy: EventLoopProxy<Action>) {
    std::thread::spawn(move || {
        let nonce = format!("{:032x}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos()) ^ (std::process::id() as u128) << 64);
        let signal = std::env::temp_dir().join(format!("waves-{nonce}.ready"));
        let ok = match std::process::Command::new(&exe).current_dir(exe.parent().unwrap_or(Path::new(".")))
            .env("WAVES_DEV_READY", &nonce).spawn() {
            Err(_) => false,
            Ok(mut child) => {
                let start = Instant::now();
                let mut ok = false;
                while start.elapsed() < STARTUP {
                    if child.try_wait().ok().flatten().is_some() { break; }
                    if signal.exists() {
                        std::thread::sleep(Duration::from_millis(500));
                        ok = child.try_wait().ok().flatten().is_none();
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
                if !ok {
                    // Only the process this player started, by its handle.
                    let _ = child.kill();
                    let _ = child.wait();
                }
                ok
            }
        };
        let _ = std::fs::remove_file(&signal);
        let _ = proxy.send_event(Action::Restarted(ok));
    });
}

pub fn sha256(data: &[u8]) -> Option<String> {
    use windows_sys::Win32::Security::Cryptography::{BCryptHash, BCRYPT_SHA256_ALG_HANDLE};
    let mut out = [0u8; 32];
    let len = u32::try_from(data.len()).ok()?;
    let status = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, null(), 0, data.as_ptr(), len, out.as_mut_ptr(), 32) };
    (status == 0).then(|| out.iter().map(|b| format!("{b:02x}")).collect())
}

struct Handle(*mut c_void);
impl Drop for Handle {
    fn drop(&mut self) { unsafe { WinHttpCloseHandle(self.0); } }
}
fn handle(h: *mut c_void) -> Result<Handle, ()> {
    if h.is_null() { Err(()) } else { Ok(Handle(h)) }
}
fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain(Some(0)).collect() }

// Fixed HTTPS host and path. GitHub redirects release files to its download host over HTTPS.
// No cookies, no credentials, nothing about the person is sent.
fn get(name: &str, limit: u64) -> Result<Vec<u8>, ()> {
    unsafe {
        let session = handle(WinHttpOpen(wide("Waves-Dev-Updater (github.com/sneezyxl/waves-addon)").as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, null(), null(), 0))?;
        if WinHttpSetTimeouts(session.0, 10000, 10000, 15000, 30000) == 0 { return Err(()); }
        let connection = handle(WinHttpConnect(session.0, wide("github.com").as_ptr(), 443, 0))?;
        let req = handle(WinHttpOpenRequest(connection.0, null(), wide(&format!("{DEV}{name}")).as_ptr(),
            null(), null(), null(), WINHTTP_FLAG_SECURE))?;
        let disable = WINHTTP_DISABLE_COOKIES;
        if WinHttpSetOption(req.0, WINHTTP_OPTION_DISABLE_FEATURE, (&disable as *const u32).cast(), 4) == 0
            || WinHttpSendRequest(req.0, null(), 0, null(), 0, 0, 0) == 0
            || WinHttpReceiveResponse(req.0, null_mut()) == 0 { return Err(()); }
        let mut status = 0u32;
        let mut size = 4;
        if WinHttpQueryHeaders(req.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(), (&mut status as *mut u32).cast(), &mut size, null_mut()) == 0 || status != 200 { return Err(()); }
        let mut buf = vec![0u8; 64 * 1024];
        let mut body = Vec::new();
        let start = Instant::now();
        loop {
            let mut n = 0;
            if WinHttpReadData(req.0, buf.as_mut_ptr().cast(), buf.len() as u32, &mut n) == 0 { return Err(()); }
            if n == 0 { return Ok(body); }
            body.extend_from_slice(&buf[..n as usize]);
            if body.len() as u64 > limit || start.elapsed() > Duration::from_secs(180) { return Err(()); }
        }
    }
}

#[test]
fn reads_build_json() {
    let ok = br#"{"commit":"a26142f0a26142f0a26142f0a26142f0a26142f0","time":1766235000,"run":5,
        "sha256":"00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff","size":2048}"#;
    let b = parse(ok).unwrap();
    assert_eq!((b.time, b.size), (1766235000, 2048));
    assert!(parse(br#"{"commit":"abc","time":1,"sha256":"00","size":1}"#).is_none());
    assert!(parse(&String::from_utf8_lossy(ok).replace("2048", "0").into_bytes()).is_none());
    assert!(parse(&String::from_utf8_lossy(ok).replace("a26142f0", "A26142F0").into_bytes()).is_none());
    assert!(parse(b"not json").is_none());
}

#[test]
fn offers_only_later_builds() {
    let b = Build { commit: "b".repeat(40), time: 200, sha256: "0".repeat(64), size: 1 };
    let own = "a".repeat(40);
    assert!(newer(&b, &own, "100", None));
    assert!(!newer(&b, &own, "200", None), "same time is not newer");
    assert!(!newer(&b, &own, "300", None), "never downgrade");
    assert!(!newer(&b, &b.commit, "100", None), "same commit");
    assert!(!newer(&b, &own, "100", Some(&b.commit)), "set aside after a failed start");
    assert!(!newer(&b, "", "", None), "local builds never update");
}

#[test]
fn dev_copy_updates_by_default() {
    assert!(default_on(None, Path::new(r"C:\Users\x\Downloads\Waves-Dev.exe")));
    assert!(default_on(None, Path::new(r"C:\Users\x\Downloads\Waves-Dev (1).exe")));
    assert!(!default_on(None, Path::new(r"C:\Users\x\Downloads\Waves.exe")));
    assert!(default_on(Some(true), Path::new("Waves.exe")));
    assert!(!default_on(Some(false), Path::new("Waves-Dev.exe")));
}

#[test]
fn hashes_with_windows_sha256() {
    assert_eq!(sha256(b"abc").unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
}

#[test]
fn swaps_and_swaps_back() {
    let dir = std::env::temp_dir().join(format!("waves-swap-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let at = |n: &str| dir.join(n);
    let files = Files { current: at("W.exe"), staged: at("W.update.exe"), previous: at("W.previous.exe"), swap: at("W.swap.exe") };
    std::fs::write(&files.current, "old").unwrap();
    std::fs::write(&files.staged, "new").unwrap();
    files.swap_in(&files.staged.clone()).unwrap();
    assert_eq!(std::fs::read_to_string(&files.current).unwrap(), "new");
    assert_eq!(std::fs::read_to_string(&files.previous).unwrap(), "old");
    files.swap_back(&files.staged.clone()).unwrap();
    assert_eq!(std::fs::read_to_string(&files.current).unwrap(), "old");
    assert_eq!(std::fs::read_to_string(&files.staged).unwrap(), "new");
    // Going back a build is the same swap with the previous player as the candidate.
    std::fs::write(&files.previous, "older").unwrap();
    files.swap_in(&files.previous.clone()).unwrap();
    assert_eq!(std::fs::read_to_string(&files.current).unwrap(), "older");
    assert_eq!(std::fs::read_to_string(&files.previous).unwrap(), "old");
    std::fs::remove_dir_all(&dir).unwrap();
}
