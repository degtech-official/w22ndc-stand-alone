use anyhow::{Context, Result, bail};
use crossbeam_channel::{Receiver, Sender, TryRecvError, bounded};
use std::{
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use w22_protocol::{
    release::{CORE, Manifest},
    wire::{Request, Response},
};

pub fn assets() -> Result<PathBuf> {
    let here = std::env::current_exe()?;
    let dir = here.parent().context("application path")?;
    let mut places = vec![dir.join("assets"), dir.join("../Resources/assets")];
    if cfg!(debug_assertions) || dir.ends_with("release") {
        places.push(Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets"))
    }
    for p in places {
        if p.join("menu/hero.mjpeg").is_file() && p.join("game").is_dir() {
            return Ok(p.canonicalize()?);
        }
    }
    bail!("Папка ресурсов W22NDC не найдена")
}
pub fn core_path() -> Result<PathBuf> {
    let here = std::env::current_exe()?;
    Ok(here.parent().context("application directory")?.join(CORE))
}
pub struct Bridge {
    child: Child,
    tx: Sender<Request>,
    rx: Receiver<(Instant, Response)>,
    failed: bool,
}
impl Bridge {
    pub fn spawn() -> Result<Self> {
        let path = core_path()?;
        let root = w22_protocol::release::approval_dir(&path)?;
        if root.join("rules.json").exists() || root.join("rules.sig").exists() {
            Manifest::check_installed(&path).context("Проверка ядра не пройдена")?;
        }
        let mut cmd = Command::new(path);
        cmd.arg("--stdio")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        let mut child = cmd.spawn().context("Не удалось запустить ядро игры")?;
        let mut input = child.stdin.take().context("input pipe")?;
        let mut output = BufReader::new(child.stdout.take().context("output pipe")?);
        let (tx, requests) = bounded(128);
        let (replies, rx) = bounded(64);
        thread::Builder::new().name("Orders".into()).spawn(move || {
            while let Ok(request) = requests.recv() {
                if serde_json::to_writer(&mut input, &request).is_err()
                    || input.write_all(b"\n").is_err()
                    || input.flush().is_err()
                {
                    break;
                }
                if matches!(request, Request::Quit) {
                    break;
                }
            }
        })?;
        thread::Builder::new()
            .name("Observations".into())
            .spawn(move || {
                let mut line = Vec::new();
                let mut cache = w22_protocol::snapshot::Cache::default();
                while let Ok(n) = Read::by_ref(&mut output)
                    .take(16 * 1024 * 1024)
                    .read_until(b'\n', &mut line)
                {
                    if n == 0 {
                        break;
                    }
                    let arrived = Instant::now();
                    let Ok(mut m) = serde_json::from_slice::<Response>(&line) else {
                        break;
                    };
                    match &mut m {
                        Response::Frame { view } => {
                            if cache.unpack(view).is_err() {
                                break;
                            }
                        }
                        Response::Room { .. } => cache.clear(),
                        _ => {}
                    }
                    if replies.send((arrived, m)).is_err() {
                        break;
                    }
                    line.clear();
                }
            })?;
        Ok(Self {
            child,
            tx,
            rx,
            failed: false,
        })
    }
    pub fn request(&self, r: Request) -> bool {
        self.tx.try_send(r).is_ok()
    }
    pub fn next(&mut self) -> Option<(Instant, Response)> {
        match self.rx.try_recv() {
            Ok(v) => Some(v),
            Err(TryRecvError::Disconnected) if !self.failed => {
                self.failed = true;
                Some((Instant::now(), Response::err("CLOSED")))
            }
            _ => None,
        }
    }
}
impl Drop for Bridge {
    fn drop(&mut self) {
        self.request(Request::Quit);
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(3) {
            while self.rx.try_recv().is_ok() {}
            if self.child.try_wait().ok().flatten().is_some() {
                return;
            }
            thread::sleep(Duration::from_millis(12))
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
