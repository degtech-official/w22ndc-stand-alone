//! The signed edition is the complete client version. SemVer build metadata
//! has no precedence, so compare the numeric revision after the core version.
use anyhow::{Context, Result, ensure};
use semver::Version;
use w22_protocol::{CLIENT_VERSION, VERSION};

pub const ARCHIVE_LIMIT: u64 = 1024 * 1024 * 1024;

fn identity(client: &str) -> Result<(Version, u16)> {
    ensure!(client.len() < 42, "VERSION");
    let (core, rev) = client.split_once('+').context("REVISION")?;
    let version = Version::parse(core)?;
    ensure!(version.pre.is_empty() && version.build.is_empty(), "VERSION");
    let n: u16 = rev.parse()?;
    ensure!(n > 0 && rev == n.to_string(), "REVISION");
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
    }
    #[test]
    fn only_a_single_canonical_positive_build_number_is_allowed() {
        for bad in [
            "0.0.50",
            "0.0.50+0",
            "0.0.50+01",
            "0.0.50++1",
            "0.0.50+1.1",
            "0.0.50+65536",
            "0.0.50-alpha+1",
            "0.0.50+beta",
            "0.0.50+1+2",
        ] {
            assert!(identity(bad).is_err(), "{bad}");
        }
    }
}
