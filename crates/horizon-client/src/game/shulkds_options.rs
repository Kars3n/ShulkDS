//! ShulkDS dual-screen Settings UI (replaces vanilla single-screen Options in ShulkDS mode).
//!
//! Styled directly after ShulkDS's Legacy4J / Minecraft 3DS visual language:
//! - Darkened tiled `block/dirt` backdrop on the bottom screen.
//! - Beveled `legacy/tiles/panel` outer containers and balanced `legacy/tiles/panel_recess` wells.
//! - Official 9-slice `gui/sprites/widget/button*` buttons with centered text and torch-coloured focus.
//! - Neutral dark stone cards (`Map` / `Opt` tab style) for sliders and the top-screen info card.
//! - Snug top-screen showcase with aligned left 16:9 real in-game previews and right info card.

use super::{Game, Screen};
use horizon_client::{
    dual_screen::{BottomPointerAction, ViewportRect},
    font::Patch,
    graphics_ui,
    hud::{
        HudAtlas, HudBatch, SHULKDS_OPTION_PREVIEW_B_SPRITE, SHULKDS_OPTION_PREVIEW_H,
        SHULKDS_OPTION_PREVIEW_SPRITE, SHULKDS_OPTION_PREVIEW_W,
        shulkds_option_preview_fade_pair_rgba, shulkds_option_preview_has_fade,
        shulkds_option_preview_rgba,
    },
    options_ui::{Act, Opt, Page, ShulkdsOptKind, ShulkdsOptRow, ShulkdsPageModel},
    ui,
};
use horizon_theme::{DARK, abgr};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

#[inline]
const fn rgba(r: u8, g: u8, b: u8, a: u8) -> u32 {
    u32::from_le_bytes([r, g, b, a])
}

// Unified ShulkDS / Legacy4J / Opt-tab palette (ABGR channel order)
const COL_TEXT_WHITE: u32 = rgba(255, 255, 255, 255);
const COL_TEXT_SOFT: u32 = abgr(DARK.ink_soft, 255);
const COL_TEXT_FOCUS: u32 = ui::FOCUS_TEXT;
const COL_TEXT_DARK: u32 = rgba(64, 64, 64, 255);
const COL_TEXT_MUTED_LIGHT: u32 = rgba(68, 68, 76, 255);
const COL_TEXT_MUTED_DARK: u32 = abgr(DARK.muted, 255);
const COL_TEXT_DISABLED: u32 = rgba(160, 160, 160, 255);

const COL_GREEN: u32 = abgr(DARK.accent, 255);
const COL_GREEN_TEXT: u32 = abgr(DARK.success, 255);
const COL_AMBER_TEXT: u32 = rgba(242, 190, 74, 255);
const COL_RED_TEXT: u32 = rgba(255, 132, 132, 255);

const COL_PANEL_BORDER: u32 = rgba(12, 12, 14, 255);
const COL_STONE_BG: u32 = abgr(DARK.surface, 240);
const COL_STONE_BG_FOCUS: u32 = abgr(DARK.plate, 248);
const COL_STONE_HI: u32 = rgba(78, 78, 82, 255);
const COL_STONE_LO: u32 = abgr(DARK.page, 255);
const COL_GROOVE_BG: u32 = abgr(DARK.page, 255);
const COL_GROOVE_INNER: u32 = abgr(DARK.plate, 255);
const COL_KNOB_WHITE: u32 = rgba(242, 244, 248, 255);
const COL_VAL_BORDER: u32 = rgba(68, 68, 72, 255);
const COL_VAL_BG: u32 = abgr(DARK.plate_soft, 255);
const COL_OVERLAY_BG: u32 = rgba(12, 12, 14, 212);
const COL_SCRIM_WORLD: u32 = rgba(0, 0, 0, 138);
const COL_SCRIM_TITLE: u32 = rgba(0, 0, 0, 112);

// Consistent bevel & layout constants:
// `panel` (24x24) has a 3px visual border (1px black + 2px bevel) -> PANEL_PAD = 8.0 leaves 5px flat face.
// `panel_recess` (24x24) has a 3px visual border (1px gap + 2px bevel) -> RECESS_PAD = 7.0 leaves 4px flat face.
const PANEL_PAD: f32 = 8.0;
const RECESS_PAD: f32 = 7.0;
const SCROLLBAR_GAP: f32 = 4.0;
const ROOT_TILE_H: f32 = 22.0;
const ROOT_TILE_GAP: f32 = 3.0;
const ROW_H_SLIDER: f32 = 24.0;
const ROW_H_STD: f32 = 20.0;
const ROW_H_HEADER: f32 = 12.0;
const ROW_H_NOTE: f32 = 13.0;
const ROW_GAP: f32 = 2.0;
const HEADER_H: f32 = 18.0;
const DOCK_H: f32 = 19.0;
const CHIP_BAR_H: f32 = 16.0;
const DRAG_THRESHOLD_PX: f32 = 5.0;

#[derive(Clone, Copy)]
enum PreviewMode {
    Missing,
    Static,
    Fade,
}

struct PreviewPixels {
    key: &'static str,
    first: Vec<u8>,
    second: Option<Vec<u8>>,
}

impl PreviewPixels {
    fn decode(key: &'static str) -> Option<Self> {
        if shulkds_option_preview_has_fade(key)
            && let Some((first, second)) = shulkds_option_preview_fade_pair_rgba(key)
        {
            return Some(Self {
                key,
                first,
                second: Some(second),
            });
        }
        let (_, _, first) = shulkds_option_preview_rgba(key)?;
        Some(Self {
            key,
            first,
            second: None,
        })
    }
}

#[derive(Clone, Debug)]
enum OptHitAction {
    Back,
    Done,
    /// Asks first: every binding goes back to its default on `ConfirmResetAll` only.
    ResetAll,
    ConfirmResetAll,
    CancelResetAll,
    /// The binding that waits for a key, back to its default.
    ResetWaitingBind,
    UndoGraphics,
    Search,
    ClearSearch,
    CancelBind,
    GraphicsPage(graphics_ui::Page),
    Row(usize),
    PackToggle {
        index: usize,
        selected: bool,
    },
    PackMove {
        index: usize,
        up: bool,
    },
    Scrollbar,
}

#[derive(Clone, Debug)]
struct OptHitRect {
    rect: [f32; 4],
    action: OptHitAction,
}

#[derive(Clone, Debug)]
enum ActiveSlider {
    Opt(Opt),
    Graphics(graphics_ui::Item),
    Shader(String),
}

pub(super) struct ShulkdsOptionsState {
    pub scroll: f32,
    pub max_scroll: f32,
    pub focus_row: usize,
    last_page_key: u64,
    /// The focused row was picked by a search: scroll to it once the list has its size.
    reveal_focus: bool,
    /// Reset All was pressed and waits for a yes or a no.
    confirm_reset: bool,
    hits: Vec<OptHitRect>,
    slider_tracks: Vec<(usize, [f32; 4], ActiveSlider)>,
    list_bounds: [f32; 4],
    pub(super) pointer_down: bool,
    pointer_start: (f32, f32),
    pointer_last: (f32, f32),
    drag_scrolling: bool,
    active_slider: Option<(ActiveSlider, [f32; 4])>,
    scrollbar_drag: bool,
    uploaded_preview: Option<(&'static str, PreviewMode)>,
    recent_previews: Vec<PreviewPixels>,
    preview_fade_started: std::time::Instant,
    last_model: Option<Arc<ShulkdsPageModel>>,
    model_revision: u64,
    prepared_for_bottom: bool,
}

struct FocusedInfo<'a> {
    title: &'a str,
    value: Option<&'a str>,
    description: &'a str,
    badge: Option<&'static str>,
    preview_key: &'static str,
    pack_icon: Option<(bool, usize)>,
    is_skin_page: bool,
    waiting_bind: Option<String>,
}

impl Default for ShulkdsOptionsState {
    fn default() -> Self {
        Self {
            scroll: 0.0,
            max_scroll: 0.0,
            focus_row: 0,
            last_page_key: 0,
            reveal_focus: false,
            confirm_reset: false,
            hits: Vec::new(),
            slider_tracks: Vec::new(),
            list_bounds: [0.0; 4],
            pointer_down: false,
            pointer_start: (0.0, 0.0),
            pointer_last: (0.0, 0.0),
            drag_scrolling: false,
            active_slider: None,
            scrollbar_drag: false,
            uploaded_preview: None,
            recent_previews: Vec::new(),
            preview_fade_started: std::time::Instant::now(),
            last_model: None,
            model_revision: 0,
            prepared_for_bottom: false,
        }
    }
}

impl ShulkdsOptionsState {
    /// A modal can skip the upper HUD, and the lower screen can skip a redraw.
    /// Only share a snapshot between the two draws of the very same frame.
    pub(super) fn begin_frame(&mut self, in_options: bool) {
        self.prepared_for_bottom = false;
        if !in_options {
            self.last_model = None;
            self.uploaded_preview = None;
            self.recent_previews.clear();
        }
    }

    fn bottom_model(&self) -> Option<Arc<ShulkdsPageModel>> {
        if self.prepared_for_bottom {
            self.last_model.clone()
        } else {
            None
        }
    }

    /// Keep the last three selections while browsing (at most six 512×288 RGBA
    /// images, 3.375 MiB). Returning to a nearby row then skips both PNG decodes.
    fn preview_pixels(&mut self, key: &'static str) -> Option<&PreviewPixels> {
        let recent = &mut self.recent_previews;
        let pixels = if let Some(i) = recent.iter().position(|p| p.key == key) {
            recent.remove(i)
        } else {
            let pixels = PreviewPixels::decode(key)?;
            if recent.len() == 3 {
                recent.remove(0);
            }
            pixels
        };
        recent.push(pixels);
        recent.last()
    }

    fn remember_model(&mut self, model: ShulkdsPageModel) -> Arc<ShulkdsPageModel> {
        if let Some(last) = &self.last_model
            && **last == model
        {
            return Arc::clone(last);
        }
        self.model_revision = self.model_revision.wrapping_add(1);
        let model = Arc::new(model);
        self.last_model = Some(Arc::clone(&model));
        model
    }

    pub(super) fn reset_on_open(&mut self) {
        self.scroll = 0.0;
        self.max_scroll = 0.0;
        self.focus_row = 0;
        self.last_page_key = 0;
        self.cancel_pointer();
        self.uploaded_preview = None;
        self.preview_fade_started = std::time::Instant::now();
        self.last_model = None;
        self.begin_frame(true);
    }

    pub(super) fn cancel_pointer(&mut self) {
        self.pointer_down = false;
        self.drag_scrolling = false;
        self.active_slider = None;
        self.scrollbar_drag = false;
    }
}

fn draw_lce_panel(batch: &mut HudBatch, atlas: &HudAtlas, x: f32, y: f32, w: f32, h: f32) {
    if atlas.sprites.contains_key("legacy/tiles/panel") {
        ui::nine_slice(batch, atlas, "legacy/tiles/panel", x, y, w, h, u32::MAX);
    } else {
        batch.fill(atlas, x, y, w, h, COL_PANEL_BORDER);
        batch.fill(
            atlas,
            x + 1.0,
            y + 1.0,
            (w - 2.0).max(0.0),
            (h - 2.0).max(0.0),
            rgba(198, 198, 198, 255),
        );
    }
}

fn draw_lce_recess(batch: &mut HudBatch, atlas: &HudAtlas, x: f32, y: f32, w: f32, h: f32) {
    if atlas.sprites.contains_key("legacy/tiles/panel_recess") {
        ui::nine_slice(
            batch,
            atlas,
            "legacy/tiles/panel_recess",
            x,
            y,
            w,
            h,
            u32::MAX,
        );
    } else {
        batch.fill(atlas, x, y, w, h, rgba(139, 139, 139, 255));
        batch.fill(atlas, x, y, w, 1.0, rgba(55, 55, 55, 255));
        batch.fill(atlas, x, y, 1.0, h, rgba(55, 55, 55, 255));
        batch.fill(atlas, x, y + h - 1.0, w, 1.0, rgba(255, 255, 255, 255));
        batch.fill(atlas, x + w - 1.0, y, 1.0, h, rgba(255, 255, 255, 255));
    }
}

fn draw_mc_button(
    batch: &mut HudBatch,
    atlas: &HudAtlas,
    rect: [f32; 4],
    active: bool,
    focused: bool,
) {
    let [x, y, w, h] = rect;
    let sprite = if !active {
        "gui/sprites/widget/button_disabled"
    } else if focused {
        "gui/sprites/widget/button_highlighted"
    } else {
        "gui/sprites/widget/button"
    };
    if atlas.sprites.contains_key(sprite) {
        ui::nine_slice(batch, atlas, sprite, x, y, w, h, u32::MAX);
    } else {
        let bg = if !active {
            rgba(72, 72, 72, 255)
        } else if focused {
            rgba(128, 128, 136, 255)
        } else {
            rgba(112, 112, 112, 255)
        };
        batch.fill(atlas, x, y, w, h, COL_PANEL_BORDER);
        batch.fill(
            atlas,
            x + 1.0,
            y + 1.0,
            (w - 2.0).max(0.0),
            (h - 2.0).max(0.0),
            bg,
        );
    }
    // Make it clearly visible when a disabled button has focus/hover.
    if !active && focused {
        let edge = rgba(224, 228, 240, 255);
        batch.fill(atlas, x, y, w, 1.0, edge);
        batch.fill(atlas, x, y + h - 1.0, w, 1.0, edge);
        batch.fill(atlas, x, y, 1.0, h, edge);
        batch.fill(atlas, x + w - 1.0, y, 1.0, h, edge);
    }
}

fn draw_stone_card(batch: &mut HudBatch, atlas: &HudAtlas, [x, y, w, h]: [f32; 4], focused: bool) {
    batch.fill(
        atlas,
        x,
        y,
        w,
        h,
        if focused {
            COL_TEXT_FOCUS
        } else {
            COL_PANEL_BORDER
        },
    );
    let iw = (w - 2.0).max(0.0);
    let ih = (h - 2.0).max(0.0);
    batch.fill(
        atlas,
        x + 1.0,
        y + 1.0,
        iw,
        ih,
        if focused {
            COL_STONE_BG_FOCUS
        } else {
            COL_STONE_BG
        },
    );
    batch.fill(
        atlas,
        x + 1.0,
        y + 1.0,
        iw,
        1.0,
        if focused {
            rgba(148, 148, 102, 255)
        } else {
            COL_STONE_HI
        },
    );
    batch.fill(
        atlas,
        x + 1.0,
        y + 1.0,
        1.0,
        ih,
        if focused {
            rgba(148, 148, 102, 255)
        } else {
            COL_STONE_HI
        },
    );
    if h >= 3.0 {
        batch.fill(atlas, x + 1.0, y + h - 2.0, iw, 1.0, COL_STONE_LO);
    }
    if w >= 3.0 {
        batch.fill(atlas, x + w - 2.0, y + 1.0, 1.0, ih, COL_STONE_LO);
    }
}

fn draw_value_pill(batch: &mut HudBatch, atlas: &HudAtlas, x: f32, y: f32, w: f32, h: f32) {
    batch.fill(atlas, x, y, w, h, COL_VAL_BORDER);
    batch.fill(
        atlas,
        x + 1.0,
        y + 1.0,
        (w - 2.0).max(0.0),
        (h - 2.0).max(0.0),
        COL_VAL_BG,
    );
}

fn badge_text_color(badge: &str) -> u32 {
    match badge {
        "Heavy" | "Conflict" | "Restart" => COL_RED_TEXT,
        "Med" | "Outdated" => COL_AMBER_TEXT,
        "Active" => COL_GREEN_TEXT,
        _ => COL_TEXT_WHITE,
    }
}

fn comparison_labels(key: &str) -> Option<(&'static str, &'static str)> {
    match key {
        "render_distance" => Some(("3 chunks", "12 chunks")),
        "fov" => Some(("FOV 50", "FOV 105")),
        "clouds" => Some(("Off", "Fancy")),
        "cloud_range" => Some(("16", "128")),
        "sky" => Some(("Off", "On")),
        "fog" => Some(("Off", "On")),
        "vignette" => Some(("Off", "On")),
        "resolution_scale" => Some(("0.4x", "1.0x")),
        "brightness" => Some(("Moody", "Bright")),
        "fullbright" => Some(("Off", "On")),
        "dynamic_lights" => Some(("Off", "On")),
        "cutout_leaves" => Some(("Fast", "Fancy")),
        "smooth_lighting" => Some(("Off", "On")),
        "leaf_culling" => Some(("Off", "Solid")),
        "mipmaps" => Some(("0", "4")),
        "dither_cutout_mips" => Some(("Off", "On")),
        "antialiasing" => Some(("Off", "FXAA")),
        "entity_shadows" => Some(("Off", "On")),
        "entity_distance" => Some(("25%", "200%")),
        "biome_blend" => Some(("Off", "15x15")),
        "particles" => Some(("Minimal", "All")),
        "weather" => Some(("Clear", "Rain")),
        "improved_transparency" => Some(("Fast", "Fabulous")),
        "high_contrast_outline" => Some(("Off", "On")),
        "glint_strength" => Some(("Off", "100%")),
        "gui_scale" => Some(("Small", "Large")),
        "menu_blur" => Some(("Off", "On")),
        "own_name_tag" => Some(("Hidden", "Shown")),
        "classic_inventory" => Some(("Legacy", "Classic")),
        "classic_crafting" => Some(("Legacy", "Classic")),
        _ => None,
    }
}

/// Remove vanilla's trailing `...` and shorten the CavernDS prefix so labels fit cleanly.
fn clean_label(label: &str) -> &str {
    let trimmed = label.trim().trim_end_matches("...").trim();
    if let Some(rest) = trimmed.strip_prefix("CavernDS ") {
        return rest;
    }
    trimmed
}

/// Short friendly names for the root 2-column category grid so zero tiles truncate.
fn root_tile_label(raw: &str) -> String {
    let stripped = clean_label(raw);
    match stripped {
        "Skin Customization" => "Skin".to_owned(),
        "Music & Sounds" => "Sounds".to_owned(),
        "Video Settings" => "Video".to_owned(),
        "Resource Packs" => "Packs".to_owned(),
        "Accessibility Settings" => "Access.".to_owned(),
        "Chat Settings" => "Chat".to_owned(),
        "Credits & Attribution" => "Credits".to_owned(),
        "Horizon Settings" | "CavernDS" | "Settings" | "CavernDS Settings" => {
            "CavernDS Settings".to_owned()
        }
        other => other.to_owned(),
    }
}

/// Helpful per-row descriptions when vanilla doesn't attach an explicit tooltip.
fn fallback_row_description(title: &str) -> Option<&'static str> {
    match clean_label(title) {
        "FOV" => Some(
            "Controls how wide your field of view is. Lower values zoom in slightly; higher values show more of the world around you.",
        ),
        "Online" => Some(
            "Manage server listing visibility, Realms notifications, and online multiplayer privacy options.",
        ),
        "Skin Customization" | "Skin" => Some(
            "Preview your character in 3D, toggle outer skin layers, switch arm model, and pick custom skins.",
        ),
        "Music & Sounds" | "Sounds" => {
            Some("Adjust master volume, background music, weather, blocks, mobs, and subtitles.")
        }
        "Video Settings" | "Video" => Some(
            "Tune render distance, brightness, clouds, smooth lighting, frame rate limit, and display quality.",
        ),
        "Controls" => Some(
            "Configure keyboard binds, mouse sensitivity, touch controls, sneak/sprint behavior, and controller settings.",
        ),
        "Language" => {
            Some("Choose the language used for menus, buttons, items, tooltips, and subtitles.")
        }
        "Chat Settings" | "Chat" => Some(
            "Adjust chat visibility, text scale, background opacity, line spacing, and link prompts.",
        ),
        "Resource Packs" | "Packs" => Some(
            "Enable, disable, and reorder custom texture and sound packs installed in resourcepacks/.",
        ),
        "Accessibility Settings" => {
            Some("Readability, contrast, damage tilt, and visual comfort options.")
        }
        "Horizon Settings" | "CavernDS" | "Settings" | "CavernDS Settings" => Some(
            "Configure CavernDS handheld features, graphics quality, shaders, controller tuning, and updates.",
        ),
        "Mods" => Some(
            "View installed native and content mods, toggle them on or off, and open their settings.",
        ),
        "Credits & Attribution" | "Credits" => {
            Some("View credits, open-source licenses, and attribution notices.")
        }
        "Key Binds" => Some(
            "Rebind keyboard and keypad controls. Duplicate bindings are flagged with a Conflict badge.",
        ),
        "Mouse Settings" => Some("Adjust mouse and scroll sensitivity, and invert the mouse."),
        "Controller Settings" => {
            Some("Tune look sensitivity, deadzones, vibration, and Reach-Around.")
        }
        "Controller Binds" => Some(
            "Choose what each controller button does. Actions that share a button get a Conflict badge.",
        ),
        "Touch Controls" => {
            Some("Configure on-screen touch behavior and custom touch button layouts.")
        }
        "Sneak" => Some("Choose whether sneaking activates while held or toggles on and off."),
        "Sprint" => Some("Choose whether sprinting activates while held or toggles on and off."),
        "Auto-Jump" => Some("Automatically jump over one-block ledges when walking toward them."),
        _ => None,
    }
}

fn is_selectable(row: &ShulkdsOptRow) -> bool {
    !matches!(row.kind, ShulkdsOptKind::Header | ShulkdsOptKind::Note)
}

fn row_height(row: &ShulkdsOptRow) -> f32 {
    match row.kind {
        ShulkdsOptKind::Header => ROW_H_HEADER,
        ShulkdsOptKind::Note => ROW_H_NOTE,
        ShulkdsOptKind::Slider { .. }
        | ShulkdsOptKind::ShaderSlider { .. }
        | ShulkdsOptKind::GraphicsSlider { .. } => ROW_H_SLIDER,
        _ => ROW_H_STD,
    }
}

/// A row's height in a list `w` wide: a note takes the lines its text wraps to.
fn list_row_height(atlas: &HudAtlas, row: &ShulkdsOptRow, w: f32) -> f32 {
    if !matches!(row.kind, ShulkdsOptKind::Note) {
        return row_height(row);
    }
    let lines = wrap_lines(atlas, clean_label(&row.label), (w - 8.0) / 0.82, 3).len();
    (lines.max(1) as f32 * 9.5 + 4.0).max(ROW_H_NOTE)
}

fn page_identity_key(
    model: &ShulkdsPageModel,
    gfx_page: Option<graphics_ui::Page>,
    search: &str,
) -> u64 {
    let mut h = DefaultHasher::new();
    model.page.hash(&mut h);
    model.title.hash(&mut h);
    model.is_root.hash(&mut h);
    search.hash(&mut h);
    if let Some(gp) = gfx_page {
        (gp as u8).hash(&mut h);
    }
    h.finish()
}

fn fit_text(atlas: &HudAtlas, text: &str, max_w: f32) -> String {
    if atlas.font.width(text) <= max_w {
        return text.to_owned();
    }
    let ellipsis = "...";
    let ew = atlas.font.width(ellipsis);
    if max_w <= ew {
        return String::new();
    }
    let mut out = String::new();
    for ch in text.chars() {
        out.push(ch);
        if atlas.font.width(&out) + ew > max_w {
            out.pop();
            break;
        }
    }
    out.push_str(ellipsis);
    out
}

/// A tile's name within `max_w` and its text scale: one line, else two smaller ones; cut short
/// only when they don't hold it either.
fn tile_lines(atlas: &HudAtlas, text: &str, max_w: f32) -> (Vec<String>, f32) {
    const SMALL: f32 = 0.8;
    if atlas.font.width(text) <= max_w {
        return (vec![text.to_owned()], 1.0);
    }
    let small_w = max_w / SMALL;
    if atlas.font.width(text) <= small_w {
        return (vec![text.to_owned()], SMALL);
    }
    let mut lines = wrap_lines(atlas, text, small_w, 3);
    if lines.len() > 2 {
        let rest = lines.split_off(1).join(" ");
        lines.push(rest);
    }
    let lines = lines.iter().map(|l| fit_text(atlas, l, small_w)).collect();
    (lines, SMALL)
}

/// Center Minecraft's 8px font cleanly inside official button sprites, matching vanilla `ui::button_as`.
#[inline]
fn mc_btn_text_y(y: f32, h: f32, scale: f32) -> f32 {
    (y + (h - 8.0 * scale) * 0.5).round()
}

fn wrap_lines(atlas: &HudAtlas, text: &str, max_w: f32, max_lines: usize) -> Vec<String> {
    let mut lines = Vec::new();
    for para in text.split('\n') {
        let trimmed = para.trim();
        if trimmed.is_empty() {
            if !lines.is_empty() && lines.len() < max_lines {
                lines.push(String::new());
            }
            continue;
        }
        let mut cur = String::new();
        for word in trimmed.split_whitespace() {
            let prev = cur.len();
            if prev != 0 {
                cur.push(' ');
            }
            cur.push_str(word);
            if prev != 0 && atlas.font.width(&cur) > max_w {
                cur.truncate(prev);
                lines.push(cur);
                if lines.len() >= max_lines {
                    return lines;
                }
                cur = word.to_owned();
            }
        }
        if !cur.is_empty() {
            lines.push(cur);
            if lines.len() >= max_lines {
                return lines;
            }
        }
    }
    lines
}

impl Game<'_> {
    /// True when the reworked ShulkDS dual-screen Settings UI should drive both screens.
    #[inline]
    pub(super) fn shulkds_options_split_active(&self) -> bool {
        self.shulkds.config.enabled
            && self.screen == Screen::Options
            && self.ui.options.shulkds_split_supported()
    }

    pub(super) fn shulkds_options_framebuffer(&self) -> [i32; 2] {
        self.renderer.as_ref().map_or([1280, 720], |r| {
            [r.config.width as i32, r.config.height as i32]
        })
    }

    fn refresh_shulkds_options_model(&mut self) -> Arc<ShulkdsPageModel> {
        let model = self
            .ui
            .options
            .shulkds_page_model(&self.settings, &self.gui.atlas);
        let gfx_page = matches!(
            model.page,
            Page::Graphics | Page::GraphicsAdvanced | Page::GraphicsHdr
        )
        .then(|| self.ui.options.graphics_page_active());
        let pkey = page_identity_key(&model, gfx_page, self.ui.options.shulkds_search_value());
        if pkey != self.shulkds_options.last_page_key {
            self.shulkds_options.last_page_key = pkey;
            self.shulkds_options.confirm_reset = false;
            self.shulkds_options.scroll = 0.0;
            self.shulkds_options.focus_row = model.rows.iter().position(is_selectable).unwrap_or(0);
        } else if !model.rows.is_empty() {
            self.shulkds_options.focus_row =
                self.shulkds_options.focus_row.min(model.rows.len() - 1);
            if !is_selectable(&model.rows[self.shulkds_options.focus_row])
                && let Some(idx) = model.rows.iter().position(is_selectable)
            {
                self.shulkds_options.focus_row = idx;
            }
        }
        if let Some(label) = self.ui.options.shulkds_take_reveal()
            && let Some(idx) = model
                .rows
                .iter()
                .position(|row| is_selectable(row) && row.label == label)
        {
            self.shulkds_options.focus_row = idx;
            self.shulkds_options.reveal_focus = true;
        }
        self.shulkds_options.remember_model(model)
    }

    fn build_focused_info<'a>(&self, model: &'a ShulkdsPageModel) -> FocusedInfo<'a> {
        let waiting_bind = self.ui.options.shulkds_waiting_for_bind();
        let is_skin_page = model.page == Page::Skin;
        let focused = model
            .rows
            .get(self.shulkds_options.focus_row)
            .filter(|r| is_selectable(r));
        if let Some(row) = focused {
            let value = match &row.kind {
                ShulkdsOptKind::Slider { value_text, .. }
                | ShulkdsOptKind::ShaderSlider { value_text, .. }
                | ShulkdsOptKind::GraphicsSlider { value_text, .. }
                | ShulkdsOptKind::GraphicsToggle { value_text, .. }
                | ShulkdsOptKind::GraphicsAction { value_text, .. }
                | ShulkdsOptKind::Toggle { value_text, .. } => {
                    (!value_text.is_empty()).then_some(value_text.as_str())
                }
                ShulkdsOptKind::Action { value, .. } => value.as_deref(),
                ShulkdsOptKind::Language { selected, .. } => (!*selected).then_some("Select"),
                ShulkdsOptKind::Pack { selected, .. } => {
                    Some(if *selected { "Enabled" } else { "Available" })
                }
                _ => None,
            };
            let title = clean_label(&row.label);
            let raw_desc = if !row.tooltip.trim().is_empty() {
                row.tooltip.as_str()
            } else {
                fallback_row_description(title).unwrap_or(&model.description)
            };
            // Avoid repeating the exact title as the first line of the description (SDS-019).
            let desc = match raw_desc.split_once('\n') {
                Some((first, rest)) if first.trim() == title.trim() => rest.trim_start(),
                _ => raw_desc,
            };
            let pack_icon = match &row.kind {
                ShulkdsOptKind::Pack {
                    index, selected, ..
                } => Some((*selected, *index)),
                _ => None,
            };
            FocusedInfo {
                title,
                value,
                description: desc,
                badge: row.badge,
                preview_key: row.preview_key,
                pack_icon,
                is_skin_page,
                waiting_bind,
            }
        } else {
            FocusedInfo {
                title: &model.title,
                value: None,
                description: &model.description,
                badge: None,
                preview_key: if is_skin_page { "skin" } else { "" },
                pack_icon: None,
                is_skin_page,
                waiting_bind,
            }
        }
    }

    fn upload_preview_patch(&mut self, batch: &mut HudBatch, key: &'static str) -> PreviewMode {
        let atlas = &self.gui.atlas;
        let Some(rect) = atlas.sprites.get(SHULKDS_OPTION_PREVIEW_SPRITE) else {
            return PreviewMode::Missing;
        };
        if let Some((uploaded, mode)) = self.shulkds_options.uploaded_preview
            && uploaded == key
        {
            return mode;
        }
        let Some(pixels) = self.shulkds_options.preview_pixels(key) else {
            return PreviewMode::Missing;
        };
        let patch = |u: f32, v: f32, data: &[u8]| Patch {
            x: (u * atlas.width as f32).round() as u32,
            y: (v * atlas.height as f32).round() as u32,
            width: SHULKDS_OPTION_PREVIEW_W,
            height: SHULKDS_OPTION_PREVIEW_H,
            rgba: data.to_vec(),
        };
        batch.patches.push(patch(rect.u0, rect.v0, &pixels.first));
        let mode = if let Some(second) = &pixels.second
            && let Some(rect) = atlas.sprites.get(SHULKDS_OPTION_PREVIEW_B_SPRITE)
        {
            batch.patches.push(patch(rect.u0, rect.v0, second));
            PreviewMode::Fade
        } else {
            PreviewMode::Static
        };
        self.shulkds_options.preview_fade_started = std::time::Instant::now();
        self.shulkds_options.uploaded_preview = Some((key, mode));
        mode
    }

    /// Computes `(blend_b_0_to_1, show_label_b)` for a smooth 5.0 s A/B crossfade loop.
    fn preview_fade_phase(elapsed_s: f32) -> (f32, bool) {
        let cycle = 5.0_f32;
        let hold = 1.8_f32;
        let fade = 0.7_f32;
        let t = elapsed_s.rem_euclid(cycle);
        let smooth = |u: f32| {
            let u = u.clamp(0.0, 1.0);
            u * u * (3.0 - 2.0 * u)
        };
        if t < hold {
            (0.0, false)
        } else if t < hold + fade {
            let k = smooth((t - hold) / fade);
            (k, k >= 0.5)
        } else if t < hold * 2.0 + fade {
            (1.0, true)
        } else {
            let k = 1.0 - smooth((t - (hold * 2.0 + fade)) / fade);
            (k, k >= 0.5)
        }
    }

    /// Top-screen Legacy4J showcase panel for ShulkDS Settings (Title & In-Game Pause).
    pub(super) fn draw_shulkds_options_top(&mut self, batch: &mut HudBatch) {
        self.watch_pack_folder();
        self.poll_diagnostics();
        self.show_skin_cloud();
        let model = self.refresh_shulkds_options_model();
        self.shulkds_options.prepared_for_bottom = true;
        let info = self.build_focused_info(&model);
        let (w, h) = (batch.width, batch.height);
        let in_world = self.title.is_none();

        batch.fill(
            &self.gui.atlas,
            0.0,
            0.0,
            w,
            h,
            if in_world {
                COL_SCRIM_WORLD
            } else {
                COL_SCRIM_TITLE
            },
        );

        // Snug outer panel whose height matches the exact 16:9 preview + header + footer (no dead void).
        let outer_w = (w - 30.0).clamp(280.0, 428.0);
        let inner_w = outer_w - PANEL_PAD * 2.0;
        let gap = 7.0;
        let img_pad = 2.0;
        let max_preview_w = ((inner_w - gap) * 0.57).floor();
        let img_w = max_preview_w - img_pad * 2.0;
        let img_h = (img_w * 9.0 / 16.0).floor();
        let body_h = img_h + img_pad * 2.0;

        let search_extra = if self.shulkds_osk_open() && self.ui.options.shulkds_search_supported()
        {
            22.0
        } else {
            0.0
        };
        let head_h = 15.0;
        let foot_h = 12.0;
        let outer_h =
            (PANEL_PAD * 2.0 + head_h + search_extra + body_h + foot_h + 6.0).min(h - 14.0);
        let cx = ((w - outer_w) * 0.5).floor();
        let cy = ((h - outer_h) * 0.5).floor();
        draw_lce_panel(batch, &self.gui.atlas, cx, cy, outer_w, outer_h);

        let inner_x = cx + PANEL_PAD;
        let head_y = cy + PANEL_PAD;

        // Breadcrumb header (crisp 1.0 text across full panel width, no top-right tag)
        let crumb = model
            .breadcrumbs
            .iter()
            .map(|c| clean_label(c))
            .collect::<Vec<_>>()
            .join(" > ");
        let crumb_fit = fit_text(&self.gui.atlas, &crumb, (inner_w - 4.0).max(40.0));
        batch.text_scaled(
            &self.gui.atlas,
            &crumb_fit,
            inner_x + 1.0,
            head_y + 2.0,
            1.0,
            COL_TEXT_DARK,
            false,
        );

        let mut body_y = head_y + head_h + 1.0;

        // Optional mirrored Search bar when bottom keyboard is active.
        if search_extra > 0.0 {
            let search_h = 17.0;
            let sprite = "gui/sprites/widget/text_field_highlighted";
            if self.gui.atlas.sprites.contains_key(sprite) {
                ui::nine_slice(
                    batch,
                    &self.gui.atlas,
                    sprite,
                    inner_x,
                    body_y,
                    inner_w,
                    search_h,
                    u32::MAX,
                );
            } else {
                draw_value_pill(batch, &self.gui.atlas, inner_x, body_y, inner_w, search_h);
            }
            let sv = self.ui.options.shulkds_search_value();
            let shown = if sv.is_empty() {
                "Type to filter options...".to_owned()
            } else {
                format!("{sv}|")
            };
            batch.text_scaled(
                &self.gui.atlas,
                &fit_text(&self.gui.atlas, &shown, inner_w - 12.0),
                inner_x + 6.0,
                body_y + 4.5,
                1.0,
                if sv.is_empty() {
                    COL_TEXT_MUTED_DARK
                } else {
                    COL_TEXT_WHITE
                },
                true,
            );
            body_y += search_extra;
        }

        // Left preview frame & Right dark stone info card share IDENTICAL top and bottom edges.
        let left_w = img_w + img_pad * 2.0;
        let px = inner_x + img_pad;
        let py = body_y + img_pad;
        draw_stone_card(
            batch,
            &self.gui.atlas,
            [inner_x, body_y, left_w, body_h],
            false,
        );

        if info.is_skin_page {
            batch.fill(&self.gui.atlas, px, py, img_w, img_h, rgba(36, 36, 40, 255));
            self.draw_title_player_in(
                batch,
                [px, py, px + img_w, py + img_h],
                (img_h * 0.40).clamp(26.0, 50.0),
                false,
            );
            let skin_lbl = "LIVE 3D";
            let slw = self.gui.atlas.font.width(skin_lbl) * 0.8 + 8.0;
            batch.fill(
                &self.gui.atlas,
                px + 4.0,
                py + 4.0,
                slw,
                11.0,
                COL_OVERLAY_BG,
            );
            batch.text_scaled(
                &self.gui.atlas,
                skin_lbl,
                px + 8.0,
                py + 6.5,
                0.8,
                COL_GREEN_TEXT,
                true,
            );
        } else if let Some((selected, index)) = info.pack_icon {
            // Resource Packs: show the focused pack's icon centered in the dark stone frame.
            let dark = horizon_client::hud::shulkds_dark_mode();
            let well_col = if dark {
                rgba(30, 32, 36, 255)
            } else {
                rgba(48, 48, 54, 255)
            };
            batch.fill(&self.gui.atlas, px, py, img_w, img_h, well_col);
            let side = (img_h - 14.0).floor().max(24.0);
            let ix = (px + (img_w - side) * 0.5).floor();
            let iy = (py + (img_h - side) * 0.5).floor();
            if let Some(icon_rgba) = self.ui.options.shulkds_pack_icon(selected, index)
                && let Some(rect) = self.gui.atlas.sprites.get("horizon/pack-icon0").copied()
            {
                let sx = (rect.u0 * self.gui.atlas.width as f32).round() as u32;
                let sy = (rect.v0 * self.gui.atlas.height as f32).round() as u32;
                batch.patches.push(Patch {
                    x: sx,
                    y: sy,
                    width: horizon_client::hud::PACK_ICON_SIZE,
                    height: horizon_client::hud::PACK_ICON_SIZE,
                    rgba: icon_rgba.to_vec(),
                });
                batch.sprite_scaled(
                    &self.gui.atlas,
                    "horizon/pack-icon0",
                    ix,
                    iy,
                    side,
                    side,
                    u32::MAX,
                );
            } else if self.gui.atlas.sprites.contains_key("misc/unknown_pack") {
                batch.sprite_scaled(
                    &self.gui.atlas,
                    "misc/unknown_pack",
                    ix,
                    iy,
                    side,
                    side,
                    u32::MAX,
                );
            }
        } else {
            let mode = if info.preview_key.is_empty() {
                PreviewMode::Missing
            } else {
                self.upload_preview_patch(batch, info.preview_key)
            };
            if matches!(mode, PreviewMode::Missing) {
                // No correlating preview image for this setting: draw a recessed box with "NO PREVIEW".
                let dark = horizon_client::hud::shulkds_dark_mode();
                let well_col = if dark {
                    rgba(30, 32, 36, 255)
                } else {
                    rgba(116, 116, 116, 255)
                };
                let text_col = if dark {
                    rgba(128, 132, 140, 255)
                } else {
                    rgba(218, 218, 222, 255)
                };
                batch.fill(&self.gui.atlas, px, py, img_w, img_h, well_col);
                let lbl = "NO PREVIEW";
                let lscale = 1.0_f32;
                let lw = self.gui.atlas.font.width(lbl) * lscale;
                batch.text_scaled(
                    &self.gui.atlas,
                    lbl,
                    (px + (img_w - lw) * 0.5).floor(),
                    (py + (img_h - 9.0 * lscale) * 0.5).floor(),
                    lscale,
                    text_col,
                    true,
                );
            } else if matches!(mode, PreviewMode::Fade) {
                let elapsed_s = self
                    .shulkds_options
                    .preview_fade_started
                    .elapsed()
                    .as_secs_f32();
                let (blend_b, show_b) = Self::preview_fade_phase(elapsed_s);
                batch.sprite_scaled(
                    &self.gui.atlas,
                    SHULKDS_OPTION_PREVIEW_SPRITE,
                    px,
                    py,
                    img_w,
                    img_h,
                    u32::MAX,
                );
                let alpha_b = (blend_b * 255.0).round() as u8;
                if alpha_b > 0 {
                    batch.sprite_scaled(
                        &self.gui.atlas,
                        SHULKDS_OPTION_PREVIEW_B_SPRITE,
                        px,
                        py,
                        img_w,
                        img_h,
                        rgba(255, 255, 255, alpha_b),
                    );
                }
                if let Some((left_lbl, right_lbl)) = comparison_labels(info.preview_key) {
                    let active_lbl = if show_b { right_lbl } else { left_lbl };
                    let lscale = 0.85;
                    let lw = self.gui.atlas.font.width(active_lbl) * lscale + 8.0;
                    batch.fill(
                        &self.gui.atlas,
                        px + 4.0,
                        py + 4.0,
                        lw,
                        12.0,
                        COL_OVERLAY_BG,
                    );
                    batch.text_scaled(
                        &self.gui.atlas,
                        active_lbl,
                        px + 8.0,
                        py + 6.5,
                        lscale,
                        if show_b {
                            COL_TEXT_FOCUS
                        } else {
                            COL_TEXT_WHITE
                        },
                        true,
                    );
                }
            } else {
                batch.sprite_scaled(
                    &self.gui.atlas,
                    SHULKDS_OPTION_PREVIEW_SPRITE,
                    px,
                    py,
                    img_w,
                    img_h,
                    u32::MAX,
                );
                // Comparison labels only (no duplicate value pill over the image).
                if let Some((left_lbl, right_lbl)) = comparison_labels(info.preview_key) {
                    let lscale = 0.8;
                    let lw = self.gui.atlas.font.width(left_lbl) * lscale + 8.0;
                    batch.fill(
                        &self.gui.atlas,
                        px + 4.0,
                        py + img_h - 14.0,
                        lw,
                        11.0,
                        COL_OVERLAY_BG,
                    );
                    batch.text_scaled(
                        &self.gui.atlas,
                        left_lbl,
                        px + 8.0,
                        py + img_h - 11.5,
                        lscale,
                        COL_TEXT_WHITE,
                        true,
                    );
                    let rw = self.gui.atlas.font.width(right_lbl) * lscale + 8.0;
                    batch.fill(
                        &self.gui.atlas,
                        px + img_w - rw - 4.0,
                        py + img_h - 14.0,
                        rw,
                        11.0,
                        COL_OVERLAY_BG,
                    );
                    batch.text_scaled(
                        &self.gui.atlas,
                        right_lbl,
                        px + img_w - rw,
                        py + img_h - 11.5,
                        lscale,
                        COL_TEXT_FOCUS,
                        true,
                    );
                }
            }
        }

        // Right dark stone info card (matches Map tab right column & Opt slider cards).
        let ix = inner_x + left_w + gap;
        let iw = (inner_x + inner_w - ix).max(80.0);
        draw_stone_card(batch, &self.gui.atlas, [ix, body_y, iw, body_h], false);

        let tx = ix + 8.0;
        let mut ty = body_y + 8.0;
        let tw = iw - 16.0;
        for line in wrap_lines(&self.gui.atlas, info.title, tw, 2) {
            batch.text_scaled(&self.gui.atlas, &line, tx, ty, 1.0, COL_TEXT_WHITE, true);
            ty += 11.0;
        }
        ty += 2.0;

        let mut chip_x = tx;
        if let Some(val) = info.value {
            let vfit = fit_text(&self.gui.atlas, val, tw * 0.72);
            let vw = self.gui.atlas.font.width(&vfit) * 0.85 + 8.0;
            draw_value_pill(batch, &self.gui.atlas, chip_x, ty, vw, 12.0);
            batch.text_scaled(
                &self.gui.atlas,
                &vfit,
                chip_x + 4.0,
                ty + 2.5,
                0.85,
                COL_TEXT_FOCUS,
                false,
            );
            chip_x += vw + 4.0;
        }
        if let Some(badge) = info.badge
            && info.value != Some(badge)
        {
            let bw = self.gui.atlas.font.width(badge) * 0.82 + 8.0;
            if chip_x + bw <= ix + iw - 6.0 {
                draw_value_pill(batch, &self.gui.atlas, chip_x, ty, bw, 12.0);
                batch.text_scaled(
                    &self.gui.atlas,
                    badge,
                    chip_x + 4.0,
                    ty + 2.5,
                    0.82,
                    badge_text_color(badge),
                    false,
                );
            }
        }
        if info.value.is_some() || info.badge.is_some() {
            ty += 16.0;
        }

        batch.fill(&self.gui.atlas, tx, ty, tw, 1.0, rgba(78, 78, 86, 255));
        ty += 5.0;

        let desc_avail_h = (body_y + body_h - ty - 6.0).max(12.0);
        let desc_scale = 0.88;
        let line_step = 10.0;
        let max_lines = (desc_avail_h / line_step).floor().max(1.0) as usize;
        let instructions = info.waiting_bind.as_ref().map(|b| {
            if self.ui.options.selected_pad_action.is_some() {
                format!(
                    "Press a gamepad button for \"{b}\".\n\nIts current button again unbinds it. \
                     Start cancels."
                )
            } else {
                format!("Press any key to rebind \"{b}\".\n\nEsc unbinds it. B cancels.")
            }
        });
        let desc_text = instructions.as_deref().unwrap_or(info.description);
        let desc_w = tw / desc_scale;
        for line in wrap_lines(&self.gui.atlas, desc_text, desc_w, max_lines) {
            batch.text_scaled(
                &self.gui.atlas,
                &line,
                tx,
                ty,
                desc_scale,
                COL_TEXT_SOFT,
                false,
            );
            ty += line_step;
        }

        // Crisp centered footer controls hint
        let fy = body_y + body_h + 6.0;
        let pages_hint;
        let hint = if self.ui.options.selected_pad_action.is_some() {
            "Press a button to bind  |  Current button: Unbind  |  Start: Cancel"
        } else if info.waiting_bind.is_some() {
            "Press a key to bind  |  Esc: Unbind  |  B: Cancel"
        } else if self.shulkds_options.confirm_reset {
            "X: Reset every binding  |  B: Keep them"
        } else if self.ui.options.page() == horizon_client::options_ui::Page::PadBinds {
            "D-Pad / Stick: Browse  |  A: Rebind  |  Y: Unbind  |  X: Reset This  |  B: Back"
        } else if self.ui.options.page() == horizon_client::options_ui::Page::KeyBinds {
            "D-Pad / Stick: Browse  |  A: Rebind  |  Y: Search  |  X: Reset This  |  B: Back"
        } else {
            // Only what the buttons do here.
            let options = &self.ui.options;
            let mut parts = vec!["D-Pad: Browse", "A: Select"];
            if model.page != Page::Main {
                parts.push("Left/Right: Change");
            }
            if options.shulkds_search_supported() {
                parts.push("Y: Search");
            }
            if options.shulkds_can_undo_graphics() {
                parts.push("X: Undo");
            } else if !options.shulkds_search_value().is_empty() {
                parts.push("X: Clear Search");
            }
            parts.push("B: Back");
            pages_hint = parts.join("  |  ");
            &pages_hint
        };
        let hscale = 0.82;
        let hint_w = self.gui.atlas.font.width(hint) * hscale;
        batch.text_scaled(
            &self.gui.atlas,
            hint,
            cx + ((outer_w - hint_w) * 0.5).max(8.0),
            fy + 1.0,
            hscale,
            COL_TEXT_MUTED_LIGHT,
            false,
        );
    }

    /// Bottom-screen reworked Options menu styled with balanced Legacy4J bevels & official buttons.
    pub(super) fn draw_shulkds_options_bottom(
        &mut self,
        batch: &mut HudBatch,
        rect: &ViewportRect,
    ) {
        let snapshot = self.shulkds_options.bottom_model();
        if snapshot.is_none() {
            self.watch_pack_folder();
            self.poll_diagnostics();
        }
        let (bx, by, bw, bh) = (rect.x, rect.y, rect.width, rect.height);
        self.draw_shulkds_bottom_backdrop(batch, rect);

        if self.shulkds_osk_open() {
            self.draw_shulkds_bottom_osk(batch, [bx, by, bw, bh]);
            return;
        }

        let model = snapshot.unwrap_or_else(|| self.refresh_shulkds_options_model());
        self.shulkds_options.hits.clear();
        self.shulkds_options.slider_tracks.clear();

        // Outer Legacy4J light-grey panel with generous balanced padding inside its bevel.
        let outer_pad = 6.0;
        let ox = bx + outer_pad;
        let oy = by + outer_pad;
        let ow = (bw - outer_pad * 2.0).max(140.0);
        let oh = (bh - outer_pad * 2.0).max(120.0);
        draw_lce_panel(batch, &self.gui.atlas, ox, oy, ow, oh);

        let ix = ox + PANEL_PAD;
        let iw = (ow - PANEL_PAD * 2.0).max(120.0);

        // 1. Header Row
        let hy = oy + PANEL_PAD;
        let mut title_x = ix + 1.0;
        if model.can_back {
            let back_r = [ix, hy, 20.0, HEADER_H];
            draw_mc_button(batch, &self.gui.atlas, back_r, true, false);
            batch.text_scaled(
                &self.gui.atlas,
                "<",
                back_r[0] + 7.0,
                mc_btn_text_y(back_r[1], back_r[3], 1.0),
                1.0,
                COL_TEXT_WHITE,
                true,
            );
            self.shulkds_options.hits.push(OptHitRect {
                rect: back_r,
                action: OptHitAction::Back,
            });
            title_x = back_r[0] + back_r[2] + 6.0;
        }

        let mut right_edge = ix + iw;
        if self.ui.options.shulkds_search_supported() {
            let has_q = !self.ui.options.shulkds_search_value().is_empty();
            if has_q {
                let clr_r = [right_edge - 17.0, hy, 17.0, HEADER_H];
                draw_mc_button(batch, &self.gui.atlas, clr_r, true, false);
                batch.text_scaled(
                    &self.gui.atlas,
                    "x",
                    clr_r[0] + 6.0,
                    mc_btn_text_y(clr_r[1], clr_r[3], 1.0),
                    1.0,
                    COL_RED_TEXT,
                    true,
                );
                self.shulkds_options.hits.push(OptHitRect {
                    rect: clr_r,
                    action: OptHitAction::ClearSearch,
                });
                right_edge -= 19.0;
            }
            let srch_lbl = if has_q {
                fit_text(
                    &self.gui.atlas,
                    self.ui.options.shulkds_search_value(),
                    56.0,
                )
            } else {
                "Find".to_owned()
            };
            let sw = (self.gui.atlas.font.width(&srch_lbl) * 0.9 + 12.0).clamp(34.0, 72.0);
            let sr = [right_edge - sw, hy, sw, HEADER_H];
            draw_mc_button(batch, &self.gui.atlas, sr, true, has_q);
            let lw = self.gui.atlas.font.width(&srch_lbl) * 0.9;
            batch.text_scaled(
                &self.gui.atlas,
                &srch_lbl,
                sr[0] + (sr[2] - lw) * 0.5,
                mc_btn_text_y(sr[1], sr[3], 0.9),
                0.9,
                if has_q {
                    COL_TEXT_FOCUS
                } else {
                    COL_TEXT_WHITE
                },
                true,
            );
            self.shulkds_options.hits.push(OptHitRect {
                rect: sr,
                action: OptHitAction::Search,
            });
            right_edge -= sw + 3.0;
        }
        if self.ui.options.shulkds_can_undo_graphics() {
            let ur = [right_edge - 36.0, hy, 36.0, HEADER_H];
            draw_mc_button(batch, &self.gui.atlas, ur, true, false);
            let lw = self.gui.atlas.font.width("Undo") * 0.9;
            batch.text_scaled(
                &self.gui.atlas,
                "Undo",
                ur[0] + (ur[2] - lw) * 0.5,
                mc_btn_text_y(ur[1], ur[3], 0.9),
                0.9,
                COL_AMBER_TEXT,
                true,
            );
            self.shulkds_options.hits.push(OptHitRect {
                rect: ur,
                action: OptHitAction::UndoGraphics,
            });
            right_edge -= 39.0;
        }

        let header_title = fit_text(
            &self.gui.atlas,
            clean_label(&model.title),
            (right_edge - title_x - 4.0).max(40.0),
        );
        batch.text_scaled(
            &self.gui.atlas,
            &header_title,
            title_x,
            hy + 5.5,
            1.0,
            COL_TEXT_DARK,
            false,
        );

        // 2. Optional Graphics Sub-Page Chip Bar
        let mut list_top = hy + HEADER_H + 5.0;
        let is_gfx = matches!(
            model.page,
            Page::Graphics | Page::GraphicsAdvanced | Page::GraphicsHdr
        );
        if is_gfx {
            let pages = self.ui.options.shulkds_graphics_pages(&self.settings);
            let n_pages = pages.len().max(1) as f32;
            let gap = 2.0;
            let chip_w = ((iw - gap * (n_pages - 1.0)) / n_pages).floor();
            for (ci, (gp, active)) in pages.into_iter().enumerate() {
                let short = match gp {
                    graphics_ui::Page::General => "General",
                    graphics_ui::Page::Quality => "Quality",
                    graphics_ui::Page::Performance => "Performance",
                    graphics_ui::Page::Advanced => "Advanced",
                    graphics_ui::Page::Hdr => "HDR",
                };
                let r = [
                    ix + ci as f32 * (chip_w + gap),
                    list_top,
                    chip_w,
                    CHIP_BAR_H,
                ];
                draw_mc_button(batch, &self.gui.atlas, r, true, active);
                // The longest name is drawn smaller rather than cut.
                let scale =
                    ((chip_w - 4.0) / self.gui.atlas.font.width(short).max(1.0)).clamp(0.6, 0.85);
                let lbl = fit_text(&self.gui.atlas, short, (chip_w - 4.0) / scale + 0.5);
                let lw = self.gui.atlas.font.width(&lbl) * scale;
                batch.text_scaled(
                    &self.gui.atlas,
                    &lbl,
                    r[0] + (r[2] - lw) * 0.5,
                    mc_btn_text_y(r[1], r[3], scale),
                    scale,
                    if active {
                        COL_TEXT_FOCUS
                    } else {
                        COL_TEXT_WHITE
                    },
                    true,
                );
                self.shulkds_options.hits.push(OptHitRect {
                    rect: r,
                    action: OptHitAction::GraphicsPage(gp),
                });
            }
            list_top += CHIP_BAR_H + 3.0;
        }

        // 3. Optional Waiting-For-Keybind Banner
        if let Some(bind_name) = self.ui.options.shulkds_waiting_for_bind() {
            let bh_banner = 17.0;
            let resets = self.ui.options.shulkds_can_reset_keys();
            let default_w = if resets { 52.0 } else { 0.0 };
            let br = [ix, list_top, iw - default_w, bh_banner];
            draw_stone_card(batch, &self.gui.atlas, br, true);
            let msg = fit_text(
                &self.gui.atlas,
                &format!("Binding: {bind_name} (tap to cancel)"),
                (br[2] - 10.0) / 0.85,
            );
            batch.text_scaled(
                &self.gui.atlas,
                &msg,
                br[0] + 5.0,
                br[1] + 4.5,
                0.85,
                COL_TEXT_FOCUS,
                true,
            );
            self.shulkds_options.hits.push(OptHitRect {
                rect: br,
                action: OptHitAction::CancelBind,
            });
            if resets {
                let dr = [
                    ix + iw - default_w + 2.0,
                    list_top,
                    default_w - 2.0,
                    bh_banner,
                ];
                draw_mc_button(batch, &self.gui.atlas, dr, true, false);
                let lw = self.gui.atlas.font.width("Default") * 0.9;
                batch.text_scaled(
                    &self.gui.atlas,
                    "Default",
                    dr[0] + (dr[2] - lw) * 0.5,
                    mc_btn_text_y(dr[1], dr[3], 0.9),
                    0.9,
                    COL_TEXT_WHITE,
                    true,
                );
                self.shulkds_options.hits.push(OptHitRect {
                    rect: dr,
                    action: OptHitAction::ResetWaitingBind,
                });
            }
            list_top += bh_banner + 3.0;
        }
        if self.shulkds_options.confirm_reset {
            let br = [ix, list_top, iw, 17.0];
            draw_stone_card(batch, &self.gui.atlas, br, true);
            let msg = fit_text(
                &self.gui.atlas,
                "Reset every binding to its default?",
                (iw - 10.0) / 0.85,
            );
            batch.text_scaled(
                &self.gui.atlas,
                &msg,
                br[0] + 5.0,
                br[1] + 4.5,
                0.85,
                COL_AMBER_TEXT,
                true,
            );
            list_top += 20.0;
        }

        // 4. Recessed List / Grid Container with clean symmetric inset margins inside its bevel
        let dock_y = oy + oh - DOCK_H - PANEL_PAD;
        let list_bottom = dock_y - 5.0;
        let list_h = (list_bottom - list_top).max(40.0);
        let scrollbar_w = 5.0;
        let content_x = ix + RECESS_PAD;
        let content_y = list_top + RECESS_PAD;
        let content_w = iw - RECESS_PAD * 2.0 - scrollbar_w - SCROLLBAR_GAP;
        let content_h = list_h - RECESS_PAD * 2.0;
        self.shulkds_options.list_bounds = [content_x, content_y, content_w, content_h];

        draw_lce_recess(batch, &self.gui.atlas, ix, list_top, iw, list_h);

        if model.is_root {
            self.draw_root_grid(batch, &model, content_x, content_y, content_w, content_h);
        } else {
            self.draw_options_list(batch, &model, content_x, content_y, content_w, content_h);
        }

        // Inset stone scrollbar inside the recess (never touches outer white bevel)
        let sx = ix + iw - RECESS_PAD - scrollbar_w;
        let sy = content_y;
        let sh = content_h;
        batch.fill(&self.gui.atlas, sx, sy, scrollbar_w, sh, COL_STONE_LO);
        if self.shulkds_options.max_scroll > 0.5 {
            let total = sh + self.shulkds_options.max_scroll;
            let thumb_h = (sh * (sh / total)).clamp(14.0, sh);
            let frac =
                (self.shulkds_options.scroll / self.shulkds_options.max_scroll).clamp(0.0, 1.0);
            let ty = sy + frac * (sh - thumb_h);
            batch.fill(
                &self.gui.atlas,
                sx,
                ty,
                scrollbar_w,
                thumb_h,
                rgba(162, 162, 166, 255),
            );
            batch.fill(
                &self.gui.atlas,
                sx,
                ty,
                scrollbar_w - 1.0,
                thumb_h - 1.0,
                rgba(218, 218, 222, 255),
            );
            self.shulkds_options.hits.push(OptHitRect {
                rect: [sx - 4.0, sy, scrollbar_w + 8.0, sh],
                action: OptHitAction::Scrollbar,
            });
        } else {
            // Subtle muted full bar when everything fits without scrolling
            batch.fill(
                &self.gui.atlas,
                sx + 1.0,
                sy + 1.0,
                scrollbar_w - 2.0,
                (sh - 2.0).max(0.0),
                rgba(58, 58, 62, 255),
            );
        }

        // 5. Bottom Dock (official Minecraft 9-slice buttons)
        let can_reset = self.ui.options.shulkds_can_reset_keys();
        let mut btns: Vec<(&str, OptHitAction)> = Vec::new();
        if self.shulkds_options.confirm_reset {
            // Yes is where Back was, so a second tap on Reset All answers no.
            btns.push(("Yes, Reset", OptHitAction::ConfirmResetAll));
            btns.push(("No", OptHitAction::CancelResetAll));
            btns.push(("Cancel", OptHitAction::CancelResetAll));
        }
        let asking = !btns.is_empty();
        if !asking && model.can_back {
            btns.push(("Back", OptHitAction::Back));
        }
        if !asking && can_reset {
            btns.push(("Reset All", OptHitAction::ResetAll));
        }
        if !asking {
            btns.push(("Done", OptHitAction::Done));
        }
        let gap = 4.0;
        let bw_each =
            ((iw - gap * (btns.len().saturating_sub(1) as f32)) / btns.len() as f32).floor();
        for (i, (lbl, act)) in btns.into_iter().enumerate() {
            let r = [ix + i as f32 * (bw_each + gap), dock_y, bw_each, DOCK_H];
            draw_mc_button(batch, &self.gui.atlas, r, true, false);
            let tw = self.gui.atlas.font.width(lbl);
            batch.text_scaled(
                &self.gui.atlas,
                lbl,
                r[0] + (r[2] - tw) * 0.5,
                mc_btn_text_y(r[1], r[3], 1.0),
                1.0,
                COL_TEXT_WHITE,
                true,
            );
            self.shulkds_options.hits.push(OptHitRect {
                rect: r,
                action: act,
            });
        }
    }

    fn draw_root_grid(
        &mut self,
        batch: &mut HudBatch,
        model: &ShulkdsPageModel,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
    ) {
        let mut content_h = 0.0f32;
        let mut grid_rows: Vec<usize> = Vec::new();
        let mut placements: Vec<(usize, [f32; 4], bool)> = Vec::new();
        let col_w = ((w - ROOT_TILE_GAP) * 0.5).floor();
        let col2_w = w - col_w - ROOT_TILE_GAP;
        for (idx, row) in model.rows.iter().enumerate() {
            if matches!(row.kind, ShulkdsOptKind::Slider { .. }) {
                placements.push((idx, [0.0, content_h, w, ROW_H_SLIDER], true));
                content_h += ROW_H_SLIDER + ROOT_TILE_GAP;
            } else if is_selectable(row) {
                grid_rows.push(idx);
            }
        }
        for (gi, &idx) in grid_rows.iter().enumerate() {
            let r = gi / 2;
            let c = gi % 2;
            let ry = content_h + r as f32 * (ROOT_TILE_H + ROOT_TILE_GAP);
            let rx = if c == 0 { 0.0 } else { col_w + ROOT_TILE_GAP };
            let rw = if c == 0 { col_w } else { col2_w };
            placements.push((idx, [rx, ry, rw, ROOT_TILE_H], false));
        }
        if !grid_rows.is_empty() {
            let nrows = grid_rows.len().div_ceil(2);
            content_h += nrows as f32 * ROOT_TILE_H + (nrows - 1) as f32 * ROOT_TILE_GAP;
        }
        self.shulkds_options.max_scroll = (content_h - h).max(0.0);
        self.shulkds_options.scroll = self
            .shulkds_options
            .scroll
            .clamp(0.0, self.shulkds_options.max_scroll);

        let scroll = self.shulkds_options.scroll;
        let clip_start = batch.vertices.len();
        for (idx, rel, is_slider) in placements {
            let rx = x + rel[0];
            let ry = y + rel[1] - scroll;
            let rw = rel[2];
            let rh = rel[3];
            if ry + rh <= y || ry >= y + h {
                continue;
            }
            let row = &model.rows[idx];
            let focused = self.shulkds_options.focus_row == idx;
            let hit_before = self.shulkds_options.hits.len();
            let track_before = self.shulkds_options.slider_tracks.len();
            if is_slider {
                self.draw_option_row(batch, idx, row, [rx, ry, rw, rh], focused);
                for hit in &mut self.shulkds_options.hits[hit_before..] {
                    let hy0 = hit.rect[1].max(y);
                    let hy1 = (hit.rect[1] + hit.rect[3]).min(y + h);
                    hit.rect[1] = hy0;
                    hit.rect[3] = (hy1 - hy0).max(0.0);
                }
                for (_, tr, _) in &mut self.shulkds_options.slider_tracks[track_before..] {
                    let ty0 = tr[1].max(y);
                    let ty1 = (tr[1] + tr[3]).min(y + h);
                    tr[1] = ty0;
                    tr[3] = (ty1 - ty0).max(0.0);
                }
                self.shulkds_options
                    .slider_tracks
                    .retain(|(_, tr, _)| tr[3] > 0.0);
                continue;
            }
            let is_shulkds_tile = row.icon == Some("shulkds/icon_settings");
            if is_shulkds_tile {
                let sprite = if focused {
                    "gui/sprites/widget/button_highlighted"
                } else {
                    "gui/sprites/widget/button"
                };
                let tint = if focused {
                    rgba(232, 148, 255, 255)
                } else {
                    rgba(204, 108, 255, 255)
                };
                if self.gui.atlas.sprites.contains_key(sprite) {
                    ui::nine_slice_scaled(
                        batch,
                        &self.gui.atlas,
                        sprite,
                        200,
                        20,
                        [3; 4],
                        rx,
                        ry,
                        rw,
                        rh,
                        tint,
                    );
                } else {
                    batch.fill(&self.gui.atlas, rx, ry, rw, rh, tint);
                }
            } else {
                draw_mc_button(
                    batch,
                    &self.gui.atlas,
                    [rx, ry, rw, rh],
                    row.active,
                    focused,
                );
            }
            let mut lx = rx + 5.0;
            if let Some(icon) = row.icon
                && self.gui.atlas.sprites.contains_key(icon)
            {
                let isz = 12.0;
                batch.sprite_scaled(
                    &self.gui.atlas,
                    icon,
                    lx,
                    ry + (rh - isz) * 0.5 - 0.5,
                    isz,
                    isz,
                    u32::MAX,
                );
                lx += isz + 5.0;
            }
            let short = root_tile_label(&row.label);
            let color = if !row.active {
                COL_TEXT_DISABLED
            } else if focused {
                COL_TEXT_FOCUS
            } else {
                COL_TEXT_WHITE
            };
            let (lines, scale) =
                tile_lines(&self.gui.atlas, &short, (rx + rw - lx - 4.0).max(16.0));
            let step = 9.0 * scale;
            let top = mc_btn_text_y(ry, rh - step * (lines.len() - 1) as f32, scale);
            for (i, line) in lines.iter().enumerate() {
                let ly = top + step * i as f32;
                batch.text_scaled(&self.gui.atlas, line, lx, ly, scale, color, true);
            }
            let hy0 = ry.max(y);
            let hy1 = (ry + rh).min(y + h);
            self.shulkds_options.hits.push(OptHitRect {
                rect: [rx, hy0, rw, (hy1 - hy0).max(0.0)],
                action: OptHitAction::Row(idx),
            });
        }
        batch.clip_since(clip_start, x, y, x + w, y + h);
    }

    fn draw_options_list(
        &mut self,
        batch: &mut HudBatch,
        model: &ShulkdsPageModel,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
    ) {
        let mut cy = 0.0f32;
        let mut offsets = Vec::with_capacity(model.rows.len());
        for row in &model.rows {
            let rh = list_row_height(&self.gui.atlas, row, w);
            offsets.push((cy, rh));
            cy += rh + ROW_GAP;
        }
        let content_h = (cy - ROW_GAP).max(0.0);
        self.shulkds_options.max_scroll = (content_h - h).max(0.0);
        if std::mem::take(&mut self.shulkds_options.reveal_focus) {
            self.ensure_shulkds_focus_visible(model);
        }
        self.shulkds_options.scroll = self
            .shulkds_options
            .scroll
            .clamp(0.0, self.shulkds_options.max_scroll);
        let scroll = self.shulkds_options.scroll;
        let clip_start = batch.vertices.len();
        for (idx, row) in model.rows.iter().enumerate() {
            let (rel_y, rh) = offsets[idx];
            let ry = y + rel_y - scroll;
            if ry + rh <= y || ry >= y + h {
                continue;
            }
            let focused = self.shulkds_options.focus_row == idx;
            let hit_before = self.shulkds_options.hits.len();
            let track_before = self.shulkds_options.slider_tracks.len();
            self.draw_option_row(batch, idx, row, [x, ry, w, rh], focused);
            for hit in &mut self.shulkds_options.hits[hit_before..] {
                let hy0 = hit.rect[1].max(y);
                let hy1 = (hit.rect[1] + hit.rect[3]).min(y + h);
                hit.rect[1] = hy0;
                hit.rect[3] = (hy1 - hy0).max(0.0);
            }
            for (_, tr, _) in &mut self.shulkds_options.slider_tracks[track_before..] {
                let ty0 = tr[1].max(y);
                let ty1 = (tr[1] + tr[3]).min(y + h);
                tr[1] = ty0;
                tr[3] = (ty1 - ty0).max(0.0);
            }
            self.shulkds_options
                .slider_tracks
                .retain(|(_, tr, _)| tr[3] > 0.0);
        }
        batch.clip_since(clip_start, x, y, x + w, y + h);
    }

    fn draw_option_row(
        &mut self,
        batch: &mut HudBatch,
        idx: usize,
        row: &ShulkdsOptRow,
        r: [f32; 4],
        focused: bool,
    ) {
        let [rx, ry, rw, rh] = r;
        let label = clean_label(&row.label);
        match &row.kind {
            ShulkdsOptKind::Header => {
                let lbl = fit_text(&self.gui.atlas, label, rw - 6.0);
                batch.text_scaled(
                    &self.gui.atlas,
                    &lbl,
                    rx + 2.0,
                    ry + 2.5,
                    0.9,
                    COL_TEXT_FOCUS,
                    true,
                );
                batch.fill(
                    &self.gui.atlas,
                    rx + 2.0,
                    ry + rh - 2.0,
                    rw - 4.0,
                    1.0,
                    rgba(96, 96, 100, 255),
                );
                return;
            }
            ShulkdsOptKind::Note => {
                let nscale = 0.82;
                let lines = wrap_lines(&self.gui.atlas, label, (rw - 8.0) / nscale, 3);
                for (li, line) in lines.iter().enumerate() {
                    batch.text_scaled(
                        &self.gui.atlas,
                        line,
                        rx + 3.0,
                        ry + 2.5 + li as f32 * 9.5,
                        nscale,
                        COL_TEXT_SOFT,
                        true,
                    );
                }
                return;
            }
            _ => {}
        }

        match &row.kind {
            ShulkdsOptKind::Slider {
                opt,
                pos,
                value_text,
            } => {
                self.draw_slider_contents(
                    batch,
                    idx,
                    label,
                    value_text,
                    *pos,
                    r,
                    row.active,
                    focused,
                    ActiveSlider::Opt(*opt),
                );
            }
            ShulkdsOptKind::GraphicsSlider {
                item,
                pos,
                value_text,
            } => {
                self.draw_slider_contents(
                    batch,
                    idx,
                    label,
                    value_text,
                    *pos,
                    r,
                    row.active,
                    focused,
                    ActiveSlider::Graphics(*item),
                );
            }
            ShulkdsOptKind::ShaderSlider {
                name,
                pos,
                value_text,
            } => {
                self.draw_slider_contents(
                    batch,
                    idx,
                    label,
                    value_text,
                    *pos,
                    r,
                    row.active,
                    focused,
                    ActiveSlider::Shader(name.clone()),
                );
            }
            ShulkdsOptKind::Toggle { on, value_text, .. }
            | ShulkdsOptKind::GraphicsToggle { on, value_text, .. } => {
                draw_mc_button(batch, &self.gui.atlas, r, row.active, focused);
                let disp_val = match value_text.as_str() {
                    "On" | "ON" => "ON",
                    "Off" | "OFF" => "OFF",
                    other => other,
                };
                let vw = self.gui.atlas.font.width(disp_val) * 0.85;
                let pill_w = (vw + 10.0).max(30.0);
                let pill_h = rh - 6.0;
                let px = rx + rw - pill_w - 4.0;
                let py = ry + 3.0;
                draw_value_pill(batch, &self.gui.atlas, px, py, pill_w, pill_h);
                batch.text_scaled(
                    &self.gui.atlas,
                    disp_val,
                    px + (pill_w - vw) * 0.5,
                    py + (pill_h - 6.8) * 0.5,
                    0.85,
                    if !row.active {
                        COL_TEXT_DISABLED
                    } else if *on {
                        COL_GREEN_TEXT
                    } else {
                        COL_TEXT_MUTED_DARK
                    },
                    false,
                );
                let lbl = fit_text(&self.gui.atlas, label, (px - rx - 10.0).max(24.0));
                batch.text_scaled(
                    &self.gui.atlas,
                    &lbl,
                    rx + 6.0,
                    mc_btn_text_y(ry, rh, 0.92),
                    0.92,
                    if !row.active {
                        COL_TEXT_DISABLED
                    } else if focused {
                        COL_TEXT_FOCUS
                    } else {
                        COL_TEXT_WHITE
                    },
                    true,
                );
                self.shulkds_options.hits.push(OptHitRect {
                    rect: r,
                    action: OptHitAction::Row(idx),
                });
            }
            ShulkdsOptKind::Language { selected, .. } => {
                draw_mc_button(batch, &self.gui.atlas, r, row.active, focused || *selected);
                let lbl = fit_text(&self.gui.atlas, label, rw - 38.0);
                batch.text_scaled(
                    &self.gui.atlas,
                    &lbl,
                    rx + 6.0,
                    mc_btn_text_y(ry, rh, 0.92),
                    0.92,
                    if focused {
                        COL_TEXT_FOCUS
                    } else if *selected {
                        COL_GREEN_TEXT
                    } else {
                        COL_TEXT_WHITE
                    },
                    true,
                );
                if *selected {
                    batch.text_scaled(
                        &self.gui.atlas,
                        "ON",
                        rx + rw - 19.0,
                        mc_btn_text_y(ry, rh, 0.85),
                        0.85,
                        COL_GREEN_TEXT,
                        true,
                    );
                }
                self.shulkds_options.hits.push(OptHitRect {
                    rect: r,
                    action: OptHitAction::Row(idx),
                });
            }
            ShulkdsOptKind::Pack {
                index,
                selected,
                can_toggle,
                can_up,
                can_down,
            } => {
                let mut right_x = rx + rw;
                if *can_toggle {
                    let tw = 20.0;
                    let tr = [right_x - tw, ry, tw, rh];
                    draw_mc_button(batch, &self.gui.atlas, tr, true, false);
                    let sym = if *selected { "-" } else { "+" };
                    batch.text_scaled(
                        &self.gui.atlas,
                        sym,
                        tr[0] + 7.5,
                        mc_btn_text_y(tr[1], tr[3], 1.0),
                        1.0,
                        if *selected {
                            COL_RED_TEXT
                        } else {
                            COL_GREEN_TEXT
                        },
                        true,
                    );
                    self.shulkds_options.hits.push(OptHitRect {
                        rect: tr,
                        action: OptHitAction::PackToggle {
                            index: *index,
                            selected: *selected,
                        },
                    });
                    right_x -= tw + 2.0;
                }
                if *can_down {
                    let bw = 24.0;
                    let dr = [right_x - bw, ry, bw, rh];
                    draw_mc_button(batch, &self.gui.atlas, dr, true, false);
                    let vw = self.gui.atlas.font.width("v") * 0.9;
                    batch.text_scaled(
                        &self.gui.atlas,
                        "v",
                        dr[0] + (bw - vw) * 0.5,
                        mc_btn_text_y(dr[1], dr[3], 0.9),
                        0.9,
                        COL_TEXT_WHITE,
                        true,
                    );
                    self.shulkds_options.hits.push(OptHitRect {
                        rect: dr,
                        action: OptHitAction::PackMove {
                            index: *index,
                            up: false,
                        },
                    });
                    right_x -= bw + 2.0;
                }
                if *can_up {
                    let bw = 24.0;
                    let ur = [right_x - bw, ry, bw, rh];
                    draw_mc_button(batch, &self.gui.atlas, ur, true, false);
                    let uw = self.gui.atlas.font.width("^") * 0.9;
                    batch.text_scaled(
                        &self.gui.atlas,
                        "^",
                        ur[0] + (bw - uw) * 0.5,
                        mc_btn_text_y(ur[1], ur[3], 0.9),
                        0.9,
                        COL_TEXT_WHITE,
                        true,
                    );
                    self.shulkds_options.hits.push(OptHitRect {
                        rect: ur,
                        action: OptHitAction::PackMove {
                            index: *index,
                            up: true,
                        },
                    });
                    right_x -= bw + 2.0;
                }
                let br = [rx, ry, (right_x - rx).max(20.0), rh];
                draw_mc_button(batch, &self.gui.atlas, br, row.active, focused);
                let lbl = fit_text(&self.gui.atlas, label, (br[2] - 12.0).max(20.0));
                batch.text_scaled(
                    &self.gui.atlas,
                    &lbl,
                    rx + 6.0,
                    mc_btn_text_y(ry, rh, 0.92),
                    0.92,
                    if focused {
                        COL_TEXT_FOCUS
                    } else if *selected {
                        COL_GREEN_TEXT
                    } else {
                        COL_TEXT_WHITE
                    },
                    true,
                );
                self.shulkds_options.hits.push(OptHitRect {
                    rect: br,
                    action: OptHitAction::Row(idx),
                });
            }
            ShulkdsOptKind::Action {
                value, has_submenu, ..
            } => {
                draw_mc_button(batch, &self.gui.atlas, r, row.active, focused);
                let mut right_edge = rx + rw - 6.0;
                if *has_submenu {
                    batch.text_scaled(
                        &self.gui.atlas,
                        ">",
                        right_edge - 4.0,
                        mc_btn_text_y(ry, rh, 0.95),
                        0.95,
                        if focused {
                            COL_TEXT_FOCUS
                        } else {
                            COL_TEXT_WHITE
                        },
                        true,
                    );
                    right_edge -= 11.0;
                }
                if let Some(val) = value {
                    let vfit = fit_text(&self.gui.atlas, val, rw * 0.42);
                    let vw = self.gui.atlas.font.width(&vfit) * 0.85 + 8.0;
                    let px = right_edge - vw;
                    let py = ry + 3.0;
                    let ph = rh - 6.0;
                    draw_value_pill(batch, &self.gui.atlas, px, py, vw, ph);
                    batch.text_scaled(
                        &self.gui.atlas,
                        &vfit,
                        px + 4.0,
                        py + (ph - 6.8) * 0.5,
                        0.85,
                        if focused {
                            COL_TEXT_FOCUS
                        } else {
                            COL_TEXT_WHITE
                        },
                        false,
                    );
                    right_edge = px - 4.0;
                }
                let lbl = fit_text(&self.gui.atlas, label, (right_edge - rx - 8.0).max(24.0));
                batch.text_scaled(
                    &self.gui.atlas,
                    &lbl,
                    rx + 6.0,
                    mc_btn_text_y(ry, rh, 0.92),
                    0.92,
                    if !row.active {
                        COL_TEXT_DISABLED
                    } else if focused {
                        COL_TEXT_FOCUS
                    } else {
                        COL_TEXT_WHITE
                    },
                    true,
                );
                self.shulkds_options.hits.push(OptHitRect {
                    rect: r,
                    action: OptHitAction::Row(idx),
                });
            }
            ShulkdsOptKind::GraphicsAction { value_text, .. } => {
                draw_mc_button(batch, &self.gui.atlas, r, row.active, focused);
                let mut right_edge = rx + rw - 6.0;
                if !value_text.is_empty() {
                    let vfit = fit_text(&self.gui.atlas, value_text, rw * 0.42);
                    let vw = self.gui.atlas.font.width(&vfit) * 0.85 + 8.0;
                    let px = right_edge - vw;
                    let py = ry + 3.0;
                    let ph = rh - 6.0;
                    draw_value_pill(batch, &self.gui.atlas, px, py, vw, ph);
                    batch.text_scaled(
                        &self.gui.atlas,
                        &vfit,
                        px + 4.0,
                        py + (ph - 6.8) * 0.5,
                        0.85,
                        if focused {
                            COL_TEXT_FOCUS
                        } else {
                            COL_TEXT_WHITE
                        },
                        false,
                    );
                    right_edge = px - 4.0;
                }
                let lbl = fit_text(&self.gui.atlas, label, (right_edge - rx - 8.0).max(24.0));
                batch.text_scaled(
                    &self.gui.atlas,
                    &lbl,
                    rx + 6.0,
                    mc_btn_text_y(ry, rh, 0.92),
                    0.92,
                    if !row.active {
                        COL_TEXT_DISABLED
                    } else if focused {
                        COL_TEXT_FOCUS
                    } else {
                        COL_TEXT_WHITE
                    },
                    true,
                );
                self.shulkds_options.hits.push(OptHitRect {
                    rect: r,
                    action: OptHitAction::Row(idx),
                });
            }
            ShulkdsOptKind::Header | ShulkdsOptKind::Note => {}
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_slider_contents(
        &mut self,
        batch: &mut HudBatch,
        idx: usize,
        label: &str,
        value_text: &str,
        pos: f32,
        r: [f32; 4],
        active: bool,
        focused: bool,
        kind: ActiveSlider,
    ) {
        draw_stone_card(batch, &self.gui.atlas, r, focused);
        let [rx, ry, rw, _rh] = r;

        let vfit = fit_text(&self.gui.atlas, value_text, 72.0);
        let vw = (self.gui.atlas.font.width(&vfit) * 0.82 + 8.0).max(24.0);
        let px = rx + rw - vw - 4.0;
        draw_value_pill(batch, &self.gui.atlas, px, ry + 2.5, vw, 10.0);
        let vtw = self.gui.atlas.font.width(&vfit) * 0.82;
        batch.text_scaled(
            &self.gui.atlas,
            &vfit,
            px + (vw - vtw) * 0.5,
            ry + 4.5,
            0.82,
            if focused {
                COL_TEXT_FOCUS
            } else {
                COL_TEXT_WHITE
            },
            false,
        );

        let lbl = fit_text(&self.gui.atlas, label, (px - rx - 8.0).max(24.0));
        batch.text_scaled(
            &self.gui.atlas,
            &lbl,
            rx + 5.0,
            ry + 4.0,
            0.88,
            if !active {
                COL_TEXT_DISABLED
            } else if focused {
                COL_TEXT_FOCUS
            } else {
                COL_TEXT_SOFT
            },
            false,
        );

        // Exact Opt-tab green groove + crisp white knob.
        let tx = rx + 6.0;
        let ty = ry + 15.5;
        let tw = (rw - 12.0).max(30.0);
        let th = 5.0;
        batch.fill(&self.gui.atlas, tx, ty, tw, th, COL_GROOVE_BG);
        batch.fill(
            &self.gui.atlas,
            tx + 1.0,
            ty + 1.0,
            (tw - 2.0).max(0.0),
            (th - 2.0).max(0.0),
            COL_GROOVE_INNER,
        );
        let clamped = pos.clamp(0.0, 1.0);
        let fill_w = ((tw - 2.0) * clamped).round().max(0.0);
        if fill_w > 0.0 {
            batch.fill(
                &self.gui.atlas,
                tx + 1.0,
                ty + 1.0,
                fill_w,
                (th - 2.0).max(0.0),
                if active {
                    COL_GREEN
                } else {
                    COL_TEXT_MUTED_DARK
                },
            );
        }
        let knob_w = 5.0;
        let knob_h = 9.0;
        let knob_x = tx + ((tw - knob_w).max(0.0) * clamped).round();
        let knob_y = ty + (th - knob_h) * 0.5;
        batch.fill(
            &self.gui.atlas,
            knob_x,
            knob_y,
            knob_w,
            knob_h,
            COL_GROOVE_BG,
        );
        batch.fill(
            &self.gui.atlas,
            knob_x + 1.0,
            knob_y + 1.0,
            knob_w - 2.0,
            knob_h - 2.0,
            COL_KNOB_WHITE,
        );

        self.shulkds_options
            .slider_tracks
            .push((idx, [tx, ty - 3.0, tw, th + 6.0], kind));
        self.shulkds_options.hits.push(OptHitRect {
            rect: r,
            action: OptHitAction::Row(idx),
        });
    }

    /// Touch / mouse handler for bottom-screen ShulkDS Settings.
    pub(super) fn handle_shulkds_options_pointer(
        &mut self,
        norm_x: f32,
        norm_y: f32,
        action: BottomPointerAction,
    ) {
        let rect = self.shulkds_bottom_gui_rect();
        let x = rect.x + norm_x.clamp(0.0, 1.0) * rect.width;
        let y = rect.y + norm_y.clamp(0.0, 1.0) * rect.height;

        match action {
            BottomPointerAction::Scroll { delta_y } => {
                self.shulkds_options.scroll = (self.shulkds_options.scroll - delta_y * 20.0)
                    .clamp(0.0, self.shulkds_options.max_scroll);
            }
            BottomPointerAction::Down { .. } => {
                self.shulkds_options.pointer_down = true;
                self.shulkds_options.pointer_start = (x, y);
                self.shulkds_options.pointer_last = (x, y);
                self.shulkds_options.drag_scrolling = false;
                self.shulkds_options.scrollbar_drag = false;
                self.shulkds_options.active_slider = None;

                if let Some((idx, tr, kind)) = self
                    .shulkds_options
                    .slider_tracks
                    .iter()
                    .find(|(_, r, _)| ui::hovered((x, y), r[0], r[1], r[2], r[3]))
                    .cloned()
                {
                    self.shulkds_options.focus_row = idx;
                    self.shulkds_options.active_slider = Some((kind.clone(), tr));
                    self.apply_shulkds_slider_at(&kind, tr, x);
                    return;
                }
                if self.shulkds_options.hits.iter().any(|h| {
                    matches!(h.action, OptHitAction::Scrollbar)
                        && ui::hovered((x, y), h.rect[0], h.rect[1], h.rect[2], h.rect[3])
                }) {
                    self.shulkds_options.scrollbar_drag = true;
                    self.apply_shulkds_scrollbar_y(y);
                }
            }
            BottomPointerAction::Move => {
                if !self.shulkds_options.pointer_down {
                    return;
                }
                if let Some((kind, tr)) = self.shulkds_options.active_slider.clone() {
                    self.apply_shulkds_slider_at(&kind, tr, x);
                    return;
                }
                if self.shulkds_options.scrollbar_drag {
                    self.apply_shulkds_scrollbar_y(y);
                    return;
                }
                let dy = y - self.shulkds_options.pointer_last.1;
                let total_d = (y - self.shulkds_options.pointer_start.1)
                    .hypot(x - self.shulkds_options.pointer_start.0);
                self.shulkds_options.pointer_last = (x, y);
                if total_d >= DRAG_THRESHOLD_PX {
                    self.shulkds_options.drag_scrolling = true;
                }
                if self.shulkds_options.drag_scrolling {
                    self.shulkds_options.scroll = (self.shulkds_options.scroll - dy)
                        .clamp(0.0, self.shulkds_options.max_scroll);
                }
            }
            BottomPointerAction::Up { .. } => {
                if !self.shulkds_options.pointer_down {
                    return;
                }
                let was_slider = self.shulkds_options.active_slider.take().is_some();
                let was_scroll =
                    self.shulkds_options.drag_scrolling || self.shulkds_options.scrollbar_drag;
                self.shulkds_options.pointer_down = false;
                self.shulkds_options.drag_scrolling = false;
                self.shulkds_options.scrollbar_drag = false;
                if was_slider {
                    let events = self.ui.options.release();
                    let _ = self.handle_option_events(events);
                    return;
                }
                if was_scroll {
                    return;
                }
                let hit = self
                    .shulkds_options
                    .hits
                    .iter()
                    .rev()
                    .find(|h| ui::hovered((x, y), h.rect[0], h.rect[1], h.rect[2], h.rect[3]))
                    .map(|h| h.action.clone());
                if let Some(act) = hit {
                    self.execute_shulkds_options_hit(act);
                }
            }
        }
    }

    fn apply_shulkds_scrollbar_y(&mut self, y: f32) {
        let [_, ly, _, lh] = self.shulkds_options.list_bounds;
        if lh > 8.0 && self.shulkds_options.max_scroll > 0.0 {
            let frac = ((y - ly) / lh).clamp(0.0, 1.0);
            self.shulkds_options.scroll = frac * self.shulkds_options.max_scroll;
        }
    }

    fn apply_shulkds_slider_at(&mut self, kind: &ActiveSlider, tr: [f32; 4], x: f32) {
        let pos = ((x - tr[0]) / tr[2].max(1.0)).clamp(0.0, 1.0);
        match kind {
            ActiveSlider::Opt(opt) => {
                let ev = self
                    .ui
                    .options
                    .shulkds_set_opt_slider(&mut self.settings, *opt, pos);
                let _ = self.handle_option_events(ev);
            }
            ActiveSlider::Graphics(item) => {
                let ev =
                    self.ui
                        .options
                        .shulkds_set_graphics_slider(&mut self.settings, *item, pos);
                let _ = self.handle_option_events(ev);
            }
            ActiveSlider::Shader(name) => {
                self.ui
                    .options
                    .shulkds_set_shader_slider(&mut self.settings, name, pos);
            }
        }
    }

    fn execute_shulkds_options_hit(&mut self, hit: OptHitAction) {
        let fb = self.shulkds_options_framebuffer();
        match hit {
            OptHitAction::Back => {
                self.audio.play_ui_back();
                let ev = self.ui.options.back(&mut self.settings);
                let _ = self.handle_option_events(ev);
            }
            OptHitAction::Done => {
                self.audio.play_ui_back();
                self.close_options();
            }
            OptHitAction::ResetAll => {
                self.audio.play_button_click();
                self.ui.options.shulkds_cancel_bind();
                self.shulkds_options.confirm_reset = true;
            }
            OptHitAction::CancelResetAll => {
                self.audio.play_ui_back();
                self.shulkds_options.confirm_reset = false;
            }
            OptHitAction::ResetWaitingBind => {
                self.audio.play_button_click();
                let ev = self
                    .ui
                    .options
                    .shulkds_reset_waiting_bind(&mut self.settings);
                let _ = self.handle_option_events(ev);
            }
            OptHitAction::ConfirmResetAll => {
                self.audio.play_button_click();
                self.shulkds_options.confirm_reset = false;
                let ev = self.ui.options.shulkds_reset_all_keys(&mut self.settings);
                let _ = self.handle_option_events(ev);
            }
            OptHitAction::UndoGraphics => {
                self.audio.play_ui_back();
                let ev = self.ui.options.shulkds_undo_graphics(&mut self.settings);
                let _ = self.handle_option_events(ev);
            }
            OptHitAction::Search => {
                self.audio.play_button_click();
                self.ui
                    .options
                    .shulkds_set_search_focused(&self.gui.atlas, true);
                self.request_field_soft_keyboard();
            }
            OptHitAction::ClearSearch => {
                self.audio.play_ui_back();
                self.ui.options.shulkds_clear_search(&self.gui.atlas);
                self.shulkds_options.scroll = 0.0;
            }
            OptHitAction::CancelBind => {
                self.audio.play_ui_back();
                self.ui.options.shulkds_cancel_bind();
            }
            OptHitAction::GraphicsPage(gp) => {
                self.audio.play_ui_scroll();
                self.ui.options.shulkds_set_graphics_page(gp);
                self.shulkds_options.scroll = 0.0;
            }
            OptHitAction::PackToggle { index, selected } => {
                self.audio.play_button_click();
                let ev = self
                    .ui
                    .options
                    .shulkds_pack_toggle(&self.gui.atlas, selected, index);
                let _ = self.handle_option_events(ev);
            }
            OptHitAction::PackMove { index, up } => {
                self.audio.play_ui_focus();
                let ev = self
                    .ui
                    .options
                    .shulkds_pack_move(&self.gui.atlas, index, up);
                let _ = self.handle_option_events(ev);
            }
            OptHitAction::Row(idx) => {
                self.shulkds_options.confirm_reset = false;
                self.shulkds_options.focus_row = idx;
                self.activate_shulkds_options_row(idx, false, fb);
            }
            OptHitAction::Scrollbar => {}
        }
    }

    fn activate_shulkds_options_row(&mut self, idx: usize, back: bool, fb: [i32; 2]) {
        let model = self
            .shulkds_options
            .last_model
            .clone()
            .unwrap_or_else(|| self.refresh_shulkds_options_model());
        let Some(row) = model.rows.get(idx) else {
            return;
        };
        if !row.active {
            return;
        }
        match &row.kind {
            ShulkdsOptKind::Action { act_idx, .. } | ShulkdsOptKind::Toggle { act_idx, .. } => {
                if let Some(act) = model.acts.get(*act_idx).cloned() {
                    if matches!(act, Act::ResetKeys | Act::ResetPadKeys) {
                        self.execute_shulkds_options_hit(OptHitAction::ResetAll);
                        return;
                    }
                    self.audio.play_button_click();
                    let ev = self.ui.options.shulkds_activate_act(
                        &mut self.settings,
                        &self.gui.atlas,
                        act,
                        back,
                        fb,
                    );
                    let _ = self.handle_option_events(ev);
                }
            }
            ShulkdsOptKind::Slider { opt, .. } => {
                let ev = self
                    .ui
                    .options
                    .step_slider_option(&mut self.settings, *opt, !back, 100.0);
                let _ = self.handle_option_events(ev);
            }
            ShulkdsOptKind::ShaderSlider { name, pos, .. } => {
                let next = (*pos + if back { -0.05 } else { 0.05 }).clamp(0.0, 1.0);
                self.ui
                    .options
                    .shulkds_set_shader_slider(&mut self.settings, name, next);
            }
            ShulkdsOptKind::GraphicsSlider { item, .. }
            | ShulkdsOptKind::GraphicsToggle { item, .. }
            | ShulkdsOptKind::GraphicsAction { item, .. } => {
                let ev =
                    self.ui
                        .options
                        .shulkds_activate_graphics(&mut self.settings, *item, back, fb);
                let _ = self.handle_option_events(ev);
            }
            ShulkdsOptKind::Language { code, .. } => {
                let ev = self
                    .ui
                    .options
                    .shulkds_pick_language(&mut self.settings, code);
                let _ = self.handle_option_events(ev);
            }
            ShulkdsOptKind::Pack {
                index,
                selected,
                can_toggle,
                ..
            } => {
                if *can_toggle {
                    let ev =
                        self.ui
                            .options
                            .shulkds_pack_toggle(&self.gui.atlas, *selected, *index);
                    let _ = self.handle_option_events(ev);
                }
            }
            ShulkdsOptKind::Header | ShulkdsOptKind::Note => {}
        }
    }

    fn ensure_shulkds_focus_visible(&mut self, model: &ShulkdsPageModel) {
        let h = self.shulkds_options.list_bounds[3];
        if h <= 20.0 {
            return;
        }
        let target = self.shulkds_options.focus_row;
        let mut cy = 0.0f32;
        if model.is_root {
            let mut grid_i = 0usize;
            for (idx, row) in model.rows.iter().enumerate() {
                if matches!(row.kind, ShulkdsOptKind::Slider { .. }) {
                    if idx == target {
                        self.scroll_to_show(cy, ROW_H_SLIDER, h);
                        return;
                    }
                    cy += ROW_H_SLIDER + ROOT_TILE_GAP;
                } else if is_selectable(row) {
                    let ry = cy + (grid_i / 2) as f32 * (ROOT_TILE_H + ROOT_TILE_GAP);
                    if idx == target {
                        self.scroll_to_show(ry, ROOT_TILE_H, h);
                        return;
                    }
                    grid_i += 1;
                }
            }
        } else {
            for (idx, row) in model.rows.iter().enumerate() {
                let rh = list_row_height(&self.gui.atlas, row, self.shulkds_options.list_bounds[2]);
                if idx == target {
                    self.scroll_to_show(cy, rh, h);
                    return;
                }
                cy += rh + ROW_GAP;
            }
        }
    }

    fn scroll_to_show(&mut self, item_y: f32, item_h: f32, view_h: f32) {
        if item_y < self.shulkds_options.scroll {
            self.shulkds_options.scroll = item_y.max(0.0);
        } else if item_y + item_h > self.shulkds_options.scroll + view_h {
            self.shulkds_options.scroll =
                (item_y + item_h - view_h).clamp(0.0, self.shulkds_options.max_scroll);
        }
    }

    /// Controller button handling for dual-screen ShulkDS Settings.
    pub(super) fn shulkds_options_pad_button(
        &mut self,
        button: horizon_client::gamepad::Button,
    ) -> bool {
        use horizon_client::gamepad::Button;
        if !self.shulkds_options_split_active() {
            return false;
        }
        if self.ui.options.shulkds_waiting_for_bind().is_some() {
            if matches!(button, Button::East) {
                self.audio.play_ui_back();
                self.ui.options.shulkds_cancel_bind();
                return true;
            }
            return false;
        }
        if self.shulkds_options.confirm_reset {
            // Only X says yes: A may still be going down from pressing the Reset All row.
            self.execute_shulkds_options_hit(if matches!(button, Button::West) {
                OptHitAction::ConfirmResetAll
            } else {
                OptHitAction::CancelResetAll
            });
            return true;
        }
        let model = self
            .shulkds_options
            .last_model
            .clone()
            .unwrap_or_else(|| self.refresh_shulkds_options_model());
        let selectable: Vec<usize> = model
            .rows
            .iter()
            .enumerate()
            .filter_map(|(i, r)| is_selectable(r).then_some(i))
            .collect();
        // Search and Clear must still work when the filter found nothing.
        if selectable.is_empty()
            && !matches!(
                button,
                Button::East | Button::Start | Button::North | Button::West
            )
        {
            return false;
        }
        let cur_pos = selectable
            .iter()
            .position(|&i| i == self.shulkds_options.focus_row)
            .unwrap_or(0);
        let fb = self.shulkds_options_framebuffer();

        // Sliders of the root page fill a line; its tiles are two to one.
        let sliders = if model.is_root {
            let slider = |i: &&usize| matches!(model.rows[**i].kind, ShulkdsOptKind::Slider { .. });
            selectable.iter().take_while(slider).count()
        } else {
            0
        };

        match button {
            Button::DPadDown => {
                let step = if model.is_root && cur_pos >= sliders {
                    2
                } else {
                    1
                };
                let next = (cur_pos + step).min(selectable.len() - 1);
                if selectable[next] != self.shulkds_options.focus_row {
                    self.audio.play_ui_focus();
                }
                self.shulkds_options.focus_row = selectable[next];
                self.ensure_shulkds_focus_visible(&model);
                true
            }
            Button::DPadUp => {
                let step = if model.is_root && cur_pos > sliders {
                    2
                } else {
                    1
                };
                // On the top line of tiles with nothing over it, Up stays.
                let next = if model.is_root && sliders == 0 && cur_pos < 2 {
                    cur_pos
                } else {
                    cur_pos.saturating_sub(step)
                };
                if selectable[next] != self.shulkds_options.focus_row {
                    self.audio.play_ui_focus();
                }
                self.shulkds_options.focus_row = selectable[next];
                self.ensure_shulkds_focus_visible(&model);
                true
            }
            Button::DPadLeft => {
                let on_slider = matches!(
                    model
                        .rows
                        .get(self.shulkds_options.focus_row)
                        .map(|r| &r.kind),
                    Some(ShulkdsOptKind::Slider { .. })
                );
                let pack_move = match model
                    .rows
                    .get(self.shulkds_options.focus_row)
                    .map(|r| &r.kind)
                {
                    Some(ShulkdsOptKind::Pack {
                        index,
                        selected: true,
                        can_up,
                        ..
                    }) => Some((*index, *can_up)),
                    _ => None,
                };
                if let Some((index, can_up)) = pack_move {
                    if can_up {
                        self.audio.play_button_click();
                        let ev = self
                            .ui
                            .options
                            .shulkds_pack_move(&self.gui.atlas, index, true);
                        let _ = self.handle_option_events(ev);
                    }
                } else if model.is_root && !on_slider {
                    let next = cur_pos.saturating_sub(1);
                    if selectable[next] != self.shulkds_options.focus_row {
                        self.audio.play_ui_focus();
                    }
                    self.shulkds_options.focus_row = selectable[next];
                    self.ensure_shulkds_focus_visible(&model);
                } else {
                    self.activate_shulkds_options_row(self.shulkds_options.focus_row, true, fb);
                }
                true
            }
            Button::DPadRight => {
                let on_slider = matches!(
                    model
                        .rows
                        .get(self.shulkds_options.focus_row)
                        .map(|r| &r.kind),
                    Some(ShulkdsOptKind::Slider { .. })
                );
                let pack_move = match model
                    .rows
                    .get(self.shulkds_options.focus_row)
                    .map(|r| &r.kind)
                {
                    Some(ShulkdsOptKind::Pack {
                        index,
                        selected: true,
                        can_down,
                        ..
                    }) => Some((*index, *can_down)),
                    _ => None,
                };
                if let Some((index, can_down)) = pack_move {
                    if can_down {
                        self.audio.play_button_click();
                        let ev = self
                            .ui
                            .options
                            .shulkds_pack_move(&self.gui.atlas, index, false);
                        let _ = self.handle_option_events(ev);
                    }
                } else if model.is_root && !on_slider {
                    let next = (cur_pos + 1).min(selectable.len() - 1);
                    if selectable[next] != self.shulkds_options.focus_row {
                        self.audio.play_ui_focus();
                    }
                    self.shulkds_options.focus_row = selectable[next];
                    self.ensure_shulkds_focus_visible(&model);
                } else {
                    self.activate_shulkds_options_row(self.shulkds_options.focus_row, false, fb);
                }
                true
            }
            Button::South => {
                self.activate_shulkds_options_row(self.shulkds_options.focus_row, false, fb);
                true
            }
            Button::East => {
                self.audio.play_ui_back();
                // From the results of the search over everything, to the menu it was asked on.
                if model.page == Page::Main && !model.is_root {
                    self.ui.options.shulkds_clear_search(&self.gui.atlas);
                    return true;
                }
                let ev = self.ui.options.back(&mut self.settings);
                let _ = self.handle_option_events(ev);
                true
            }
            Button::North => {
                if let Some(ShulkdsOptKind::Action { act_idx, .. }) = model
                    .rows
                    .get(self.shulkds_options.focus_row)
                    .map(|row| &row.kind)
                    && let Some(act) = model.acts.get(*act_idx)
                    && self.ui.options.shulkds_unbind_pad(&mut self.settings, act)
                {
                    self.audio.play_button_click();
                    let _ =
                        self.handle_option_events(vec![horizon_client::options_ui::Event::Changed]);
                    return true;
                }
                if self.ui.options.shulkds_search_supported() {
                    self.audio.play_button_click();
                    self.ui
                        .options
                        .shulkds_set_search_focused(&self.gui.atlas, true);
                    self.request_field_soft_keyboard();
                    return true;
                }
                false
            }
            Button::West => {
                if self.ui.options.shulkds_can_reset_keys() && !selectable.is_empty() {
                    // The focused binding only: Reset All is a row and a button that ask first.
                    if let Some(ShulkdsOptKind::Action { act_idx, .. }) = model
                        .rows
                        .get(self.shulkds_options.focus_row)
                        .map(|row| &row.kind)
                        && let Some(act) = model.acts.get(*act_idx)
                        && let Some(ev) =
                            self.ui.options.shulkds_reset_bind(&mut self.settings, act)
                    {
                        self.audio.play_button_click();
                        let _ = self.handle_option_events(ev);
                    }
                    return true;
                }
                if self.ui.options.shulkds_can_undo_graphics() {
                    self.audio.play_button_click();
                    let ev = self.ui.options.shulkds_undo_graphics(&mut self.settings);
                    let _ = self.handle_option_events(ev);
                    return true;
                }
                if !self.ui.options.shulkds_search_value().is_empty() {
                    self.audio.play_button_click();
                    self.ui.options.shulkds_clear_search(&self.gui.atlas);
                    return true;
                }
                false
            }
            Button::LeftBumper
            | Button::RightBumper
            | Button::LeftTrigger
            | Button::RightTrigger => {
                let dir = if matches!(button, Button::RightBumper | Button::RightTrigger) {
                    1i32
                } else {
                    -1i32
                };
                if matches!(
                    model.page,
                    Page::Graphics | Page::GraphicsAdvanced | Page::GraphicsHdr
                ) {
                    let pages = self.ui.options.shulkds_graphics_pages(&self.settings);
                    if let Some(at) = pages.iter().position(|&(_, a)| a) {
                        let n = pages.len() as i32;
                        let next = ((at as i32 + dir).rem_euclid(n)) as usize;
                        self.audio.play_ui_scroll();
                        self.ui.options.shulkds_set_graphics_page(pages[next].0);
                        self.shulkds_options.scroll = 0.0;
                    }
                } else {
                    let next = if dir > 0 {
                        (cur_pos + 5).min(selectable.len() - 1)
                    } else {
                        cur_pos.saturating_sub(5)
                    };
                    if selectable[next] != self.shulkds_options.focus_row {
                        self.audio.play_ui_focus();
                    }
                    self.shulkds_options.focus_row = selectable[next];
                    self.ensure_shulkds_focus_visible(&model);
                }
                true
            }
            Button::Start => {
                self.audio.play_ui_back();
                self.close_options();
                true
            }
            _ => false,
        }
    }

    /// Signature used by `should_present_shulkds_bottom` to avoid unnecessary GPU redraws.
    pub(super) fn shulkds_options_bottom_sig(&self) -> u64 {
        let mut h = DefaultHasher::new();
        self.ui.options.page().hash(&mut h);
        self.ui.options.shulkds_graphics_page_id().hash(&mut h);
        (self.ui.options.shulkds_can_undo_graphics() as u8).hash(&mut h);
        self.shulkds_options.focus_row.hash(&mut h);
        (self.shulkds_options.scroll.round() as i32).hash(&mut h);
        self.shulkds_options.pointer_down.hash(&mut h);
        self.shulkds_options.confirm_reset.hash(&mut h);
        self.shulkds_options.last_page_key.hash(&mut h);
        self.ui.options.shulkds_search_value().hash(&mut h);
        self.ui.options.shulkds_waiting_for_bind().hash(&mut h);
        // Includes all row values and actions. The dashboard separately tracks
        // the background and theme, even when they are changed from another tab.
        self.shulkds_options.model_revision.hash(&mut h);
        self.settings.language.hash(&mut h);
        h.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_two_screens_share_one_snapshot_only_within_a_frame() {
        let mut state = ShulkdsOptionsState::default();
        let mut model = ShulkdsPageModel {
            page: Page::Main,
            is_root: true,
            title: "Options".into(),
            description: String::new(),
            breadcrumbs: vec![],
            can_back: false,
            rows: vec![ShulkdsOptRow {
                label: "Controls".into(),
                tooltip: String::new(),
                active: true,
                preview_key: "",
                icon: None,
                badge: None,
                kind: ShulkdsOptKind::Action {
                    act_idx: 0,
                    value: None,
                    has_submenu: true,
                },
            }],
            acts: vec![Act::Push(Page::Controls)],
        };
        let upper = state.remember_model(model.clone());
        state.prepared_for_bottom = true;
        assert!(Arc::ptr_eq(&upper, &state.bottom_model().unwrap()));
        let revision = state.model_revision;
        // The upper HUD may be covered even if the lower one draws this frame.
        state.begin_frame(true);
        assert!(state.bottom_model().is_none());
        assert!(Arc::ptr_eq(&upper, &state.remember_model(model.clone())));
        assert_eq!(state.model_revision, revision);
        model.rows[0].active = false;
        state.remember_model(model.clone());
        assert_eq!(state.model_revision, revision + 1);
        // A new destination with the very same caption also replaces the hit target.
        model.acts[0] = Act::Push(Page::Controller);
        state.remember_model(model);
        assert_eq!(state.model_revision, revision + 2);
        state.begin_frame(false);
        assert!(state.last_model.is_none());
    }

    #[test]
    fn recent_previews_keep_pairs_together_and_are_released_on_exit() {
        let mut state = ShulkdsOptionsState::default();
        let clouds = state.preview_pixels("clouds").unwrap();
        let a = clouds.first.as_ptr();
        let b = clouds.second.as_ref().unwrap().as_ptr();
        assert!(state.preview_pixels("vignette").unwrap().second.is_none());
        state.preview_pixels("sky").unwrap();
        let again = state.preview_pixels("clouds").unwrap();
        assert_eq!(again.first.as_ptr(), a);
        assert_eq!(again.second.as_ref().unwrap().as_ptr(), b);
        state.preview_pixels("weather").unwrap();
        assert!(state.preview_pixels("missing").is_none());
        assert_eq!(
            state
                .recent_previews
                .iter()
                .map(|p| p.key)
                .collect::<Vec<_>>(),
            ["sky", "clouds", "weather"]
        );
        state.begin_frame(false);
        assert!(state.recent_previews.is_empty());
    }

    #[test]
    fn comparison_labels_match_split_previews() {
        assert_eq!(
            comparison_labels("render_distance"),
            Some(("3 chunks", "12 chunks"))
        );
        assert_eq!(comparison_labels("fov"), Some(("FOV 50", "FOV 105")));
        assert_eq!(comparison_labels("clouds"), Some(("Off", "Fancy")));
        assert_eq!(comparison_labels("brightness"), Some(("Moody", "Bright")));
        assert_eq!(comparison_labels("overview"), None);
    }

    #[test]
    fn clean_and_root_labels_drop_ellipses() {
        assert_eq!(clean_label("Video Settings..."), "Video Settings");
        assert_eq!(root_tile_label("Music & Sounds..."), "Sounds");
        assert_eq!(root_tile_label("Video Settings..."), "Video");
        assert_eq!(root_tile_label("Skin Customization..."), "Skin");
        assert_eq!(root_tile_label("Horizon Settings..."), "CavernDS Settings");
        assert_eq!(root_tile_label("CavernDS Settings..."), "CavernDS Settings");
    }

    #[test]
    fn preview_assets_decode_at_exact_slot_size() {
        for key in [
            "render_distance",
            "fov",
            "clouds",
            "cloud_range",
            "sky",
            "fog",
            "vignette",
            "resolution_scale",
            "brightness",
            "fullbright",
            "dynamic_lights",
            "cutout_leaves",
            "smooth_lighting",
            "leaf_culling",
            "mipmaps",
            "dither_cutout_mips",
            "antialiasing",
            "entity_shadows",
            "entity_distance",
            "biome_blend",
            "particles",
            "weather",
            "improved_transparency",
            "high_contrast_outline",
            "glint_strength",
            "attack_indicator",
            "gui_scale",
            "menu_blur",
            "high_contrast",
            "dark_mode",
            "own_name_tag",
            "classic_inventory",
            "classic_crafting",
            "skin",
        ] {
            let decoded =
                shulkds_option_preview_rgba(key).unwrap_or_else(|| panic!("missing preview {key}"));
            assert_eq!(decoded.0, SHULKDS_OPTION_PREVIEW_W);
            assert_eq!(decoded.1, SHULKDS_OPTION_PREVIEW_H);
            assert_eq!(
                decoded.2.len(),
                (SHULKDS_OPTION_PREVIEW_W * SHULKDS_OPTION_PREVIEW_H * 4) as usize
            );
        }
    }

    #[test]
    fn abgr_colors_keep_expected_rgb_channels() {
        assert_eq!(COL_TEXT_FOCUS.to_le_bytes(), [255, 224, 138, 255]);
        assert_eq!(COL_GREEN.to_le_bytes(), [134, 201, 90, 255]);
        assert_eq!(COL_STONE_BG.to_le_bytes(), [26, 41, 44, 240]);
    }
}
