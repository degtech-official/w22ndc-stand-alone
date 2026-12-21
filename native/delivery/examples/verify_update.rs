//! Offline acceptance check for a signed edition. The package is unpacked in a
//! disposable profile. No check for updates, activation or visible app launch.
use anyhow::{Context, Result, bail, ensure};
use std::{
    env, fs,
    io::{self, Read},
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};
use w22_delivery::{Action, Report, run};
use w22_protocol::{release::file_hash, user};

fn request(action: Action) -> Result<(Report, Option<u64>)> {
    let job = run(action)?;
    let mut first = None;
    loop {
        match job.inbox.recv_timeout(Duration::from_secs(180))? {
            Report::Progress(n) => {
                first.get_or_insert(n);
            }
            Report::Failed(reason) => bail!(reason),
            other => return Ok((other, first)),
        }
    }
}

fn probe(source: &Path, temp: &Path) -> Result<()> {
    let root = user::data()?;
    ensure!(root.starts_with(temp) && !root.exists(), "Use a fresh profile");
    let dir = root.join("Updates");
    let catalog = source.parent().context("Catalog folder")?.join("catalog.json");
    ensure!(matches!(request(Action::Cached)?.0, Report::Empty));
    let name = w22_delivery::inspect_catalog(&catalog)?;
    ensure!(source.file_name().and_then(|n| n.to_str()) == Some(name.as_str()));
    let digest = file_hash(source)?;

    // A prior interrupted import left two checked chunks and a partial one.
    let part = dir.join(format!("{digest}.part"));
    let prefix = 2 * 1024 * 1024;
    io::copy(
        &mut fs::File::open(source)?.take(prefix + 137),
        &mut fs::File::create_new(&part)?,
    )?;
    let (Report::Offer(offer), first) = request(Action::Import(source.to_owned()))? else {
        bail!("No offer");
    };
    ensure!(first == Some(prefix) && !part.exists(), "Resume offset");
    ensure!(offer.ready && offer.local && offer.package.digest == digest);
    ensure!(offer.done == offer.package.bytes && offer.package.file() == name);
    let (Report::Offer(cached), _) = request(Action::Cached)? else {
        bail!("No cached version");
    };
    ensure!(cached.ready && cached.checked == offer.checked);
    ensure!(!dir.join("pending.json").exists());
    ensure!(matches!(request(Action::Install)?.0, Report::Prepared));
    ensure!(dir.join("pending.json").is_file() && !dir.join("active.json").exists());
    // The test process cannot accept a pending installation in place of its UI.
    ensure!(w22_delivery::activate().is_err() && !dir.join("active.json").exists());
    println!(
        "Verified {name}: resume, offline import, all files, signed engine, startup and activation guard."
    );
    Ok(())
}
fn main() -> Result<()> {
    let mut args = env::args_os().skip(1);
    let source = PathBuf::from(
        args.next()
            .context("Expected the release ZIP next to catalog.json")?,
    )
    .canonicalize()?;
    if let Some(dir) = args.next() {
        return probe(&source, &PathBuf::from(dir));
    }
    let dir = tempfile::tempdir()?;
    let home = dir.path().join("Тест 100% #1");
    fs::create_dir(&home)?;
    let status = Command::new(env::current_exe()?)
        .env("HOME", &home)
        .env("LOCALAPPDATA", &home)
        .env_remove("W22_TEST_PROFILE")
        .arg(&source)
        .arg(dir.path())
        .status()?;
    ensure!(status.success(), "Offline check failed");
    Ok(())
}
