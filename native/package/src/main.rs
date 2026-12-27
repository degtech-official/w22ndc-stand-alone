//! Native packaging only. Signing keys do not belong in this tool.
#[cfg(target_os = "macos")]
mod apple;
mod files;
mod verify;
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    env, fs,
    io::Write,
    path::{Path, PathBuf},
};
use w22_protocol::{
    CLIENT_VERSION, VERSION,
    release::{CORE, approval_dir, file_hash, hash, platform},
};

const BUNDLE: &str = if cfg!(windows) {
    "W22NDC Stand-alone"
} else {
    "W22NDC Stand-alone.app"
};
const CLIENT: &str = if cfg!(windows) { "w22ndc.exe" } else { "w22ndc" };
const LAUNCH: &str = if cfg!(windows) {
    "W22NDC Stand-alone.exe"
} else {
    "W22NDC Stand-alone"
};
const MCP: &str = if cfg!(windows) { "w22-mcp.exe" } else { "w22-mcp" };

fn write_report(dest: &Path, report: &Value) -> Result<()> {
    let mut bytes = serde_json::to_vec_pretty(report)?;
    bytes.push(b'\n');
    fs::write(dest, bytes)?;
    println!("{report}");
    Ok(())
}
fn candidate(root: &Path, bin: &Path) -> Result<()> {
    verify::source(root)?;
    let dir = root.join("out/candidate");
    fs::create_dir_all(&dir)?;
    let exe = dir.join(CORE);
    fs::copy(bin.join(CORE), &exe)?;
    #[cfg(target_os = "macos")]
    apple::sign(&exe)?;
    let check = verify::core(&exe)?;
    let manifest = verify::mcp(&bin.join(MCP))?;
    ensure!(
        manifest == fs::read(root.join("release/mcp-tools.json"))?,
        "MCP contract"
    );
    fs::write(dir.join("mcp-tools.json"), &manifest)?;
    let report = json!({"version":CLIENT_VERSION,"core_version":VERSION,"rules":files::fingerprint(root)?,
        "check":check,"core":file_hash(&exe)?,"manifest":hash(&manifest),"platform":platform()});
    write_report(&dir.join("candidate.json"), &report)
}
fn package(root: &Path, bin: &Path, source: Option<&Path>, publish: bool) -> Result<()> {
    if publish {
        verify::source(root)?
    }
    let output = root.join("out");
    fs::create_dir_all(&output)?;
    let temp = tempfile::Builder::new().prefix("staging-").tempdir_in(&output)?;
    let bundle = temp.path().join(BUNDLE);
    let macos = if cfg!(windows) {
        bundle.clone()
    } else {
        bundle.join("Contents/MacOS")
    };
    let core = macos.join(CORE);
    let support = approval_dir(&core)?;
    fs::create_dir_all(&macos)?;
    fs::create_dir_all(&support)?;
    let app = macos.join(LAUNCH);
    fs::copy(bin.join(CLIENT), &app)?;
    fs::copy(bin.join(MCP), macos.join(MCP))?;
    if let Some(path) = source {
        files::approved(root, path, &core)?;
    } else {
        fs::copy(bin.join(CORE), &core)?;
        #[cfg(target_os = "macos")]
        apple::sign(&core)?;
    }
    files::assets(&root.join("assets"), &support.join("assets"))?;
    #[cfg(target_os = "macos")]
    apple::finish(&bundle, &macos)?;
    let mut info = verify::bundle(root, &app, source.is_some(), publish)?;
    let edition = if publish {
        w22_delivery::edition::artifact(CLIENT_VERSION)
    } else {
        CLIENT_VERSION
    };
    let prefix = format!(
        "w22ndc-stand-alone-{edition}-{}{}",
        platform(),
        if publish { "" } else { "-local" }
    );
    let file = temp.path().join(format!("{prefix}.zip"));
    files::archive(&bundle, &file)?;
    info["archive"] = json!(file_hash(&file)?);
    let size = file.metadata()?.len();
    if publish {
        let max_mib = if edition != CLIENT_VERSION { 768 } else { 1024 };
        ensure!(size <= max_mib * 1024 * 1024, "Archive exceeds update limit");
    }
    info["bytes"] = json!(size);
    write_report(&temp.path().join("publication.json"), &info)?;
    // A previous working app may be open, or contain the owner's local
    // experiments. Never delete or overwrite it on a repeated build.
    let mut dir = output.join(&prefix);
    for counter in 2u32.. {
        if !dir.try_exists()? {
            break;
        }
        dir = output.join(format!("{prefix}-{counter}"))
    }
    fs::rename(temp.path(), &dir)?;
    let _ = temp.keep();
    println!("Готово  {}", dir.display());
    if source.is_none() {
        println!("Локальное ядро. Сетевая игра отключена.")
    }
    Ok(())
}
fn argument(a: &mut impl Iterator<Item = std::ffi::OsString>) -> Result<PathBuf> {
    Ok(PathBuf::from(a.next().context("Expected path")?).canonicalize()?)
}
fn main() -> Result<()> {
    ensure!(
        platform() != "unsupported",
        "Windows x64, macOS Apple Silicon or macOS Intel"
    );
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()?;
    let this = env::current_exe()?;
    let bin = this.parent().context("tool directory")?;
    let mut args = env::args_os().skip(1);
    let action = args.next().unwrap_or_default();
    match action.to_str() {
        Some("candidate") => candidate(&root, bin),
        Some("check") => verify::source(&root),
        Some("version") => {
            println!("{CLIENT_VERSION}");
            Ok(())
        }
        Some("tools") => Ok(std::io::stdout().write_all(&verify::mcp(&bin.join(MCP))?)?),
        Some("local") => package(&root, bin, None, false),
        Some("with-core") => {
            let src = argument(&mut args)?;
            ensure!(src.is_file(), "Pass a signed release ZIP");
            package(&root, bin, Some(&src), false)
        }
        Some("release") => {
            let dir = argument(&mut args)?;
            ensure!(dir.is_dir(), "Pass a verified CI directory");
            package(&root, bin, Some(&dir), true)
        }
        _ => bail!("w22-pack local | with-core <ZIP> | version | tools | check | candidate | release <dir>"),
    }
}
