//! Update feed and the shapes of the settings page's manual check (docs/auto-update.md).
//!
//! Updates come from one or two feeds compiled in from `QT_UPDATE_SERVERS` (comma separated,
//! production first, then an optional test feed). A feed is either
//! - a manifest URL template with `{platform}` (and optionally `{channel}`), e.g. the GitHub
//!   release feed `https://github.com/OWNER/REPO/releases/latest/download/latest-{platform}.json`;
//! - or an update server base URL, which serves the manifest at
//!   `/client-updates/v1/quicktext/<channel>/<macos|windows>/latest.json` (204 when nothing is
//!   published).
//!
//! Either way the answer is a tauri updater v2 manifest. The addresses are fixed at build time; a manifest cannot point
//! the client elsewhere for the next check. Every check reads all of them, and the newest version
//! wins ([`pick_newest`]; the same version on both: production). One server failing does not fail
//! the check. A build without `QT_UPDATE_SERVERS` never contacts an update server.
//!
//! The runtime (download, minisign verification, install) is [`crate::autoupdate`]; the background
//! loop and the manual check in 设置 share it.
use crate::error::CommandError;
use semver::Version;
use serde::Serialize;

/// Product segment of the update paths.
pub const PRODUCT: &str = "quicktext";
/// `QT_UPDATE_SERVERS` as compiled in: e.g.
/// `https://github.com/OWNER/REPO/releases/latest/download/latest-{platform}.json` or
/// `https://updates.example.com,https://test-updates.example.com`.
pub const SERVERS_ENV: Option<&str> = option_env!("QT_UPDATE_SERVERS");
/// At most a production and a test server.
pub const MAX_SERVERS: usize = 2;
/// Frontend event with an [`UpdateProgress`] payload.
pub const PROGRESS_EVENT: &str = "update-download-progress";

/// Which server announced an update.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Production,
    Test,
}

/// The platform segment of the update paths for this build; `None` where nothing is published.
pub fn platform_segment() -> Option<&'static str> {
    if cfg!(target_os = "macos") {
        Some("macos")
    } else if cfg!(windows) {
        Some("windows")
    } else {
        None
    }
}

/// The feeds in `spec` (see [`SERVERS_ENV`]): production first, then test. `None` when `spec`
/// names no feed, more than [`MAX_SERVERS`], or one that is not a plain `https://` URL (no query,
/// fragment or credentials).
pub fn parse_servers(spec: &str) -> Option<Vec<(Source, String)>> {
    let bases: Vec<&str> = spec
        .split(',')
        .map(|b| {
            let b = b.trim();
            if b.contains("{platform}") {
                b
            } else {
                b.trim_end_matches('/')
            }
        })
        .filter(|b| !b.is_empty())
        .collect();
    if bases.is_empty() || bases.len() > MAX_SERVERS {
        return None;
    }
    let plain = |b: &str| {
        b.strip_prefix("https://")
            .is_some_and(|rest| !rest.is_empty() && !rest.contains(['?', '#', '@', ' ']))
    };
    if !bases.iter().all(|b| plain(b)) {
        return None;
    }
    Some(
        bases
            .into_iter()
            .zip([Source::Production, Source::Test])
            .map(|(base, source)| (source, base.to_string()))
            .collect(),
    )
}

/// The manifest addresses of a channel on the servers in `spec`, production first; `None` for an
/// unknown channel or platform, or no usable server.
pub fn manifest_urls_from(
    spec: &str,
    channel: &str,
    platform: &str,
) -> Option<Vec<(Source, String)>> {
    if channel != "stable" || !matches!(platform, "macos" | "windows") {
        return None;
    }
    let servers = parse_servers(spec)?;
    Some(
        servers
            .into_iter()
            .map(|(source, base)| {
                let url = if base.contains("{platform}") {
                    base.replace("{platform}", platform)
                        .replace("{channel}", channel)
                } else {
                    format!("{base}/client-updates/v1/{PRODUCT}/{channel}/{platform}/latest.json")
                };
                (source, url)
            })
            .collect(),
    )
}

/// [`manifest_urls_from`] for the servers compiled into this build.
pub fn manifest_urls(channel: &str, platform: &str) -> Option<Vec<(Source, String)>> {
    manifest_urls_from(SERVERS_ENV?, channel, platform)
}

/// The newest of the servers' answers. `Ok(None)`: no server has a newer version (at least one
/// answered); `Err`: every server failed. On equal versions the earlier answer (production) wins.
pub fn pick_newest<T, E>(
    answers: impl IntoIterator<Item = Result<Option<(Version, T)>, E>>,
) -> Result<Option<(Version, T)>, Vec<E>> {
    let mut errors = Vec::new();
    let mut answered = false;
    let mut best: Option<(Version, T)> = None;
    for answer in answers {
        match answer {
            Err(e) => errors.push(e),
            Ok(found) => {
                answered = true;
                if let Some((version, item)) = found {
                    if best.as_ref().is_none_or(|(b, _)| version > *b) {
                        best = Some((version, item));
                    }
                }
            }
        }
    }
    if answered {
        Ok(best)
    } else {
        Err(errors)
    }
}

/// `CommandError::Update.kind` values.
pub mod kind {
    /// This build has no update channel (local builds) or no platform package.
    pub const DISABLED: &str = "disabled";
    /// Neither server could be read.
    pub const NETWORK: &str = "network";
    /// Download or signature verification failed.
    pub const DOWNLOAD: &str = "download";
    /// A check or download is already running.
    pub const BUSY: &str = "busy";
    /// The version asked for is not the one the last check found.
    pub const STALE: &str = "stale";
    /// Nothing downloaded to install.
    pub const NOT_READY: &str = "not_ready";
    pub const INSTALL: &str = "install";
}

/// The user-facing error; `detail` (English, technical) goes to the log only.
pub fn fail(
    kind: &'static str,
    message: impl Into<String>,
    detail: impl AsRef<str>,
) -> CommandError {
    tracing::warn!(
        event = "update.failed",
        kind,
        detail = detail.as_ref(),
        "update step failed"
    );
    CommandError::Update {
        kind,
        message: message.into(),
    }
}

// ---- the IPC shapes (src/lib/update.ts) ----

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct UpdateInfo {
    pub version: String,
    /// Plain text, as published.
    pub notes: String,
    /// RFC 3339.
    pub pub_date: Option<String>,
    pub source: Source,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct UpdateCheck {
    pub current: String,
    /// The newer version found; `None` when this build is the newest.
    pub latest: Option<UpdateInfo>,
    pub update_available: bool,
    /// `latest` is downloaded and verified: 「重启并更新」 installs it.
    pub ready: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct UpdateProgress {
    pub version: String,
    pub downloaded: u64,
    pub total: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct UpdateDownload {
    /// Downloaded and verified against the embedded public key.
    pub version: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    #[test]
    fn servers_come_from_the_build_and_production_comes_first() {
        let spec = " https://updates.example.com/ , https://test-updates.example.com/api ";
        let urls = manifest_urls_from(spec, "stable", "macos").unwrap();
        assert_eq!(
            urls,
            vec![
                (
                    Source::Production,
                    "https://updates.example.com/client-updates/v1/quicktext/stable/macos/latest.json"
                        .to_string()
                ),
                (
                    Source::Test,
                    "https://test-updates.example.com/api/client-updates/v1/quicktext/stable/macos/latest.json"
                        .to_string()
                ),
            ]
        );
        let only = manifest_urls_from("https://updates.example.com", "stable", "windows").unwrap();
        assert_eq!(only.len(), 1);
        assert!(only[0].1.ends_with("/quicktext/stable/windows/latest.json"));
        assert!(manifest_urls_from(spec, "beta", "macos").is_none());
        assert!(manifest_urls_from(spec, "stable", "linux").is_none());
    }

    #[test]
    fn a_feed_with_platform_is_a_manifest_template() {
        let github = "https://github.com/o/r/releases/latest/download/latest-{platform}.json";
        let urls = manifest_urls_from(github, "stable", "windows").unwrap();
        assert_eq!(
            urls,
            vec![(
                Source::Production,
                "https://github.com/o/r/releases/latest/download/latest-windows.json".to_string()
            )]
        );
        let both = manifest_urls_from(
            "https://a.example/{channel}/{platform}.json,https://test.example",
            "stable",
            "macos",
        )
        .unwrap();
        assert_eq!(both[0].1, "https://a.example/stable/macos.json");
        assert_eq!(
            both[1].1,
            "https://test.example/client-updates/v1/quicktext/stable/macos/latest.json"
        );
    }

    #[test]
    fn unusable_server_lists_disable_updates() {
        for spec in [
            "",
            " , ",
            "http://updates.example.com",
            "updates.example.com",
            "https://",
            "https://a.example,https://b.example,https://c.example",
            "https://updates.example.com/?x=1",
            "https://user:pass@updates.example.com",
        ] {
            assert!(parse_servers(spec).is_none(), "{spec:?}");
        }
    }

    #[test]
    fn the_newest_wins_and_production_wins_a_tie() {
        let picked = pick_newest::<_, ()>([
            Ok(Some((v("0.5.1"), "prod"))),
            Ok(Some((v("0.5.2"), "test"))),
        ]);
        assert_eq!(picked.unwrap().unwrap().1, "test");
        let tie = pick_newest::<_, ()>([
            Ok(Some((v("0.5.2"), "prod"))),
            Ok(Some((v("0.5.2"), "test"))),
        ]);
        assert_eq!(tie.unwrap().unwrap().1, "prod");
        let pre = pick_newest::<_, ()>([
            Ok(Some((v("0.6.0-rc.1"), "prod"))),
            Ok(Some((v("0.6.0"), "test"))),
        ]);
        assert_eq!(pre.unwrap().unwrap().1, "test");
    }

    #[test]
    fn one_server_failing_does_not_fail_the_check() {
        let picked = pick_newest([Err("down"), Ok(Some((v("0.5.1"), "test")))]);
        assert_eq!(picked.unwrap().unwrap().1, "test");
        let none = pick_newest::<&str, _>([Ok(None), Err("down")]);
        assert_eq!(none.unwrap(), None);
        let up_to_date = pick_newest::<&str, ()>([Ok(None), Ok(None)]);
        assert_eq!(up_to_date.unwrap(), None);
        let all_failed = pick_newest::<&str, _>([Err("a"), Err("b")]);
        assert_eq!(all_failed.unwrap_err(), vec!["a", "b"]);
    }

    #[test]
    fn the_ipc_shapes_are_snake_case() {
        let check = UpdateCheck {
            current: "0.5.0".into(),
            latest: Some(UpdateInfo {
                version: "0.5.1".into(),
                notes: "说明".into(),
                pub_date: None,
                source: Source::Test,
            }),
            update_available: true,
            ready: false,
        };
        let json = serde_json::to_value(&check).unwrap();
        assert_eq!(json["latest"]["source"], "test");
        assert_eq!(json["update_available"], true);
        assert_eq!(json["ready"], false);
    }
}
