//! A single user-requested envelope carries the exact signed TUF metadata.
//! Keep the role bytes in memory, even when the profile path contains spaces.
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};
use tough::{RepositoryLoader, Transport, TransportError, TransportErrorKind, TransportStream};
use url::Url;
use w22_protocol::{
    CLIENT_VERSION,
    release::{hex, platform, verify_document},
};

pub const SHARD: u64 = 1024 * 1024;
pub const INDEX_LIMIT: u64 = 2 * 1024 * 1024;
const ROOT: &[u8] = include_bytes!("../trust/1.root.json");
const MIN_LEVEL: u64 = 500001;
const PLATFORMS: [&str; 3] = ["win32-x64", "darwin-x64", "darwin-arm64"];
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FileEntry {
    pub bytes: u64,
    pub digest: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Package {
    pub schema: String,
    pub edition: String,
    pub platform: String,
    pub level: u64,
    pub protocol: u32,
    pub note: String,
    pub bytes: u64,
    pub expanded: u64,
    pub digest: String,
    pub chunks: Vec<String>,
    pub files: BTreeMap<String, FileEntry>,
}
impl Package {
    pub fn client_version(&self) -> String {
        super::edition::client(&self.edition, self.level)
    }
    pub fn file(&self) -> String {
        let version = self.client_version();
        format!(
            "w22ndc-stand-alone-{}-{}.zip",
            super::edition::artifact(&version),
            self.platform
        )
    }
    pub fn fresh(&self) -> bool {
        self.client_version() != CLIENT_VERSION
    }
    pub fn bundle(&self) -> &'static str {
        if self.platform == "win32-x64" {
            "W22NDC Stand-alone"
        } else {
            "W22NDC Stand-alone.app"
        }
    }
    pub fn exe(&self) -> &'static str {
        if self.platform == "win32-x64" {
            "W22NDC Stand-alone.exe"
        } else {
            "Contents/MacOS/W22NDC Stand-alone"
        }
    }
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.schema == "w22-desktop/1" && self.protocol == 1 && self.level >= MIN_LEVEL,
            "GENERATION"
        );
        ensure!(PLATFORMS.contains(&self.platform.as_str()), "PLATFORM");
        super::edition::check(&self.client_version())?;
        ensure!(
            self.note.chars().count() <= 380 && !self.note.chars().any(|c| c.is_control()),
            "DESCRIPTION"
        );
        ensure!(
            (65536..=1024 * SHARD).contains(&self.bytes) && (65536..=1600 * SHARD).contains(&self.expanded),
            "LIMIT"
        );
        ensure!(
            self.chunks.len() as u64 == self.bytes.div_ceil(SHARD)
                && self.chunks.iter().all(|v| digest(v))
                && digest(&self.digest),
            "DIGEST"
        );
        ensure!(
            (5..=2048).contains(&self.files.len()) && self.files.contains_key(self.exe()),
            "TREE"
        );
        let mut size = 0u64;
        let mut paths = BTreeSet::new();
        for (path, item) in &self.files {
            ensure!(
                safe_name(path)
                    && paths.insert(path.to_ascii_lowercase())
                    && item.bytes <= self.expanded
                    && digest(&item.digest),
                "ENTRY"
            );
            size = size.checked_add(item.bytes).context("LIMIT")?;
        }
        ensure!(size == self.expanded, "SIZE");
        Ok(())
    }
}
pub fn safe_name(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= 224
        && path.is_ascii()
        && path.split('/').all(|c| {
            if c.is_empty()
                || c.len() > 144
                || c.starts_with(['.', ' '])
                || c.ends_with(['.', ' '])
                || !c
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b" _-.()".contains(&b))
            {
                return false;
            }
            let stem = c.split('.').next().unwrap().trim_end().to_ascii_uppercase();
            !matches!(stem.as_str(), "CON" | "PRN" | "NUL" | "AUX")
                && !(stem.len() == 4
                    && stem.as_bytes()[3].is_ascii_digit()
                    && (stem.starts_with("COM") || stem.starts_with("LPT")))
        })
}
pub fn digest(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Approval {
    pub document: String,
    pub signature: String,
}
impl Approval {
    fn signed(&self) -> Result<()> {
        ensure!(
            self.document.len() < 512 * 1024 && self.signature.len() <= 128,
            "LENGTH"
        );
        verify_document(self.document.as_bytes(), &self.signature).context("SIGNATURE")
    }

    // Only keep the previous receipt. A future launch must re-check the entire
    // package against the launcher's version floor before using it.
    pub(super) fn previous(&self, bytes: &[u8]) -> bool {
        serde_json::from_slice::<Approval>(bytes)
            .is_ok_and(|old| old.document != self.document && old.signed().is_ok())
    }

    pub fn verify(&self) -> Result<Package> {
        self.signed()?;
        let pack: Package = serde_json::from_str(&self.document)?;
        pack.validate()?;
        Ok(pack)
    }
}
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    metadata: BTreeMap<String, String>,
}
fn recognized(name: &str) -> bool {
    matches!(name, "timestamp.json" | "snapshot.json" | "targets.json")
        || name.strip_suffix(".root.json").is_some_and(|s| {
            s.len() <= 6 && s.bytes().all(|b| b.is_ascii_digit()) && s.parse::<u32>().is_ok_and(|v| v > 1)
        })
}

// The URI is only a namespace for tough. No filesystem path, URL decoding
// or network access is involved when a role is fetched.
const CATALOG: &str = "w22-catalog://bundle/";

#[tough::async_trait]
impl Transport for Envelope {
    async fn fetch(&self, url: Url) -> Result<TransportStream, TransportError> {
        let role = url
            .as_str()
            .strip_prefix(CATALOG)
            .filter(|s| recognized(s))
            .ok_or_else(|| TransportError::new(TransportErrorKind::Other, &url))?;
        let data = self
            .metadata
            .get(role)
            .ok_or_else(|| TransportError::new(TransportErrorKind::FileNotFound, &url))?;
        let bytes = tough::Bytes::copy_from_slice(data.as_bytes());
        Ok(Box::pin(futures_util::stream::iter([Ok(bytes)])))
    }
}

pub struct Verified {
    pub approval: Approval,
    pub bundle: Package,
    pub serial: u64,
}

pub fn verify(bytes: &[u8], state: &Path) -> Result<Verified> {
    ensure!(bytes.len() as u64 <= INDEX_LIMIT, "LENGTH");
    let envelope: Envelope = serde_json::from_slice(bytes)?;
    ensure!((3..=35).contains(&envelope.metadata.len()), "METADATA");
    // The local repository persists the trusted versions across separate checks.
    let trusted = state.join("Trusted");
    fs::create_dir_all(&trusted)?;
    ensure!(fs::symlink_metadata(&trusted)?.file_type().is_dir(), "LINK");
    ensure!(envelope.metadata.keys().all(|role| recognized(role)), "METADATA");
    let base = Url::parse(CATALOG)?;
    let task = RepositoryLoader::new(&ROOT, base.clone(), base)
        .transport(envelope)
        .datastore(trusted)
        .limits(tough::Limits {
            max_root_updates: 32,
            max_targets_size: INDEX_LIMIT,
            ..Default::default()
        })
        .load();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let repo = rt.block_on(task).context("TUF")?;
    let targets = &repo.targets().signed;
    ensure!(
        targets.delegations.is_none() && targets.targets.len() == PLATFORMS.len(),
        "CATALOG"
    );
    let mut bundles = BTreeMap::new();
    for (name, target) in &targets.targets {
        let approval: Approval =
            serde_json::from_value(target.custom.get("publisher").context("PUBLISHER")?.clone())?;
        let pack = approval.verify()?;
        ensure!(
            pack.file() == name.raw()
                && name.raw() == name.resolved()
                && pack.bytes == target.length
                && pack.digest == hex(target.hashes.sha256.as_ref()),
            "CATALOG"
        );
        ensure!(
            bundles.insert(pack.platform.clone(), (approval, pack)).is_none(),
            "PLATFORM"
        );
    }
    let (approval, bundle) = bundles.remove(platform()).context("PLATFORM")?;
    ensure!(
        bundles
            .values()
            .all(|(_, p)| p.edition == bundle.edition && p.level == bundle.level),
        "MIXED"
    );
    Ok(Verified {
        approval,
        bundle,
        serial: targets.version.get(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn catalog_exposes_only_exact_role_bytes() {
        let data = "first line\nвторая строка  \n";
        let envelope = Envelope {
            metadata: BTreeMap::from([("targets.json".into(), data.to_owned())]),
        };
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        rt.block_on(async {
            use tough::IntoVec;
            let good = Url::parse(CATALOG).unwrap().join("targets.json").unwrap();
            let bytes = envelope.fetch(good).await.unwrap().into_vec().await.unwrap();
            assert_eq!(bytes, data.as_bytes());
            for raw in [
                "file:///targets.json",
                "https://bundle/targets.json",
                "w22-catalog://other/targets.json",
                "w22-catalog://bundle/%2Ftargets.json",
                "w22-catalog://bundle/targets.json?key",
                "w22-catalog://bundle/targets.json#ignored",
            ] {
                assert!(envelope.fetch(Url::parse(raw).unwrap()).await.is_err());
            }
            let missing = Url::parse(CATALOG).unwrap().join("2.root.json").unwrap();
            let err = envelope.fetch(missing).await.err().unwrap();
            assert_eq!(err.kind(), TransportErrorKind::FileNotFound);
        });
    }

    #[test]
    fn archive_entries_and_roles_are_strict() {
        for n in [
            "../bad",
            "C:/windows",
            "a/../a",
            "a//a",
            "test\\bad",
            "x:stream",
            "con.ini",
            "NUL",
            "lpt5",
            "./rules.json",
            "a/ /b",
            "aux .dat",
            "path.",
        ] {
            assert!(!safe_name(n), "{n}")
        }
        for n in [
            "Contents/_CodeSignature/CodeResources",
            "W22NDC Stand-alone.exe",
            "assets/game/left-large.glb",
        ] {
            assert!(safe_name(n), "{n}")
        }
        for n in [
            "../snapshot.json",
            "c:x",
            "status.json",
            "1.root.json",
            "root.json",
            "00.root.json",
        ] {
            assert!(!recognized(n))
        }
        assert!(recognized("2.root.json"));
    }
    #[test]
    fn empty_and_corrupt_metadata_are_not_trusted() {
        let dir = tempfile::tempdir().unwrap();
        let data = br#"{"metadata":{"targets.json":"{}","timestamp.json":"{}","snapshot.json":"{}"}}"#;
        let state = dir.path().join("Updates");
        assert!(verify(data, &state).is_err());
        assert!(state.join("Trusted/latest_known_time.json").is_file());
        assert!(
            Approval {
                document: "{}".into(),
                signature: "AA==".into()
            }
            .verify()
            .is_err()
        )
    }
}
