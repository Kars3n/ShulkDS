//! Android: the prompt when GitHub has a newer CavernDS release than this one (`starling_releases`).
//! Update downloads its APK and hands it to Android's installer, which asks the player (and, the
//! first time, to allow installing from CavernDS) and offers to open the game again once it is in;
//! Tomorrow asks again in a day; No, at the next start.
//!
//! Only a release asks: a debug build is signed with another key (`STARLING_UPDATE_TEST=<version>`
//! overrides that for local testing).
use super::Game;
use super::shulkds_title::ShulkdsUpdateView;
use horizon_client::{
    hud::HudBatch,
    starling_releases::{self as releases, Update as Release},
    ui_theme::{Face, Ui, color},
};
use sha2::{Digest, Sha256};
use std::cell::Cell;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use winit::event::{Touch, TouchPhase};

/// How long Tomorrow keeps the prompt away.
const LATER: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Clone, PartialEq)]
enum Stage {
    Checking,
    Ask,
    Downloading,
    /// The installer was shown; it may be shown again.
    Installing,
    UpToDate(String),
    Failed(String),
}

#[derive(Clone)]
struct DevOverride {
    repositories: Vec<String>,
    token: Option<String>,
    asset_prefix: String,
}

/// What the check and the download threads hand the game.
#[derive(Default)]
struct Shared {
    release: Option<Release>,
    check_done: Option<(u64, String, Result<Option<Release>, String>)>,
    done: u64,
    total: u64,
    /// The APK's name in files/updates/ once downloaded, or why it is not.
    downloaded: Option<Result<String, String>>,
    token: Option<String>,
}

#[derive(Default)]
pub(super) struct UpdateOffer {
    started: bool,
    manual: bool,
    generation: u64,
    stage: Option<Stage>,
    shared: Arc<Mutex<Shared>>,
    cancel: Arc<AtomicBool>,
    /// The buttons as last drawn (UI units), at most three.
    buttons: Cell<[Option<[f32; 4]>; 3]>,
}

fn updates() -> PathBuf {
    horizon_client::logging::private_home().join("updates")
}

/// Written by Tomorrow: the time (Unix seconds) before which the prompt is not made.
fn later() -> PathBuf {
    horizon_client::logging::private_home().join("update-later")
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn apply_dev_override_text(cfg: &mut DevOverride, text: &str) {
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim();
        if val.is_empty() {
            continue;
        }
        match key {
            "repo" => cfg.repositories = vec![val.to_owned()],
            "token" => cfg.token = Some(val.to_owned()),
            "asset_prefix" => cfg.asset_prefix = val.to_owned(),
            _ => {}
        }
    }
}

fn load_dev_override() -> DevOverride {
    let (default_repos, asset_prefix, allow_override) =
        releases::channel_for_package(crate::android::package_id().as_deref());
    let mut cfg = DevOverride {
        repositories: default_repos.iter().map(|s| (*s).to_owned()).collect(),
        token: None,
        asset_prefix: asset_prefix.to_owned(),
    };
    if !allow_override {
        return cfg;
    }
    let candidates = [
        Game::game_dir().join("update-dev.txt"),
        horizon_client::logging::private_home().join("update-dev.txt"),
    ];
    if let Some(path) = candidates.into_iter().find(|p| p.is_file())
        && let Ok(text) = std::fs::read_to_string(&path)
    {
        apply_dev_override_text(&mut cfg, &text);
    }
    cfg
}

fn current_app_version(_dev: &DevOverride) -> Option<String> {
    if let Some(pretend) = std::env::var("STARLING_UPDATE_TEST")
        .ok()
        .filter(|v| !v.is_empty())
    {
        return Some(pretend);
    }
    match crate::android::app_version() {
        Some((version, true)) => Some(version),
        _ => None,
    }
}

/// Fetches a URL with optional GitHub Bearer auth, stripping Authorization before following
/// any cross-origin CDN redirect (e.g. GitHub API asset -> S3 presigned URL).
fn get_response(
    agent: &ureq::Agent,
    url: &str,
    user_agent: &str,
    token: Option<&str>,
    accept: Option<&str>,
) -> Result<ureq::Response, String> {
    let mut req = agent.get(url).set("User-Agent", user_agent);
    if let Some(a) = accept {
        req = req.set("Accept", a);
    }
    if let Some(tok) = token {
        req = req.set("Authorization", &format!("Bearer {tok}"));
    }
    let resp = req.call().map_err(|e| e.to_string())?;
    if matches!(resp.status(), 301 | 302 | 303 | 307 | 308)
        && let Some(loc) = resp.header("Location")
    {
        if !loc.starts_with("https://") {
            return Err("Unsafe redirect while downloading update.".into());
        }
        return ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(15))
            .timeout_read(Duration::from_secs(30))
            .build()
            .get(loc)
            .set("User-Agent", user_agent)
            .call()
            .map_err(|e| e.to_string());
    }
    Ok(resp)
}

/// A repository's latest release, as GitHub's API serves it.
fn latest(url: &str, current: &str, token: Option<&str>) -> Result<serde_json::Value, String> {
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(15))
        .build();
    let ua = format!("CavernDS/{current}");
    let text = get_response(&agent, url, &ua, token, Some("application/vnd.github+json"))?
        .into_string()
        .map_err(|e| e.to_string())?;
    serde_json::from_str(&text).map_err(|e| e.to_string())
}

fn fetch_sums_sha256(
    sums_url: &str,
    asset_name: &str,
    current: &str,
    token: Option<&str>,
) -> Option<String> {
    let agent = ureq::AgentBuilder::new()
        .redirects(if token.is_some() { 0 } else { 5 })
        .timeout(Duration::from_secs(15))
        .build();
    let ua = format!("CavernDS/{current}");
    let accept = if token.is_some() && sums_url.starts_with("https://api.github.com/") {
        Some("application/octet-stream")
    } else {
        None
    };
    let text = get_response(&agent, sums_url, &ua, token, accept)
        .ok()?
        .into_string()
        .ok()?;
    let bytes = releases::sha256_from_sums(&text, asset_name)?;
    Some(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// The newest ShulkDS release on GitHub, when it is newer than `current` and has its APK:
/// every configured repository asked, an error only when none answered.
fn check(current: &str, cfg: &DevOverride) -> Result<Option<Release>, String> {
    let mut found = Vec::new();
    let mut errors = Vec::new();
    let abi = releases::process_abi();
    for repository in &cfg.repositories {
        match latest(
            &releases::latest_url(repository),
            current,
            cfg.token.as_deref(),
        ) {
            Ok(release) => found.extend(releases::update_in_with_prefix(
                &release,
                current,
                abi,
                &cfg.asset_prefix,
            )),
            Err(e) => errors.push(format!("{repository}: {e}")),
        }
    }
    if errors.len() == cfg.repositories.len() {
        return Err(errors.join("; "));
    }
    let mut best = releases::newest(found);
    if let Some(ref mut rel) = best
        && rel.sha256.is_none()
        && let Some(sums_url) = &rel.sums_url
    {
        rel.sha256 = fetch_sums_sha256(sums_url, &rel.name, current, cfg.token.as_deref());
    }
    Ok(best)
}

/// The release's APK into files/updates/, checked; its name there.
fn download(
    release: &Release,
    token: Option<&str>,
    shared: &Mutex<Shared>,
    cancel: &AtomicBool,
) -> Result<String, String> {
    let ok = |n: &str| {
        !n.is_empty()
            && n.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    };
    if !ok(&release.name) || !release.url.starts_with("https://") {
        return Err(format!(
            "the release's APK is named oddly: {}",
            release.name
        ));
    }
    let dir = updates();
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let part = dir.join(format!("{}.part", release.name));

    let use_api_asset = token.is_some() && release.api_asset_url.starts_with("https://");
    let fetch_url = if use_api_asset {
        &release.api_asset_url
    } else {
        &release.url
    };
    // No limit on the whole download (a slow network), only on each wait.
    let agent = ureq::AgentBuilder::new()
        .redirects(if use_api_asset { 0 } else { 5 })
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(30))
        .build();
    let ua = format!("CavernDS/{}", release.version);
    let accept = use_api_asset.then_some("application/octet-stream");
    let response = get_response(&agent, fetch_url, &ua, token, accept)?;
    let total = response
        .header("Content-Length")
        .and_then(|l| l.parse().ok())
        .unwrap_or(release.size);
    shared.lock().unwrap_or_else(PoisonError::into_inner).total = total;
    let mut body = response.into_reader();
    let mut file = std::fs::File::create(&part).map_err(|e| format!("{}: {e}", part.display()))?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 256 * 1024];
    let mut done = 0;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("Cancelled.".into());
        }
        let n = body.read(&mut buffer).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
        file.write_all(&buffer[..n])
            .map_err(|e| format!("{}: {e}", part.display()))?;
        done += n as u64;
        shared.lock().unwrap_or_else(PoisonError::into_inner).done = done;
    }
    file.sync_all().map_err(|e| e.to_string())?;
    let got: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if release.sha256.as_ref().is_some_and(|want| *want != got) || done == 0 {
        let _ = std::fs::remove_file(&part);
        return Err("The download came out damaged. Try again.".into());
    }
    std::fs::rename(&part, dir.join(&release.name)).map_err(|e| e.to_string())?;
    Ok(release.name.clone())
}

/// The UI's scale for a window of `w` x `h` pixels (as `Ui::new`).
fn density(w: f32, h: f32) -> f32 {
    (w / 1040.0).min(h / 700.0).clamp(1.0, 4.0)
}

fn spawn_check_thread(
    shared: Arc<Mutex<Shared>>,
    generation: u64,
    current: String,
    cfg: DevOverride,
) {
    shared.lock().unwrap_or_else(PoisonError::into_inner).token = cfg.token.clone();
    let _ = std::thread::Builder::new()
        .name("update check".into())
        .spawn(move || {
            let result = check(&current, &cfg);
            if let Ok(Some(ref r)) = result {
                log::info!("Horizon: CavernDS {} is out (this is {current})", r.version);
            } else if let Err(ref e) = result {
                log::info!("Horizon: could not look for a newer CavernDS: {e}");
            }
            shared
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .check_done = Some((generation, current, result));
        });
}

impl Game<'_> {
    /// Trigger an immediate update check from Options -> Horizon / ShulkDS.
    pub(super) fn check_updates_now(&mut self) {
        let cfg = load_dev_override();
        let current = current_app_version(&cfg).unwrap_or_else(|| {
            crate::android::app_version()
                .map(|(v, _)| v)
                .unwrap_or_else(|| horizon_core::release::VERSION.to_owned())
        });
        let mut back = 0;
        while self.screen == super::Screen::Options && back < 6 {
            let _ = self.options_key(winit::keyboard::KeyCode::Escape, None);
            back += 1;
        }
        let offer = &mut self.update_offer;
        offer.started = true;
        offer.manual = true;
        offer.generation = offer.generation.wrapping_add(1);
        offer.cancel.store(false, Ordering::Relaxed);
        offer.stage = Some(Stage::Checking);
        let check_gen = offer.generation;
        {
            let mut s = offer.shared.lock().unwrap_or_else(PoisonError::into_inner);
            s.release = None;
            s.check_done = None;
            s.done = 0;
            s.total = 0;
            s.downloaded = None;
        }
        spawn_check_thread(offer.shared.clone(), check_gen, current, cfg);
    }

    /// Once at start (the check, in the background), then the download while it runs.
    pub(super) fn poll_update_offer(&mut self) {
        let auto_enabled = self.settings.extras.shulkds_auto_updates;
        let offer = &mut self.update_offer;
        if !offer.started {
            offer.started = true;
            // An update installed, or one left: the APK goes.
            let _ = std::fs::remove_dir_all(updates());
            if !auto_enabled {
                return;
            }
            let cfg = load_dev_override();
            let Some(current) = current_app_version(&cfg) else {
                return;
            };
            let until = std::fs::read_to_string(later())
                .ok()
                .and_then(|t| t.trim().parse::<u64>().ok());
            if until.is_some_and(|t| now() < t) {
                return;
            }
            offer.generation = offer.generation.wrapping_add(1);
            spawn_check_thread(offer.shared.clone(), offer.generation, current, cfg);
            return;
        }
        let mut shared = offer.shared.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((check_gen, checked_ver, result)) = shared.check_done.take()
            && check_gen == offer.generation
        {
            let was_manual = offer.manual;
            offer.manual = false;
            match result {
                Ok(Some(release)) => {
                    shared.release = Some(release);
                    if !offer.cancel.load(Ordering::Relaxed) {
                        offer.stage = Some(Stage::Ask);
                    }
                }
                Ok(None) => {
                    if was_manual {
                        offer.stage = Some(Stage::UpToDate(checked_ver));
                    }
                }
                Err(e) => {
                    if was_manual {
                        offer.stage = Some(Stage::Failed(e));
                    }
                }
            }
        }
        if offer.stage == Some(Stage::Downloading)
            && let Some(result) = shared.downloaded.take()
        {
            offer.stage = Some(match result {
                Ok(name) if crate::android::install_update(&name) => Stage::Installing,
                Ok(_) => Stage::Failed("Android has no installer that takes the update.".into()),
                Err(e) => Stage::Failed(e),
            });
        }
    }

    /// Over the title (or when triggered manually), and not over the folder offer.
    fn update_offer_shown(&self) -> Option<Stage> {
        if self.files_offer_shown().is_some() {
            return None;
        }
        if self.title.is_none() && !self.update_offer.manual && self.update_offer.stage.is_none() {
            return None;
        }
        if self.title.is_none() && self.screen == super::Screen::Options {
            return None;
        }
        self.update_offer.stage.clone()
    }

    fn release(&self) -> Option<Release> {
        self.update_offer
            .shared
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .release
            .clone()
    }

    fn build_update_strings(
        stage: &Stage,
        release: Option<&Release>,
        done: u64,
        total: u64,
    ) -> ShulkdsUpdateView {
        let mb = |bytes: u64| format!("{:.0}", bytes as f64 / 1_000_000.0);
        let version = release.map_or_else(String::new, |r| r.version.clone());
        let size_bytes = release.map_or(0, |r| r.size);
        let highlights = release.map_or_else(Vec::new, |r| r.highlights.clone());
        let (stage_title, body, progress, buttons): (
            String,
            String,
            Option<f32>,
            Vec<&'static str>,
        ) = match stage {
            Stage::Checking => (
                "Checking for Updates".into(),
                "Contacting GitHub for the latest CavernDS release...".into(),
                None,
                vec!["Cancel"],
            ),
            Stage::Ask => (
                format!("CavernDS {version} is out"),
                format!(
                    "Update now? CavernDS downloads it ({} MB) and Android installs it over this \
                     build. Your worlds and settings stay.",
                    mb(size_bytes)
                ),
                None,
                vec!["Update", "Tomorrow", "No"],
            ),
            Stage::Downloading => {
                let frac = if total > 0 {
                    (done as f32 / total as f32).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                (
                    format!("Downloading CavernDS {version}"),
                    format!("{} of {} MB", mb(done), mb(total)),
                    Some(frac),
                    vec!["Cancel"],
                )
            }
            Stage::Installing => (
                format!("Install CavernDS {version}"),
                "Android asks to install the update (the first time, allow unknown installs for \
                 CavernDS). Once finished, open CavernDS again."
                    .into(),
                None,
                vec!["Install", "Later"],
            ),
            Stage::UpToDate(ver) => (
                "CavernDS is Up to Date".into(),
                format!("You are already running the latest release (v{ver})."),
                None,
                vec!["Close"],
            ),
            Stage::Failed(e) => (
                "Update Check Failed".into(),
                e.clone(),
                None,
                if release.is_some() {
                    vec!["Try again", "Later"]
                } else {
                    vec!["Retry check", "Close"]
                },
            ),
        };
        ShulkdsUpdateView {
            version,
            size_mb: if size_bytes > 0 {
                mb(size_bytes)
            } else {
                String::new()
            },
            highlights,
            stage_title,
            body,
            progress,
            buttons,
        }
    }

    pub(super) fn shulkds_update_modal_view(&self) -> Option<ShulkdsUpdateView> {
        let stage = self.update_offer_shown()?;
        let release = self.release();
        let (done, total) = {
            let shared = self
                .update_offer
                .shared
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            (
                shared.done,
                shared.total.max(release.as_ref().map_or(0, |r| r.size)),
            )
        };
        Some(Self::build_update_strings(
            &stage,
            release.as_ref(),
            done,
            total,
        ))
    }

    pub(super) fn shulkds_update_sig(&self) -> u64 {
        let Some(stage) = &self.update_offer.stage else {
            return 0;
        };
        let disc: u64 = match stage {
            Stage::Checking => 1,
            Stage::Ask => 2,
            Stage::Downloading => 3,
            Stage::Installing => 4,
            Stage::UpToDate(_) => 5,
            Stage::Failed(_) => 6,
        };
        let (done, total, has_rel) = {
            let shared = self
                .update_offer
                .shared
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            (
                shared.done,
                shared.total,
                u64::from(shared.release.is_some()),
            )
        };
        let pct = if total > 0 {
            ((done * 100) / total).min(100)
        } else {
            done / (64 * 1024)
        };
        (disc << 32) ^ (has_rel << 24) ^ pct
    }

    pub(super) fn shulkds_update_act(&mut self, button: usize) {
        let Some(stage) = self.update_offer_shown() else {
            return;
        };
        let release = self.release();
        let (shared_arc, token) = {
            let s = self
                .update_offer
                .shared
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            (self.update_offer.shared.clone(), s.token.clone())
        };
        let offer = &mut self.update_offer;
        match (stage, button) {
            (Stage::Ask, 0) | (Stage::Failed(_), 0) if release.is_some() => {
                if let Some(release) = release {
                    offer.stage = Some(Stage::Downloading);
                    offer.cancel.store(false, Ordering::Relaxed);
                    let cancel = offer.cancel.clone();
                    {
                        let mut s = shared_arc.lock().unwrap_or_else(PoisonError::into_inner);
                        s.done = 0;
                        s.downloaded = None;
                    }
                    let _ = std::thread::Builder::new()
                        .name("update download".into())
                        .spawn(move || {
                            let result = download(&release, token.as_deref(), &shared_arc, &cancel);
                            if let Err(e) = &result {
                                log::warn!("Horizon: the update did not download: {e}");
                            }
                            shared_arc
                                .lock()
                                .unwrap_or_else(PoisonError::into_inner)
                                .downloaded = Some(result);
                        });
                }
            }
            (Stage::Failed(_), 0) => {
                self.check_updates_now();
            }
            (Stage::Ask, 1) => {
                let _ = std::fs::write(later(), (now() + LATER.as_secs()).to_string());
                offer.stage = None;
                offer.cancel.store(true, Ordering::Relaxed);
            }
            (Stage::Installing, 0) => {
                if let Some(release) = release
                    && !crate::android::install_update(&release.name)
                {
                    offer.stage = Some(Stage::Failed(
                        "Android has no installer that takes the update.".into(),
                    ));
                }
            }
            // Checking/Downloading Cancel, Ask No, Installing Later, UpToDate Close, Failed Close:
            _ => {
                offer.manual = false;
                offer.generation = offer.generation.wrapping_add(1);
                offer.cancel.store(true, Ordering::Relaxed);
                offer.stage = None;
            }
        }
    }

    /// A Legacy4J-themed card in the middle of the top/main screen when not using the dual-screen
    /// title modal (for example, checking for updates from in-game Options).
    pub(super) fn draw_update_offer(&self, batch: &mut HudBatch) {
        if self.shulkds_title_split_mode() {
            return;
        }
        let Some(stage) = self.update_offer_shown() else {
            return;
        };
        let release = self.release();
        let (done, total) = {
            let shared = self
                .update_offer
                .shared
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            (
                shared.done,
                shared.total.max(release.as_ref().map_or(0, |r| r.size)),
            )
        };
        let view = Self::build_update_strings(&stage, release.as_ref(), done, total);
        let title = if view.version.is_empty() {
            view.stage_title.clone()
        } else {
            format!("CavernDS v{} Available", view.version)
        };
        let buttons = view.buttons;

        let a = &self.gui.atlas;
        let (w, h) = (batch.width, batch.height);
        batch.fill(a, 0.0, 0.0, w, h, u32::from_le_bytes([0, 0, 0, 128]));

        let panel_pad = 8.0;
        let recess_pad = 7.0;
        let card_w = (w - 32.0).clamp(240.0, 348.0);
        let inner_w = (card_w - panel_pad * 2.0).max(160.0);
        let text_w = (inner_w - recess_pad * 2.0 - 16.0).max(120.0);

        let body_text = horizon_client::text::Text::literal(view.body.clone());
        let body_lines: Vec<String> = a
            .font
            .split(&body_text, text_w / 0.85)
            .into_iter()
            .take(5)
            .map(|l| l.plain())
            .collect();

        let mut extra_lines: Vec<(String, u32, f32)> = Vec::new();
        if !view.highlights.is_empty() {
            extra_lines.push((
                "Highlights:".into(),
                u32::from_le_bytes([242, 186, 68, 255]),
                0.82,
            ));
            for item in view.highlights.iter().take(3) {
                let bullet = horizon_client::text::Text::literal(format!("- {item}"));
                for line in a.font.split(&bullet, text_w / 0.78).into_iter().take(2) {
                    extra_lines.push((
                        line.plain(),
                        u32::from_le_bytes([232, 232, 236, 255]),
                        0.78,
                    ));
                }
            }
        }

        let bar_h = if view.progress.is_some() { 16.0 } else { 0.0 };
        let info_h = 12.0
            + body_lines.len() as f32 * 10.0
            + if extra_lines.is_empty() {
                0.0
            } else {
                6.0 + extra_lines.len() as f32 * 9.5
            }
            + bar_h;
        let recess_h = (info_h + recess_pad * 2.0).clamp(48.0, (h - 90.0).max(48.0));
        let btn_h = 20.0;
        let card_h = panel_pad + 16.0 + recess_h + 6.0 + btn_h + panel_pad;
        let ox = ((w - card_w) * 0.5).floor();
        let oy = ((h - card_h) * 0.5).floor().max(6.0);

        let dark_border = u32::from_le_bytes([22, 22, 24, 255]);
        let stone_fill = u32::from_le_bytes([42, 42, 46, 255]);
        let stone_bevel = u32::from_le_bytes([78, 78, 84, 255]);
        let title_col = u32::from_le_bytes([52, 52, 56, 255]);
        let white = u32::from_le_bytes([255, 255, 255, 255]);
        let green = u32::from_le_bytes([82, 184, 98, 255]);
        let amber = u32::from_le_bytes([242, 186, 68, 255]);
        let red = u32::from_le_bytes([228, 84, 84, 255]);
        let muted = u32::from_le_bytes([188, 190, 196, 255]);

        let themed =
            horizon_client::hud::shulkds_ui_active() && a.sprites.contains_key("legacy/tiles/panel");
        if themed {
            horizon_client::ui::nine_slice_scaled(
                batch,
                a,
                "legacy/tiles/panel",
                24,
                24,
                [8; 4],
                ox,
                oy,
                card_w,
                card_h,
                u32::MAX,
            );
        } else {
            batch.fill(a, ox, oy, card_w, card_h, stone_fill);
        }

        let ix = ox + panel_pad;
        let hy = oy + panel_pad;
        let header = if view.size_mb.is_empty() {
            title.clone()
        } else {
            format!("{title} ({} MB)", view.size_mb)
        };
        let hw = HudBatch::text_width(a, &header);
        let hs = if hw > inner_w - 4.0 && hw > 0.0 {
            ((inner_w - 4.0) / hw).clamp(0.65, 1.0)
        } else {
            1.0
        };
        batch.text_scaled(a, &header, ix + 1.0, hy + 2.0, hs, title_col, false);

        let ry = hy + 16.0;
        if themed && a.sprites.contains_key("legacy/tiles/panel_recess") {
            horizon_client::ui::nine_slice_scaled(
                batch,
                a,
                "legacy/tiles/panel_recess",
                24,
                24,
                [8; 4],
                ix,
                ry,
                inner_w,
                recess_h,
                u32::MAX,
            );
        } else {
            batch.fill(a, ix, ry, inner_w, recess_h, dark_border);
        }

        let scx = ix + recess_pad;
        let scy = ry + recess_pad;
        let scw = (inner_w - recess_pad * 2.0).max(40.0);
        let sch = (recess_h - recess_pad * 2.0).max(24.0);
        batch.fill(a, scx, scy, scw, sch, stone_fill);
        batch.fill(a, scx, scy, scw, 1.0, dark_border);
        batch.fill(a, scx, scy + sch - 1.0, scw, 1.0, dark_border);
        batch.fill(a, scx, scy, 1.0, sch, dark_border);
        batch.fill(a, scx + scw - 1.0, scy, 1.0, sch, dark_border);
        batch.fill(a, scx + 1.0, scy + 1.0, scw - 2.0, 1.0, stone_bevel);
        batch.fill(a, scx + 1.0, scy + 1.0, 1.0, sch - 2.0, stone_bevel);

        let mut ty = scy + 6.0;
        let clip_start = batch.vertices.len();
        for line in &body_lines {
            let col = if !view.version.is_empty() {
                white
            } else {
                muted
            };
            batch.text_scaled(a, line, scx + 8.0, ty, 0.85, col, true);
            ty += 10.0;
        }
        if !extra_lines.is_empty() {
            ty += 4.0;
            for (line, col, sc) in &extra_lines {
                if ty + 8.0 > scy + sch - bar_h - 3.0 {
                    break;
                }
                batch.text_scaled(a, line, scx + 8.0, ty, *sc, *col, true);
                ty += 9.5;
            }
        }
        batch.clip_since(
            clip_start,
            scx + 2.0,
            scy + 2.0,
            scx + scw - 2.0,
            scy + sch - 2.0,
        );

        if let Some(f) = view.progress {
            let bw = (scw - 16.0).max(20.0);
            let bar_y = scy + sch - 12.0;
            batch.fill(
                a,
                scx + 8.0,
                bar_y,
                bw,
                6.0,
                u32::from_le_bytes([16, 18, 22, 255]),
            );
            if f > 0.0 {
                batch.fill(a, scx + 8.0, bar_y, (bw * f).max(6.0), 6.0, green);
            }
        }

        // First button is the primary action on the right; others sit to its left.
        let by = oy + card_h - panel_pad - btn_h;
        let gap = 5.0;
        let n = buttons.len().max(1);
        let bw = ((inner_w - gap * (n as f32 - 1.0)) / n as f32).floor();
        let mut drawn = [None; 3];
        for (i, text) in buttons.iter().enumerate() {
            let bx = ix + inner_w - bw - i as f32 * (bw + gap);
            let rect = [bx, by, bw, btn_h];
            if a.sprites.contains_key("gui/sprites/widget/button") {
                horizon_client::ui::nine_slice_scaled(
                    batch,
                    a,
                    "gui/sprites/widget/button",
                    200,
                    20,
                    [3; 4],
                    bx,
                    by,
                    bw,
                    btn_h,
                    u32::MAX,
                );
            } else {
                batch.fill(a, bx, by, bw, btn_h, stone_fill);
            }
            let accent = if i == 0 && n > 1 {
                green
            } else if i == 1 && n == 3 {
                amber
            } else {
                red
            };
            batch.fill(
                a,
                bx + 2.0,
                by + btn_h - 3.0,
                (bw - 4.0).max(4.0),
                2.0,
                accent,
            );
            let lw = HudBatch::text_width(a, text);
            let ls = if lw > bw - 10.0 && lw > 0.0 {
                ((bw - 10.0) / lw).clamp(0.65, 0.92)
            } else {
                0.92
            };
            let lx = bx + (bw - lw * ls) * 0.5;
            let ly = by + (btn_h - 8.0 * ls) * 0.5 - 0.5;
            batch.text_scaled(a, text, lx, ly, ls, white, true);
            drawn[i] = Some(rect);
        }
        self.update_offer.buttons.set(drawn);
    }

    /// While the card shows it takes every touch; a lifted finger on a button acts.
    pub(super) fn update_offer_touch(&mut self, touch: &Touch) -> bool {
        if self.shulkds_title_split_mode() {
            return false;
        }
        if self.update_offer_shown().is_none() {
            return false;
        }
        if touch.phase != TouchPhase::Ended {
            return true;
        }
        let [w, h] = self.touch_size();
        let d = density(w as f32, h as f32);
        let p = [touch.location.x as f32 / d, touch.location.y as f32 / d];
        let inside = |r: [f32; 4]| {
            p[0] >= r[0] && p[0] <= r[0] + r[2] && p[1] >= r[1] && p[1] <= r[1] + r[3]
        };
        let Some(button) = self
            .update_offer
            .buttons
            .get()
            .iter()
            .position(|r| r.is_some_and(inside))
        else {
            return true;
        };
        self.shulkds_update_act(button);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apply_dev_override_text_updates_repo_token_and_prefix() {
        let mut cfg = DevOverride {
            repositories: vec!["example/CavernDS-Dev".to_owned()],
            token: None,
            asset_prefix: "cavernds-dev".to_owned(),
        };
        apply_dev_override_text(
            &mut cfg,
            "# dev token\ntoken = ghp_example123\nrepo = example/CavernDS-Dev\nasset_prefix = cavernds-dev\n",
        );
        assert_eq!(cfg.repositories, ["example/CavernDS-Dev"]);
        assert_eq!(cfg.token.as_deref(), Some("ghp_example123"));
        assert_eq!(cfg.asset_prefix, "cavernds-dev");
    }
}
