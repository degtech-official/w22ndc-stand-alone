//! The publisher signs the simulation SemVer and a monotonically increasing
//! package level. The last four digits of that level identify the client
//! revision. The separate fields keep existing launcher receipts readable.
use anyhow::{Context, Result, ensure};
use semver::Version;
use w22_protocol::{CLIENT_VERSION, VERSION};

pub(super) fn client(core: &str, level: u64) -> String {
    format!("{core}+{}", level % 10_000)
}

// 0.0.49 builds both the release URL and the ZIP name from the core alone.
// Only the first transition needs a short public filename.
pub fn artifact(client: &str) -> &str {
    match client {
        "0.0.50+1" => "0.0.50",
        _ => client,
    }
}

fn identity(client: &str) -> Result<(Version, u64)> {
    ensure!(client.len() < 42, "VERSION");
    let (core, rev) = client.split_once('+').context("REVISION")?;
    let version = Version::parse(core)?;
    ensure!(version.pre.is_empty() && version.build.is_empty(), "VERSION");
    let n: u64 = rev.parse()?;
    ensure!((1..10_000).contains(&n) && rev == n.to_string(), "REVISION");
    Ok((version, n))
}

pub fn check(client: &str) -> Result<()> {
    let current = identity(CLIENT_VERSION)?;
    ensure!(current.0.to_string() == VERSION, "VERSION");
    ensure!(identity(client)? >= current, "DOWNGRADE");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn client_revisions_are_numeric_and_reset_for_each_core() {
        let v = |s| identity(s).unwrap();
        assert!(v("0.0.50+10") > v("0.0.50+9"));
        assert!(v("0.0.51+1") > v("0.0.50+10"));
        assert!(check(CLIENT_VERSION).is_ok());
        assert!(check("0.0.49+9999").is_err());
        for bad in [
            "0.0.50",
            "0.0.50+0",
            "0.0.50+01",
            "0.0.50++1",
            "0.0.50+1.1",
            "0.0.50+10000",
            "0.0.50-alpha+1",
            "0.0.50+beta",
        ] {
            assert!(identity(bad).is_err(), "{bad}");
        }
    }
    #[test]
    fn first_release_is_addressable_by_the_old_launcher() {
        assert_eq!(client("0.0.50", 500001), "0.0.50+1");
        assert_eq!(artifact(&client("0.0.50", 500001)), "0.0.50");
        assert_eq!(artifact(&client("0.0.50", 500002)), "0.0.50+2");
        assert_eq!(artifact(&client("0.0.51", 510001)), "0.0.51+1");
        assert!(identity(&client("0.0.50+2", 500001)).is_err());
    }
}
