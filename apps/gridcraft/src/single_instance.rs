//! One GridCraft window per user: a second launch hands its files to the running instance and
//! exits, so opening a workbook from Explorer joins the window already on screen instead of
//! starting a separate window that knows only about that one file.
//!
//! The running instance listens on a loopback port and writes `instance-<channel>.json` (port,
//! pid and a random token) into its settings folder. A launch using the same settings folder reads
//! that file and sends `{"token": ..., "files": [...]}`. The running instance opens each file the
//! way File › Open does — in the window in use, with the previous workbook staying under Open
//! files — and brings its window forward; a launch with no files only brings the window forward.
//! A stale file (the owner was killed) is detected by a refused connection and removed.
//!
//! Only a normal desktop start takes part: runs with `--control`, `--sample`, or without
//! preferences (agents' runs) neither register nor forward. `GRIDCRAFT_SINGLE_INSTANCE=1` forces
//! the feature for a test that drives the owner through the control channel, and `0` turns it off.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

/// How long a launch waits for a just-started owner to publish its endpoint.
const CONNECT_TIMEOUT: Duration = Duration::from_millis(300);
/// The most one request may carry; enough for a long list of paths.
const MAX_REQUEST: u64 = 1 << 20;
/// How many times a launch retries reaching an instance that is in the middle of starting.
const START_RETRIES: u32 = 20;

/// What became of this launch.
pub enum Claim {
    /// This launch owns the single instance: keep the handle alive for the whole run and ask it
    /// for files handed over by later launches ([`SingleInstance::take`]).
    Owner(SingleInstance),
    /// Another instance was running: it has the files (or the bring-forward request) and this
    /// launch should end now.
    Forwarded,
    /// The mechanism could not be set up (or was not asked for): start normally.
    Skipped,
}

/// A forwarded request: files to open and whether the window should come forward.
struct Incoming {
    files: Vec<String>,
    focus: bool,
}

/// The running instance's end of the single-instance channel. Dropping it removes the instance
/// file and lock when they are still ours.
pub struct SingleInstance {
    incoming: Arc<Mutex<Vec<Incoming>>>,
    wake: Arc<Mutex<Option<egui::Context>>>,
    file: PathBuf,
    lock: PathBuf,
    token: String,
}

impl SingleInstance {
    /// Registers the UI context used to wake the event loop when a forwarded request arrives.
    pub fn attach_context(&self, ctx: egui::Context) {
        if let Ok(mut slot) = self.wake.lock() {
            *slot = Some(ctx);
        }
    }

    /// Files a later launch handed over, plus whether to bring the window forward; empties the
    /// queue. Called from the app's `logic` pass.
    pub fn take(&self) -> (Vec<String>, bool) {
        let mut files = Vec::new();
        let mut focus = false;
        if let Ok(mut queue) = self.incoming.lock() {
            for request in queue.drain(..) {
                files.extend(request.files);
                focus |= request.focus;
            }
        }
        (files, focus)
    }
}

impl Drop for SingleInstance {
    fn drop(&mut self) {
        // Only clean up when the files on disk are still ours: a restarted owner has already
        // replaced them, and its endpoint must stay.
        let ours = std::fs::read_to_string(&self.file)
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .is_some_and(|value| value.get("token").and_then(Value::as_str) == Some(self.token.as_str()));
        if ours {
            let _ = std::fs::remove_file(&self.file);
            let _ = std::fs::remove_file(&self.lock);
        }
    }
}

/// Names of the instance file and its lock, per channel (`stable` / `nightly`).
fn names(salt: &str) -> (PathBuf, PathBuf) {
    (PathBuf::from(format!("instance-{salt}.json")), PathBuf::from(format!("instance-{salt}.lock")))
}

/// Decide whether this launch forwards its files to a running instance or becomes the owner.
///
/// `dir` is the settings folder (`%APPDATA%\GridCraft`, or the nightly profile's folder);
/// `salt` keeps the stable and nightly channels apart. Files are handed to the running instance
/// with their spelling unchanged.
pub fn claim(dir: &Path, salt: &str, files: &[String]) -> Claim {
    let (file_name, lock_name) = names(salt);
    let file = dir.join(file_name);
    let lock = dir.join(lock_name);
    // The settings folder may not exist yet on a first run.
    let _ = std::fs::create_dir_all(dir);
    // 1. A running instance? Give a simultaneous start a moment to publish its endpoint.
    for _ in 0..START_RETRIES {
        match read_instance(&file) {
            Some(info) => {
                if forward(&info, files).is_ok() {
                    return Claim::Forwarded;
                }
                // Refused or malformed: the owner is gone. Clear the stale record and take over.
                let _ = std::fs::remove_file(&file);
                break;
            }
            None => {
                if lock.exists() {
                    // Somebody is starting: wait for its instance file instead of racing it.
                    std::thread::sleep(Duration::from_millis(60));
                    continue;
                }
                break;
            }
        }
    }
    // 2. Take the lock, then publish our own endpoint. A lock without a reachable instance after
    //    a short wait is stale (the owner was killed); it is cleared and taken over.
    let mut locked = false;
    for attempt in 0..START_RETRIES {
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&lock) {
            Ok(mut handle) => {
                let _ = writeln!(handle, "{}", std::process::id());
                locked = true;
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                if let Some(info) = read_instance(&file)
                    && forward(&info, files).is_ok()
                {
                    return Claim::Forwarded;
                }
                if attempt >= 6 {
                    let _ = std::fs::remove_file(&lock);
                }
                std::thread::sleep(Duration::from_millis(60));
            }
            Err(_) => break,
        }
    }
    if !locked {
        return Claim::Skipped;
    }
    if let Some(info) = read_instance(&file)
        && forward(&info, files).is_ok()
    {
        let _ = std::fs::remove_file(&lock);
        return Claim::Forwarded;
    }
    match listen(&file, &lock) {
        Ok(handle) => Claim::Owner(handle),
        Err(error) => {
            log::warn!("single instance: could not listen for later launches: {error}");
            let _ = std::fs::remove_file(&lock);
            Claim::Skipped
        }
    }
}

/// Binds a loopback listener on an ephemeral port, records its endpoint in `file`, and starts the
/// thread that receives later launches' requests.
fn listen(file: &Path, lock: &Path) -> std::io::Result<SingleInstance> {
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let port = listener.local_addr()?.port();
    let token = random_token();
    let record = json!({"pid": std::process::id(), "port": port, "token": token});
    // Write-then-rename so a reader never sees half a record.
    let temp = file.with_extension("json.tmp");
    std::fs::write(&temp, record.to_string())?;
    std::fs::rename(&temp, file)?;
    let instance = SingleInstance {
        incoming: Arc::new(Mutex::new(Vec::new())),
        wake: Arc::new(Mutex::new(None)),
        file: file.to_path_buf(),
        lock: lock.to_path_buf(),
        token: token.clone(),
    };
    let incoming = Arc::clone(&instance.incoming);
    let wake = Arc::clone(&instance.wake);
    std::thread::Builder::new().name("gridcraft-single-instance".into()).spawn(move || {
        for stream in listener.incoming().flatten() {
            receive(stream, &token, &incoming, &wake);
        }
    })?;
    Ok(instance)
}

/// Reads one request from a later launch, checks its token and queues the files, then wakes the
/// event loop so the app's next `logic` pass opens them.
fn receive(stream: TcpStream, token: &str, incoming: &Arc<Mutex<Vec<Incoming>>>, wake: &Arc<Mutex<Option<egui::Context>>>) {
    let _ = stream.set_read_timeout(Some(Duration::from_millis(800)));
    let Ok(reader) = stream.try_clone() else { return };
    let mut line = String::new();
    if BufReader::new(reader).take(MAX_REQUEST).read_line(&mut line).is_err() || line.is_empty() {
        return;
    }
    let Ok(request) = serde_json::from_str::<Value>(&line) else { return };
    if request.get("token").and_then(Value::as_str) != Some(token) {
        return;
    }
    let files: Vec<String> = request
        .get("files")
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(Value::as_str).filter(|p| !p.is_empty()).map(str::to_string).collect())
        .unwrap_or_default();
    let focus = files.is_empty() || request.get("focus").and_then(Value::as_bool).unwrap_or(true);
    if let Ok(mut queue) = incoming.lock() {
        queue.push(Incoming { files, focus });
    }
    if let Ok(slot) = wake.lock()
        && let Some(ctx) = slot.as_ref()
    {
        ctx.request_repaint();
    }
    let mut stream = stream;
    let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));
    let _ = stream.write_all(b"{\"ok\":true}\n");
    let _ = stream.flush();
}

/// Reads the running instance's record; `None` when it is missing or malformed.
fn read_instance(file: &Path) -> Option<Value> {
    let text = std::fs::read_to_string(file).ok()?;
    let value: Value = serde_json::from_str(&text).ok()?;
    let port = value.get("port").and_then(Value::as_u64)?;
    if port == 0 || port > u16::MAX as u64 {
        return None;
    }
    value.get("token").and_then(Value::as_str)?;
    Some(value)
}

/// Sends `files` to the running instance and waits for its acknowledgement. Any failure means the
/// recorded endpoint is not answering (a stale file) or the request was refused.
fn forward(info: &Value, files: &[String]) -> Result<(), String> {
    let port = info.get("port").and_then(Value::as_u64).ok_or("no port")? as u16;
    let token = info.get("token").and_then(Value::as_str).ok_or("no token")?;
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let mut stream = TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT).map_err(|e| e.to_string())?;
    let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));
    let _ = stream.set_read_timeout(Some(Duration::from_millis(1500)));
    let request = json!({"token": token, "files": files, "focus": true});
    stream.write_all(request.to_string().as_bytes()).map_err(|e| e.to_string())?;
    stream.write_all(b"\n").map_err(|e| e.to_string())?;
    stream.flush().map_err(|e| e.to_string())?;
    let mut reply = String::new();
    BufReader::new(stream).read_line(&mut reply).map_err(|e| e.to_string())?;
    let reply: Value = serde_json::from_str(&reply).map_err(|_| "no acknowledgement")?;
    if reply.get("ok").and_then(Value::as_bool) == Some(true) { Ok(()) } else { Err("the running instance refused the request".into()) }
}

/// A token no other process can guess: two hashes keyed by `RandomState` (std seeds each one from
/// the OS) over the process id. It only protects a loopback endpoint while this app runs.
fn random_token() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut out = String::new();
    for round in 0..2u64 {
        let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
        hasher.write_u32(std::process::id());
        hasher.write_u64(round);
        out.push_str(&format!("{:016x}", hasher.finish()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("gridcraft-single-instance-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_second_launch_hands_its_files_to_the_owner_and_does_not_start_another() {
        let dir = temp_dir("handoff");
        let Claim::Owner(owner) = claim(&dir, "test", &["first.xlsx".to_string()]) else { panic!("the first launch owns the instance") };
        assert!(dir.join("instance-test.json").exists(), "the owner publishes its endpoint");
        assert!(dir.join("instance-test.lock").exists(), "the owner holds the lock");
        // The owner's own launch files are not handed to itself.
        assert_eq!(owner.take(), (Vec::<String>::new(), false));

        // A second launch (another workbook) forwards and is told to end: no second owner.
        let second = claim(&dir, "test", &["second.xlsx".to_string()]);
        assert!(matches!(second, Claim::Forwarded), "the second launch is forwarded");
        drop(second);
        let (files, focus) = owner.take();
        assert_eq!(files, vec!["second.xlsx".to_string()], "the owner gets the second launch's files");
        assert!(focus, "the owner brings its window forward");

        // A launch with no files only asks the window to come forward.
        assert!(matches!(claim(&dir, "test", &[]), Claim::Forwarded));
        let (files, focus) = owner.take();
        assert!(files.is_empty() && focus, "a bare launch brings the window forward");

        // Dropping the owner removes its endpoint: the next launch becomes the owner itself.
        drop(owner);
        assert!(!dir.join("instance-test.json").exists());
        assert!(!dir.join("instance-test.lock").exists());
        let Claim::Owner(next) = claim(&dir, "test", &[]) else { panic!("a launch after the owner quit owns the instance") };
        drop(next);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_stale_instance_file_or_lock_is_taken_over() {
        let dir = temp_dir("stale");
        // A file left by a killed owner: its port is not listening and its lock is still there.
        std::fs::write(dir.join("instance-test.json"), r#"{"pid":999999,"port":1,"token":"dead"}"#).unwrap();
        std::fs::write(dir.join("instance-test.lock"), "999999\n").unwrap();
        let Claim::Owner(owner) = claim(&dir, "test", &[]) else { panic!("a stale record must not block the launch") };
        let info = read_instance(&dir.join("instance-test.json")).expect("the new owner published its own endpoint");
        assert_ne!(info["token"], "dead");
        drop(owner);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_later_launch_does_not_remove_an_owner_it_did_not_create() {
        let dir = temp_dir("ownership");
        let Claim::Owner(owner) = claim(&dir, "test", &[]) else { panic!("first launch owns") };
        let second = claim(&dir, "test", &["late.xlsx".to_string()]);
        assert!(matches!(second, Claim::Forwarded));
        // Forwarded launches never write or delete the owner's files.
        assert!(dir.join("instance-test.json").exists() && dir.join("instance-test.lock").exists());
        assert_eq!(owner.take().0, vec!["late.xlsx".to_string()]);
        drop(owner);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_record_requires_a_port_and_token() {
        let dir = temp_dir("record");
        let file = dir.join("instance-test.json");
        for text in ["", "not json", "{}", "[]", r#"{"port":0,"token":"x"}"#, r#"{"port":70000,"token":"x"}"#, r#"{"port":1234}"#] {
            std::fs::write(&file, text).unwrap();
            assert!(read_instance(&file).is_none(), "{text:?} is not a usable record");
        }
        assert!(read_instance(&dir.join("missing.json")).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
