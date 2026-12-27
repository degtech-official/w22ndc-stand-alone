//! A version always occupies a separate directory. Do not patch a live EXE,
//! a signed .app, its helpers, or anything in the user's profile in place.
use crate::{
    transfer::ready,
    trust::{Approval, Package, SHARD, safe_name},
};
use anyhow::{Context, Result, bail, ensure};
use std::{
    collections::BTreeSet,
    fs::{self, File, OpenOptions},
    io::{self, Read},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};
use w22_protocol::{
    CLIENT_VERSION,
    release::{CORE, Manifest, file_hash, limited},
};

fn inventory(dir: &Path, rel: &Path, p: &Package, count: &mut usize) -> Result<()> {
    let base = dir.join(rel);
    ensure!(fs::symlink_metadata(&base)?.file_type().is_dir(), "TREE");
    for entry in fs::read_dir(base)? {
        let entry = entry?;
        let path = rel.join(entry.file_name());
        let name = path.to_str().context("PATH")?.replace('\\', "/");
        ensure!(safe_name(&name), "PATH");
        let kind = entry.file_type()?;
        if kind.is_dir() {
            ensure!(
                p.files.keys().any(|k| k.starts_with(&(name.clone() + "/"))),
                "TREE"
            );
            inventory(dir, &path, p, count)?
        } else {
            ensure!(kind.is_file(), "LINK");
            let spec = p.files.get(&name).context("UNEXPECTED_FILE")?;
            ensure!(
                entry.metadata()?.len() == spec.bytes && file_hash(&dir.join(&path))? == spec.digest,
                "DIGEST"
            );
            *count += 1
        }
    }
    Ok(())
}
pub fn validate(root: &Path, p: &Package) -> Result<PathBuf> {
    let mut count = 0;
    inventory(root, Path::new(""), p, &mut count)?;
    ensure!(count == p.files.len(), "TREE");
    let exe = root.join(p.exe());
    let bin = exe.parent().context("BINARY")?;
    let support = w22_protocol::release::approval_dir(&exe)?;
    let rules = Manifest::from_bytes(
        &limited(&support.join("rules.json"), 16 * 1024)?,
        std::str::from_utf8(&limited(&support.join("rules.sig"), 512)?)?,
    )?;
    let (core, _) = p.edition.split_once('+').context("VERSION")?;
    ensure!(rules.version == core, "VERSION");
    rules.verify(&bin.join(CORE))?;
    #[cfg(target_os = "macos")]
    {
        let status = Command::new("/usr/bin/codesign")
            .args(["--verify", "--strict", "--deep"])
            .arg(root)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()?;
        ensure!(status.success(), "CODESIGN");
    }
    Ok(exe)
}
fn unpack(source: &Path, p: &Package, root: &Path) -> Result<()> {
    let mut archive = zip::ZipArchive::new(File::open(source)?)?;
    ensure!(archive.len() <= p.files.len() + 128, "ZIP_COUNT");
    let prefix = format!("{}/", p.bundle());
    let mut names = BTreeSet::new();
    for i in 0..archive.len() {
        let mut file = archive.by_index(i)?;
        ensure!(!file.is_symlink() && file.enclosed_name().is_some(), "LINK");
        let name = file.name()?.strip_prefix(&prefix).context("PREFIX")?.to_owned();
        if file.is_dir() {
            ensure!(
                name.is_empty() || name.strip_suffix('/').is_some_and(safe_name),
                "DIR"
            );
            continue;
        }
        ensure!(
            file.is_file() && safe_name(&name) && names.insert(name.clone()),
            "PATH"
        );
        let entry = p.files.get(&name).context("UNEXPECTED_FILE")?;
        ensure!(entry.bytes == file.size(), "ZIP_SIZE");
        let path = root.join(&name);
        fs::create_dir_all(path.parent().context("PATH")?)?;
        let mut dest = OpenOptions::new().create_new(true).write(true).open(&path)?;
        let n = io::copy(&mut (&mut file).take(entry.bytes + 1), &mut dest)?;
        ensure!(n == entry.bytes, "ZIP_SIZE");
        #[cfg(target_os = "macos")]
        if name.starts_with("Contents/MacOS/") && !name.ends_with(".json") && !name.ends_with(".sig") {
            use std::os::unix::fs::PermissionsExt;
            dest.set_permissions(fs::Permissions::from_mode(0o755))?;
        }
        dest.sync_all()?;
    }
    ensure!(names.len() == p.files.len(), "TREE");
    Ok(())
}
fn start(exe: &Path, flag: &str) -> Result<Child> {
    let mut cmd = Command::new(exe);
    cmd.arg(flag)
        .current_dir(exe.parent().context("APP")?)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    Ok(cmd.spawn()?)
}
fn probe(exe: &Path, flag: &str) -> Result<()> {
    let start_time = Instant::now();
    let mut process = start(exe, flag)?;
    while start_time.elapsed() < Duration::from_secs(60) {
        if let Some(status) = process.try_wait()? {
            ensure!(status.success(), "SELF_TEST");
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    let _ = process.kill();
    let _ = process.wait();
    bail!("SELF_TEST")
}

pub fn stage(state: &Path, source: &Path, p: &Package) -> Result<PathBuf> {
    ensure!(ready(source, p)?, "DIGEST");
    let versions = state.join("Versions");
    fs::create_dir_all(&versions)?;
    ensure!(fs::symlink_metadata(&versions)?.file_type().is_dir(), "LINK");
    let dest = versions.join(&p.digest);
    let root = dest.join(p.bundle());
    if !dest.exists() {
        ensure!(fs2::available_space(&versions)? > p.expanded + 64 * SHARD, "DISK");
        let stage = tempfile::Builder::new()
            .prefix("staging-")
            .tempdir_in(&versions)?;
        let tree = stage.path().join(p.bundle());
        unpack(source, p, &tree)?;
        let exe = validate(&tree, p)?;
        probe(&exe, "--check-verified")?;
        probe(&exe, "--smoke")?;
        fs::rename(stage.path(), &dest)?;
        // TempDir removes only its original unique (now absent) path.
    }
    ensure!(fs::symlink_metadata(&dest)?.file_type().is_dir(), "LINK");
    validate(&root, p)
}

fn ticket(state: &Path, name: &str) -> Result<(Approval, Package, PathBuf)> {
    let approval: Approval = serde_json::from_slice(&limited(&state.join(name), 512 * 1024)?)?;
    let p = approval.verify()?;
    ensure!(p.platform == w22_protocol::release::platform(), "PLATFORM");
    let path = state.join("Versions").join(&p.digest).join(p.bundle());
    Ok((approval, p, path))
}

// Catalog expiry is checked for any new installation. Launch of a local,
// already approved version instead checks the durable publisher receipt.
pub fn installed() -> Result<Option<PathBuf>> {
    let state = super::folder()?;
    let active = state.join("active.json");
    if !active.is_file() {
        return Ok(None);
    }
    for ticket_name in ["active.json", "previous.json"] {
        let Ok((_, p, root)) = ticket(&state, ticket_name) else {
            continue;
        };
        if !p.fresh() {
            return Ok(None);
        }
        if let Ok(exe) = validate(&root, &p) {
            return Ok(Some(exe));
        }
    }
    Ok(None)
}
pub fn route() -> Result<bool> {
    if let Some(exe) = installed()? {
        start(&exe, "--current")?;
        return Ok(true);
    }
    Ok(false)
}
pub fn restart() -> Result<()> {
    let state = super::folder()?;
    let (_, p, root) = ticket(&state, "pending.json")?;
    let exe = validate(&root, &p)?;
    start(&exe, "--activate")?;
    Ok(())
}
// Mark active only after a frame was presented and the official core has
// responded. An interrupted update continues to launch the prior client.
pub fn activate() -> Result<()> {
    let state = super::folder()?;
    let _guard = super::guard(&state)?;
    let (a, p, root) = ticket(&state, "pending.json")?;
    ensure!(
        p.edition == CLIENT_VERSION
            && root.join(p.exe()).canonicalize()? == std::env::current_exe()?.canonicalize()?,
        "SWITCH"
    );
    validate(&root, &p)?;
    // The old release is normally older than CLIENT_VERSION. Never authorize a
    // downgrade here, just preserve its original signed receipt for recovery.
    if let Ok(current) = limited(&state.join("active.json"), 512 * 1024)
        && a.previous(&current)
    {
        super::write(&state, "previous.json", &current)?
    }
    super::write(&state, "active.json", &serde_json::to_vec(&a)?)?;
    fs::remove_file(state.join("pending.json"))?;
    Ok(())
}
