use super::BUNDLE;
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, BufWriter, Read},
    path::{Path, PathBuf},
};
use w22_protocol::{
    VERSION,
    release::{CORE, Manifest, approval_dir, hex, limited},
};
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

fn paths(dir: &Path, rel: &Path, out: &mut BTreeMap<String, PathBuf>) -> Result<()> {
    for item in fs::read_dir(dir.join(rel))? {
        let item = item?;
        let path = rel.join(item.file_name());
        let kind = item.file_type()?;
        ensure!(!kind.is_symlink(), "Unexpected link: {}", path.display());
        if kind.is_dir() {
            paths(dir, &path, out)?
        } else {
            let name = path.to_str().context("File name")?.replace('\\', "/");
            ensure!(
                kind.is_file() && name.is_ascii() && name.split('/').all(|c| !c.starts_with('.')),
                "Invalid bundle entry {name}"
            );
            ensure!(out.insert(name, dir.join(path)).is_none(), "Duplicate")
        }
    }
    Ok(())
}
pub fn assets(src: &Path, dest: &Path) -> Result<()> {
    let mut list = BTreeMap::new();
    for dir in ["distant", "game", "layouts", "menu", "studio", "type", "ui"] {
        paths(src, Path::new(dir), &mut list)?
    }
    for (name, file) in list {
        let extension = file.extension().and_then(|v| v.to_str()).unwrap_or_default();
        ensure!(
            matches!(
                extension,
                "glb" | "bin" | "mjpeg" | "png" | "ttf" | "svg" | "json" | "txt"
            ),
            "Unexpected asset {name}"
        );
        let at = dest.join(name);
        fs::create_dir_all(at.parent().context("Asset path")?)?;
        fs::copy(file, at)?;
    }
    Ok(())
}

pub fn fingerprint(repo: &Path) -> Result<String> {
    // Use a stable relative path and exact LF source bytes. This label separates
    // incompatible releases, while the manifest binds each actual executable.
    let mut list = BTreeMap::new();
    let base = repo.join("native");
    for name in ["protocol", "engine", "planner"] {
        paths(&base, Path::new(&format!("{name}/src")), &mut list)?;
        let manifest = format!("{name}/Cargo.toml");
        list.insert(manifest.clone(), base.join(manifest));
    }
    for file in ["engine/scenarios/canonical.json"] {
        list.insert(file.into(), base.join(file));
    }
    let mut hash = Sha256::new();
    for (name, file) in list {
        hash.update(name.as_bytes());
        hash.update([0]);
        let bytes = fs::read(file)?;
        hash.update((bytes.len() as u64).to_le_bytes());
        hash.update(bytes);
    }
    Ok(hex(&hash.finalize()))
}

fn install(core: &Path, document: &[u8], signature: &[u8], digest: &str) -> Result<()> {
    let approval = Manifest::from_bytes(document, std::str::from_utf8(signature)?)?;
    ensure!(
        approval.version == VERSION && approval.rules == digest,
        "Incorrect version or changed engine sources"
    );
    approval.verify(core)?;
    let support = approval_dir(core)?;
    fs::write(support.join("rules.json"), document)?;
    fs::write(support.join("rules.sig"), signature)?;
    Manifest::check_installed(core)?;
    Ok(())
}
pub fn approved(repo: &Path, src: &Path, core: &Path) -> Result<()> {
    let digest = fingerprint(repo)?;
    if src.is_dir() {
        // CI artifact from the tested baseline job.
        let release = repo.join("release");
        fs::copy(src.join(CORE), core)?;
        install(
            core,
            &limited(&release.join("rules.json"), 16384)?,
            &limited(&release.join("rules.sig"), 512)?,
            &digest,
        )?;
    } else {
        // Optional external release. Read just three fixed members. No paths
        // or commands from this archive are evaluated during extraction.
        let mut archive = ZipArchive::new(File::open(src)?)?;
        let (bin, support) = if cfg!(windows) {
            ("", "")
        } else {
            ("Contents/MacOS/", "Contents/Resources/")
        };
        let mut member = |name: &str, max: u64| -> Result<Vec<u8>> {
            let f = archive.by_name(&format!("{BUNDLE}/{name}"))?;
            ensure!(
                f.is_file() && !f.is_symlink() && f.size() <= max,
                "Invalid archive member"
            );
            let mut out = vec![];
            f.take(max + 1).read_to_end(&mut out)?;
            ensure!(out.len() as u64 <= max, "Incorrect member size");
            Ok(out)
        };
        let document = member(&format!("{support}rules.json"), 16384)?;
        let signature = member(&format!("{support}rules.sig"), 512)?;
        let engine = member(&format!("{bin}{CORE}"), 64 * 1024 * 1024)?;
        fs::write(core, engine)?;
        install(core, &document, &signature, &digest)?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(core, fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}
pub fn archive(bundle: &Path, path: &Path) -> Result<()> {
    let mut list = BTreeMap::new();
    paths(bundle, Path::new(""), &mut list)?;
    let mut zip = ZipWriter::new(BufWriter::new(File::create_new(path)?));
    for (name, file) in list {
        let mode = if name.starts_with("Contents/MacOS/") || name.ends_with(".exe") {
            0o755
        } else {
            0o644
        };
        let compressed = name.ends_with(".bin")
            || name.ends_with(".png")
            || name.ends_with(".mjpeg")
            || name.ends_with(".icns");
        let codec = if compressed {
            CompressionMethod::Stored
        } else {
            CompressionMethod::Deflated
        };
        let options = SimpleFileOptions::default()
            .unix_permissions(mode)
            .compression_method(codec);
        zip.start_file(format!("{BUNDLE}/{name}"), options)?;
        io::copy(&mut File::open(file)?, &mut zip)?;
    }
    zip.finish()?.into_inner()?.sync_all()?;
    Ok(())
}
