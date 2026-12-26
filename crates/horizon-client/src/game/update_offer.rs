//! In-app updates for each CavernDS package, using the existing title cards.
//! Network and APK validation run off the game thread. Android only receives
//! a verified file after the player chooses Install.
use super::Game;
use super::shulkds_title::ShulkdsUpdateView;
use horizon_client::{
    hud::HudBatch,
    starling_releases::{
        self as releases, Update as Release,
        app_updates::{self, Check},
    },
    title::Mode,
};
use std::cell::Cell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use winit::event::{Touch, TouchPhase};

const LATER: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Clone, PartialEq)]
enum Stage {
    Checking,
    Ask,
    Downloading,
    Ready(String),
    UpToDate,
    NoBuild,
    Failed(String),
}

#[derive(Default)]
struct Shared {
    check_done: Option<Result<Check, String>>,
    done: u64,
    downloaded: Option<Result<String, String>>,
}

#[derive(Default)]
pub(super) struct UpdateOffer {
    started: bool,
    manual: bool,
    current: String,
    edition: &'static str,
    stage: Option<Stage>,
    release: Option<Release>,
    shared: Arc<Mutex<Shared>>,
    cancel: Arc<AtomicBool>,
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

/// The UI's scale for a window of `w` x `h` pixels (as `Ui::new`).
fn density(w: f32, h: f32) -> f32 {
    (w / 1040.0).min(h / 700.0).clamp(1.0, 4.0)
}

impl UpdateOffer {
    // Give each check/download its own mailbox. A cancelled worker may still
    // be waiting on the network when the user retries.
    fn new_job(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        self.cancel = Arc::default();
        self.shared = Arc::default();
        self.buttons.set([None; 3]);
    }

    fn start_check(&mut self, manual: bool) {
        self.new_job();
        self.started = true;
        self.manual = manual;
        self.release = None;
        self.stage = manual.then_some(Stage::Checking);
        let (Some((current, _)), Some(package)) =
            (crate::android::app_version(), crate::android::package_id())
        else {
            self.stage =
                manual.then(|| Stage::Failed("Could not read the installed app version.".into()));
            return;
        };
        self.current = current.clone();
        self.edition = app_updates::edition(releases::channel_for_package(Some(&package)).1);
        let shared = self.shared.clone();
        if std::thread::Builder::new()
            .name("update check".into())
            .spawn(move || {
                let result = app_updates::check(&current, &package);
                if let Err(err) = &result {
                    log::info!("CavernDS update check: {err}");
                }
                shared
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .check_done = Some(result);
            })
            .is_err()
        {
            self.stage = manual.then(|| Stage::Failed("Could not start the update check.".into()));
        }
    }

    fn start_download(&mut self, release: Release) {
        self.new_job();
        self.stage = Some(Stage::Downloading);
        let cancel = self.cancel.clone();
        let shared = self.shared.clone();
        let dir = updates();
        if std::thread::Builder::new()
            .name("update download".into())
            .spawn(move || {
                let result = app_updates::download(&release, &dir, &cancel, |done| {
                    shared.lock().unwrap_or_else(PoisonError::into_inner).done = done;
                })
                .and_then(|name| {
                    let verified = crate::android::validate_update(&name, &release.version);
                    if verified.is_err() || cancel.load(Ordering::Relaxed) {
                        let _ = std::fs::remove_file(dir.join(&name));
                    }
                    verified.map(|()| name)
                });
                shared
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .downloaded = Some(result);
            })
            .is_err()
        {
            self.stage = Some(Stage::Failed("Could not start the update download.".into()));
        }
    }
}

impl Game<'_> {
    /// The manual action ignores the automatic-check setting and the Tomorrow timer.
    pub(super) fn check_updates_now(&mut self) {
        if self.title.is_none() {
            return;
        }
        for _ in 0..6 {
            if self.screen != super::Screen::Options {
                break;
            }
            let _ = self.options_key(winit::keyboard::KeyCode::Escape, None);
        }
        self.update_offer.start_check(true);
    }

    pub(super) fn poll_update_offer(&mut self) {
        let offer = &mut self.update_offer;
        if !offer.started {
            offer.started = true;
            // An update installed, or one left: the APK goes.
            let _ = std::fs::remove_dir_all(updates());
            if self.settings.extras.shulkds_auto_updates {
                let until = std::fs::read_to_string(later())
                    .ok()
                    .and_then(|t| t.trim().parse::<u64>().ok());
                if until.is_none_or(|t| t <= now()) {
                    offer.start_check(false);
                }
            }
            return;
        }
        if offer.cancel.load(Ordering::Relaxed) {
            return;
        }
        let mut shared = offer.shared.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(result) = shared.check_done.take() {
            offer.stage = match result {
                Ok(Check::Available(release))
                    if offer.manual || self.settings.extras.shulkds_auto_updates =>
                {
                    offer.release = Some(release);
                    Some(Stage::Ask)
                }
                Ok(Check::NoBuild) if offer.manual => Some(Stage::NoBuild),
                Ok(Check::Current) if offer.manual => Some(Stage::UpToDate),
                Err(e) if offer.manual => Some(Stage::Failed(e)),
                _ => None,
            };
        }
        if offer.stage == Some(Stage::Downloading)
            && let Some(result) = shared.downloaded.take()
        {
            offer.stage = Some(match result {
                Ok(name) => Stage::Ready(name),
                Err(e) => Stage::Failed(e),
            });
        }
    }

    fn update_offer_shown(&self) -> Option<Stage> {
        let stage = self.update_offer.stage.as_ref()?;
        let title = self.title.as_ref()?;
        if self.files_offer_shown().is_some()
            || matches!(self.screen, super::Screen::Options | super::Screen::Win)
            || (!self.update_offer.manual
                && (!matches!(title.mode, Mode::Main)
                    || !self.settings.extras.shulkds_auto_updates))
        {
            return None;
        }
        Some(stage.clone())
    }

    pub(super) fn shulkds_update_modal_view(&self) -> Option<ShulkdsUpdateView> {
        let stage = self.update_offer_shown()?;
        let offer = &self.update_offer;
        let release = offer.release.as_ref();
        let current = &offer.current;
        let edition = offer.edition;
        let done = offer
            .shared
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .done;
        let mb = |bytes: u64| format!("{:.1}", bytes as f64 / 1_000_000.0);
        let version = release.map_or("", |r| r.version.as_str());
        let size_bytes = release.map_or(0, |r| r.size);
        let show_details = stage == Stage::Ask;
        let highlights = if show_details {
            release.map_or_else(Vec::new, |r| r.highlights.clone())
        } else {
            Vec::new()
        };
        let (stage_title, body, progress, buttons): (
            String,
            String,
            Option<f32>,
            Vec<&'static str>,
        ) = match stage {
            Stage::Checking => (
                "Checking for Updates".into(),
                format!("Checking GitHub for a newer version of {edition} {current}..."),
                None,
                vec!["Cancel"],
            ),
            Stage::Ask => (
                format!("{edition} {version} Available"),
                format!(
                    "Update from {current}? CavernDS will download and verify the {} MB APK before you install it.",
                    mb(size_bytes)
                ),
                None,
                vec!["Download", "Tomorrow", "Later"],
            ),
            Stage::Downloading => (
                format!("Downloading {edition} {version}"),
                if done == size_bytes {
                    "Verifying the download and signing certificate...".into()
                } else {
                    format!("{} of {} MB", mb(done), mb(size_bytes))
                },
                Some((done as f32 / size_bytes.max(1) as f32).clamp(0.0, 1.0)),
                vec!["Cancel"],
            ),
            Stage::Ready(_) => (
                format!("Install {edition} {version}"),
                format!(
                    "Update verified. Confirm the update in Android. If prompted, allow installs from {edition}, then return here."
                ),
                None,
                vec!["Install", "Later"],
            ),
            Stage::UpToDate => (
                "Up to Date".into(),
                format!(
                    "{edition} {current} is installed. No newer matching release is available."
                ),
                None,
                vec!["Close"],
            ),
            Stage::NoBuild => (
                "No Published Build".into(),
                format!(
                    "{edition} {current} is installed. No matching APK is available in the fork's GitHub releases yet."
                ),
                None,
                vec!["Close"],
            ),
            Stage::Failed(e) => (
                if release.is_some() {
                    "Update Failed"
                } else {
                    "Update Check Failed"
                }
                .into(),
                e,
                None,
                vec!["Retry", "Close"],
            ),
        };
        Some(ShulkdsUpdateView {
            size_mb: if show_details {
                mb(size_bytes)
            } else {
                String::new()
            },
            highlights,
            stage_title,
            body,
            progress,
            buttons,
        })
    }

    pub(super) fn shulkds_update_sig(&self) -> u64 {
        let Some(stage) = self.update_offer_shown() else {
            return 0;
        };
        let id = match stage {
            Stage::Checking => 1,
            Stage::Ask => 2,
            Stage::Downloading => 3,
            Stage::Ready(_) => 4,
            Stage::UpToDate => 5,
            Stage::Failed(_) => 6,
            Stage::NoBuild => 7,
        };
        let progress = if stage == Stage::Downloading {
            let done = self
                .update_offer
                .shared
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .done;
            let size = self
                .update_offer
                .release
                .as_ref()
                .map_or(1, |r| r.size.max(1));
            (done * 100 / size).min(100)
        } else {
            0
        };
        (id << 32) | progress
    }

    pub(super) fn shulkds_update_act(&mut self, button: usize) {
        let Some(stage) = self.update_offer_shown() else {
            return;
        };
        let offer = &mut self.update_offer;
        match (stage, button) {
            (Stage::Ask | Stage::Failed(_), 0) => {
                if let Some(release) = offer.release.clone() {
                    offer.start_download(release);
                } else {
                    offer.start_check(true);
                }
            }
            (Stage::Ready(name), 0) => {
                if !crate::android::install_update(&name) {
                    offer.stage = Some(Stage::Failed(
                        "Could not open the Android installer. Check your install permissions."
                            .into(),
                    ));
                }
            }
            (stage, button) => {
                if matches!((stage, button), (Stage::Ask, 1)) {
                    let _ = std::fs::write(later(), (now() + LATER.as_secs()).to_string());
                }
                offer.cancel.store(true, Ordering::Relaxed);
                offer.stage = None;
                offer.release = None;
            }
        }
    }

    /// A Legacy4J-themed card on single-screen Android devices.
    pub(super) fn draw_update_offer(&self, batch: &mut HudBatch) {
        if self.shulkds_title_split_mode() {
            return;
        }
        let Some(view) = self.shulkds_update_modal_view() else {
            return;
        };
        let title = view.stage_title;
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

        let themed = horizon_client::hud::shulkds_ui_active()
            && a.sprites.contains_key("legacy/tiles/panel");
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
            let col = if !view.size_mb.is_empty() {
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
