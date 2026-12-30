//! Explicit stable-channel lookup only. Metadata never authorizes an install.
use crate::update_core::{Version, MAX_MANIFEST};
use serde::Deserialize;
use std::{
    cmp::Ordering,
    path::PathBuf,
    process::{Command, Stdio},
};

const API: &str = "https://api.github.com/repos/ShadowWalkerNC/BibleDesk/releases/latest";
pub(super) const RELEASES: &str = "https://github.com/ShadowWalkerNC/BibleDesk/releases";
const UNAVAILABLE: &str = "Could not confirm the stable Windows release. Check the official releases page or try again later.";

#[derive(Deserialize)]
struct Listing {
    tag_name: String,
    html_url: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}
#[derive(Deserialize)]
struct Asset {
    name: String,
    state: String,
    size: u64,
    browser_download_url: String,
}

fn status(bytes: &[u8], installed: &str) -> Option<String> {
    if bytes.len() as u64 > MAX_MANIFEST {
        return None;
    }
    let entry: Listing = serde_json::from_slice(bytes).ok()?;
    let tag = entry.tag_name;
    let number = tag.strip_prefix('v')?;
    let published = Version::parse(number).ok()?;
    if entry.draft
        || entry.prerelease
        || number.contains('-')
        || entry.html_url != format!("{RELEASES}/tag/{tag}")
    {
        return None;
    }
    let name = format!("BibleDesk-{number}-Windows-x64-Setup.exe");
    let mut matches = entry.assets.iter().filter(|a| a.name == name);
    let setup = matches.next()?;
    if matches.next().is_some()
        || setup.size == 0
        || setup.state != "uploaded"
        || setup.browser_download_url != format!("{RELEASES}/download/{tag}/{name}")
    {
        return None;
    }
    Some(match published.cmp(&Version::parse(installed).ok()?) {
        Ordering::Greater => format!("Version {number} is available. Review the release notes and signature information before choosing a download."),
        Ordering::Equal => format!("This version matches the current stable release ({number})."),
        Ordering::Less => format!("This build is newer than the listed stable release ({number}). No downgrade is recommended."),
    })
}

pub(super) fn check() -> String {
    lookup().unwrap_or_else(|| UNAVAILABLE.to_owned())
}

fn lookup() -> Option<String> {
    let system = PathBuf::from(std::env::var_os("SystemRoot")?);
    if !system.is_absolute() {
        return None;
    }
    let mut cmd = Command::new(system.join("System32").join("curl.exe"));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    // Ignore curl configuration. No credentials, redirects, app version or device fields.
    let output = cmd
        .args([
            "-q",
            "--silent",
            "--fail",
            "--proto",
            "=https",
            "--max-time",
            "12",
            "--connect-timeout",
            "5",
            "--max-filesize",
            &MAX_MANIFEST.to_string(),
            "--user-agent",
            "BibleDesk-Release-Check",
            "--write-out",
            "%{http_code}",
            "--",
            API,
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    status(
        output.stdout.strip_suffix(b"200")?,
        env!("BIBLEDESK_PRODUCT_VERSION"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn stable_windows_listing_only() {
        let mut listing = json!({
            "tag_name":"v1.0.10","draft":false,"prerelease":false,
            "html_url":format!("{RELEASES}/tag/v1.0.10"),
            "assets":[{"name":"BibleDesk-1.0.10-Windows-x64-Setup.exe","state":"uploaded","size":12,
            "browser_download_url":format!("{RELEASES}/download/v1.0.10/BibleDesk-1.0.10-Windows-x64-Setup.exe")}]
        });
        let bytes = listing.to_string();
        assert!(status(bytes.as_bytes(), "1.0.9")
            .unwrap()
            .contains("is available"));
        assert!(status(bytes.as_bytes(), "1.0.10")
            .unwrap()
            .contains("matches"));
        assert!(status(bytes.as_bytes(), "1.1.0")
            .unwrap()
            .contains("No downgrade"));
        for (pointer, value) in [
            ("/draft", json!(true)),
            ("/prerelease", json!(true)),
            ("/tag_name", json!("v1.0.10-beta.1")),
            ("/html_url", json!("https://example.invalid")),
            ("/assets/0/size", json!(0)),
            (
                "/assets/0/browser_download_url",
                json!("https://example.invalid"),
            ),
            ("/assets/0/state", json!("new")),
            ("/assets", json!([])),
        ] {
            let mut bad = listing.clone();
            *bad.pointer_mut(pointer).unwrap() = value;
            assert!(
                status(bad.to_string().as_bytes(), "1.0.0").is_none(),
                "{pointer}"
            );
        }
        let asset = listing["assets"][0].clone();
        listing["assets"].as_array_mut().unwrap().push(asset);
        assert!(status(listing.to_string().as_bytes(), "1.0.0").is_none());
        assert!(status(b"{", "1.0.0").is_none());
        assert!(status(bytes.as_bytes(), "unknown").is_none());
    }
}
