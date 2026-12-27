//! Download only upon an explicit request. An interrupted write never
//! advances the verified prefix; chunk boundaries come from signed metadata.
use super::trust::{INDEX_LIMIT, Package, SHARD};
use anyhow::{Context, Result, bail, ensure};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use url::Url;
use w22_protocol::release::{file_hash, hash};

const CATALOG: &str =
    "https://raw.githubusercontent.com/degtech-official/w22ndc-stand-alone/main/release/catalog.json";
const BASE: &str = "https://github.com/degtech-official/w22ndc-stand-alone/releases/download";
fn allowed(url: &Url, index: bool) -> bool {
    if url.scheme() != "https"
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return false;
    }
    if index {
        return url.as_str() == CATALOG;
    }
    match url.host_str() {
        Some("github.com") => url.as_str().starts_with(&format!("{BASE}/v")),
        Some(
            "release-assets.githubusercontent.com"
            | "objects.githubusercontent.com"
            | "github-releases.githubusercontent.com",
        ) => true,
        _ => false,
    }
}
fn request(endpoint: &str, index: bool, offset: u64) -> Result<ureq::http::Response<ureq::Body>> {
    let mut url = Url::parse(endpoint)?;
    let agent = ureq::Agent::new_with_config(
        ureq::Agent::config_builder()
            .https_only(true)
            .max_redirects(0)
            .timeout_connect(Some(Duration::from_secs(12)))
            .timeout_recv_response(Some(Duration::from_secs(15)))
            .timeout_per_read(Some(Duration::from_secs(15)))
            .timeout_global(Some(Duration::from_secs(if index { 30 } else { 1800 })))
            .user_agent("W22NDC-Desktop/1")
            .build(),
    );
    for _ in 0..4 {
        ensure!(allowed(&url, index), "ORIGIN");
        let mut req = agent.get(url.as_str()).header("Accept-Encoding", "identity");
        if offset > 0 {
            req = req.header("Range", format!("bytes={offset}-"))
        }
        let res = req.call().context("HTTPS")?;
        if !res.status().is_redirection() {
            return Ok(res);
        }
        url = url.join(res.headers().get("location").context("REDIRECT")?.to_str()?)?;
    }
    bail!("REDIRECT")
}
pub fn index() -> Result<Vec<u8>> {
    let response = request(CATALOG, true, 0)?;
    ensure!(response.status().as_u16() == 200, "HTTP");
    let mut data = vec![];
    response
        .into_body()
        .into_reader()
        .take(INDEX_LIMIT + 1)
        .read_to_end(&mut data)?;
    ensure!(data.len() as u64 <= INDEX_LIMIT, "SIZE");
    Ok(data)
}
fn archive_url(edition: &str, file: &str) -> String {
    format!("{BASE}/v{edition}/{file}").replace('+', "%2B")
}
fn input(pack: &Package, done: u64) -> Result<(impl Read, u64)> {
    let response = request(&archive_url(&pack.edition, &pack.file()), false, done)?;
    let offset = match response.status().as_u16() {
        206 => {
            let range = format!("bytes {}-{}/{}", done, pack.bytes - 1, pack.bytes);
            ensure!(
                response
                    .headers()
                    .get("content-range")
                    .is_some_and(|s| s == &range),
                "RANGE"
            );
            done
        }
        // Some mirrors ignore Range. Validate the existing prefix again as
        // it passes and retain it if this response is interrupted.
        200 => 0,
        _ => bail!("HTTP"),
    };
    if let Some(header) = response.headers().get("content-length") {
        ensure!(header.to_str()?.parse::<u64>()? == pack.bytes - offset, "SIZE")
    }
    Ok((response.into_body().into_reader(), offset))
}
fn check(pack: &Package, buf: &[u8], start: u64) -> bool {
    pack.chunks
        .get((start / SHARD) as usize)
        .is_some_and(|h| hash(buf) == *h)
}
fn prefix(file: &mut File, pack: &Package) -> Result<u64> {
    let size = file.metadata()?.len().min(pack.bytes);
    let mut p = 0;
    let mut buffer = vec![0u8; SHARD as usize];
    file.rewind()?;
    while p < size {
        let n = SHARD.min(pack.bytes - p);
        if p + n > size {
            break;
        }
        let data = &mut buffer[..n as usize];
        file.read_exact(data)?;
        if !check(pack, data, p) {
            break;
        }
        p += n;
    }
    Ok(p)
}

fn transfer(
    pack: &Package,
    mut r: impl Read,
    mut at: u64,
    file: &mut File,
    done: u64,
    cancel: &AtomicBool,
    progress: &mut impl FnMut(u64),
) -> Result<()> {
    let mut buffer = vec![0u8; SHARD as usize];
    file.seek(SeekFrom::Start(done))?;
    while at < pack.bytes {
        let n = SHARD.min(pack.bytes - at);
        let data = &mut buffer[..n as usize];
        for block in data.chunks_mut(32 * 1024) {
            ensure!(!cancel.load(Ordering::Acquire), "CANCEL");
            r.read_exact(block)?;
        }
        ensure!(check(pack, data, at), "DIGEST");
        if at >= done {
            file.write_all(data)?;
            if (at / SHARD) % 8 == 7 {
                file.sync_data()?
            }
            progress(at + n)
        }
        at += n
    }
    ensure!(r.read(&mut [0u8; 1])? == 0, "SIZE");
    file.sync_all()?;
    Ok(())
}
pub fn safe_file(path: &Path) -> Result<()> {
    if let Ok(meta) = fs::symlink_metadata(path) {
        ensure!(meta.file_type().is_file(), "LINK")
    }
    Ok(())
}
pub fn ready(path: &Path, pack: &Package) -> Result<bool> {
    safe_file(path)?;
    Ok(path.is_file() && fs::metadata(path)?.len() == pack.bytes && file_hash(path)? == pack.digest)
}
pub fn acquire(
    dir: &Path,
    pack: &Package,
    offline: Option<&Path>,
    cancel: &AtomicBool,
    progress: &mut impl FnMut(u64),
) -> Result<()> {
    let dest = dir.join(format!("{}.zip", pack.digest));
    if ready(&dest, pack)? {
        progress(pack.bytes);
        return Ok(());
    }
    let part = dest.with_extension("part");
    safe_file(&part)?;
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .truncate(false)
        .create(true)
        .open(&part)?;
    let done = prefix(&mut file, pack)?;
    file.set_len(done)?;
    progress(done);
    ensure!(!cancel.load(Ordering::Acquire), "CANCEL");
    ensure!(
        fs2::available_space(dir)? >= pack.bytes - done + 8 * SHARD,
        "DISK"
    );
    if done < pack.bytes {
        if let Some(source) = offline {
            safe_file(source)?;
            let mut r = File::open(source)?;
            ensure!(r.metadata()?.len() == pack.bytes, "SIZE");
            r.seek(SeekFrom::Start(done))?;
            transfer(pack, r, done, &mut file, done, cancel, progress)?
        } else {
            let (r, start) = input(pack, done)?;
            transfer(pack, r, start, &mut file, done, cancel, progress)?
        }
    }
    drop(file);
    ensure!(ready(&part, pack)?, "DIGEST");
    fs::rename(part, dest)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn release_url_preserves_the_full_revision_in_both_segments() {
        let path = archive_url("0.0.50+1", "w22ndc-stand-alone-0.0.50+1-win32-x64.zip");
        assert_eq!(
            path,
            format!("{BASE}/v0.0.50%2B1/w22ndc-stand-alone-0.0.50%2B1-win32-x64.zip")
        );
        assert!(allowed(&Url::parse(&path).unwrap(), false));
    }
    #[test]
    fn sources_are_fixed() {
        assert!(allowed(&Url::parse(CATALOG).unwrap(), true));
        for n in [
            "http://github.com",
            "https://objects.githubusercontent.com.example.org",
            "https://example.org",
            "https://github.com.invalid/",
            "https://github.com/other/project",
            "https://example.org@objects.githubusercontent.com",
        ] {
            assert!(!allowed(&Url::parse(n).unwrap(), false))
        }
    }
    #[test]
    fn truncation_damage_and_server_without_range() {
        let bytes: Vec<u8> = (0..SHARD * 2 + 742).map(|i| (i % 251) as u8).collect();
        let p = Package {
            schema: String::new(),
            edition: String::new(),
            platform: String::new(),
            level: 1,
            protocol: 1,
            note: String::new(),
            bytes: bytes.len() as u64,
            expanded: 0,
            digest: hash(&bytes),
            chunks: bytes.chunks(SHARD as usize).map(hash).collect(),
            files: Default::default(),
        };
        let mut f = tempfile::tempfile().unwrap();
        let cancel = AtomicBool::new(false);
        let cut = SHARD as usize;
        assert!(transfer(&p, &bytes[..cut + 7], 0, &mut f, 0, &cancel, &mut |_| {}).is_err());
        assert_eq!(prefix(&mut f, &p).unwrap(), SHARD);
        transfer(&p, &bytes[..], 0, &mut f, SHARD, &cancel, &mut |_| {}).unwrap();
        assert_eq!(prefix(&mut f, &p).unwrap(), p.bytes);
        f.seek(SeekFrom::Start(SHARD + 52)).unwrap();
        f.write_all(&[0xFF; 4]).unwrap();
        assert_eq!(prefix(&mut f, &p).unwrap(), SHARD);
        cancel.store(true, Ordering::Release);
        assert!(transfer(&p, &bytes[cut..], SHARD, &mut f, SHARD, &cancel, &mut |_| {}).is_err());
        cancel.store(false, Ordering::Release);
        transfer(&p, &bytes[cut..], SHARD, &mut f, SHARD, &cancel, &mut |_| {}).unwrap();
        assert_eq!(prefix(&mut f, &p).unwrap(), p.bytes);
    }
}
