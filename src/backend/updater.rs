use std::time::Duration;

use serde::Deserialize;

use crate::config;
use crate::i18n::{Language, StatusMessage};
use crate::logger;

/// GitHub repository slug used for Releases self-update checks.
pub const REPO_SLUG: &str = "OutLaid/FastWU";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub tag_name: String,
    pub html_url: String,
    pub is_newer: bool,
}

#[derive(Debug, Deserialize)]
struct GitHubLatestRelease {
    tag_name: String,
    html_url: String,
}

pub fn is_placeholder_repo() -> bool {
    REPO_SLUG.contains("<OWNER>")
}

/// Parses a semantic version tag like `"v0.1.0"`, `"0.2"`, or `"v1.2.3-beta.1"`
/// into `(major, minor, patch)`.
pub fn parse_semver_tuple(version: &str) -> Option<(u64, u64, u64)> {
    let trimmed = version.trim();
    let stripped = trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed);

    // Strip any `-prerelease` or `+build` metadata before splitting numeric segments.
    let core = stripped
        .split(['-', '+'])
        .next()
        .map(str::trim)
        .filter(|s| !s.is_empty())?;

    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next()?.parse::<u64>().ok()?;
    let patch = match parts.next() {
        Some(p) => p.parse::<u64>().ok()?,
        None => 0,
    };
    if parts.next().is_some() {
        return None;
    }

    Some((major, minor, patch))
}

fn parse_prerelease_part(version: &str) -> Option<&str> {
    let trimmed = version.trim();
    let stripped = trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed);
    let without_build = stripped.split('+').next()?.trim();
    let (_, pre) = without_build.split_once('-')?;
    let pre = pre.trim();
    if pre.is_empty() {
        None
    } else {
        Some(pre)
    }
}

fn compare_prerelease(cur: Option<&str>, cand: Option<&str>) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    match (cur, cand) {
        (None, None) => Ordering::Equal,
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (Some(a), Some(b)) => {
            let mut a_parts = a.split('.');
            let mut b_parts = b.split('.');
            loop {
                match (a_parts.next(), b_parts.next()) {
                    (None, None) => return Ordering::Equal,
                    (None, Some(_)) => return Ordering::Less,
                    (Some(_), None) => return Ordering::Greater,
                    (Some(ap), Some(bp)) => {
                        let ord = match (ap.parse::<u64>(), bp.parse::<u64>()) {
                            (Ok(an), Ok(bn)) => an.cmp(&bn),
                            (Ok(_), Err(_)) => Ordering::Less,
                            (Err(_), Ok(_)) => Ordering::Greater,
                            (Err(_), Err(_)) => ap.cmp(bp),
                        };
                        if ord != Ordering::Equal {
                            return ord;
                        }
                    }
                }
            }
        }
    }
}

pub fn is_newer_version(current: &str, candidate: &str) -> bool {
    match (parse_semver_tuple(current), parse_semver_tuple(candidate)) {
        (Some(cur), Some(cand)) => {
            if cand != cur {
                cand > cur
            } else {
                compare_prerelease(
                    parse_prerelease_part(current),
                    parse_prerelease_part(candidate),
                ) == std::cmp::Ordering::Less
            }
        }
        _ => false,
    }
}

fn build_updater_client(proxy_url: &str) -> Result<reqwest::Client, String> {
    let mut builder = reqwest::Client::builder()
        .timeout(Duration::from_secs(12))
        .user_agent(format!("FastWU/{CURRENT_VERSION}"));

    let trimmed_proxy = proxy_url.trim();
    if !trimmed_proxy.is_empty() {
        let safe_proxy = config::sanitize_url(trimmed_proxy);
        logger::info(&format!("Self-update check using proxy: {safe_proxy}"));
        let proxy = reqwest::Proxy::all(trimmed_proxy)
            .map_err(|err| format!("Invalid proxy URL ({safe_proxy}): {err}"))?;
        builder = builder.proxy(proxy);
    }

    builder
        .build()
        .map_err(|err| format!("Failed to construct HTTP client: {err}"))
}

/// Queries the GitHub Releases `latest` endpoint for newer versions of FastWU.
pub async fn check_latest_release(proxy_url: &str) -> Result<ReleaseInfo, StatusMessage> {
    if is_placeholder_repo() {
        return Err(StatusMessage::SelfUpdateNotConfigured);
    }

    let client = build_updater_client(proxy_url).map_err(StatusMessage::Raw)?;
    let url = format!("https://api.github.com/repos/{REPO_SLUG}/releases/latest");

    let response = client
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|err| StatusMessage::Raw(format!("Failed to reach GitHub Releases API: {err}")))?;

    let status = response.status();
    if !status.is_success() {
        return Err(StatusMessage::Raw(format!(
            "GitHub Releases API returned HTTP {status}."
        )));
    }

    let payload: GitHubLatestRelease = response
        .json()
        .await
        .map_err(|err| StatusMessage::Raw(format!("Failed to parse GitHub release metadata: {err}")))?;

    let tag_name = payload.tag_name.trim().to_string();
    if tag_name.is_empty() {
        return Err(StatusMessage::Raw(
            "GitHub release metadata did not include a tag_name.".to_string(),
        ));
    }

    let html_url = if payload.html_url.trim().is_empty() {
        format!("https://github.com/{REPO_SLUG}/releases/latest")
    } else {
        payload.html_url.trim().to_string()
    };

    let is_newer = is_newer_version(CURRENT_VERSION, &tag_name);
    Ok(ReleaseInfo {
        tag_name,
        html_url,
        is_newer,
    })
}

#[allow(dead_code)]
fn _updater_log_helper(msg: &StatusMessage) -> String {
    msg.format(Language::En)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repo_slug_points_to_outlaid_fastwu() {
        assert_eq!(REPO_SLUG, "OutLaid/FastWU");
        assert!(!is_placeholder_repo());
    }

    #[test]
    fn semver_parsing_handles_prefixes_and_prereleases() {
        assert_eq!(parse_semver_tuple("v0.2.0"), Some((0, 2, 0)));
        assert_eq!(parse_semver_tuple("0.1.0"), Some((0, 1, 0)));
        assert_eq!(parse_semver_tuple("V1.2"), Some((1, 2, 0)));
        assert_eq!(parse_semver_tuple("v1.2.3-beta.1+build5"), Some((1, 2, 3)));
        assert_eq!(parse_semver_tuple("invalid"), None);
        assert_eq!(parse_semver_tuple("1.2.3.4"), None);
        assert_eq!(parse_semver_tuple(""), None);
    }

    #[test]
    fn version_comparison_detects_newer_releases() {
        assert!(is_newer_version("0.1.0", "v0.2.0"));
        assert!(is_newer_version("0.1.0", "v0.1.1"));
        assert!(is_newer_version("0.1.0", "1.0.0"));
        assert!(is_newer_version("0.1.0-beta.1", "v0.1.0"));
        assert!(is_newer_version("0.1.0-beta.1", "v0.1.0-beta.2"));
        assert!(!is_newer_version("0.1.0-beta.1", "v0.1.0-beta.1"));
        assert!(!is_newer_version("0.1.0", "v0.1.0-beta.2"));
        assert!(!is_newer_version("0.1.0", "v0.1.0"));
        assert!(!is_newer_version("0.2.0", "v0.1.9"));
        assert!(!is_newer_version("0.1.0", "not-a-version"));
    }
}
