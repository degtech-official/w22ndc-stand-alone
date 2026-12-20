use anyhow::{Result, ensure};
use std::{fs, path::Path, process::Command};

fn codesign(path: &Path, args: &[&str]) -> Result<()> {
    let status = Command::new("/usr/bin/codesign").args(args).arg(path).status()?;
    ensure!(status.success(), "codesign failed for {}", path.display());
    Ok(())
}
pub fn sign(file: &Path) -> Result<()> {
    codesign(file, &["--force", "--sign", "-", "--timestamp=none"])?;
    codesign(file, &["--verify", "--strict"])
}
pub fn finish(bundle: &Path, macos: &Path) -> Result<()> {
    let contents = bundle.join("Contents");
    let base = w22_protocol::VERSION.split('-').next().unwrap();
    let revision = w22_protocol::VERSION
        .rsplit('-')
        .next()
        .and_then(|v| v.parse::<u32>().ok())
        .unwrap_or_default();
    let build = env!("CARGO_PKG_VERSION_PATCH").parse::<u32>()? * 100 + revision + 1;
    let plist = include_str!("../Info.plist.in")
        .replace("@BASE@", base)
        .replace("@VERSION@", w22_protocol::VERSION)
        .replace("@BUILD@", &build.to_string());
    fs::write(contents.join("Info.plist"), plist)?;
    fs::write(
        contents.join("Resources/W22NDC.icns"),
        include_bytes!("../game.icns"),
    )?;
    sign(&macos.join(super::MCP))?;
    // The independently approved engine has already been signed. Never re-sign
    // nested code when sealing the wrapper, since that changes the engine hash.
    sign(bundle)?;
    codesign(bundle, &["--verify", "--strict", "--deep"])
}
