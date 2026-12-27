//! Explicit, authenticated desktop updates. No startup or periodic network traffic.
pub fn date(epoch: u64) -> String {
    use time::{OffsetDateTime, UtcOffset};
    let Ok(t) = OffsetDateTime::from_unix_timestamp(epoch as i64) else {
        return "—".into();
    };
    let zone = UtcOffset::local_offset_at(t);
    let at = t.to_offset(zone.unwrap_or(UtcOffset::UTC));
    format!(
        "{:02}.{:02}.{}   {:02}:{:02}{}",
        at.day(),
        u8::from(at.month()),
        at.year(),
        at.hour(),
        at.minute(),
        if zone.is_ok() { "" } else { " UTC" }
    )
}

pub mod edition;
mod install;
mod transfer;
mod trust;
use anyhow::{Context, Result, bail, ensure};
pub use install::{activate, restart, route};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, channel},
    },
    time::SystemTime,
};
pub use trust::Package;
use w22_protocol::{
    release::{CORE, Manifest, limited, platform},
    user,
};

fn folder() -> Result<PathBuf> {
    Ok(user::data()?.join("Updates"))
}
fn guard(state: &Path) -> Result<File> {
    fs::create_dir_all(state)?;
    ensure!(fs::symlink_metadata(state)?.file_type().is_dir(), "LINK");
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .truncate(false)
        .create(true)
        .open(state.join("install.lock"))?;
    file.try_lock().context("BUSY")?;
    Ok(file)
}
fn write(dir: &Path, file: &str, data: &[u8]) -> Result<()> {
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(data)?;
    tmp.as_file().sync_all()?;
    tmp.persist(dir.join(file))?;
    Ok(())
}
#[derive(Serialize, Deserialize)]
struct Accepted {
    index: String,
    date: u64,
    local: bool,
    level: u64,
    serial: u64,
    hash: String,
}
impl Accepted {
    fn read(path: &Path) -> Result<Option<Self>> {
        let file = path.join("accepted.json");
        if !file.is_file() {
            return Ok(None);
        }
        Ok(Some(serde_json::from_slice(&limited(
            &file,
            4 * trust::INDEX_LIMIT,
        )?)?))
    }
}
#[derive(Clone, Debug)]
pub struct Offer {
    pub package: Package,
    pub checked: u64,
    pub local: bool,
    pub done: u64,
    pub ready: bool,
}
#[derive(Clone, Debug)]
pub enum Action {
    Cached,
    Check,
    Import(PathBuf),
    Download,
    Install,
    Inspect,
}
pub enum Report {
    Offer(Box<Offer>),
    Progress(u64),
    Prepared,
    Inspected,
    Empty,
    Failed(String),
}
pub struct Job {
    pub inbox: Receiver<Report>,
    cancel: Arc<AtomicBool>,
}
impl Job {
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Release)
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        self.cancel()
    }
}
pub fn run(action: Action) -> Result<Job> {
    let (tx, inbox) = channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let interrupted = cancel.clone();
    std::thread::Builder::new()
        .name("Releases".into())
        .spawn(move || {
            let mut progress = |n| {
                let _ = tx.send(Report::Progress(n));
            };
            let result = execute(&action, &interrupted, &mut progress);
            let last = match result {
                Ok(m) => m,
                Err(e) => {
                    if cfg!(debug_assertions) {
                        eprintln!("Update: {e:#}")
                    }
                    Report::Failed(reason(&e, interrupted.load(Ordering::Acquire)).to_owned())
                }
            };
            let _ = tx.send(last);
        })?;
    Ok(Job { inbox, cancel })
}
fn reason(e: &anyhow::Error, cancel: bool) -> &'static str {
    if cancel {
        return "Загрузка прервана. Проверенная часть сохранена.";
    }
    match e.to_string().as_str() {
        "HTTPS" | "HTTP" => "Не удалось подключиться к каталогу выпусков. Можно продолжать играть.",
        "DOWNGRADE" | "GENERATION" | "STALE" => "Этот выпуск старее уже принятого. Установка отменена.",
        "PLATFORM" => "Пакет предназначен для другого компьютера.",
        "OFFLINE" => "Рядом с архивом нужен подписанный каталог catalog.json.",
        "DISK" => "На диске недостаточно места для двух комплектов игры.",
        "SELF_TEST" => "Новая сборка не прошла контрольный запуск. Текущая версия сохранена.",
        "BUSY" => "Другой экземпляр игры уже проверяет обновление.",
        "CORE" => "Проверка ядра не пройдена. Нужен официальный пакет игры.",
        "TUF" | "SIGNATURE" => {
            "Подписи или срок действия каталога не прошли проверку. Проверьте дату компьютера."
        }
        "NO_UPDATE" => "Сначала проверьте обновления или выберите официальный архив.",
        _ => "Не удалось подтвердить целостность выпуска. Установка отменена.",
    }
}
fn execute(action: &Action, cancel: &AtomicBool, progress: &mut impl FnMut(u64)) -> Result<Report> {
    use Action::*;
    if matches!(action, Inspect) {
        let core = std::env::current_exe()?.parent().context("PATH")?.join(CORE);
        Manifest::check_installed(&core).context("CORE")?;
        return Ok(Report::Inspected);
    }
    let dir = folder()?;
    let _guard = guard(&dir)?;
    let previous = Accepted::read(&dir)?;
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)?
        .as_secs();
    let check = matches!(action, Check | Import(_));
    let bytes = match action {
        Check => transfer::index()?,
        Import(file) => {
            let sidecar = file.parent().context("OFFLINE")?.join("catalog.json");
            limited(&sidecar, trust::INDEX_LIMIT).context("OFFLINE")?
        }
        _ => {
            // A manual upgrade preserves the old accepted level for rollback
            // checks. Do not present an obsolete cached package as an error.
            if matches!(action, Cached) && previous.as_ref().is_none_or(|m| m.level < trust::MIN_LEVEL) {
                return Ok(Report::Empty);
            }
            previous.as_ref().context("NO_UPDATE")?.index.as_bytes().to_vec()
        }
    };
    let verified = trust::verify(&bytes, &dir)?;
    let p = verified.bundle;
    ensure!(p.platform == platform(), "PLATFORM");
    if let Some(old) = &previous {
        ensure!(
            p.level >= old.level
                && verified.serial >= old.serial
                && (p.level > old.level || p.digest == old.hash),
            "STALE"
        )
    }
    let (date, local) = if check {
        (now, matches!(action, Import(_)))
    } else {
        let data = previous.context("NO_UPDATE")?;
        (data.date, data.local)
    };
    let archive = dir.join(format!("{}.zip", p.digest));
    if let Import(path) = action {
        ensure!(
            path.file_name().and_then(|s| s.to_str()) == Some(&p.file()),
            "PLATFORM"
        );
        transfer::acquire(&dir, &p, Some(path), cancel, progress)?
    }
    if check {
        let meta = Accepted {
            index: String::from_utf8(bytes)?,
            date,
            local,
            level: p.level,
            serial: verified.serial,
            hash: p.digest.clone(),
        };
        write(&dir, "accepted.json", &serde_json::to_vec(&meta)?)?;
    }
    ensure!(!cancel.load(Ordering::Acquire), "CANCEL");
    match action {
        Download => transfer::acquire(&dir, &p, None, cancel, progress)?,
        Install => {
            install::stage(&dir, &archive, &p)?;
            ensure!(!cancel.load(Ordering::Acquire), "CANCEL");
            write(&dir, "pending.json", &serde_json::to_vec(&verified.approval)?)?;
            return Ok(Report::Prepared);
        }
        _ => {}
    }
    let ready = transfer::ready(&archive, &p)?;
    let done = if ready {
        p.bytes
    } else {
        let size = fs::metadata(archive.with_extension("part"))
            .map(|m| m.len())
            .unwrap_or_default();
        (size.min(p.bytes) / trust::SHARD) * trust::SHARD
    };
    Ok(Report::Offer(Box::new(Offer {
        package: p,
        checked: date,
        local,
        done,
        ready,
    })))
}

pub fn inspect_catalog(path: &Path) -> Result<String> {
    let tmp = tempfile::tempdir()?;
    let data = limited(path, trust::INDEX_LIMIT)?;
    let verified = trust::verify(&data, tmp.path())?;
    if verified.bundle.platform != platform() {
        bail!("PLATFORM")
    }
    Ok(verified.bundle.file())
}
