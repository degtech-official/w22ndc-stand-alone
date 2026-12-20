//! One application-owned, local-only channel. A stdio client learns its
//! ephemeral capability from the OS user profile, never from an MCP tool.
use anyhow::{Context, Result, bail, ensure};
#[cfg(not(windows))]
use interprocess::local_socket::{ListenerNonblockingMode, ListenerOptions, Name, Stream, prelude::*};
#[cfg(windows)]
use interprocess::os::windows::named_pipe::{DuplexPipeStream, PipeListenerOptions, pipe_mode::Bytes};
#[cfg(windows)]
type Stream = DuplexPipeStream<Bytes>;
use rand_core::{OsRng, RngCore};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, BufRead, Read, Write},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
    thread,
    time::{Duration, Instant},
};
use w22_protocol::{
    release::{hex, limited},
    user,
};
pub const MAX: u64 = 96 * 1024;
const REPLY: u64 = 12 * 1024 * 1024;
const TTL: Duration = Duration::from_secs(8);
pub const BINARY: &str = if cfg!(windows) { "w22-mcp.exe" } else { "w22-mcp" };
pub fn config() -> Result<String> {
    let bin = std::env::current_exe()?.parent().context("APP")?.join(BINARY);
    ensure!(bin.is_file(), "MCP_PATH");
    Ok(serde_json::to_string_pretty(
        &json!({"mcpServers":{"w22ndc":{"command":bin,"args":[]}}}),
    )?)
}
pub fn line(reader: &mut impl BufRead, limit: u64) -> Result<Option<Vec<u8>>> {
    let mut data = Vec::new();
    if reader.take(limit + 1).read_until(b'\n', &mut data)? == 0 {
        return Ok(None);
    }
    ensure!(data.len() as u64 <= limit && data.last() == Some(&b'\n'), "SIZE");
    Ok(Some(data))
}
fn random() -> String {
    let mut bytes = [0u8; 24];
    OsRng.fill_bytes(&mut bytes);
    hex(&bytes)
}
fn directory() -> Result<PathBuf> {
    Ok(user::data()?.join("Connections"))
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Endpoint {
    id: String,
    token: String,
}
impl Endpoint {
    fn new() -> Self {
        Self {
            id: random(),
            token: random(),
        }
    }
    #[cfg(windows)]
    fn socket(&self) -> Result<String> {
        self.valid()?;
        Ok(format!(r"\\.\pipe\w22ndc-{}", self.id))
    }
    fn valid(&self) -> Result<()> {
        ensure!(
            self.id.len() == 48
                && self.token.len() == 48
                && self
                    .id
                    .bytes()
                    .chain(self.token.bytes())
                    .all(|b| b.is_ascii_hexdigit()),
            "ENDPOINT"
        );
        Ok(())
    }
    #[cfg(not(windows))]
    fn socket(&self) -> Result<Name<'static>> {
        self.valid()?;
        {
            use interprocess::local_socket::GenericFilePath;
            // Keep the address shorter than sockaddr_un.sun_path on macOS.
            Ok(format!("/tmp/w22ndc-{}.sock", self.id).to_fs_name::<GenericFilePath>()?)
        }
    }
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Frame {
    token: String,
    call: Call,
}
#[derive(Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Call {
    pub name: String,
    pub args: Value,
}

pub struct Pending {
    pub call: Call,
    reply: SyncSender<Value>,
    received: Instant,
}
impl Pending {
    pub fn fresh(&self) -> bool {
        self.received.elapsed() < Duration::from_secs(4)
    }
    pub fn finish(self, value: Value) {
        let _ = self.reply.try_send(value);
    }
}
pub struct EndpointServer {
    pub inbox: Receiver<Pending>,
    stop: Arc<AtomicBool>,
    worker: thread::JoinHandle<()>,
    file: PathBuf,
    _owner: File,
}
fn temporary(e: &io::Error) -> bool {
    matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted)
        || cfg!(windows) && e.raw_os_error() == Some(232)
}
fn again() {
    thread::park_timeout(Duration::from_millis(2));
}
fn send(stream: &mut Stream, data: &impl Serialize, limit: u64) -> Result<()> {
    let mut wire = serde_json::to_vec(data)?;
    ensure!((wire.len() as u64) < limit, "SIZE");
    wire.push(b'\n');
    let until = Instant::now() + TTL;
    let mut at = 0;
    while at < wire.len() {
        ensure!(Instant::now() < until, "IPC_TIMEOUT");
        match stream.write(&wire[at..(at + 4096).min(wire.len())]) {
            Ok(0) => again(),
            Ok(n) => at += n,
            Err(e) if temporary(&e) => again(),
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}
fn receive(s: &mut Stream, limit: u64) -> Result<Vec<u8>> {
    let until = Instant::now() + TTL;
    let mut wire = vec![];
    let mut buf = [0u8; 8192];
    loop {
        ensure!(Instant::now() < until, "IPC_TIMEOUT");
        match s.read(&mut buf) {
            // PIPE_NOWAIT reports zero until the peer has produced its
            // message. A bounded deadline also handles a closed pipe.
            Ok(0) if cfg!(windows) => again(),
            Ok(0) => bail!("CLOSED"),
            Ok(n) => {
                wire.extend_from_slice(&buf[..n]);
                ensure!(wire.len() as u64 <= limit, "SIZE");
                if buf[..n].contains(&b'\n') {
                    return Ok(wire);
                }
            }
            Err(e) if temporary(&e) => again(),
            Err(e) => return Err(e.into()),
        }
    }
}
fn serve(mut stream: Stream, token: &str, dst: &SyncSender<Pending>) -> Result<()> {
    stream.set_nonblocking(true)?;
    let frame: Frame = serde_json::from_slice(&receive(&mut stream, MAX)?)?;
    ensure!(frame.token == token, "DENIED");
    let (reply, rx) = mpsc::sync_channel(1);
    let intent = Pending {
        call: frame.call,
        reply,
        received: Instant::now(),
    };
    dst.try_send(intent).map_err(|_| anyhow::anyhow!("BUSY"))?;
    let value = rx.recv_timeout(Duration::from_secs(5))?;
    send(&mut stream, &value, REPLY)?;
    // The Windows local-socket adapter intentionally has no synchronous
    // flush. Keep the pipe open until its peer has consumed the full reply.
    ensure!(receive(&mut stream, 4)? == b"0\n", "UNREAD");
    Ok(())
}
impl EndpointServer {
    pub fn open() -> Result<Self> {
        Self::in_dir(directory()?)
    }
    fn in_dir(folder: PathBuf) -> Result<Self> {
        fs::create_dir_all(&folder)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&folder, fs::Permissions::from_mode(0o700))?;
        }
        let owner = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(folder.join("mcp.lock"))?;
        owner.try_lock().context("MCP_BUSY")?;
        let endpoint = Endpoint::new();
        #[cfg(not(windows))]
        let listener = {
            let listener = ListenerOptions::new().name(endpoint.socket()?).create_sync()?;
            listener.set_nonblocking(ListenerNonblockingMode::Accept)?;
            listener
        };
        // PIPE_NOWAIT does not accept a message larger than its available
        // buffer. Use a byte stream with room for multiple 4 KiB writes.
        #[cfg(windows)]
        let listener = PipeListenerOptions::new()
            .path(endpoint.socket()?)
            .nonblocking(true)
            .accept_remote(false)
            .input_buffer_size_hint(65536)
            .output_buffer_size_hint(65536)
            .create_duplex::<Bytes>()?;
        let file = folder.join("session.json");
        let mut metadata = tempfile::NamedTempFile::new_in(&folder)?;
        metadata.write_all(&serde_json::to_vec(&endpoint)?)?;
        metadata.as_file().sync_all()?;
        let (tx, inbox) = mpsc::sync_channel(4);
        let stop = Arc::new(AtomicBool::new(false));
        let end = stop.clone();
        let worker = thread::Builder::new()
            .name("Local control".into())
            .spawn(move || {
                while !end.load(Ordering::Acquire) {
                    match listener.accept() {
                        Ok(stream) => {
                            if let Err(err) = serve(stream, &endpoint.token, &tx)
                                && cfg!(debug_assertions)
                            {
                                eprintln!("Local connection: {err}")
                            }
                        }
                        Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                            thread::park_timeout(Duration::from_millis(32))
                        }
                        Err(e) => {
                            if cfg!(debug_assertions) {
                                eprintln!("Local listener: {e}")
                            }
                            break;
                        }
                    }
                }
            })?;
        let port = Self {
            inbox,
            stop,
            worker,
            file,
            _owner: owner,
        };
        metadata.persist(&port.file)?;
        Ok(port)
    }
}
impl Drop for EndpointServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.worker.thread().unpark();
        let _ = fs::remove_file(&self.file);
    }
}
fn request(endpoint: &Endpoint, call: Call) -> Result<Value> {
    #[cfg(windows)]
    let mut stream = Stream::connect_by_path(endpoint.socket()?)?;
    #[cfg(not(windows))]
    let mut stream = Stream::connect(endpoint.socket()?)?;
    stream.set_nonblocking(true)?;
    send(
        &mut stream,
        &Frame {
            token: endpoint.token.clone(),
            call,
        },
        MAX,
    )?;
    let v: Value = serde_json::from_slice(&receive(&mut stream, REPLY)?)?;
    send(&mut stream, &0, 8)?;
    if v.is_object() { Ok(v) } else { bail!("RESPONSE") }
}
pub fn call(intent: Call) -> Result<Value> {
    let data = limited(&directory()?.join("session.json"), 1024)?;
    request(&serde_json::from_slice(&data)?, intent)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn many_observations_small_and_large_are_not_lost() {
        let folder = tempfile::tempdir().unwrap();
        let port = EndpointServer::in_dir(folder.path().to_owned()).unwrap();
        let meta = folder.path().join("session.json");
        let end: Endpoint = serde_json::from_slice(&fs::read(&meta).unwrap()).unwrap();
        let sizes = [5, 600, 4096, 90000, 75, 251000, 16];
        let client = thread::spawn(move || {
            for n in sizes {
                let got = request(
                    &end,
                    Call {
                        name: "observe_side".into(),
                        args: json!({"n":n}),
                    },
                )
                .unwrap_or_else(|e| panic!("{n} byte response: {e}"));
                assert_eq!(got["test"].as_str().unwrap().len(), n);
            }
        });
        for n in sizes {
            let intent = port.inbox.recv_timeout(Duration::from_secs(8)).unwrap();
            assert_eq!(intent.call.args["n"], n);
            intent.finish(json!({"ok":true,"test":"x".repeat(n)}));
        }
        client.join().unwrap()
    }
    #[test]
    fn one_local_consent_and_revocation() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().to_owned();
        let port = EndpointServer::in_dir(path.clone()).unwrap();
        assert!(EndpointServer::in_dir(path.clone()).is_err());
        let meta = path.join("session.json");
        let end: Endpoint = serde_json::from_slice(&fs::read(&meta).unwrap()).unwrap();
        let reply = thread::spawn(move || {
            request(
                &end,
                Call {
                    name: "who_am_i".into(),
                    args: json!({}),
                },
            )
        });
        let intent = port.inbox.recv_timeout(Duration::from_secs(4)).unwrap();
        assert!(intent.fresh());
        intent.finish(json!({"ok":true}));
        assert_eq!(reply.join().unwrap().unwrap()["ok"], true);
        drop(port);
        assert!(!meta.exists());
    }
}
