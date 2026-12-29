//! Update logic that needs no network: release choice, version compare, checksum and signature.

use anyhow::{anyhow, bail, Context, Result};
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};

pub const ZIP_NAME: &str = "windowsill-windows-x64.zip";
/// Where people report problems.
pub const ISSUES_URL: &str = "https://github.com/bakedleo/Windowsill/issues";
pub const RELEASES_API: &str = "https://api.github.com/repos/bakedleo/Windowsill/releases";

/// Minisign public key of the Windowsill release key (base64 line of the .pub file).
pub const RELEASE_PUBLIC_KEY: &str = include_str!("../../assets/release.pub.b64");

#[derive(Debug, Clone, Deserialize)]
pub struct Asset {
    pub name: String,
    #[serde(default)]
    pub size: u64,
    pub browser_download_url: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Release {
    pub tag_name: String,
    #[serde(default)]
    pub prerelease: bool,
    #[serde(default)]
    pub draft: bool,
    /// (null for a release without notes)
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub assets: Vec<Asset>,
}

impl Release {
    pub fn version(&self) -> Option<Version> {
        parse_version(&self.tag_name)
    }
    pub fn asset(&self, name: &str) -> Option<&Asset> {
        self.assets.iter().find(|a| a.name == name)
    }
}

pub fn parse_version(tag: &str) -> Option<Version> {
    Version::parse(tag.trim().trim_start_matches(['v', 'V'])).ok()
}

/// Picks the newest usable release above `current`: not a draft, has the ZIP, its .sha256 and
/// .minisig, is not listed as bad, and is not a pre-release unless `allow_pre`.
pub fn pick_update<'a>(current: &Version, releases: &'a [Release], allow_pre: bool, bad: &[String]) -> Option<&'a Release> {
    releases
        .iter()
        .filter(|r| !r.draft && (allow_pre || !r.prerelease))
        .filter(|r| r.asset(ZIP_NAME).is_some() && r.asset(&format!("{ZIP_NAME}.sha256")).is_some() && r.asset(&format!("{ZIP_NAME}.minisig")).is_some())
        .filter_map(|r| r.version().map(|v| (v, r)))
        .filter(|(v, _)| {
            // a stable channel user never gets a semver pre-release even if mislabelled
            (allow_pre || v.pre.is_empty()) && v > current && !bad.iter().any(|b| parse_version(b).as_ref() == Some(v))
        })
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, r)| r)
}

/// A newer release that `pick_update` passes over only because files are missing: it is still being uploaded.
pub fn unfinished(current: &Version, releases: &[Release], allow_pre: bool, bad: &[String]) -> Option<Version> {
    let whole = |r: &Release| {
        let mut r = r.clone();
        r.assets = [ZIP_NAME.to_string(), format!("{ZIP_NAME}.sha256"), format!("{ZIP_NAME}.minisig")].map(|name| Asset { name, size: 0, browser_download_url: String::new() }).into();
        r
    };
    let all: Vec<Release> = releases.iter().map(whole).collect();
    pick_update(current, &all, allow_pre, bad).and_then(Release::version)
}

/// Of the versions kept in the update folder, those no longer needed: installed or older ones, bad
/// ones, and all but the newest of the rest. Names that are no version are left alone.
pub fn done_with(current: &Version, kept: &[String], bad: &[String]) -> Vec<String> {
    let waits = |v: &Version| v > current && !bad.iter().any(|b| parse_version(b).as_ref() == Some(v));
    let newest = kept.iter().filter_map(|k| Version::parse(k).ok()).filter(waits).max();
    kept.iter().filter(|k| Version::parse(k).map(|v| Some(&v) != newest.as_ref()).unwrap_or(false)).cloned().collect()
}

/// Parses a `.sha256` file: "<hex>  <name>" or just "<hex>".
pub fn parse_sha256_file(text: &str) -> Result<[u8; 32]> {
    let hex_part = text.split_whitespace().next().ok_or_else(|| anyhow!("empty checksum file"))?;
    let bytes = hex::decode(hex_part).context("checksum is not hex")?;
    bytes.try_into().map_err(|_| anyhow!("checksum is not 32 bytes"))
}

/// Checks the ZIP against its SHA-256 file and the minisign signature made with the release key.
/// The signature's trusted comment must name `expected_version`, so an old signed ZIP cannot be
/// passed off as a newer release.
pub fn verify_package(zip: &[u8], sha256_text: &str, minisig_text: &str, public_key_b64: &str, expected_version: &Version) -> Result<()> {
    let want = parse_sha256_file(sha256_text)?;
    let got: [u8; 32] = Sha256::digest(zip).into();
    if want != got {
        bail!("SHA-256 mismatch");
    }
    verify_signed(zip, minisig_text, public_key_b64, expected_version)
}

/// The signature alone.
pub fn verify_signed(data: &[u8], minisig_text: &str, public_key_b64: &str, expected_version: &Version) -> Result<()> {
    let pk = minisign_verify::PublicKey::from_base64(public_key_b64.trim()).map_err(|e| anyhow!("bad public key: {e}"))?;
    let sig = minisign_verify::Signature::decode(minisig_text).map_err(|e| anyhow!("bad signature file: {e}"))?;
    pk.verify(data, &sig, false).map_err(|e| anyhow!("signature check failed: {e}"))?;
    let comment = sig.trusted_comment();
    let named = comment.split('\t').find_map(|kv| kv.strip_prefix("version:")).and_then(parse_version).ok_or_else(|| anyhow!("signature does not name a version"))?;
    if &named != expected_version {
        bail!("signature is for version {named}, release is {expected_version}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rel(tag: &str, pre: bool, full: bool) -> Release {
        let mut assets = vec![Asset { name: ZIP_NAME.into(), size: 1, browser_download_url: "u".into() }];
        if full {
            assets.push(Asset { name: format!("{ZIP_NAME}.sha256"), size: 1, browser_download_url: "u".into() });
            assets.push(Asset { name: format!("{ZIP_NAME}.minisig"), size: 1, browser_download_url: "u".into() });
        }
        Release { tag_name: tag.into(), prerelease: pre, draft: false, body: None, assets }
    }

    #[test]
    fn what_github_answers_is_read() {
        let asset = |name: &str| format!(r#"{{"id":1,"name":"{name}","label":null,"state":"uploaded","size":3,"digest":"sha256:00","browser_download_url":"https://github.com/o/r/releases/download/v1.2.0/{name}"}}"#);
        let assets = [ZIP_NAME.to_string(), format!("{ZIP_NAME}.sha256"), format!("{ZIP_NAME}.minisig")].map(|n| asset(&n)).join(",");
        let text = format!(r#"[{{"id":7,"tag_name":"v1.2.0","name":null,"draft":false,"prerelease":false,"immutable":false,"author":{{"login":"o"}},"body":null,"assets":[{assets}]}}]"#);
        let all: Vec<Release> = serde_json::from_str(&text).unwrap();
        let r = pick_update(&parse_version("1.1.0").unwrap(), &all, false, &[]).unwrap();
        assert_eq!((r.tag_name.as_str(), r.body.as_deref()), ("v1.2.0", None));
        assert!(r.asset(ZIP_NAME).unwrap().browser_download_url.ends_with(ZIP_NAME));
    }

    #[test]
    fn versions_order() {
        let m1 = parse_version("v1.0.0-m1").unwrap();
        let m2 = parse_version("v1.0.0-m2").unwrap();
        let v1 = parse_version("1.0.0").unwrap();
        assert!(m1 < m2 && m2 < v1);
        assert!(parse_version("v1.0.1").unwrap() > v1);
        assert!(parse_version("nonsense").is_none());
    }

    #[test]
    fn picks_newest_allowed() {
        let rs = vec![rel("v1.0.0-m2", true, true), rel("v1.0.0", false, true), rel("v1.1.0-m1", true, true), rel("v1.2.0", false, false)];
        let cur = parse_version("1.0.0-m1").unwrap();
        assert_eq!(pick_update(&cur, &rs, false, &[]).unwrap().tag_name, "v1.0.0");
        assert_eq!(pick_update(&cur, &rs, true, &[]).unwrap().tag_name, "v1.1.0-m1");
        // v1.2.0 lacks signature assets: skipped
        let cur = parse_version("1.1.0-m1").unwrap();
        assert!(pick_update(&cur, &rs, true, &[]).is_none());
        assert_eq!(unfinished(&cur, &rs, true, &[]), parse_version("1.2.0"));
        assert_eq!(unfinished(&cur, &rs, true, &["1.2.0".into()]), None);
        // bad versions skipped
        let cur = parse_version("1.0.0-m1").unwrap();
        assert_eq!(pick_update(&cur, &rs, false, &["1.0.0".into()]).map(|r| r.tag_name.as_str()), None);
    }

    #[test]
    fn sha_file() {
        let h = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
        assert_eq!(hex::encode(parse_sha256_file(&format!("{h}  file.zip\n")).unwrap()), h);
        assert!(parse_sha256_file("zz").is_err());
    }

    #[test]
    fn update_folder_is_tidied() {
        let kept = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let now = parse_version("1.5.1").unwrap();
        assert_eq!(done_with(&now, &kept(&["1.0.0-m3", "1.5.1", "1.6.0-m1", "1.6.0", "notes"]), &[]), ["1.0.0-m3", "1.5.1", "1.6.0-m1"]);
        assert_eq!(done_with(&now, &kept(&["1.6.0"]), &kept(&["v1.6.0"])), ["1.6.0"]);
        assert!(done_with(&now, &kept(&["1.6.0"]), &[]).is_empty());
    }

    // Test vectors: made with tools/relsign against a throwaway key (tests/data).
    #[test]
    fn signature_checks() {
        let zip = include_bytes!("../../tests/data/sample.zip");
        let sha = include_str!("../../tests/data/sample.zip.sha256");
        let sig = include_str!("../../tests/data/sample.zip.minisig");
        let pk = include_str!("../../tests/data/test.pub.b64");
        let v = parse_version("9.9.9").unwrap();
        verify_package(zip, sha, sig, pk, &v).unwrap();
        // wrong version in trusted comment
        assert!(verify_package(zip, sha, sig, pk, &parse_version("9.9.10").unwrap()).is_err());
        // tampered data
        let mut bad = zip.to_vec();
        bad[0] ^= 1;
        assert!(verify_package(&bad, sha, sig, pk, &v).is_err());
        // wrong key (the real release key)
        assert!(verify_package(zip, sha, sig, RELEASE_PUBLIC_KEY, &v).is_err());
    }
}
