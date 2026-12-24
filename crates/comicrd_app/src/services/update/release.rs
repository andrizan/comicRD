//! The newest release, as GitHub describes it.

use std::time::Duration;

use serde_json::Value;

use crate::platform::install;

const LATEST: &str = "https://api.github.com/repos/andrizan/comicRD/releases/latest";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    pub notes: String,
    /// The release's page.
    pub page: String,
    /// What a copy that cannot update itself downloads: the file for this
    /// system, or the page where the release has none.
    pub package_url: String,
    pub installer_url: String,
    pub installer_name: String,
    pub installer_size: u64,
    /// SHA-256 of the installer in lower-case hex. `None` when GitHub
    /// publishes none: then the app does not install it by itself.
    pub sha256: Option<String>,
}

/// Asks GitHub. `None` when there is nothing newer than `current`.
pub fn check(current: &str) -> Result<Option<Release>, String> {
    let answer = ask(LATEST, super::CHECK_LIMIT)?;
    Ok(newer_release(&answer, current, install::package_suffix()))
}

/// Fetches a JSON document, in `limit` or not at all.
fn ask(url: &str, limit: Duration) -> Result<Value, String> {
    let text = super::client(limit)
        .timeout_global(Some(limit))
        .build()
        .new_agent()
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .call()
        .and_then(|mut response| response.body_mut().read_to_string())
        .map_err(|error| error.to_string())?;
    serde_json::from_str(&text).map_err(|error| error.to_string())
}

/// The release in GitHub's answer, if it has a Windows installer and is newer
/// than `current`. The name of this system's file ends in `package`.
fn newer_release(answer: &Value, current: &str, package: Option<&str>) -> Option<Release> {
    let text = |value: &Value, key: &str| value[key].as_str().unwrap_or_default().to_string();
    let tag = text(answer, "tag_name");
    let version = tag.strip_prefix('v').unwrap_or(&tag).to_string();
    let assets = answer["assets"].as_array()?;
    let installer = assets.iter().find(|asset| {
        let name = asset["name"].as_str().unwrap_or_default();
        name.ends_with(".exe") && name.contains("setup")
    })?;
    if version.is_empty() || !is_newer(&version, current) {
        return None;
    }
    let page = text(answer, "html_url");
    let package_url = package.and_then(|suffix| {
        let named = |asset: &&Value| {
            let name = asset["name"].as_str();
            name.is_some_and(|name| name.ends_with(suffix))
        };
        let url = &assets.iter().find(named)?["browser_download_url"];
        url.as_str().map(str::to_string)
    });
    Some(Release {
        version,
        notes: text(answer, "body"),
        package_url: package_url.unwrap_or_else(|| page.clone()),
        page,
        installer_url: installer["browser_download_url"].as_str()?.to_string(),
        installer_name: text(installer, "name"),
        installer_size: installer["size"].as_u64().unwrap_or_default(),
        sha256: sha256_of(&text(installer, "digest")),
    })
}

/// The digest GitHub gives as `sha256:<hex>`.
fn sha256_of(digest: &str) -> Option<String> {
    let hex = digest.strip_prefix("sha256:")?.to_ascii_lowercase();
    (hex.len() == 64 && hex.bytes().all(|byte| byte.is_ascii_hexdigit())).then_some(hex)
}

/// Compares versions number by number. What is missing counts as 0, so `2.9` is
/// newer than `2.8.3`. A version with a suffix comes before the one without:
/// whoever tries `3.0.0-beta.1` is told about `3.0.0`.
fn is_newer(latest: &str, current: &str) -> bool {
    let rank = |version: &str| {
        let end = version
            .find(|c: char| !c.is_ascii_digit() && c != '.')
            .unwrap_or(version.len());
        let (numbers, suffix) = version.split_at(end);
        let mut numbers: Vec<u64> = numbers
            .split('.')
            .map(|part| part.parse().unwrap_or_default())
            .collect();
        numbers.resize(numbers.len().max(4), 0);
        (numbers, suffix.is_empty())
    };
    rank(latest) > rank(current)
}

#[cfg(test)]
mod tests {
    use std::{
        net::TcpListener,
        time::{Duration, Instant},
    };

    use serde_json::{Value, json};

    use super::{ask, is_newer, newer_release};

    /// A line that is up but dead: the connection stands and nothing comes.
    #[test]
    fn a_server_that_never_answers_is_given_up_on() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let started = Instant::now();
        assert!(ask(&url, Duration::from_millis(300)).is_err());
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    /// No network at all: no such host, or nobody at the address.
    #[test]
    fn a_server_that_is_not_there_is_an_error_at_once() {
        let started = Instant::now();
        for url in ["http://127.0.0.1:1/", "http://comicrd.invalid/"] {
            assert!(ask(url, Duration::from_secs(2)).is_err(), "{url}");
        }
        assert!(started.elapsed() < Duration::from_secs(8));
    }

    fn answer(tag: &str, digest: &str) -> Value {
        json!({
            "tag_name": tag,
            "body": "Notes",
            "html_url": "https://github.com/andrizan/comicRD/releases/tag/v9",
            "assets": [
                {"name": "comicrd-9-linux-x86_64.tar.gz", "browser_download_url": "https://x/l"},
                {
                    "name": "comicrd-9-windows-x86_64-setup.exe",
                    "browser_download_url": "https://x/w",
                    "size": 42,
                    "digest": digest,
                },
            ],
        })
    }

    #[test]
    fn versions_compare_by_number() {
        assert!(is_newer("2.10.0", "2.9.9"));
        assert!(is_newer("2.9", "2.8.3"));
        assert!(is_newer("3.0.0.1", "3.0.0"));
        assert!(!is_newer("3.0.0", "3.0.0"));
        assert!(!is_newer("2.8.3-beta", "2.8.3"));
        assert!(!is_newer("2.11.1", "3.0.0-dev"));
        assert!(!is_newer("nonsense", "1.0"));
    }

    /// The numbers in a suffix are not part of the version: `3.0.0-beta.1` once
    /// counted as 3.0.0.1, and its users were never told about 3.0.0.
    #[test]
    fn a_trial_version_comes_before_the_release_it_leads_to() {
        assert!(is_newer("3.0.0", "3.0.0-beta.1"));
        assert!(is_newer("3.0.0", "3.0.0-dev"));
        assert!(is_newer("3.0.1", "3.0.0-beta.1"));
        assert!(!is_newer("2.11.1", "3.0.0-beta.1"));
    }

    #[test]
    fn a_newer_release_is_read_with_its_checksum() {
        let hex = "AB".repeat(32);
        let release = newer_release(&answer("v9.0.0", &format!("sha256:{hex}")), "3.0.0", None)
            .expect("a release");
        assert_eq!(release.version, "9.0.0");
        assert_eq!(release.installer_url, "https://x/w");
        assert_eq!(release.installer_size, 42);
        assert_eq!(release.sha256, Some(hex.to_lowercase()));
    }

    #[test]
    fn the_file_for_this_system_is_offered_or_else_the_page() {
        let offered = |suffix| {
            newer_release(&answer("v9.0.0", ""), "3.0.0", suffix)
                .expect("a release")
                .package_url
        };
        assert_eq!(offered(Some("-linux-x86_64.tar.gz")), "https://x/l");
        let page = "https://github.com/andrizan/comicRD/releases/tag/v9";
        assert_eq!(offered(Some("-macos.zip")), page);
        assert_eq!(offered(None), page);
    }

    #[test]
    fn a_checksum_that_is_none_is_not_trusted() {
        for digest in [
            "",
            "md5:00",
            "sha256:1234",
            &format!("sha256:{}", "zz".repeat(32)),
        ] {
            let release = newer_release(&answer("v9.0.0", digest), "3.0.0", None).unwrap();
            assert_eq!(release.sha256, None, "{digest}");
        }
    }

    #[test]
    fn nothing_newer_no_installer_or_no_answer_is_no_release() {
        assert_eq!(newer_release(&answer("v3.0.0", ""), "3.0.0", None), None);
        assert_eq!(newer_release(&answer("", ""), "3.0.0", None), None);
        let mut without = answer("v9.0.0", "");
        without["assets"] = json!([{"name": "comicrd-9-linux-x86_64.tar.gz"}]);
        assert_eq!(newer_release(&without, "3.0.0", None), None);
        assert_eq!(
            newer_release(&json!({"message": "rate limit"}), "3.0.0", None),
            None
        );
    }
}
