// The old launcher's trust file stays untouched. Only the editor makes network
// requests. Neither the old Worker address nor a manifest supplies a download URL.
use super::*;
use url::Url;

const REPO: &str = "javiersuweijie/kindle-folio";
const MANIFEST: &str = "manifest.json";

fn endpoint(t: &Trust, api: bool) -> String {
    // Same loopback-only host test harness as the original updater. Never
    // compiled into a Windows, Kindle or Mac release executable.
    #[cfg(any(
        all(windows, test),
        all(target_os = "linux", any(test, not(feature = "kindle")))
    ))]
    if t.origin.starts_with("http://127.0.0.1") {
        return t.origin.clone();
    }
    let _ = t;
    if api {
        "https://api.github.com"
    } else {
        "https://github.com"
    }
    .into()
}

fn allowed_redirect(url: &Url, asset: &str) -> bool {
    if url.scheme() != "https"
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return false;
    }
    match url.host_str() {
        Some("github.com") => url
            .path()
            .strip_prefix(&format!("/{REPO}/releases/download/v"))
            .and_then(|s| s.split_once('/'))
            .is_some_and(|(version, name)| build(version).is_some() && name == asset),
        Some(
            "release-assets.githubusercontent.com"
            | "objects.githubusercontent.com"
            | "github-releases.githubusercontent.com",
        ) => true,
        _ => false,
    }
}

fn get(t: &Trust, path: &str, asset: &str) -> R<ureq::Response> {
    let api = asset.is_empty();
    let base = endpoint(t, api);
    let mut url = Url::parse(&format!("{base}{path}"))?;
    let client = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(8))
        .redirects(0)
        .build();
    let timeout = Duration::from_secs(if api || asset == MANIFEST { 15 } else { 150 });
    let start = Instant::now();
    for _ in 0..=4 {
        let remaining = timeout
            .checked_sub(start.elapsed())
            .ok_or("Update request timed out")?;
        let res = client
            .get(url.as_str())
            .timeout(remaining)
            .set("User-Agent", concat!("Folio/", env!("CARGO_PKG_VERSION")))
            .set("Accept-Encoding", "identity")
            .call()
            .map_err(|e| match e {
                ureq::Error::Status(404, _) => "Release or file unavailable on GitHub",
                ureq::Error::Status(403 | 429, _) => "GitHub limited requests · try again later",
                _ => "GitHub unavailable · check Wi-Fi and clock",
            })?;
        match res.status() {
            200 => return Ok(res),
            301 | 302 | 303 | 307 | 308 if !api => {
                let next = url.join(res.header("Location").ok_or("Missing release redirect")?)?;
                if !allowed_redirect(&next, asset)
                    && !(base.starts_with("http://")
                        && next.origin() == url.origin()
                        && next.username().is_empty()
                        && next.password().is_none())
                {
                    return Err("Unexpected release redirect".into());
                }
                url = next;
            }
            _ => return Err("Unexpected GitHub response".into()),
        }
    }
    Err("Too many release redirects".into())
}

fn json<T: serde::de::DeserializeOwned>(res: ureq::Response, limit: u64) -> R<T> {
    let mut data = Vec::new();
    res.into_reader().take(limit + 1).read_to_end(&mut data)?;
    if data.len() as u64 > limit {
        return Err("Oversized release metadata".into());
    }
    Ok(serde_json::from_slice(&data)?)
}

#[derive(Deserialize)]
struct Tag {
    tag_name: String,
    prerelease: bool,
    draft: bool,
}

fn beta_version(t: &Trust) -> R<String> {
    // GitHub's /latest excludes pre-releases. Only beta users need the API.
    let path = format!("/repos/{REPO}/releases?per_page=30");
    let tags: Vec<Tag> = json(get(t, &path, "")?, 1024 * 1024)?;
    tags.into_iter()
        .filter(|tag| tag.prerelease && !tag.draft)
        .filter_map(|tag| {
            let v = tag.tag_name.strip_prefix('v')?;
            let n = build(v)?;
            v.contains("-beta.").then(|| (n, v.to_owned()))
        })
        .max_by_key(|(n, _)| *n)
        .map(|(_, v)| v)
        .ok_or_else(|| "No recent beta release · try Stable".into())
}

#[derive(Deserialize)]
struct Manifest {
    targets: std::collections::HashMap<String, Envelope>,
}

pub(super) fn latest(t: &Trust, beta: bool) -> R<(Envelope, Option<String>)> {
    let tag = beta.then(|| beta_version(t)).transpose()?;
    let prefix = match &tag {
        Some(v) => format!("download/v{v}"),
        None => "latest/download".to_owned(),
    };
    let path = format!("/{REPO}/releases/{prefix}/{MANIFEST}");
    let mut m: Manifest = json(get(t, &path, MANIFEST)?, 16384)?;
    let env = m.targets.remove(target()).ok_or(if runtime_updates() {
        "This release has no signed Kindle runtime"
    } else {
        "Missing editor for this device"
    })?;
    Ok((env, tag))
}

pub(super) fn download(t: &Trust, version: &str) -> R<ureq::Response> {
    // version has already passed signature, compatibility and build() checks.
    let asset = if cfg!(windows) {
        "Folio-Windows-x64.exe".to_owned()
    } else {
        format!("folio-{PLATFORM}")
    };
    let path = format!("/{REPO}/releases/download/v{version}/{asset}");
    get(t, &path, &asset)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn github_redirects() {
        for url in [
            "https://github.com/javiersuweijie/kindle-folio/releases/download/v1.2.3/manifest.json",
            "https://release-assets.githubusercontent.com/github-production-release-asset/abc?foo=bar",
        ] {
            assert!(allowed_redirect(&Url::parse(url).unwrap(), MANIFEST));
        }
        for url in [
            "https://github.com/other/project/releases/download/v1.2.3/manifest.json",
            "https://github.com/javiersuweijie/kindle-folio/releases/download/v1.2.3/other",
            "http://objects.githubusercontent.com/file",
            "https://objects.githubusercontent.com:444/file",
            "https://objects.githubusercontent.com.example.org/file",
            "https://user@release-assets.githubusercontent.com/file",
            "https://example.org/file",
            "http://127.0.0.1/file",
        ] {
            assert!(!allowed_redirect(&Url::parse(url).unwrap(), MANIFEST));
        }
    }
}
