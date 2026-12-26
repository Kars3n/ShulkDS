//! Public CavernDS release feed and verified, cancellable APK downloads.
//! No account token, game data or device identifier is sent to GitHub.
use super::{
    REPOSITORIES, Update, channel_for_package, newer, newest, package_in, process_abi,
    sha256_from_sums, version_numbers,
};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    time::Duration,
};

const MAX_APK_BYTES: u64 = 512 * 1024 * 1024;
const DAMAGED: &str = "The update is incomplete or its checksum differs. Please try again.";
const MISSING_HASH: &str =
    "This release has no valid SHA-256 checksum. Please wait for a verified build.";

#[derive(Debug, PartialEq)]
pub enum Check {
    NoBuild,
    Current,
    Available(Update),
}

pub fn edition(prefix: &str) -> &'static str {
    match prefix {
        "cavernds-dev" => "CavernDS Dev",
        "cavernds-preview" => "CavernDS Preview",
        _ => "CavernDS",
    }
}

/// A newer unrelated release (or the native mod catalog) must not hide this APK.
fn select(
    feed: &serde_json::Value,
    current: &str,
    abi: &str,
    prefix: &str,
) -> Result<Check, String> {
    version_numbers(current).ok_or("The installed app version is missing or invalid.")?;
    let rows = feed
        .as_array()
        .ok_or("GitHub returned an invalid release list.")?;
    let matching = rows
        .iter()
        .filter(|r| r["draft"] != true && (prefix != "cavernds" || r["prerelease"] != true))
        .filter_map(|r| package_in(r, abi, prefix));
    let Some(release) = newest(matching) else {
        return Ok(Check::NoBuild);
    };
    if !newer(&release.version, current) {
        return Ok(Check::Current);
    }
    if !valid_apk(&release) || !(1..=MAX_APK_BYTES).contains(&release.size) {
        return Err("The update's file address or size is invalid.".into());
    }
    Ok(Check::Available(release))
}

fn valid_asset(url: &str, name: &str) -> bool {
    let prefix = format!("https://github.com/{}/releases/download/", REPOSITORIES[0]);
    url.strip_prefix(&prefix)
        .and_then(|tail| tail.split_once('/'))
        .is_some_and(|(tag, file)| {
            !tag.is_empty()
                && tag != "."
                && tag != ".."
                && tag
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
                && file == name
        })
}

fn valid_apk(release: &Update) -> bool {
    valid_asset(&release.url, &release.name)
        && release.url.rsplit('/').nth(1).is_some_and(|tag| {
            let tag = tag.strip_prefix("cavernds-").unwrap_or(tag);
            tag.strip_prefix('v').unwrap_or(tag) == release.version
        })
}

fn request(url: &str, version: &str, download: bool) -> Result<ureq::Response, String> {
    let mut agent = ureq::AgentBuilder::new()
        .redirects(0)
        .timeout_connect(Duration::from_secs(12))
        .timeout_read(Duration::from_secs(25));
    if !download {
        agent = agent.timeout(Duration::from_secs(18));
    }
    let agent = agent.build();
    let mut address = url.to_owned();
    for _ in 0..5 {
        let reply = agent
            .get(&address)
            .set("User-Agent", &format!("CavernDS/{version}"))
            .set(
                "Accept",
                if download {
                    "application/octet-stream"
                } else {
                    "application/vnd.github+json"
                },
            )
            .call()
            .map_err(|e| match e {
                ureq::Error::Status(403 | 429, _) => {
                    "GitHub is busy or has limited requests. Try again later.".to_owned()
                }
                ureq::Error::Status(code, _) => {
                    format!("GitHub returned HTTP {code}. Please try again later.")
                }
                _ => "Could not reach GitHub. Check your connection and try again.".to_owned(),
            })?;
        match reply.status() {
            200 => return Ok(reply),
            301 | 302 | 303 | 307 | 308 if download => {
                let next = reply
                    .header("Location")
                    .ok_or("Missing download location.")?;
                if ![
                    "https://release-assets.githubusercontent.com/",
                    "https://objects.githubusercontent.com/",
                    "https://github-releases.githubusercontent.com/",
                ]
                .iter()
                .any(|prefix| next.starts_with(prefix))
                {
                    return Err("GitHub redirected to an unexpected download location.".into());
                }
                address = next.to_owned();
            }
            _ => return Err("Unexpected response while checking GitHub.".into()),
        }
    }
    Err("Too many download redirects.".into())
}

fn read_text(reply: ureq::Response, limit: u64) -> Result<String, String> {
    let mut text = String::new();
    reply
        .into_reader()
        .take(limit + 1)
        .read_to_string(&mut text)
        .map_err(|_| "Unable to read the update information.")?;
    if text.len() as u64 > limit {
        return Err("Update information too large.".into());
    }
    Ok(text)
}

fn checksum(
    release: &Update,
    fetch: impl FnOnce(&str) -> Result<String, String>,
) -> Result<String, String> {
    if let Some(hex) = &release.sha256 {
        return if hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            Ok(hex.to_ascii_lowercase())
        } else {
            Err(MISSING_HASH.into())
        };
    }
    let url = release
        .sums_url
        .as_deref()
        .filter(|url| {
            ["SHA256SUMS.txt", "SHA256SUMS"]
                .iter()
                .any(|name| valid_asset(url, name))
                && url.rsplit_once('/').map(|v| v.0) == release.url.rsplit_once('/').map(|v| v.0)
        })
        .ok_or(MISSING_HASH)?;
    let bytes = sha256_from_sums(&fetch(url)?, &release.name).ok_or(MISSING_HASH)?;
    Ok(bytes.iter().map(|n| format!("{n:02x}")).collect())
}

pub fn check(current: &str, package: &str) -> Result<Check, String> {
    if !matches!(
        package,
        "dev.kars3n.cavernds" | "dev.kars3n.cavernds.dev" | "dev.kars3n.cavernds.preview"
    ) {
        return Err("No update channel for this app.".into());
    }
    version_numbers(current).ok_or("The installed app version is missing or invalid.")?;
    let (_, prefix, _) = channel_for_package(Some(package));
    let url = format!(
        "https://api.github.com/repos/{}/releases?per_page=100",
        REPOSITORIES[0]
    );
    let data = read_text(request(&url, current, false)?, 8 * 1024 * 1024)?;
    let feed =
        serde_json::from_str(&data).map_err(|_| "GitHub returned invalid update information.")?;
    let mut result = select(&feed, current, process_abi(), prefix)?;
    if let Check::Available(release) = &mut result {
        release.sha256 = Some(checksum(release, |url| {
            read_text(request(url, current, true)?, 128 * 1024)
        })?);
    }
    Ok(result)
}

pub fn download(
    release: &Update,
    dir: &Path,
    cancel: &AtomicBool,
    progress: impl FnMut(u64),
) -> Result<String, String> {
    if !valid_apk(release) {
        return Err("Invalid update location.".into());
    }
    let reply = request(&release.url, &release.version, true)?;
    if let Some(size) = reply
        .header("Content-Length")
        .and_then(|s| s.parse::<u64>().ok())
        && size != release.size
    {
        return Err(DAMAGED.into());
    }
    save_verified(release, dir, reply.into_reader(), cancel, progress)
}

fn save_verified(
    release: &Update,
    dir: &Path,
    mut input: impl Read,
    cancel: &AtomicBool,
    mut progress: impl FnMut(u64),
) -> Result<String, String> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    if !release.name.ends_with(".apk")
        || !release
            .name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
        || !(1..=MAX_APK_BYTES).contains(&release.size)
    {
        return Err("Invalid update file.".into());
    }
    let expected = release.sha256.as_deref().ok_or(MISSING_HASH)?;
    fs::create_dir_all(dir).map_err(|_| "Could not create the update directory.")?;
    // An old cancelled download may still be waiting for a network read when a retry starts.
    let attempt = NEXT.fetch_add(1, Ordering::Relaxed);
    let name = format!("{attempt}-{}", release.name);
    let part = dir.join(format!("{name}.part"));
    let mut file = fs::File::create_new(&part)
        .map_err(|_| "Could not start the download. Check your free space.")?;
    let result = (|| {
        let mut hasher = Sha256::new();
        let mut buf = vec![0; 128 * 1024];
        let mut done = 0;
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err("Cancelled.".into());
            }
            let n = input
                .read(&mut buf)
                .map_err(|_| "The download was interrupted. Please retry.")?;
            if n == 0 {
                break;
            }
            done += n as u64;
            if done > release.size {
                return Err(DAMAGED.into());
            }
            file.write_all(&buf[..n])
                .map_err(|_| "Cannot save the update. Check your free space.")?;
            hasher.update(&buf[..n]);
            progress(done);
        }
        if done != release.size || format!("{:x}", hasher.finalize()) != expected {
            return Err(DAMAGED.into());
        }
        file.sync_all()
            .map_err(|_| "Could not finish saving the update.")?;
        drop(file);
        if cancel.load(Ordering::Relaxed) {
            return Err("Cancelled.".into());
        }
        fs::rename(&part, dir.join(&name)).map_err(|_| "Could not finalize the update.")?;
        Ok(name)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&part);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    const ABI: &str = "arm64-v8a";
    const STABLE: &str = "cavernds";
    const DEV: &str = "cavernds-dev";

    fn fixture(version: &str, prefix: &str, abi: &str, bytes: &[u8]) -> Value {
        let file = format!("{prefix}-{version}-{abi}.apk");
        let path = format!("https://github.com/Kars3n/ShulkDS/releases/download/v{version}");
        json!({
            "tag_name": format!("v{version}"), "draft": false, "prerelease": false,
            "assets": [{
                "name": file, "browser_download_url": format!("{path}/{file}"),
                "size": bytes.len(), "digest": format!("sha256:{:x}", Sha256::digest(bytes)),
            }, {
                "name": "SHA256SUMS.txt", "browser_download_url": format!("{path}/SHA256SUMS.txt")
            }]
        })
    }

    #[test]
    fn no_published_build_is_distinct_from_up_to_date() {
        let check = |feed| select(&feed, "1.1.2", ABI, STABLE);
        assert_eq!(check(json!([])), Ok(Check::NoBuild));
        assert_eq!(
            check(json!([{"tag_name":"native-builds"}])),
            Ok(Check::NoBuild)
        );
        assert_eq!(
            check(json!([fixture("1.1.2", STABLE, ABI, b"a")])),
            Ok(Check::Current)
        );
        assert_eq!(
            check(json!([fixture("1.0.0", STABLE, ABI, b"a")])),
            Ok(Check::Current)
        );
        assert!(check(json!({"message":"server error"})).is_err());
        assert!(super::check("1.0.1", "org.example").is_err());
        assert!(super::check("unknown", "dev.kars3n.cavernds").is_err());
    }

    #[test]
    fn respects_package_abi_and_publication_status_across_the_feed() {
        let mut pre = fixture("2.0.0", STABLE, ABI, b"pre");
        pre["prerelease"] = json!(true);
        let mut draft = fixture("3.0.0", STABLE, ABI, b"draft");
        draft["draft"] = json!(true);
        let mut dev_pre = fixture("1.2.0", DEV, ABI, b"dev");
        dev_pre["prerelease"] = json!(true);
        let feed = json!([
            {"tag_name":"native-builds"}, pre, draft, dev_pre,
            fixture("9.0.0",STABLE,"x86",b"x"),
            fixture("1.1.10",STABLE,ABI,b"ten"),
            fixture("1.1.9",STABLE,ABI,b"nine"),
            fixture("9.0.1-beta",STABLE,ABI,b"bad")
        ]);
        for (channel, expected) in [(STABLE, "1.1.10"), (DEV, "1.2.0")] {
            let Check::Available(update) = select(&feed, "1.1.2", ABI, channel).unwrap() else {
                panic!()
            };
            assert_eq!(update.version, expected);
            assert_eq!(update.name, format!("{channel}-{expected}-{ABI}.apk"));
        }
        assert_eq!(
            select(&feed, "1.1.2", ABI, "cavernds-preview"),
            Ok(Check::NoBuild)
        );
    }

    #[test]
    fn only_matching_fork_assets_and_trusted_checksums_are_accepted() {
        let mut row = fixture("1.2.0", DEV, ABI, b"apk");
        let mut update = package_in(&row, ABI, DEV).unwrap();
        let digest = checksum(&update, |_| panic!()).unwrap();
        update.sha256 = Some("ab".into());
        assert!(checksum(&update, |_| panic!()).is_err());
        update.sha256 = None;
        let file = update.name.clone();
        assert_eq!(
            checksum(&update, |_| Ok(format!("{digest}  {file}\n"))),
            Ok(digest.clone())
        );
        assert!(checksum(&update, |_| Ok(format!("{digest}  other.apk\n"))).is_err());
        assert!(checksum(&update, |_| Ok(format!("{}é  {file}", "c".repeat(63)))).is_err());
        update.sums_url =
            Some("https://github.com/Kars3n/ShulkDS/releases/download/v9.0/SHA256SUMS.txt".into());
        assert!(checksum(&update, |_| panic!()).is_err());
        update.sums_url = None;
        assert!(checksum(&update, |_| panic!()).is_err());
        for url in [
            format!("https://attacker.example/{file}"),
            format!("https://github.com/Kars3n/ShulkDS/releases/download/v9.9.9/{file}"),
            format!("https://github.com/Kars3n/ShulkDS/releases/download/v1.2.0/{file}?x"),
        ] {
            row["assets"][0]["browser_download_url"] = json!(url);
            assert!(select(&json!([row]), "1.1.0", ABI, DEV).is_err());
        }
    }

    #[test]
    fn downloads_are_atomic_cancel_safe_and_bounded() {
        let data = vec![123u8; 250000];
        let row = fixture("1.2.0", DEV, ABI, &data);
        let mut release = package_in(&row, ABI, DEV).unwrap();
        let root = std::env::temp_dir().join(format!(
            "cavernds-apk-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let cancel = AtomicBool::new(false);
        for bytes in [
            &data[..0],
            &data[..100],
            &vec![0; data.len()][..],
            &vec![123; data.len() + 1][..],
        ] {
            assert!(save_verified(&release, &root, bytes, &cancel, |_| {}).is_err());
        }
        assert!(
            save_verified(&release, &root, &data[..], &cancel, |_| cancel
                .store(true, Ordering::Relaxed))
            .is_err()
        );
        assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
        cancel.store(false, Ordering::Relaxed);
        let mut progress = 0;
        let done = save_verified(&release, &root, &data[..], &cancel, |n| progress = n).unwrap();
        assert_eq!(progress, release.size);
        assert_eq!(fs::read(root.join(&done)).unwrap(), data);
        assert_ne!(
            save_verified(&release, &root, &data[..], &cancel, |_| {}).unwrap(),
            done
        );
        release.size = MAX_APK_BYTES + 1;
        assert!(save_verified(&release, &root, &data[..], &cancel, |_| {}).is_err());
        release.size = data.len() as u64;
        release.name = "../other.apk".into();
        assert!(save_verified(&release, &root, &data[..], &cancel, |_| {}).is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
