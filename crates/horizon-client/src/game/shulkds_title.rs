//! ShulkDS: Dual-Screen 3DS-Inspired Modern Main Menu & Title Sub-Pages.
//!
//! Splits title navigation across both displays cleanly:
//! - **Top Screen:** Atmospheric panorama with crisp Minecraft + ShulkDS branding,
//!   live animated 3D player avatar, or rich Hero Showcase cards previewing the selected
//!   world, live world-creation blueprint, or live multiplayer server status.
//! - **Bottom Screen:** Touch-first modern dark-slate 3DS hub with large Hero cards,
//!   drag-scrollable World/Server lists, interactive Create World builder with Android IME
//!   text input, and an Options Category Quick-Jump companion.

use super::{Game, Screen, event_loop::EventLoopCtl};
use horizon_client::{
    Result, accounts,
    dual_screen::{BottomPointerAction, PointerButton, ViewportRect},
    gamepad::Button,
    hud::{HudBatch, rgba},
    lang,
    multiplayer::{Outcome as MpOutcome, Screen as MpScreen},
    options_ui::Page,
    save::WorldPreset,
    title::{Action, DIFFICULTIES, Mode, WorldEntry},
    ui,
};
use winit::keyboard::KeyCode;

const CARD_BG: u32 = u32::from_le_bytes([24, 24, 26, 224]);
const CARD_SEL: u32 = u32::from_le_bytes([52, 52, 56, 232]);
const BORDER_DARK: u32 = u32::from_le_bytes([10, 10, 12, 255]);
const BORDER_SOFT: u32 = u32::from_le_bytes([86, 86, 92, 255]);
const BORDER_GLOW: u32 = u32::from_le_bytes([255, 255, 255, 240]);
const TEXT_WHITE: u32 = u32::from_le_bytes([255, 255, 255, 255]);
const TEXT_MUTED: u32 = u32::from_le_bytes([188, 192, 204, 255]);
const ACCENT_GREEN: u32 = u32::from_le_bytes([74, 204, 120, 255]);
const ACCENT_BLUE: u32 = u32::from_le_bytes([88, 168, 250, 255]);
const ACCENT_AMBER: u32 = u32::from_le_bytes([242, 178, 74, 255]);
const ACCENT_SILVER: u32 = u32::from_le_bytes([154, 168, 192, 255]);
const ACCENT_RED: u32 = u32::from_le_bytes([224, 86, 86, 255]);
const ACCENT_VIOLET: u32 = u32::from_le_bytes([178, 124, 240, 255]);
const FEATURED_SERVER_ADDR: &str = "shulk.sensh.in";
const FEATURED_SERVER_NAME: &str = "ShulkDS Server";
const BISECT_URL: &str = "https://bisecthosting.com/SHULK";
const FEATURED_ROW_H: f32 = 44.0;
const FEATURED_ROW_GAP: f32 = 4.0;
const BISECT_BANNER_H: f32 = 18.0;

pub(super) struct ShulkdsUpdateView {
    pub version: String,
    pub size_mb: String,
    pub highlights: Vec<String>,
    pub stage_title: String,
    pub body: String,
    pub progress: Option<f32>,
    pub buttons: Vec<&'static str>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum HitAct {
    MainSingleplayer,
    MainMultiplayer,
    MainFriends,
    MainOptions,
    MainLanguage,
    MainAccess,
    MainCredits,
    MainShulkSettings,
    MainQuit,
    MainProfile,
    BackToMain,
    SelectRow(usize),
    SelectPlay,
    SelectCreate,
    SelectEdit,
    SelectCopy,
    SelectDelete,
    CreateTab(usize),
    CreateFocusField(u8),
    CreateMode(bool, bool),
    CreateDifficulty(usize),
    CreateButton(u8),
    MpRow(usize),
    MpFeaturedJoin,
    MpBisectPromo,
    MpButton(u8),
    WarningCheck,
    WarningProceed,
    WarningBack,
    OptionsPage(Page),
    OptionsDone,
    ModalBack,
    ModalOpenKeyboard,
    EditFocusName,
    EditButton(u8),
    UpdateAction(u8),
}

#[derive(Clone)]
struct HitItem {
    rect: [f32; 4],
    act: HitAct,
    enabled: bool,
    focusable: bool,
}

pub(super) struct ShulkdsTitleState {
    pub(super) pending_action: Option<Action>,
    world_scroll: f32,
    server_scroll: f32,
    max_scroll: f32,
    scroll_rect: Option<[f32; 4]>,
    drag_start_y: Option<f32>,
    drag_last_y: f32,
    drag_moved: bool,
    pointer_pos: Option<(f32, f32)>,
    pub(super) pointer_down: bool,
    focus_idx: usize,
    last_mode_tag: u8,
    pending_row_focus: Option<usize>,
    pub(super) top_create_origin: Option<(f32, f32)>,
    hits: Vec<HitItem>,
}

impl ShulkdsTitleState {
    pub(super) fn hud_signature(&self) -> u64 {
        let mut h: u64 = self.focus_idx as u64 ^ (u64::from(self.last_mode_tag) << 32);
        h = h.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ u64::from(self.world_scroll.to_bits());
        h = h.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ u64::from(self.server_scroll.to_bits());
        h ^ (u64::from(self.pointer_down) << 63)
            ^ (u64::from(self.top_create_origin.is_some()) << 62)
    }
}

impl Default for ShulkdsTitleState {
    fn default() -> Self {
        Self {
            pending_action: None,
            world_scroll: 0.0,
            server_scroll: 0.0,
            max_scroll: 0.0,
            scroll_rect: None,
            drag_start_y: None,
            drag_last_y: 0.0,
            drag_moved: false,
            pointer_pos: None,
            pointer_down: false,
            focus_idx: 1,
            last_mode_tag: u8::MAX,
            pending_row_focus: None,
            top_create_origin: None,
            hits: Vec::new(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BottomTitleKind {
    Main,
    Select,
    Edit,
    Create,
    MultiplayerList,
    MultiplayerWarning,
    Options,
    DetailModal,
}

impl Game<'_> {
    #[inline]
    pub(super) fn shulkds_title_active(&self) -> bool {
        self.shulkds.config.enabled && self.title.is_some()
    }

    #[inline]
    pub(super) fn shulkds_multiplayer_list_active(&self) -> bool {
        self.shulkds_title_active()
            && self.current_title_kind() == Some(BottomTitleKind::MultiplayerList)
    }

    #[inline]
    pub(super) fn shulkds_featured_promo_anim_active(&self) -> bool {
        self.shulkds_title_active()
            && matches!(
                self.current_title_kind(),
                Some(BottomTitleKind::MultiplayerList | BottomTitleKind::Main)
            )
    }

    /// True when both screens render custom 3DS-inspired dual-screen title UI.
    pub(super) fn shulkds_title_split_mode(&self) -> bool {
        if !self.shulkds_title_active() || matches!(self.screen, Screen::Options | Screen::Win) {
            return false;
        }
        let Some(title) = self.title.as_ref() else {
            return false;
        };
        match &title.mode {
            Mode::Main
            | Mode::Select { .. }
            | Mode::Edit { .. }
            | Mode::MultiplayerWarning { .. } => true,
            Mode::Create { .. } => !title.has_create_modal(),
            Mode::Multiplayer(MpScreen::List { .. }) => true,
            _ => false,
        }
    }

    fn current_title_kind(&self) -> Option<BottomTitleKind> {
        if !self.shulkds_title_active() {
            return None;
        }
        if self.screen == Screen::Options {
            return Some(BottomTitleKind::Options);
        }
        let title = self.title.as_ref()?;
        Some(match &title.mode {
            Mode::Main => BottomTitleKind::Main,
            Mode::Select { .. } => BottomTitleKind::Select,
            Mode::Edit { .. } => BottomTitleKind::Edit,
            Mode::Create { .. } if !title.has_create_modal() => BottomTitleKind::Create,
            Mode::Multiplayer(MpScreen::List { .. }) => BottomTitleKind::MultiplayerList,
            Mode::MultiplayerWarning { .. } => BottomTitleKind::MultiplayerWarning,
            _ => BottomTitleKind::DetailModal,
        })
    }

    fn sync_title_mode_tag(&mut self, tag: u8) {
        if self.shulkds_title.last_mode_tag != tag {
            self.shulkds_title.last_mode_tag = tag;
            if detail_modal_requests_keyboard(
                tag,
                self.title.as_mut().is_some_and(|t| t.text_focused()),
            ) {
                self.request_field_soft_keyboard();
            } else {
                self.dismiss_soft_keyboard();
            }
            self.shulkds_title.pending_row_focus = None;
            self.shulkds_title.drag_start_y = None;
            self.shulkds_title.drag_moved = false;
            self.shulkds_title.pointer_down = false;
            self.shulkds_title.pointer_pos = None;
            self.shulkds.dashboard.pointer_down = false;
            match tag {
                0 => {
                    self.shulkds_title.focus_idx = 1;
                }
                1 => {
                    if let Some(title) = self.title.as_mut()
                        && let Mode::Select { worlds, selected } = &mut title.mode
                        && !worlds.is_empty()
                    {
                        let row = selected.unwrap_or(0).min(worlds.len() - 1);
                        *selected = Some(row);
                        self.shulkds_title.world_scroll = if row == 0 {
                            0.0
                        } else {
                            ((row as f32) * 34.0 - 34.0).max(0.0)
                        };
                        self.shulkds_title.focus_idx = 2;
                        self.shulkds_title.pending_row_focus = Some(row);
                    } else {
                        self.shulkds_title.world_scroll = 0.0;
                        self.shulkds_title.focus_idx = 1;
                    }
                }
                3 => {
                    if let Some(title) = self.title.as_mut()
                        && let Mode::Multiplayer(screen) = &mut title.mode
                    {
                        let count = screen.list_summaries().len();
                        if count > 0 {
                            let row = screen.selected_row().unwrap_or(0).min(count - 1);
                            screen.set_selected_row(Some(row));
                        }
                    }
                    self.shulkds_title.server_scroll = 0.0;
                    self.shulkds_title.focus_idx = 3;
                }
                4 => {
                    self.shulkds_title.focus_idx = 1;
                }
                _ => {
                    self.shulkds_title.focus_idx = 0;
                }
            }
        }
    }

    fn clipped_list_hit_rect(r: [f32; 4], bx: f32, by: f32, list_y: f32, list_h: f32) -> [f32; 4] {
        let hit_top = r[1].max(list_y);
        let hit_bot = (r[1] + r[3]).min(list_y + list_h);
        [r[0] - bx, hit_top - by, r[2], (hit_bot - hit_top).max(1.0)]
    }

    fn draw_title_card(
        &self,
        batch: &mut HudBatch,
        [x, y, w, h]: [f32; 4],
        bg: u32,
        border: u32,
        top_accent: Option<u32>,
    ) {
        let a = &self.gui.atlas;
        batch.fill(a, x, y, w, h, border);
        batch.fill(
            a,
            x + 1.0,
            y + 1.0,
            (w - 2.0).max(0.0),
            (h - 2.0).max(0.0),
            bg,
        );
        batch.fill(a, x + 1.0, y + 1.0, (w - 2.0).max(0.0), 1.0, BORDER_SOFT);
        if let Some(col) = top_accent {
            batch.fill(a, x + 1.0, y + 1.0, (w - 2.0).max(0.0), 2.5, col);
        }
    }

    fn draw_title_lce_panel(&self, batch: &mut HudBatch, [x, y, w, h]: [f32; 4]) {
        let a = &self.gui.atlas;
        if a.sprites.contains_key("legacy/tiles/panel") {
            ui::nine_slice_scaled(
                batch,
                a,
                "legacy/tiles/panel",
                24,
                24,
                [8; 4],
                x,
                y,
                w,
                h,
                u32::MAX,
            );
        } else {
            self.draw_stone_panel(batch, [x, y, w, h]);
        }
    }

    fn draw_title_lce_recess(&self, batch: &mut HudBatch, [x, y, w, h]: [f32; 4]) {
        let a = &self.gui.atlas;
        if a.sprites.contains_key("legacy/tiles/panel_recess") {
            ui::nine_slice_scaled(
                batch,
                a,
                "legacy/tiles/panel_recess",
                24,
                24,
                [8; 4],
                x,
                y,
                w,
                h,
                u32::MAX,
            );
        } else {
            self.draw_stone_panel(batch, [x, y, w, h]);
        }
    }

    fn draw_title_scrollbar(
        &self,
        batch: &mut HudBatch,
        [sx, sy, sw, sh]: [f32; 4],
        scroll: f32,
        max_scroll: f32,
    ) {
        let a = &self.gui.atlas;
        batch.fill(a, sx, sy, sw, sh, rgba(18, 18, 20, 255));
        if max_scroll > 0.5 {
            let total = sh + max_scroll;
            let thumb_h = (sh * (sh / total)).clamp(14.0, sh);
            let frac = (scroll / max_scroll).clamp(0.0, 1.0);
            let ty = sy + frac * (sh - thumb_h);
            batch.fill(a, sx, ty, sw, thumb_h, rgba(162, 162, 166, 255));
            batch.fill(
                a,
                sx,
                ty,
                (sw - 1.0).max(1.0),
                1.0,
                rgba(210, 210, 214, 255),
            );
        } else {
            batch.fill(
                a,
                sx + 1.0,
                sy + 1.0,
                (sw - 2.0).max(1.0),
                (sh - 2.0).max(1.0),
                rgba(76, 76, 82, 255),
            );
        }
    }

    pub(super) fn draw_stone_panel(&self, batch: &mut HudBatch, [x, y, w, h]: [f32; 4]) {
        let a = &self.gui.atlas;
        batch.fill(a, x, y, w, h, rgba(12, 12, 14, 255));
        let iw = (w - 2.0).max(0.0);
        let ih = (h - 2.0).max(0.0);
        batch.fill(a, x + 1.0, y + 1.0, iw, ih, rgba(28, 28, 30, 232));
        batch.fill(a, x + 1.0, y + 1.0, iw, 1.0, rgba(78, 78, 82, 255));
        batch.fill(a, x + 1.0, y + 1.0, 1.0, ih, rgba(78, 78, 82, 255));
        if h >= 3.0 {
            batch.fill(a, x + 1.0, y + h - 2.0, iw, 1.0, rgba(18, 18, 20, 255));
        }
        if w >= 3.0 {
            batch.fill(a, x + w - 2.0, y + 1.0, 1.0, ih, rgba(18, 18, 20, 255));
        }
    }

    fn draw_text_field_box(&self, batch: &mut HudBatch, [x, y, w, h]: [f32; 4], focused: bool) {
        let a = &self.gui.atlas;
        let sprite = if focused {
            "gui/sprites/widget/text_field_highlighted"
        } else {
            "gui/sprites/widget/text_field"
        };
        if a.sprites.contains_key(sprite) {
            ui::nine_slice(batch, a, sprite, x, y, w, h, u32::MAX);
        } else {
            let border = if focused {
                TEXT_WHITE
            } else {
                rgba(160, 160, 160, 255)
            };
            batch.fill(a, x, y, w, h, border);
            batch.fill(
                a,
                x + 1.0,
                y + 1.0,
                (w - 2.0).max(0.0),
                (h - 2.0).max(0.0),
                rgba(0, 0, 0, 255),
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_official_button(
        &self,
        batch: &mut HudBatch,
        rect: [f32; 4],
        enabled: bool,
        focused: bool,
        hovered: bool,
        active: bool,
        pressed: bool,
    ) {
        let sprite = if !enabled {
            "gui/sprites/widget/button_disabled"
        } else if focused || hovered || active {
            "gui/sprites/widget/button_highlighted"
        } else {
            "gui/sprites/widget/button"
        };
        let a = &self.gui.atlas;
        if a.sprites.contains_key(sprite) {
            let tint = if pressed {
                rgba(210, 210, 210, 255)
            } else {
                u32::MAX
            };
            ui::nine_slice(batch, a, sprite, rect[0], rect[1], rect[2], rect[3], tint);
        } else {
            let bg = if !enabled {
                rgba(22, 24, 30, 195)
            } else if pressed {
                rgba(48, 56, 70, 245)
            } else if active || focused || hovered {
                CARD_SEL
            } else {
                CARD_BG
            };
            let bd = if !enabled {
                BORDER_DARK
            } else if focused || hovered || active {
                BORDER_GLOW
            } else {
                BORDER_DARK
            };
            self.draw_title_card(batch, rect, bg, bd, None);
        }
        // Make it clearly visible when a disabled button is focused or hovered.
        if !enabled && (focused || hovered) {
            let edge = rgba(224, 228, 240, 255);
            let [x, y, w, h] = rect;
            batch.fill(a, x, y, w, 1.0, edge);
            batch.fill(a, x, y + h - 1.0, w, 1.0, edge);
            batch.fill(a, x, y, 1.0, h, edge);
            batch.fill(a, x + w - 1.0, y, 1.0, h, edge);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_title_pill_btn(
        &mut self,
        batch: &mut HudBatch,
        bx: f32,
        by: f32,
        rect: [f32; 4],
        label: &str,
        accent: Option<u32>,
        enabled: bool,
        active: bool,
        act: HitAct,
    ) {
        let focus_ordinal = self
            .shulkds_title
            .hits
            .iter()
            .filter(|h| h.focusable)
            .count();
        let focused = self.shulkds_title.focus_idx == focus_ordinal;
        self.shulkds_title.hits.push(HitItem {
            rect: [rect[0] - bx, rect[1] - by, rect[2], rect[3]],
            act,
            enabled,
            focusable: true,
        });
        let hovered =
            enabled && self.hit_under_pointer([rect[0] - bx, rect[1] - by, rect[2], rect[3]]);
        let pressed = hovered && self.shulkds_title.pointer_down;
        self.draw_official_button(batch, rect, enabled, focused, hovered, active, pressed);
        let a = &self.gui.atlas;
        let tw = HudBatch::text_width(a, label).max(1.0);
        let scale = ((rect[2] - 8.0).max(8.0) / tw)
            .min((rect[3] - 4.0).max(6.0) / 8.0)
            .clamp(0.55, 1.0);
        let fg = if !enabled {
            rgba(160, 160, 160, 255)
        } else if active || focused || hovered {
            rgba(255, 255, 160, 255)
        } else if accent == Some(ACCENT_RED) {
            rgba(255, 132, 132, 255)
        } else {
            TEXT_WHITE
        };
        let tx = rect[0] + (rect[2] - tw * scale) * 0.5;
        let ty = rect[1] + (rect[3] - 8.0 * scale) * 0.5 + if pressed { 1.0 } else { 0.0 };
        batch.text_scaled(a, label, tx, ty, scale, fg, true);
    }

    fn draw_title_tinted_pill_btn(
        &mut self,
        batch: &mut HudBatch,
        bx: f32,
        by: f32,
        rect: [f32; 4],
        label: &str,
        [normal, hover, press, fallback_accent]: [u32; 4],
        act: HitAct,
    ) {
        let focus_ordinal = self
            .shulkds_title
            .hits
            .iter()
            .filter(|h| h.focusable)
            .count();
        let focused = self.shulkds_title.focus_idx == focus_ordinal;
        self.shulkds_title.hits.push(HitItem {
            rect: [rect[0] - bx, rect[1] - by, rect[2], rect[3]],
            act,
            enabled: true,
            focusable: true,
        });
        let hovered = self.hit_under_pointer([rect[0] - bx, rect[1] - by, rect[2], rect[3]]);
        let pressed = hovered && self.shulkds_title.pointer_down;
        let a = &self.gui.atlas;
        // Always tint the neutral button sprite so hover/focus produces a brighter
        // version of the button's own hue instead of blending with the blue highlight sprite.
        let sprite = "gui/sprites/widget/button";
        let tint = if pressed {
            press
        } else if focused || hovered {
            hover
        } else {
            normal
        };
        if a.sprites.contains_key(sprite) {
            ui::nine_slice_scaled(
                batch, a, sprite, 200, 20, [3; 4], rect[0], rect[1], rect[2], rect[3], tint,
            );
        } else {
            self.draw_title_card(batch, rect, tint, fallback_accent, None);
        }
        let tw = HudBatch::text_width(a, label).max(1.0);
        let scale = ((rect[2] - 8.0).max(8.0) / tw)
            .min((rect[3] - 4.0).max(6.0) / 8.0)
            .clamp(0.55, 1.0);
        let fg = if focused || hovered {
            rgba(255, 255, 160, 255)
        } else {
            TEXT_WHITE
        };
        let tx = rect[0] + (rect[2] - tw * scale) * 0.5;
        let ty = rect[1] + (rect[3] - 8.0 * scale) * 0.5 + if pressed { 1.0 } else { 0.0 };
        batch.text_scaled(a, label, tx, ty, scale, fg, true);
    }

    fn hit_under_pointer(&self, local_rect: [f32; 4]) -> bool {
        let Some((px, py)) = self.shulkds_title.pointer_pos else {
            return false;
        };
        px >= local_rect[0]
            && px <= local_rect[0] + local_rect[2]
            && py >= local_rect[1]
            && py <= local_rect[1] + local_rect[3]
    }

    fn draw_title_top_vignette(&self, batch: &mut HudBatch, w: f32, h: f32, show_top_bar: bool) {
        let a = &self.gui.atlas;
        if show_top_bar {
            batch.fill(a, 0.0, 0.0, w, 15.0, rgba(10, 10, 12, 165));
        }
        batch.fill(a, 0.0, h - 14.0, w, 14.0, rgba(10, 10, 12, 165));
    }

    fn fit_text_width(&self, text: &str, max_w: f32, max_scale: f32) -> (String, f32) {
        let a = &self.gui.atlas;
        let raw = HudBatch::text_width(a, text).max(1.0);
        if raw * max_scale <= max_w {
            return (text.to_owned(), max_scale);
        }
        let min_scale = (max_scale * 0.72).max(0.60);
        if raw * min_scale <= max_w {
            return (text.to_owned(), max_w / raw);
        }
        let mut s = text.to_owned();
        while !s.is_empty() && HudBatch::text_width(a, &format!("{s}..")) * min_scale > max_w {
            s.pop();
        }
        let out = if s.is_empty() {
            String::new()
        } else {
            format!("{s}..")
        };
        (out, min_scale)
    }

    fn game_mode_badge(mode: i32, hardcore: bool) -> (&'static str, u32) {
        if hardcore {
            ("Hardcore", ACCENT_RED)
        } else {
            match mode {
                1 => ("Creative", ACCENT_AMBER),
                2 => ("Adventure", ACCENT_VIOLET),
                3 => ("Spectator", ACCENT_SILVER),
                _ => ("Survival", ACCENT_GREEN),
            }
        }
    }

    fn world_preset_label(preset: WorldPreset) -> String {
        let key = preset.label();
        let fallback = match preset {
            WorldPreset::Normal => "Default",
            WorldPreset::Flat => "Superflat",
            WorldPreset::LargeBiomes => "Large Biomes",
            WorldPreset::Amplified => "Amplified",
            WorldPreset::SingleBiomeSurface => "Single Biome",
            WorldPreset::Debug => "Debug",
        };
        lang::get_or(key, fallback)
    }

    // -------------------------------------------------------------------------
    // Top Screen Rendering (Clean Panorama + 3D Showcase)
    // -------------------------------------------------------------------------

    pub(super) fn draw_shulkds_title_top(&mut self, batch: &mut HudBatch) {
        self.shulkds_title.top_create_origin = None;
        let (w, h) = (batch.width, batch.height);
        let kind = self.current_title_kind();
        let panel_title_col = rgba(52, 52, 56, 255);
        let panel_hint_col = rgba(88, 88, 94, 255);
        let panel_pad = 8.0;

        if kind == Some(BottomTitleKind::Main) && self.shulkds_update_modal_view().is_none() {
            self.draw_title_top_vignette(batch, w, h, false);
        } else {
            batch.fill(&self.gui.atlas, 0.0, 0.0, w, h, rgba(0, 0, 0, 112));
        }

        if let Some(upd) = self.shulkds_update_modal_view() {
            let outer_w = (w - 30.0).clamp(280.0, 428.0);
            let outer_h = (h - 24.0).clamp(132.0, 196.0);
            let ox = ((w - outer_w) * 0.5).floor();
            let oy = ((h - outer_h) * 0.5).floor();
            self.draw_title_lce_panel(batch, [ox, oy, outer_w, outer_h]);

            let ix = ox + panel_pad;
            let iw = outer_w - panel_pad * 2.0;
            let hy = oy + panel_pad;
            batch.text_scaled(
                &self.gui.atlas,
                "ShulkDS > Update",
                ix + 1.0,
                hy + 1.0,
                1.0,
                panel_title_col,
                false,
            );

            let recess_y = hy + 15.0;
            let recess_h = (oy + outer_h - panel_pad - recess_y).max(74.0);
            self.draw_title_lce_recess(batch, [ix, recess_y, iw, recess_h]);
            let recess_pad = 7.0;
            let card_x = ix + recess_pad;
            let card_y = recess_y + recess_pad;
            let card_w = (iw - recess_pad * 2.0).max(60.0);
            let card_h = (recess_h - recess_pad * 2.0).max(60.0);
            self.draw_stone_panel(batch, [card_x, card_y, card_w, card_h]);

            let hdr = if upd.version.is_empty() {
                upd.stage_title.clone()
            } else {
                format!("ShulkDS v{} Available", upd.version)
            };
            let (hdr_fit, hs) = self.fit_text_width(&hdr, card_w - 18.0, 1.08);
            batch.text_scaled(
                &self.gui.atlas,
                &hdr_fit,
                card_x + 9.0,
                card_y + 8.0,
                hs,
                ACCENT_GREEN,
                true,
            );

            let mut ly = card_y + 23.0;
            if !upd.size_mb.is_empty() {
                let sz = format!("Download size: {} MB", upd.size_mb);
                batch.text_scaled(
                    &self.gui.atlas,
                    &sz,
                    card_x + 9.0,
                    ly,
                    0.82,
                    TEXT_MUTED,
                    true,
                );
                ly += 12.0;
            }
            batch.fill(
                &self.gui.atlas,
                card_x + 9.0,
                ly,
                (card_w - 18.0).max(20.0),
                1.0,
                rgba(64, 64, 68, 255),
            );
            ly += 6.0;

            let inner_w = (card_w - 18.0).max(40.0);
            if !upd.highlights.is_empty() {
                batch.text_scaled(
                    &self.gui.atlas,
                    "Highlights:",
                    card_x + 9.0,
                    ly,
                    0.85,
                    ACCENT_AMBER,
                    true,
                );
                ly += 11.0;
                let max_y = card_y + card_h - 8.0;
                for item in &upd.highlights {
                    let bullet = format!("- {item}");
                    let txt = horizon_client::text::Text::literal(bullet);
                    let wrapped = self.gui.atlas.font.split(&txt, inner_w / 0.80);
                    for line in wrapped.into_iter().take(2) {
                        if ly + 9.0 > max_y {
                            break;
                        }
                        let s = line.plain();
                        batch.text_scaled(
                            &self.gui.atlas,
                            &s,
                            card_x + 9.0,
                            ly,
                            0.80,
                            TEXT_WHITE,
                            true,
                        );
                        ly += 10.0;
                    }
                    ly += 2.0;
                    if ly + 9.0 > max_y {
                        break;
                    }
                }
            } else {
                let txt = horizon_client::text::Text::literal(upd.body.clone());
                let wrapped = self.gui.atlas.font.split(&txt, inner_w / 0.85);
                for line in wrapped.into_iter().take(6) {
                    let s = line.plain();
                    batch.text_scaled(
                        &self.gui.atlas,
                        &s,
                        card_x + 9.0,
                        ly,
                        0.85,
                        TEXT_WHITE,
                        true,
                    );
                    ly += 11.0;
                }
            }
            return;
        }

        match kind {
            Some(BottomTitleKind::Main) => {
                let is_dev = is_dev_build();
                let hide_splash = self.settings.file.bool("hideSplashTexts");
                let logo_cx = (w * 0.5).floor();
                let logo_scale = ((w * 0.68) / 280.0).clamp(0.70, 1.08);
                let logo_h = 280.0
                    * logo_scale
                    * if is_dev
                        && self
                            .gui
                            .atlas
                            .sprites
                            .contains_key("shulkds/logo_dualscreen_dev")
                    {
                        330.0 / 1024.0
                    } else {
                        215.0 / 1024.0
                    };
                let logo_y = (h * 0.10).floor().max(16.0);
                if let Some(title) = self.title.as_ref() {
                    title.draw_logo_and_splash(
                        &self.gui.atlas,
                        batch,
                        logo_cx,
                        logo_y,
                        logo_scale,
                        hide_splash,
                        is_dev,
                    );
                }

                // Centered live animated 3D Player Avatar beneath the logo
                let av_top = (logo_y + logo_h + 26.0).floor();
                let av_bot = (h - 20.0).floor();
                if av_bot - av_top >= 52.0 {
                    let av_h = (av_bot - av_top).clamp(52.0, 118.0);
                    let av_w = (av_h * 0.85).clamp(52.0, 108.0);
                    let av_x0 = (w - av_w) * 0.5;
                    let p_rect = [av_x0, av_top, av_x0 + av_w, av_top + av_h];
                    let model_sz = (av_h * 0.40).clamp(22.0, 44.0);
                    self.draw_title_player_in(batch, p_rect, model_sz, true);
                }

                // Subtle bottom footer bar
                let ver = format!(
                    "Horizon/ShulkDS v{} ({})",
                    horizon_core::release::VERSION,
                    horizon_core::VANILLA_VERSION
                );
                batch.text_scaled(&self.gui.atlas, &ver, 6.0, h - 11.0, 0.85, TEXT_MUTED, true);
                let notice = lang::get_or(
                    "horizon.title.not_affiliated",
                    "Not affiliated with Mojang or Microsoft",
                );
                let nw = HudBatch::text_width(&self.gui.atlas, &notice) * 0.80;
                batch.text_scaled(
                    &self.gui.atlas,
                    &notice,
                    w - nw - 6.0,
                    h - 11.0,
                    0.80,
                    TEXT_MUTED,
                    true,
                );
            }
            Some(BottomTitleKind::Select) => {
                // Auto-select first world so the showcase card is immediately populated
                if let Some(title) = self.title.as_mut()
                    && let Mode::Select { worlds, selected } = &mut title.mode
                    && selected.is_none()
                    && !worlds.is_empty()
                {
                    *selected = Some(0);
                }
                let Some(title) = self.title.as_ref() else {
                    return;
                };
                let Mode::Select { worlds, selected } = &title.mode else {
                    return;
                };

                let outer_w = (w - 24.0).clamp(280.0, 444.0);
                let inner_w = outer_w - panel_pad * 2.0;
                let head_h = 15.0;
                let foot_h = 12.0;
                let body_h = (h - 72.0).clamp(108.0, 152.0);
                let outer_h = (panel_pad * 2.0 + head_h + body_h + foot_h + 6.0).min(h - 14.0);
                let ox = ((w - outer_w) * 0.5).floor();
                let oy = ((h - outer_h) * 0.5).floor();
                self.draw_title_lce_panel(batch, [ox, oy, outer_w, outer_h]);

                let ix = ox + panel_pad;
                let hy = oy + panel_pad;
                let world_word = if worlds.len() == 1 { "World" } else { "Worlds" };
                let crumb = format!("Home > Singleplayer  ({} {world_word})", worlds.len());
                let (crumb_fit, cs) = self.fit_text_width(&crumb, inner_w - 4.0, 1.0);
                batch.text_scaled(
                    &self.gui.atlas,
                    &crumb_fit,
                    ix + 1.0,
                    hy + 2.0,
                    cs,
                    panel_title_col,
                    false,
                );

                let body_y = hy + head_h + 1.0;
                let gap = 7.0;
                if let Some(idx) = *selected
                    && let Some(world) = worlds.get(idx)
                {
                    let (mode_lbl, mode_col) =
                        Self::game_mode_badge(world.game_mode, world.hardcore);
                    // Full 16:9 widescreen preview on the left + narrower details card on the right
                    let icon_pad = 4.0;
                    let right_min_w = 132.0;
                    let ideal_preview_h = (body_h - icon_pad * 2.0).max(54.0);
                    let max_left_w = (inner_w - gap - right_min_w).max(96.0);
                    let left_w = (ideal_preview_h * 16.0 / 9.0 + icon_pad * 2.0).min(max_left_w);
                    let right_x = ix + left_w + gap;
                    let right_w = (inner_w - left_w - gap).max(right_min_w);
                    self.draw_stone_panel(batch, [ix, body_y, left_w, body_h]);
                    self.draw_stone_panel(batch, [right_x, body_y, right_w, body_h]);

                    let preview_w = (left_w - icon_pad * 2.0).max(32.0);
                    let preview_h = (preview_w * 9.0 / 16.0).min(body_h - icon_pad * 2.0);
                    let preview_x = (ix + (left_w - preview_w) * 0.5).floor();
                    let preview_y = (body_y + (body_h - preview_h) * 0.5).floor();
                    batch.fill(
                        &self.gui.atlas,
                        preview_x,
                        preview_y,
                        preview_w,
                        preview_h,
                        rgba(12, 12, 14, 255),
                    );
                    if !title.draw_world_preview_at(
                        &self.gui.atlas,
                        batch,
                        world,
                        preview_x,
                        preview_y,
                        preview_w,
                        preview_h,
                    ) {
                        let icon_sz = (preview_h - 10.0).clamp(32.0, preview_w - 8.0);
                        let icon_x = (preview_x + (preview_w - icon_sz) * 0.5).floor();
                        let icon_y = (preview_y + (preview_h - icon_sz) * 0.5).floor();
                        title.draw_world_icon_at(
                            &self.gui.atlas,
                            batch,
                            world,
                            idx % horizon_client::hud::WORLD_ICON_SLOTS,
                            icon_x,
                            icon_y,
                            icon_sz,
                        );
                    }

                    let tx = right_x + 8.0;
                    let tw_avail = (right_w - 16.0).max(60.0);
                    let (wname, wscale) = self.fit_text_width(&world.name, tw_avail, 1.05);
                    batch.text_scaled(
                        &self.gui.atlas,
                        &wname,
                        tx,
                        body_y + 8.0,
                        wscale,
                        TEXT_WHITE,
                        true,
                    );

                    // Pills: Game mode + Commands
                    let pill_y = body_y + 23.0;
                    let mpw = HudBatch::text_width(&self.gui.atlas, mode_lbl) * 0.8 + 9.0;
                    self.draw_title_card(
                        batch,
                        [tx, pill_y, mpw, 13.0],
                        rgba(20, 20, 24, 255),
                        mode_col,
                        None,
                    );
                    batch.text_scaled(
                        &self.gui.atlas,
                        mode_lbl,
                        tx + 4.5,
                        pill_y + 3.0,
                        0.8,
                        mode_col,
                        true,
                    );

                    if world.commands {
                        let cmd_x = tx + mpw + 4.0;
                        let cmd_lbl = "Commands";
                        let cmw = HudBatch::text_width(&self.gui.atlas, cmd_lbl) * 0.78 + 8.0;
                        if cmd_x + cmw < right_x + right_w - 6.0 {
                            self.draw_title_card(
                                batch,
                                [cmd_x, pill_y, cmw, 13.0],
                                rgba(20, 20, 24, 255),
                                BORDER_SOFT,
                                None,
                            );
                            batch.text_scaled(
                                &self.gui.atlas,
                                cmd_lbl,
                                cmd_x + 4.0,
                                pill_y + 3.0,
                                0.78,
                                TEXT_MUTED,
                                true,
                            );
                        }
                    }

                    let div_y = pill_y + 18.0;
                    batch.fill(
                        &self.gui.atlas,
                        tx,
                        div_y,
                        tw_avail,
                        1.0,
                        rgba(64, 64, 68, 255),
                    );

                    let date: chrono::DateTime<chrono::Local> = world.modified.into();
                    let date_txt = date.format("%Y-%m-%d %H:%M").to_string();
                    let (date_fit, ds) = self.fit_text_width(&date_txt, tw_avail, 0.8);
                    batch.text_scaled(
                        &self.gui.atlas,
                        &date_fit,
                        tx,
                        div_y + 6.0,
                        ds,
                        TEXT_MUTED,
                        true,
                    );

                    let folder_txt = format!("Folder: {}", world.folder);
                    let (folder_fit, fs) = self.fit_text_width(&folder_txt, tw_avail, 0.8);
                    batch.text_scaled(
                        &self.gui.atlas,
                        &folder_fit,
                        tx,
                        div_y + 18.0,
                        fs,
                        TEXT_MUTED,
                        true,
                    );

                    let ver_fallback = format!(
                        "Minecraft {}",
                        if world.version.is_empty() {
                            horizon_core::VANILLA_VERSION
                        } else {
                            &world.version
                        }
                    );
                    let (status_txt, status_col) = if world.corrupted {
                        ("Corrupted data", ACCENT_RED)
                    } else if world.locked {
                        ("World is locked", ACCENT_RED)
                    } else if world.incompatible.is_some() {
                        ("Incompatible version", ACCENT_AMBER)
                    } else if world.file_fixing || world.downgrade {
                        ("Needs upgrade", ACCENT_AMBER)
                    } else {
                        (ver_fallback.as_str(), TEXT_MUTED)
                    };
                    let (st_fit, ss) = self.fit_text_width(status_txt, tw_avail, 0.8);
                    batch.text_scaled(
                        &self.gui.atlas,
                        &st_fit,
                        tx,
                        div_y + 30.0,
                        ss,
                        status_col,
                        true,
                    );
                } else {
                    self.draw_stone_panel(batch, [ix, body_y, inner_w, body_h]);
                    let msg = "No worlds yet — tap + New below to begin";
                    let mw = HudBatch::text_width(&self.gui.atlas, msg) * 0.92;
                    batch.text_scaled(
                        &self.gui.atlas,
                        msg,
                        ix + (inner_w - mw) * 0.5,
                        body_y + (body_h - 8.0) * 0.5,
                        0.92,
                        TEXT_WHITE,
                        true,
                    );
                }
                let hint = "Select a world below, or double-tap to play";
                let (h_fit, hs) = self.fit_text_width(hint, inner_w, 0.82);
                batch.text_scaled(
                    &self.gui.atlas,
                    &h_fit,
                    ix + 1.0,
                    oy + outer_h - panel_pad - 8.0,
                    hs,
                    panel_hint_col,
                    false,
                );
            }
            Some(BottomTitleKind::Edit) => {
                let Some(title) = self.title.as_ref() else {
                    return;
                };
                let Mode::Edit { world, name, .. } = &title.mode else {
                    return;
                };

                let outer_w = (w - 24.0).clamp(280.0, 444.0);
                let inner_w = outer_w - panel_pad * 2.0;
                let head_h = 15.0;
                let foot_h = 12.0;
                let body_h = (h - 72.0).clamp(108.0, 152.0);
                let outer_h = (panel_pad * 2.0 + head_h + body_h + foot_h + 6.0).min(h - 14.0);
                let ox = ((w - outer_w) * 0.5).floor();
                let oy = ((h - outer_h) * 0.5).floor();
                self.draw_title_lce_panel(batch, [ox, oy, outer_w, outer_h]);

                let ix = ox + panel_pad;
                let hy = oy + panel_pad;
                let (crumb_fit, cs) =
                    self.fit_text_width("Home > Singleplayer > Edit World", inner_w - 4.0, 1.0);
                batch.text_scaled(
                    &self.gui.atlas,
                    &crumb_fit,
                    ix + 1.0,
                    hy + 2.0,
                    cs,
                    panel_title_col,
                    false,
                );

                let body_y = hy + head_h + 1.0;
                let gap = 7.0;
                let (mode_lbl, mode_col) = Self::game_mode_badge(world.game_mode, world.hardcore);
                let icon_pad = 4.0;
                let right_min_w = 132.0;
                let ideal_preview_h = (body_h - icon_pad * 2.0).max(54.0);
                let max_left_w = (inner_w - gap - right_min_w).max(96.0);
                let left_w = (ideal_preview_h * 16.0 / 9.0 + icon_pad * 2.0).min(max_left_w);
                let right_x = ix + left_w + gap;
                let right_w = (inner_w - left_w - gap).max(right_min_w);
                self.draw_stone_panel(batch, [ix, body_y, left_w, body_h]);
                self.draw_stone_panel(batch, [right_x, body_y, right_w, body_h]);

                let preview_w = (left_w - icon_pad * 2.0).max(32.0);
                let preview_h = (preview_w * 9.0 / 16.0).min(body_h - icon_pad * 2.0);
                let preview_x = (ix + (left_w - preview_w) * 0.5).floor();
                let preview_y = (body_y + (body_h - preview_h) * 0.5).floor();
                batch.fill(
                    &self.gui.atlas,
                    preview_x,
                    preview_y,
                    preview_w,
                    preview_h,
                    rgba(12, 12, 14, 255),
                );
                if !title.draw_world_preview_at(
                    &self.gui.atlas,
                    batch,
                    world,
                    preview_x,
                    preview_y,
                    preview_w,
                    preview_h,
                ) {
                    let icon_sz = (preview_h - 10.0).clamp(32.0, preview_w - 8.0);
                    let icon_x = (preview_x + (preview_w - icon_sz) * 0.5).floor();
                    let icon_y = (preview_y + (preview_h - icon_sz) * 0.5).floor();
                    title.draw_world_icon_at(
                        &self.gui.atlas,
                        batch,
                        world,
                        0,
                        icon_x,
                        icon_y,
                        icon_sz,
                    );
                }

                let tx = right_x + 8.0;
                let tw_avail = (right_w - 16.0).max(60.0);
                let display_name = if name.is_empty() {
                    "(Unnamed)"
                } else {
                    name.as_str()
                };
                let (wname, wscale) = self.fit_text_width(display_name, tw_avail, 1.05);
                batch.text_scaled(
                    &self.gui.atlas,
                    &wname,
                    tx,
                    body_y + 8.0,
                    wscale,
                    if name.is_empty() {
                        TEXT_MUTED
                    } else {
                        TEXT_WHITE
                    },
                    true,
                );

                let pill_y = body_y + 23.0;
                let mpw = HudBatch::text_width(&self.gui.atlas, mode_lbl) * 0.8 + 9.0;
                self.draw_title_card(
                    batch,
                    [tx, pill_y, mpw, 13.0],
                    rgba(20, 20, 24, 255),
                    mode_col,
                    None,
                );
                batch.text_scaled(
                    &self.gui.atlas,
                    mode_lbl,
                    tx + 4.5,
                    pill_y + 3.0,
                    0.8,
                    mode_col,
                    true,
                );
                if world.commands {
                    let cmd_x = tx + mpw + 4.0;
                    let cmd_lbl = "Commands";
                    let cmw = HudBatch::text_width(&self.gui.atlas, cmd_lbl) * 0.78 + 8.0;
                    if cmd_x + cmw < right_x + right_w - 6.0 {
                        self.draw_title_card(
                            batch,
                            [cmd_x, pill_y, cmw, 13.0],
                            rgba(20, 20, 24, 255),
                            BORDER_SOFT,
                            None,
                        );
                        batch.text_scaled(
                            &self.gui.atlas,
                            cmd_lbl,
                            cmd_x + 4.0,
                            pill_y + 3.0,
                            0.78,
                            TEXT_MUTED,
                            true,
                        );
                    }
                }

                let div_y = pill_y + 18.0;
                batch.fill(
                    &self.gui.atlas,
                    tx,
                    div_y,
                    tw_avail,
                    1.0,
                    rgba(64, 64, 68, 255),
                );
                let date: chrono::DateTime<chrono::Local> = world.modified.into();
                let date_txt = date.format("%Y-%m-%d %H:%M").to_string();
                let (date_fit, ds) = self.fit_text_width(&date_txt, tw_avail, 0.8);
                batch.text_scaled(
                    &self.gui.atlas,
                    &date_fit,
                    tx,
                    div_y + 6.0,
                    ds,
                    TEXT_MUTED,
                    true,
                );
                let folder_txt = format!("Folder: {}", world.folder);
                let (folder_fit, fs) = self.fit_text_width(&folder_txt, tw_avail, 0.8);
                batch.text_scaled(
                    &self.gui.atlas,
                    &folder_fit,
                    tx,
                    div_y + 18.0,
                    fs,
                    TEXT_MUTED,
                    true,
                );
                let ver_txt = format!(
                    "Minecraft {}",
                    if world.version.is_empty() {
                        horizon_core::VANILLA_VERSION
                    } else {
                        &world.version
                    }
                );
                let (v_fit, vs) = self.fit_text_width(&ver_txt, tw_avail, 0.8);
                batch.text_scaled(
                    &self.gui.atlas,
                    &v_fit,
                    tx,
                    div_y + 30.0,
                    vs,
                    TEXT_MUTED,
                    true,
                );

                let hint = "Edit world name and manage backups below";
                let (h_fit, hs) = self.fit_text_width(hint, inner_w, 0.82);
                batch.text_scaled(
                    &self.gui.atlas,
                    &h_fit,
                    ix + 1.0,
                    oy + outer_h - panel_pad - 8.0,
                    hs,
                    panel_hint_col,
                    false,
                );
            }
            Some(BottomTitleKind::Create) => {
                if self.shulkds_osk_open() {
                    let outer_w = (w - 30.0).clamp(260.0, 380.0);
                    let outer_h = (h - 18.0).clamp(182.0, 238.0);
                    let ox = ((w - outer_w) * 0.5).floor();
                    let oy = ((h - outer_h) * 0.5).floor();
                    self.draw_title_lce_panel(batch, [ox, oy, outer_w, outer_h]);
                    self.sync_title_mode_tag(2);
                    self.shulkds_title.hits.clear();
                    self.shulkds_title.scroll_rect = None;
                    self.shulkds_title.max_scroll = 0.0;
                    self.shulkds_title.top_create_origin = Some((ox, oy));
                    self.draw_bottom_title_create(batch, ox, oy, outer_w, outer_h);
                    return;
                }
                let Some(title) = self.title.as_ref() else {
                    return;
                };
                let Mode::Create {
                    name,
                    seed,
                    creative,
                    options,
                    ..
                } = &title.mode
                else {
                    return;
                };

                let (mode_lbl, mode_col) =
                    Self::game_mode_badge(if *creative { 1 } else { 0 }, options.hardcore);
                let diff_idx = options.difficulty().min(DIFFICULTIES.len() - 1);
                let diff_lbl = lang::get_or(
                    &format!("options.difficulty.{}", DIFFICULTIES[diff_idx]),
                    DIFFICULTIES[diff_idx],
                );
                let preset_lbl = Self::world_preset_label(options.world_type);

                let outer_w = (w - 30.0).clamp(280.0, 428.0);
                let inner_w = outer_w - panel_pad * 2.0;
                let head_h = 15.0;
                let foot_h = 12.0;
                let body_h = (h - 76.0).clamp(96.0, 124.0);
                let outer_h = (panel_pad * 2.0 + head_h + body_h + foot_h + 6.0).min(h - 14.0);
                let ox = ((w - outer_w) * 0.5).floor();
                let oy = ((h - outer_h) * 0.5).floor();
                self.draw_title_lce_panel(batch, [ox, oy, outer_w, outer_h]);

                let ix = ox + panel_pad;
                let hy = oy + panel_pad;
                batch.text_scaled(
                    &self.gui.atlas,
                    "Home > Singleplayer > Create World",
                    ix + 1.0,
                    hy + 2.0,
                    1.0,
                    panel_title_col,
                    false,
                );

                let body_y = hy + head_h + 1.0;
                self.draw_stone_panel(batch, [ix, body_y, inner_w, body_h]);

                let tx = ix + 10.0;
                let tw_avail = (inner_w - 20.0).max(80.0);
                let disp_name = if name.trim().is_empty() {
                    "New World"
                } else {
                    name.as_str()
                };
                let (nm_fit, ns) = self.fit_text_width(disp_name, tw_avail, 1.25);
                batch.text_scaled(
                    &self.gui.atlas,
                    &nm_fit,
                    tx,
                    body_y + 9.0,
                    ns,
                    TEXT_WHITE,
                    true,
                );

                let badge_y = body_y + 27.0;
                let bw1 = HudBatch::text_width(&self.gui.atlas, mode_lbl) * 0.85 + 12.0;
                self.draw_title_card(
                    batch,
                    [tx, badge_y, bw1, 14.0],
                    rgba(20, 20, 24, 255),
                    mode_col,
                    None,
                );
                batch.text_scaled(
                    &self.gui.atlas,
                    mode_lbl,
                    tx + 6.0,
                    badge_y + 3.0,
                    0.85,
                    mode_col,
                    true,
                );

                let bw2 = HudBatch::text_width(&self.gui.atlas, &diff_lbl) * 0.85 + 12.0;
                self.draw_title_card(
                    batch,
                    [tx + bw1 + 5.0, badge_y, bw2, 14.0],
                    rgba(20, 20, 24, 255),
                    BORDER_SOFT,
                    None,
                );
                batch.text_scaled(
                    &self.gui.atlas,
                    &diff_lbl,
                    tx + bw1 + 11.0,
                    badge_y + 3.0,
                    0.85,
                    TEXT_WHITE,
                    true,
                );

                let div_y = badge_y + 19.0;
                batch.fill(
                    &self.gui.atlas,
                    tx,
                    div_y,
                    tw_avail,
                    1.0,
                    rgba(64, 64, 68, 255),
                );

                let seed_txt = if seed.trim().is_empty() {
                    "Seed: Random".to_owned()
                } else {
                    format!("Seed: {}", seed.trim())
                };
                batch.text_scaled(
                    &self.gui.atlas,
                    &format!("World Type: {preset_lbl}"),
                    tx,
                    div_y + 6.0,
                    0.88,
                    TEXT_WHITE,
                    true,
                );
                let (sd_fit, ss) = self.fit_text_width(&seed_txt, tw_avail, 0.84);
                batch.text_scaled(
                    &self.gui.atlas,
                    &sd_fit,
                    tx,
                    div_y + 18.0,
                    ss,
                    TEXT_MUTED,
                    true,
                );

                let cmds = if options.commands(*creative) {
                    "Commands: ON"
                } else {
                    "Commands: OFF"
                };
                let structs = if options.structures {
                    "Structures: ON"
                } else {
                    "Structures: OFF"
                };
                let bonus = if options.bonus_chest() {
                    "Bonus Chest"
                } else {
                    "No Bonus"
                };
                let flags = format!("{cmds}  ·  {structs}  ·  {bonus}");
                let (fl_fit, fs) = self.fit_text_width(&flags, tw_avail, 0.82);
                batch.text_scaled(
                    &self.gui.atlas,
                    &fl_fit,
                    tx,
                    body_y + body_h - 15.0,
                    fs,
                    ACCENT_BLUE,
                    true,
                );

                let hint = "Configure world options on the bottom screen";
                let (h_fit, hs) = self.fit_text_width(hint, inner_w, 0.82);
                batch.text_scaled(
                    &self.gui.atlas,
                    &h_fit,
                    ix + 1.0,
                    oy + outer_h - panel_pad - 8.0,
                    hs,
                    panel_hint_col,
                    false,
                );
            }
            Some(BottomTitleKind::MultiplayerList) => {
                if let Some(title) = self.title.as_mut()
                    && let Mode::Multiplayer(screen) = &mut title.mode
                {
                    let total = screen.list_summaries().len();
                    if screen.selected_row().is_none() && total > 0 {
                        screen.set_selected_row(Some(0));
                    }
                }
                let Some(title) = self.title.as_ref() else {
                    return;
                };
                let Mode::Multiplayer(screen) = &title.mode else {
                    return;
                };
                let summaries = screen.list_summaries();
                let sel = screen.selected_row();

                let outer_w = (w - 30.0).clamp(280.0, 428.0);
                let inner_w = outer_w - panel_pad * 2.0;
                let head_h = 15.0;
                let foot_h = 12.0;
                let body_h = (h - 76.0).clamp(92.0, 124.0);
                let outer_h = (panel_pad * 2.0 + head_h + body_h + foot_h + 6.0).min(h - 14.0);
                let ox = ((w - outer_w) * 0.5).floor();
                let oy = ((h - outer_h) * 0.5).floor();
                let focused_featured = self
                    .shulkds_title
                    .hits
                    .iter()
                    .filter(|hi| hi.focusable)
                    .nth(self.shulkds_title.focus_idx)
                    .is_some_and(|hi| matches!(hi.act, HitAct::MpFeaturedJoin));
                let hovered_featured = self.shulkds_title.hits.iter().any(|hi| {
                    matches!(hi.act, HitAct::MpFeaturedJoin) && self.hit_under_pointer(hi.rect)
                });
                let show_featured_top = focused_featured || hovered_featured;

                if show_featured_top {
                    let t_bg = self.started.elapsed().as_secs_f32();
                    let p_bg = 0.5 + 0.5 * (t_bg * 2.6).sin();
                    // Multi-ring soft outward-fading purple pulse glow.
                    let rings: [(f32, f32, f32); 6] = [
                        (1.0, 38.0, 42.0),
                        (2.0, 28.0, 32.0),
                        (3.5, 19.0, 22.0),
                        (5.0, 12.0, 14.0),
                        (6.5, 6.0, 8.0),
                        (8.0, 3.0, 4.0),
                    ];
                    for (pad, base_a, pulse_a) in rings.into_iter().rev() {
                        let a = (base_a + pulse_a * p_bg).clamp(0.0, 255.0) as u8;
                        batch.fill(
                            &self.gui.atlas,
                            ox - pad,
                            oy - pad,
                            outer_w + pad * 2.0,
                            outer_h + pad * 2.0,
                            rgba(164, 82, 248, a),
                        );
                    }
                    if self.gui.atlas.sprites.contains_key("legacy/tiles/panel") {
                        ui::nine_slice(
                            batch,
                            &self.gui.atlas,
                            "legacy/tiles/panel",
                            ox,
                            oy,
                            outer_w,
                            outer_h,
                            rgba(164, 118, 224, 255),
                        );
                    } else {
                        batch.fill(&self.gui.atlas, ox, oy, outer_w, outer_h, rgba(28, 12, 48, 255));
                        batch.fill(
                            &self.gui.atlas,
                            ox + 1.0,
                            oy + 1.0,
                            outer_w - 2.0,
                            outer_h - 2.0,
                            rgba(54, 26, 86, 248),
                        );
                    }
                } else {
                    self.draw_title_lce_panel(batch, [ox, oy, outer_w, outer_h]);
                }

                let ix = ox + panel_pad;
                let hy = oy + panel_pad;
                let server_word = if summaries.len() == 1 {
                    "Server"
                } else {
                    "Servers"
                };
                let crumb = format!("Home > Multiplayer  ({} {server_word})", summaries.len());
                let (crumb_fit, cs) = self.fit_text_width(&crumb, inner_w - 4.0, 1.0);
                batch.text_scaled(
                    &self.gui.atlas,
                    &crumb_fit,
                    ix + 1.0,
                    hy + 2.0,
                    cs,
                    if show_featured_top { rgba(244, 226, 255, 255) } else { panel_title_col },
                    show_featured_top,
                );

                let body_y = hy + head_h + 1.0;
                let gap = 7.0;
                if show_featured_top {
                    screen.ensure_ping_icon(FEATURED_SERVER_ADDR);
                    let ping = screen.ping_for_address(FEATURED_SERVER_ADDR);
                    let t = self.started.elapsed().as_secs_f32();
                    let pulse = 0.5 + 0.5 * (t * 2.6).sin();

                    // Pulsing purple outer halo wrapping the whole preview area.
                    let halo_a = (44.0 + 46.0 * pulse) as u8;
                    let halo_b = (78.0 + 62.0 * pulse) as u8;
                    batch.fill(
                        &self.gui.atlas,
                        ix - 2.0,
                        body_y - 2.0,
                        inner_w + 4.0,
                        body_h + 4.0,
                        rgba(156, 76, 240, halo_a),
                    );
                    batch.fill(
                        &self.gui.atlas,
                        ix - 1.0,
                        body_y - 1.0,
                        inner_w + 2.0,
                        body_h + 2.0,
                        rgba(206, 134, 255, halo_b),
                    );

                    let left_w = body_h.clamp(76.0, 114.0);
                    let right_x = ix + left_w + gap;
                    let right_w = (inner_w - left_w - gap).max(110.0);

                    // Layered royal-purple gradient card bodies.
                    let draw_purple_card = |b: &mut HudBatch, a: &horizon_client::hud::HudAtlas, r: [f32; 4]| {
                        let [cx, cy, cw, ch] = r;
                        b.fill(a, cx, cy, cw, ch, rgba(28, 10, 48, 255));
                        let bh = ((ch - 2.0) / 4.0).ceil();
                        let shades = [
                            rgba(68, 28, 112, 248),
                            rgba(54, 22, 90, 248),
                            rgba(40, 16, 68, 248),
                            rgba(30, 12, 52, 248),
                        ];
                        for (i, col) in shades.iter().enumerate() {
                            let by0 = cy + 1.0 + i as f32 * bh;
                            let h0 = ((cy + ch - 1.0) - by0).clamp(0.0, bh);
                            if h0 > 0.0 {
                                b.fill(a, cx + 1.0, by0, (cw - 2.0).max(0.0), h0, *col);
                            }
                        }
                        let edge = rgba(198, 132, 255, (180.0 + 60.0 * pulse) as u8);
                        b.fill(a, cx + 1.0, cy + 1.0, (cw - 2.0).max(0.0), 1.0, edge);
                    };
                    draw_purple_card(batch, &self.gui.atlas, [ix, body_y, left_w, body_h]);
                    draw_purple_card(batch, &self.gui.atlas, [right_x, body_y, right_w, body_h]);

                    // Diagonal sweeping glossy sheen across the right purple card.
                    let sheen_cycle = (t * 0.42) % 1.0;
                    let sheen_w = 24.0;
                    let slant = 20.0;
                    let sheen_head = (right_x - slant - sheen_w)
                        + sheen_cycle * (right_w + slant * 2.0 + sheen_w * 2.0);
                    let step_h: f32 = 2.0;
                    let mut sy_sh = body_y + 1.0;
                    let bot_sh = body_y + body_h - 1.0;
                    while sy_sh < bot_sh {
                        let sh = step_h.min(bot_sh - sy_sh);
                        let frac = ((sy_sh - body_y) / body_h.max(1.0)).clamp(0.0, 1.0);
                        let sx_mid = sheen_head - frac * slant;
                        let x0 = (sx_mid - sheen_w * 0.5).max(right_x + 1.0);
                        let x1 = (sx_mid + sheen_w * 0.5).min(right_x + right_w - 1.0);
                        if x1 > x0 {
                            batch.fill(&self.gui.atlas, x0, sy_sh, x1 - x0, sh, rgba(232, 198, 255, 22));
                        }
                        let cx0 = (sx_mid - 4.0).max(right_x + 1.0);
                        let cx1 = (sx_mid + 4.0).min(right_x + right_w - 1.0);
                        if cx1 > cx0 {
                            batch.fill(&self.gui.atlas, cx0, sy_sh, cx1 - cx0, sh, rgba(255, 240, 255, 32));
                        }
                        sy_sh += sh;
                    }

                    // Rising floating pixel particles inside the preview card.
                    for i in 0..8usize {
                        let seed = i as f32 * 0.731;
                        let px_f = ((seed * 3.17) % 1.0).clamp(0.05, 0.95);
                        let drift = ((t * 0.16 + seed) % 1.0).clamp(0.0, 1.0);
                        let sx = (right_x + 6.0 + px_f * (right_w - 12.0)).round();
                        let sy = (body_y + body_h - 6.0 - drift * (body_h - 12.0)).round();
                        let fade = (drift * std::f32::consts::PI).sin().clamp(0.0, 1.0);
                        let alpha = (fade * 140.0) as u8;
                        let sz = if i % 3 == 0 { 2.0 } else { 1.0 };
                        batch.fill(
                            &self.gui.atlas,
                            sx,
                            sy,
                            sz,
                            sz,
                            rgba(232, 196, 255, alpha),
                        );
                    }

                    // Twinkling lavender sparkles across both preview cards.
                    let stars: [(f32, f32, f32, f32); 6] = [
                        (right_x, 0.84, 0.14, 0.3),
                        (right_x, 0.92, 0.34, 1.5),
                        (right_x, 0.78, 0.60, 2.8),
                        (right_x, 0.90, 0.78, 4.1),
                        (right_x, 0.62, 0.12, 5.2),
                        (ix, 0.14, 0.12, 2.0),
                    ];
                    for (base_x, fx, fy, phase) in stars {
                        let cw = if base_x == ix { left_w } else { right_w };
                        let tw = 0.5 + 0.5 * (t * 3.2 + phase).sin();
                        let alpha = (65.0 + 170.0 * tw) as u8;
                        let sx = (base_x + cw * fx).round();
                        let sy = (body_y + body_h * fy).round();
                        let col = rgba(244, 218, 255, alpha);
                        batch.fill(&self.gui.atlas, sx - 1.0, sy, 3.0, 1.0, col);
                        batch.fill(&self.gui.atlas, sx, sy - 1.0, 1.0, 3.0, col);
                    }

                    let icon_pad = 6.0;
                    let icon_sz = (left_w - icon_pad * 2.0).min(body_h - icon_pad * 2.0);
                    let icon_x = (ix + (left_w - icon_sz) * 0.5).round();
                    let icon_y = (body_y + (body_h - icon_sz) * 0.5).round();
                    let icon_border = rgba(
                        (200.0 + 42.0 * pulse) as u8,
                        (134.0 + 66.0 * pulse) as u8,
                        255,
                        255,
                    );
                    batch.fill(
                        &self.gui.atlas,
                        icon_x - 1.0,
                        icon_y - 1.0,
                        icon_sz + 2.0,
                        icon_sz + 2.0,
                        icon_border,
                    );
                    if self.gui.atlas.sprites.contains_key("shulkds/featured_server_icon") {
                        batch.sprite_scaled(
                            &self.gui.atlas,
                            "shulkds/featured_server_icon",
                            icon_x,
                            icon_y,
                            icon_sz,
                            icon_sz,
                            u32::MAX,
                        );
                    }

                    let tx = right_x + 9.0;
                    let tw_avail = (right_w - 18.0).max(60.0);

                    // Glowing FEATURED pill.
                    let badge = "FEATURED SERVER";
                    let b_w = HudBatch::text_width(&self.gui.atlas, badge) * 0.64 + 8.0;
                    let b_y = (body_y + 7.0).round();
                    batch.fill(&self.gui.atlas, tx, b_y, b_w, 10.0, icon_border);
                    batch.fill(&self.gui.atlas, tx + 1.0, b_y + 1.0, b_w - 2.0, 8.0, rgba(64, 24, 108, 250));
                    batch.text_scaled(
                        &self.gui.atlas,
                        badge,
                        tx + 4.0,
                        b_y + (10.0 - 8.0 * 0.64) * 0.5,
                        0.64,
                        rgba(248, 224, 255, 255),
                        true,
                    );

                    let (sname, sscale) = self.fit_text_width(FEATURED_SERVER_NAME, tw_avail, 1.2);
                    batch.text_scaled(
                        &self.gui.atlas,
                        &sname,
                        tx,
                        (body_y + 21.0).round(),
                        sscale,
                        rgba(255, 244, 190, 255),
                        true,
                    );

                    let (status_txt, status_col, players_txt, ver_txt, motd_txt) = match &ping {
                        Some(horizon_client::multiplayer::Ping::Ok {
                            motd,
                            players,
                            ms,
                            version,
                            ..
                        }) => {
                            let pl = players
                                .map(|(n, m)| format!("{n}/{m} Players"))
                                .unwrap_or_else(|| "Online".to_owned());
                            let raw_motd = motd.plain().replace('\n', " ");
                            let clean = raw_motd.split_whitespace().collect::<Vec<_>>().join(" ");
                            (
                                format!("{ms} ms"),
                                rgba(96, 232, 128, 255),
                                pl,
                                version.clone(),
                                if clean.is_empty() {
                                    "Survival · Custom Enchants · Homes".to_owned()
                                } else {
                                    clean
                                },
                            )
                        }
                        Some(horizon_client::multiplayer::Ping::Pinging) | None => (
                            "Pinging...".to_owned(),
                            rgba(218, 178, 255, 255),
                            "Official Server".to_owned(),
                            horizon_core::version::VANILLA_VERSION.to_owned(),
                            "Survival · Custom Enchants · Homes".to_owned(),
                        ),
                        _ => (
                            "Offline".to_owned(),
                            ACCENT_RED,
                            "Unavailable".to_owned(),
                            "".to_owned(),
                            "Survival · Custom Enchants · Homes".to_owned(),
                        ),
                    };
                    batch.fill(&self.gui.atlas, tx, (body_y + 34.0).round(), tw_avail, 1.0, rgba(186, 118, 255, 220));
                    let st_y = (body_y + 39.0).round();
                    batch.fill(&self.gui.atlas, tx, st_y + 1.5, 5.0, 5.0, status_col);
                    let (st_fit, st_sc) = self.fit_text_width(
                        &format!("{players_txt}  ·  {status_txt}"),
                        tw_avail - 9.0,
                        0.82,
                    );
                    batch.text_scaled(
                        &self.gui.atlas,
                        &st_fit,
                        tx + 9.0,
                        st_y,
                        st_sc,
                        TEXT_WHITE,
                        true,
                    );
                    let addr_line = if ver_txt.is_empty() {
                        FEATURED_SERVER_ADDR.to_owned()
                    } else {
                        format!("{FEATURED_SERVER_ADDR}  ({ver_txt})")
                    };
                    let (addr_fit, addr_sc) = self.fit_text_width(&addr_line, tw_avail, 0.78);
                    batch.text_scaled(
                        &self.gui.atlas,
                        &addr_fit,
                        tx,
                        (body_y + 51.0).round(),
                        addr_sc,
                        rgba(222, 182, 255, 255),
                        true,
                    );
                    let (motd_fit, motd_sc) = self.fit_text_width(&motd_txt, tw_avail, 0.74);
                    batch.text_scaled(
                        &self.gui.atlas,
                        &motd_fit,
                        tx,
                        (body_y + 63.0).round(),
                        motd_sc,
                        rgba(238, 228, 248, 255),
                        true,
                    );

                    // Bottom feature chips, cleanly anchored above the card bottom.
                    let tags = ["Enchants", "Homes", "TPA", "Safe Spawn"];
                    let mut px_tag = tx;
                    let py_tag = (body_y + body_h - 16.5).round();
                    for tag in tags {
                        let tw = HudBatch::text_width(&self.gui.atlas, tag) * 0.64 + 8.0;
                        if px_tag + tw > right_x + right_w - 6.0 {
                            break;
                        }
                        batch.fill(&self.gui.atlas, px_tag, py_tag, tw, 11.0, rgba(96, 48, 152, 238));
                        batch.fill(&self.gui.atlas, px_tag + 1.0, py_tag + 1.0, tw - 2.0, 1.0, rgba(206, 152, 255, 110));
                        batch.text_scaled(
                            &self.gui.atlas,
                            tag,
                            px_tag + 4.0,
                            py_tag + (11.0 - 8.0 * 0.64) * 0.5,
                            0.64,
                            rgba(248, 232, 255, 255),
                            true,
                        );
                        px_tag += tw + 4.0;
                    }
                } else if let Some(idx) = sel
                    && let Some(srv) = summaries.get(idx)
                {
                    let accent = if srv.is_lan {
                        ACCENT_GREEN
                    } else if srv.online {
                        ACCENT_BLUE
                    } else if srv.pinging {
                        ACCENT_AMBER
                    } else {
                        ACCENT_RED
                    };
                    let left_w = body_h.clamp(76.0, 114.0);
                    let right_x = ix + left_w + gap;
                    let right_w = (inner_w - left_w - gap).max(110.0);
                    self.draw_stone_panel(batch, [ix, body_y, left_w, body_h]);
                    self.draw_stone_panel(batch, [right_x, body_y, right_w, body_h]);

                    let icon_pad = 6.0;
                    let icon_sz = (left_w - icon_pad * 2.0).min(body_h - icon_pad * 2.0);
                    let icon_x = ix + (left_w - icon_sz) * 0.5;
                    let icon_y = body_y + (body_h - icon_sz) * 0.5;
                    screen.draw_row_icon(&self.gui.atlas, batch, idx, icon_x, icon_y, icon_sz);

                    let tx = right_x + 9.0;
                    let tw_avail = (right_w - 18.0).max(60.0);
                    let (sname, sscale) = self.fit_text_width(&srv.name, tw_avail, 1.15);
                    batch.text_scaled(
                        &self.gui.atlas,
                        &sname,
                        tx,
                        body_y + 8.0,
                        sscale,
                        TEXT_WHITE,
                        true,
                    );

                    let status_txt = if srv.is_lan {
                        "LAN Game".to_owned()
                    } else if let Some(ms) = srv.ping_ms {
                        format!("{ms} ms")
                    } else if srv.pinging {
                        "Pinging...".to_owned()
                    } else if srv.incompatible {
                        "Incompatible".to_owned()
                    } else {
                        "Offline".to_owned()
                    };
                    let pill_y = body_y + 24.0;
                    let spw = HudBatch::text_width(&self.gui.atlas, &status_txt) * 0.85 + 10.0;
                    self.draw_title_card(
                        batch,
                        [tx, pill_y, spw, 13.0],
                        rgba(20, 20, 24, 255),
                        accent,
                        None,
                    );
                    batch.text_scaled(
                        &self.gui.atlas,
                        &status_txt,
                        tx + 5.0,
                        pill_y + 3.0,
                        0.85,
                        accent,
                        true,
                    );

                    if let Some((online, max)) = srv.players {
                        let p_txt = format!("{online}/{max} players");
                        let px_pos = tx + spw + 6.0;
                        let p_avail = (right_x + right_w - 8.0 - px_pos).max(20.0);
                        let (pf, ps) = self.fit_text_width(&p_txt, p_avail, 0.82);
                        batch.text_scaled(
                            &self.gui.atlas,
                            &pf,
                            px_pos,
                            pill_y + 3.0,
                            ps,
                            TEXT_WHITE,
                            true,
                        );
                    }

                    let div_y = pill_y + 18.0;
                    batch.fill(
                        &self.gui.atlas,
                        tx,
                        div_y,
                        tw_avail,
                        1.0,
                        rgba(64, 64, 68, 255),
                    );

                    let motd_clean = srv.motd.replace('\n', " ");
                    let (motd_fit, ms) = self.fit_text_width(&motd_clean, tw_avail, 0.82);
                    batch.text_scaled(
                        &self.gui.atlas,
                        &motd_fit,
                        tx,
                        div_y + 6.0,
                        ms,
                        TEXT_MUTED,
                        true,
                    );

                    if !self.settings.file.bool("hideServerAddress") {
                        let (addr_fit, as_s) = self.fit_text_width(&srv.address, tw_avail, 0.80);
                        batch.text_scaled(
                            &self.gui.atlas,
                            &addr_fit,
                            tx,
                            div_y + 19.0,
                            as_s,
                            TEXT_MUTED,
                            true,
                        );
                    }
                } else {
                    self.draw_stone_panel(batch, [ix, body_y, inner_w, body_h]);
                    let msg = "No servers saved — tap + Add or Direct below";
                    let mw = HudBatch::text_width(&self.gui.atlas, msg) * 0.90;
                    batch.text_scaled(
                        &self.gui.atlas,
                        msg,
                        ix + (inner_w - mw) * 0.5,
                        body_y + (body_h - 8.0) * 0.5,
                        0.90,
                        TEXT_WHITE,
                        true,
                    );
                }
                let hint = "Select a server below, or tap Direct Connection";
                let bisect_hint = "BisectHosting: 25% off at bisecthosting.com/SHULK";
                let foot_y = oy + outer_h - panel_pad - 8.0;
                let (b_fit, bs) = self.fit_text_width(bisect_hint, inner_w * 0.52, 0.78);
                let bw_txt = HudBatch::text_width(&self.gui.atlas, &b_fit) * bs;
                let (h_fit, hs) = self.fit_text_width(hint, (inner_w - bw_txt - 10.0).max(60.0), 0.78);
                batch.text_scaled(
                    &self.gui.atlas,
                    &h_fit,
                    ix + 1.0,
                    foot_y,
                    hs,
                    panel_hint_col,
                    false,
                );
                batch.text_scaled(
                    &self.gui.atlas,
                    &b_fit,
                    ix + inner_w - bw_txt - 1.0,
                    foot_y,
                    bs,
                    rgba(56, 178, 198, 255),
                    false,
                );
            }
            Some(BottomTitleKind::MultiplayerWarning) => {
                let outer_w = (w - 30.0).clamp(280.0, 428.0);
                let inner_w = outer_w - panel_pad * 2.0;
                let outer_h = (h - 56.0).clamp(112.0, 152.0);
                let ox = ((w - outer_w) * 0.5).floor();
                let oy = ((h - outer_h) * 0.5).floor();
                self.draw_title_lce_panel(batch, [ox, oy, outer_w, outer_h]);

                let ix = ox + panel_pad;
                let hy = oy + panel_pad;
                batch.text_scaled(
                    &self.gui.atlas,
                    "Home > Multiplayer > Caution",
                    ix + 1.0,
                    hy + 2.0,
                    1.0,
                    panel_title_col,
                    false,
                );
                let card_y = hy + 16.0;
                let card_h = (oy + outer_h - panel_pad - card_y).max(60.0);
                self.draw_stone_panel(batch, [ix, card_y, inner_w, card_h]);
                let hdr = lang::get_or(
                    "multiplayerWarning.header",
                    "Caution: Third-Party Online Play",
                );
                let (hf, hs) = self.fit_text_width(&hdr, inner_w - 20.0, 1.0);
                batch.text_scaled(
                    &self.gui.atlas,
                    &hf,
                    ix + 10.0,
                    card_y + 9.0,
                    hs,
                    ACCENT_AMBER,
                    true,
                );
                let msg = lang::get_or(
                    "multiplayerWarning.message",
                    "Online play is offered by third-party servers that are not owned, operated, or supervised by Mojang Studios or Microsoft.",
                );
                let msg_text = horizon_client::text::Text::literal(msg);
                let lines = self
                    .gui
                    .atlas
                    .font
                    .split(&msg_text, (inner_w - 20.0) / 0.85);
                for (i, line) in lines.into_iter().take(5).enumerate() {
                    let s = line.plain();
                    batch.text_scaled(
                        &self.gui.atlas,
                        &s,
                        ix + 10.0,
                        card_y + 25.0 + i as f32 * 10.5,
                        0.85,
                        TEXT_WHITE,
                        true,
                    );
                }
            }
            _ => {}
        }
    }

    // -------------------------------------------------------------------------
    // Bottom Screen Rendering & Touch Interaction
    // -------------------------------------------------------------------------

    pub(super) fn draw_shulkds_title_bottom(&mut self, batch: &mut HudBatch, rect: &ViewportRect) {
        let Some(kind) = self.current_title_kind() else {
            return;
        };
        let update_modal = self.shulkds_update_modal_view();
        let tag = if update_modal.is_some() {
            7
        } else {
            match kind {
                BottomTitleKind::Main => 0,
                BottomTitleKind::Select => 1,
                BottomTitleKind::Edit => 9,
                BottomTitleKind::Create => 2,
                BottomTitleKind::MultiplayerList => 3,
                BottomTitleKind::MultiplayerWarning => 4,
                BottomTitleKind::Options => 5,
                BottomTitleKind::DetailModal => 6,
            }
        };
        let osk_open = self.shulkds_osk_open();
        let preserve_top_create_hits = osk_open && kind == BottomTitleKind::Create;
        if !preserve_top_create_hits {
            self.sync_title_mode_tag(tag);
            self.shulkds_title.hits.clear();
            self.shulkds_title.scroll_rect = None;
            self.shulkds_title.max_scroll = 0.0;
        }

        let (bx, by, bw, bh) = (rect.x, rect.y, rect.width, rect.height);
        let screen_w = batch.width;
        if bx > 0.0 || (bx + bw) < screen_w {
            let bezel = rgba(10, 10, 14, 255);
            let border = rgba(28, 28, 34, 255);
            if bx > 0.0 {
                batch.fill(&self.gui.atlas, 0.0, by, bx, bh, bezel);
                batch.fill(&self.gui.atlas, bx - 1.0, by, 1.0, bh, border);
            }
            let rx = bx + bw;
            if rx < screen_w {
                batch.fill(&self.gui.atlas, rx, by, screen_w - rx, bh, bezel);
                batch.fill(&self.gui.atlas, rx, by, 1.0, bh, border);
            }
        }

        // Official Minecraft tiled dark block menu backdrop
        let backdrop = self.settings.extras.shulkds_backdrop.sprite();
        let sprite = if self.gui.atlas.sprites.contains_key(backdrop) {
            backdrop
        } else {
            "block/dirt"
        };
        if self.gui.atlas.sprites.contains_key(sprite) {
            ui::tiled(
                batch,
                &self.gui.atlas,
                sprite,
                bx,
                by,
                bw,
                bh,
                32.0,
                rgba(74, 74, 74, 255),
            );
        } else {
            batch.fill(&self.gui.atlas, bx, by, bw, bh, rgba(34, 24, 18, 255));
        }

        if let Some(upd) = update_modal {
            self.draw_bottom_title_update(batch, bx, by, bw, bh, &upd);
            return;
        }

        if osk_open {
            self.draw_shulkds_bottom_osk(batch, [bx, by, bw, bh]);
            return;
        }

        match kind {
            BottomTitleKind::Main => self.draw_bottom_title_main(batch, bx, by, bw, bh),
            BottomTitleKind::Select => self.draw_bottom_title_select(batch, bx, by, bw, bh),
            BottomTitleKind::Edit => self.draw_bottom_title_edit(batch, bx, by, bw, bh),
            BottomTitleKind::Create => self.draw_bottom_title_create(batch, bx, by, bw, bh),
            BottomTitleKind::MultiplayerList => {
                self.draw_bottom_title_multiplayer(batch, bx, by, bw, bh)
            }
            BottomTitleKind::MultiplayerWarning => {
                self.draw_bottom_title_warning(batch, bx, by, bw, bh)
            }
            BottomTitleKind::Options => self.draw_bottom_title_options(batch, bx, by, bw, bh),
            BottomTitleKind::DetailModal => self.draw_bottom_title_modal(batch, bx, by, bw, bh),
        }
    }

    fn draw_bottom_title_main(&mut self, batch: &mut HudBatch, bx: f32, by: f32, bw: f32, bh: f32) {
        let pad = 8.0;
        let ix = bx + pad;
        let iw = (bw - pad * 2.0).max(80.0);

        // Header strip
        let hdr_y = by + 6.0;
        let hdr_h = 16.0;
        let ver_hdr = format!("Minecraft {}", horizon_core::VANILLA_VERSION);
        batch.text_scaled(
            &self.gui.atlas,
            &ver_hdr,
            ix + 2.0,
            hdr_y + (hdr_h - 8.0 * 0.92) * 0.5,
            0.92,
            TEXT_MUTED,
            true,
        );
        let player_name = self.worlds_name();
        let prof_lbl = format!("Profile: {player_name}");
        let prof_w =
            (HudBatch::text_width(&self.gui.atlas, &prof_lbl) * 0.80 + 16.0).clamp(76.0, iw * 0.62);
        self.draw_title_pill_btn(
            batch,
            bx,
            by,
            [ix + iw - prof_w, hdr_y, prof_w, hdr_h],
            &prof_lbl,
            Some(ACCENT_SILVER),
            true,
            false,
            HitAct::MainProfile,
        );

        let world_cnt = self.title.as_ref().map_or(0, |t| t.world_count_cached());
        let allows_mp = self.title.as_ref().is_some_and(|t| t.allows_multiplayer);

        let util_h = 16.0;
        let util_y = by + bh - util_h - 8.0;
        let cards_y = hdr_y + hdr_h + 7.0;
        let cards_h = (util_y - 7.0 - cards_y).max(60.0);
        let gap = 6.0;
        let row1_h = ((cards_h - gap) * 0.50).floor().clamp(26.0, 38.0);
        let row2_h = ((cards_h - gap) * 0.50).floor().clamp(24.0, 36.0);
        let grid_h = row1_h + gap + row2_h;
        let cards_y = cards_y + ((cards_h - grid_h) * 0.5).max(0.0).floor();
        let col_w = ((iw - gap) * 0.5).floor();
        let col2_w = (iw - col_w - gap).max(col_w);

        let sp_sub = if world_cnt == 0 {
            "Create Your First World".to_owned()
        } else if world_cnt == 1 {
            "1 Saved World".to_owned()
        } else {
            format!("{world_cnt} Saved Worlds")
        };
        let sp_title = lang::get_or("menu.singleplayer", "Singleplayer");
        let mp_title = lang::get_or("menu.multiplayer", "Multiplayer");
        let opt_title = lang::get_or("menu.options", "Options");

        self.draw_hero_menu_tile(
            batch,
            bx,
            by,
            [ix, cards_y, col_w, row1_h],
            &sp_title,
            &sp_sub,
            ACCENT_GREEN,
            Some("block/grass_block_side"),
            false,
            true,
            HitAct::MainSingleplayer,
        );
        self.draw_hero_menu_tile(
            batch,
            bx,
            by,
            [ix + col_w + gap, cards_y, col2_w, row1_h],
            &mp_title,
            if allows_mp {
                "Servers & LAN"
            } else {
                "Multiplayer Disabled"
            },
            ACCENT_BLUE,
            Some("item/ender_eye"),
            false,
            allows_mp,
            HitAct::MainMultiplayer,
        );
        if allows_mp {
            self.draw_new_server_callout(batch, [ix + col_w + gap, cards_y, col2_w, row1_h]);
        }
        self.draw_hero_menu_tile(
            batch,
            bx,
            by,
            [ix, cards_y + row1_h + gap, col_w, row2_h],
            "Friends",
            "Join Invite Code",
            ACCENT_AMBER,
            Some("gui/sprites/friends/friends"),
            false,
            true,
            HitAct::MainFriends,
        );
        self.draw_hero_menu_tile(
            batch,
            bx,
            by,
            [ix + col_w + gap, cards_y + row1_h + gap, col2_w, row2_h],
            &opt_title,
            "Video, Sound & Pad",
            ACCENT_SILVER,
            None,
            true,
            true,
            HitAct::MainOptions,
        );

        // Bottom 4-pill utility bar
        let u_gap = 4.0;
        let uw = ((iw - u_gap * 3.0) / 4.0).floor();
        let last_uw = (iw - (uw + u_gap) * 3.0).max(uw);
        self.draw_title_tinted_pill_btn(
            batch,
            bx,
            by,
            [ix, util_y, uw, util_h],
            "ShulkDS",
            [
                rgba(204, 108, 255, 255),
                rgba(232, 148, 255, 255),
                rgba(168, 72, 235, 255),
                ACCENT_VIOLET,
            ],
            HitAct::MainShulkSettings,
        );
        self.draw_title_pill_btn(
            batch,
            bx,
            by,
            [ix + uw + u_gap, util_y, uw, util_h],
            "Language",
            None,
            true,
            false,
            HitAct::MainLanguage,
        );
        self.draw_title_pill_btn(
            batch,
            bx,
            by,
            [ix + (uw + u_gap) * 2.0, util_y, uw, util_h],
            "Access.",
            None,
            true,
            false,
            HitAct::MainAccess,
        );
        self.draw_title_tinted_pill_btn(
            batch,
            bx,
            by,
            [ix + (uw + u_gap) * 3.0, util_y, last_uw, util_h],
            "Quit",
            [
                rgba(226, 76, 76, 255),
                rgba(255, 118, 118, 255),
                rgba(186, 56, 56, 255),
                ACCENT_RED,
            ],
            HitAct::MainQuit,
        );
    }

    #[allow(clippy::too_many_arguments)]
    /// Pulsing royal-purple speech bubble callout above the Multiplayer tile
    /// on the Main Menu, matching the featured `shulk.sensh.in` card theme.
    fn draw_new_server_callout(&self, batch: &mut HudBatch, [tx, ty, tw, _th]: [f32; 4]) {
        let a = &self.gui.atlas;
        let t = self.started.elapsed().as_secs_f32();
        let pulse = 0.5 + 0.5 * (t * 3.0).sin();
        let bob = (t * 2.6).sin() * 1.4;

        let label = "NEW SHULK OFFICIAL SERVER!";
        let max_inner = (tw - 8.0).max(60.0);
        let (lbl_fit, sc) = self.fit_text_width(label, max_inner, 0.72);
        let ltw = HudBatch::text_width(a, &lbl_fit) * sc;
        let bw = (ltw + 14.0).min(tw).max(76.0);
        let bh = 16.0;
        let bx = (tx + (tw - bw) * 0.5).round();
        let by = (ty - bh - 9.0 + bob).round();

        // Pulsing purple outer halo.
        let halo_outer = (28.0 + 48.0 * pulse) as u8;
        let halo_inner = (64.0 + 68.0 * pulse) as u8;
        batch.fill(a, bx - 2.0, by - 2.0, bw + 4.0, bh + 4.0, rgba(156, 76, 240, halo_outer));
        batch.fill(a, bx - 1.0, by - 1.0, bw + 2.0, bh + 2.0, rgba(212, 136, 255, halo_inner));

        // Glowing lavender border + layered royal-purple gradient body.
        let border_col = rgba(
            (204.0 + 38.0 * pulse) as u8,
            (138.0 + 62.0 * pulse) as u8,
            255,
            255,
        );
        batch.fill(a, bx, by, bw, bh, border_col);
        let half = (bh - 2.0) * 0.5;
        batch.fill(a, bx + 1.0, by + 1.0, bw - 2.0, half, rgba(78, 30, 128, 252));
        batch.fill(
            a,
            bx + 1.0,
            by + 1.0 + half,
            bw - 2.0,
            (bh - 2.0 - half).max(0.0),
            rgba(46, 16, 80, 252),
        );
        batch.fill(a, bx + 1.0, by + 1.0, bw - 2.0, 1.0, rgba(242, 212, 255, 190));

        // Pixel-stepped downward pointer triangle aimed at Multiplayer tile.
        let tip_x = (tx + tw * 0.5).round();
        batch.fill(a, tip_x - 4.0, by + bh - 1.0, 8.0, 1.0, rgba(46, 16, 80, 252));
        batch.fill(a, tip_x - 4.0, by + bh, 8.0, 1.0, border_col);
        batch.fill(a, tip_x - 3.0, by + bh, 6.0, 1.0, rgba(46, 16, 80, 252));
        batch.fill(a, tip_x - 3.0, by + bh + 1.0, 6.0, 1.0, border_col);
        batch.fill(a, tip_x - 2.0, by + bh + 1.0, 4.0, 1.0, rgba(46, 16, 80, 252));
        batch.fill(a, tip_x - 2.0, by + bh + 2.0, 4.0, 1.0, border_col);
        batch.fill(a, tip_x - 1.0, by + bh + 2.0, 2.0, 1.0, rgba(46, 16, 80, 252));
        batch.fill(a, tip_x - 1.0, by + bh + 3.0, 2.0, 1.0, border_col);

        // Two subtle twinkling lavender cross-sparkles on the edges.
        for (ox, oy, phase) in [(4.0, 4.0, 0.4), (bw - 5.0, bh - 5.0, 2.6)] {
            let twk = 0.5 + 0.5 * (t * 3.8 + phase).sin();
            let alpha = (70.0 + 175.0 * twk) as u8;
            let sx = (bx + ox).round();
            let sy = (by + oy).round();
            let col = rgba(244, 218, 255, alpha);
            batch.fill(a, sx - 1.0, sy, 3.0, 1.0, col);
            batch.fill(a, sx, sy - 1.0, 1.0, 3.0, col);
        }

        // Pulsing crisp white-to-warm-gold text.
        let txt_col = rgba(
            255,
            (242.0 + 13.0 * pulse) as u8,
            (255.0 - 65.0 * pulse) as u8,
            255,
        );
        batch.text_scaled(
            a,
            &lbl_fit,
            bx + (bw - ltw) * 0.5,
            by + (bh - 8.0 * sc) * 0.5 + 0.5,
            sc,
            txt_col,
            true,
        );
    }

    fn draw_hero_menu_tile(
        &mut self,
        batch: &mut HudBatch,
        bx: f32,
        by: f32,
        rect: [f32; 4],
        title: &str,
        subtitle: &str,
        _accent: u32,
        sprite: Option<&str>,
        gear_icon: bool,
        enabled: bool,
        act: HitAct,
    ) {
        let focus_ordinal = self
            .shulkds_title
            .hits
            .iter()
            .filter(|h| h.focusable)
            .count();
        let focused = self.shulkds_title.focus_idx == focus_ordinal;
        self.shulkds_title.hits.push(HitItem {
            rect: [rect[0] - bx, rect[1] - by, rect[2], rect[3]],
            act,
            enabled,
            focusable: true,
        });
        let hovered =
            enabled && self.hit_under_pointer([rect[0] - bx, rect[1] - by, rect[2], rect[3]]);
        let pressed = hovered && self.shulkds_title.pointer_down;
        self.draw_official_button(batch, rect, enabled, focused, hovered, false, pressed);

        let press_off = if pressed { 1.0 } else { 0.0 };
        let icon_sz = (rect[3] - 18.0).clamp(14.0, 24.0);
        let ix = rect[0] + 9.0;
        let iy = rect[1] + (rect[3] - icon_sz) * 0.5 + press_off;
        let mut text_x = ix;
        let sprite_key = sprite.and_then(|sp| {
            if self.gui.atlas.sprites.contains_key(sp) {
                Some(sp)
            } else if sp == "gui/sprites/friends/friends"
                && self.gui.atlas.sprites.contains_key("item/compass_16")
            {
                Some("item/compass_16")
            } else {
                None
            }
        });
        if let Some(sp) = sprite_key {
            self.draw_title_card(
                batch,
                [ix - 2.0, iy - 2.0, icon_sz + 4.0, icon_sz + 4.0],
                rgba(16, 16, 20, 150),
                rgba(0, 0, 0, 175),
                None,
            );
            batch.sprite_scaled(
                &self.gui.atlas,
                sp,
                ix,
                iy,
                icon_sz,
                icon_sz,
                if enabled {
                    u32::MAX
                } else {
                    rgba(140, 140, 140, 180)
                },
            );
            text_x = ix + icon_sz + 8.0;
        } else if gear_icon {
            self.draw_title_card(
                batch,
                [ix - 2.0, iy - 2.0, icon_sz + 4.0, icon_sz + 4.0],
                rgba(16, 16, 20, 150),
                rgba(0, 0, 0, 175),
                None,
            );
            self.draw_3ds_options_icon(batch, ix, iy, icon_sz);
            text_x = ix + icon_sz + 8.0;
        }

        let avail = (rect[0] + rect[2] - 6.0 - text_x).max(20.0);
        let (t_fit, ts) = self.fit_text_width(title, avail, 1.05);
        let (s_fit, ss) = self.fit_text_width(subtitle, avail, 0.78);
        let block_h = 8.0 * ts + 3.0 + 8.0 * ss;
        let ty0 = rect[1] + (rect[3] - block_h) * 0.5 + press_off;
        let fg = if !enabled {
            rgba(160, 160, 160, 255)
        } else if focused || hovered {
            rgba(255, 255, 160, 255)
        } else {
            TEXT_WHITE
        };
        let sub_fg = if !enabled {
            rgba(128, 128, 134, 255)
        } else {
            rgba(214, 218, 228, 255)
        };
        batch.text_scaled(&self.gui.atlas, &t_fit, text_x, ty0, ts, fg, true);
        batch.text_scaled(
            &self.gui.atlas,
            &s_fit,
            text_x,
            ty0 + 8.0 * ts + 3.0,
            ss,
            sub_fg,
            true,
        );
    }

    fn draw_bottom_title_edit(&mut self, batch: &mut HudBatch, bx: f32, by: f32, bw: f32, bh: f32) {
        let Some(title) = self.title.as_ref() else {
            return;
        };
        let Mode::Edit {
            world,
            name,
            focused: name_focused,
        } = &title.mode
        else {
            return;
        };
        let folder = world.folder.clone();
        let name = name.clone();
        let name_focused = *name_focused;
        let has_icon = title.has_world_icon_or_preview(&folder);
        let can_save = !name.trim().is_empty();

        let outer_pad = 6.0;
        let panel_pad = 8.0;
        let recess_pad = 7.0;
        let ox = bx + outer_pad;
        let oy = by + outer_pad;
        let ow = (bw - outer_pad * 2.0).max(160.0);
        let oh = (bh - outer_pad * 2.0).max(140.0);
        self.draw_title_lce_panel(batch, [ox, oy, ow, oh]);

        let ix = ox + panel_pad;
        let iw = (ow - panel_pad * 2.0).max(120.0);
        let hy = oy + panel_pad;

        let hdr = "Edit World";
        let hw = HudBatch::text_width(&self.gui.atlas, hdr);
        batch.text_scaled(
            &self.gui.atlas,
            hdr,
            ix + (iw - hw) * 0.5,
            hy + 3.0,
            1.0,
            rgba(52, 52, 56, 255),
            false,
        );

        let foot_h = 20.0;
        let foot_y = oy + oh - panel_pad - foot_h;
        let recess_y = hy + 17.0;
        let recess_h = (foot_y - 6.0 - recess_y).max(80.0);
        self.draw_title_lce_recess(batch, [ix, recess_y, iw, recess_h]);

        let gx = ix + recess_pad;
        let gy = recess_y + recess_pad;
        let gw = (iw - recess_pad * 2.0).max(80.0);
        let gh = (recess_h - recess_pad * 2.0).max(60.0);

        // 4 evenly spaced rows inside the recessed well:
        // Row 0: World Name field
        // Row 1: Reset Icon | Make Backup
        // Row 2: World Folder | Backups Folder
        // Row 3: Optimize World | Mods
        // Row 4: Copy World | Delete World
        let gap = 5.0;
        let lbl_h = 10.0;
        let field_h = 18.0;
        let name_y = gy + lbl_h;

        batch.text_scaled(
            &self.gui.atlas,
            "World Name",
            gx + 1.0,
            gy + 1.0,
            0.78,
            rgba(232, 232, 236, 255),
            true,
        );

        let name_ord = self
            .shulkds_title
            .hits
            .iter()
            .filter(|h| h.focusable)
            .count();
        let name_pad_focused = self.shulkds_title.focus_idx == name_ord;
        let caret = if name_focused { "|" } else { "" };
        let name_disp = format!("{name}{caret}");
        self.draw_text_field_box(
            batch,
            [gx, name_y, gw, field_h],
            name_focused || name_pad_focused,
        );
        let (name_fit, ns) = self.fit_text_width(&name_disp, (gw - 12.0).max(20.0), 0.92);
        batch.text_scaled(
            &self.gui.atlas,
            &name_fit,
            gx + 6.0,
            name_y + (field_h - 8.0 * ns) * 0.5,
            ns,
            TEXT_WHITE,
            true,
        );
        self.shulkds_title.hits.push(HitItem {
            rect: [gx - bx, name_y - by, gw, field_h],
            act: HitAct::EditFocusName,
            enabled: true,
            focusable: true,
        });

        let grid_y = name_y + field_h + 7.0;
        let grid_h = (gy + gh - grid_y).max(40.0);
        let row_h = ((grid_h - gap * 3.0) / 4.0).clamp(15.0, 22.0);
        let col_w = ((gw - gap) * 0.5).floor();
        let rows: [[(&str, bool, HitAct, Option<u32>); 2]; 3] = [
            [
                ("Reset Icon", has_icon, HitAct::EditButton(30), None),
                ("Make Backup", true, HitAct::EditButton(32), None),
            ],
            [
                ("World Folder", true, HitAct::EditButton(31), None),
                ("Backups Folder", true, HitAct::EditButton(33), None),
            ],
            [
                ("Optimize World", true, HitAct::EditButton(34), None),
                ("Copy World", true, HitAct::EditButton(37), None),
            ],
        ];
        for (r, pair) in rows.iter().enumerate() {
            let ry = grid_y + r as f32 * (row_h + gap);
            for (c, (label, enabled, act, accent)) in pair.iter().enumerate() {
                let cx = if c == 0 { gx } else { gx + col_w + gap };
                let cw = if c == 0 { col_w } else { gx + gw - cx };
                self.draw_title_pill_btn(
                    batch,
                    bx,
                    by,
                    [cx, ry, cw, row_h],
                    label,
                    *accent,
                    *enabled,
                    false,
                    *act,
                );
            }
        }
        self.draw_title_pill_btn(
            batch,
            bx,
            by,
            [gx, grid_y + 3.0 * (row_h + gap), gw, row_h],
            "Delete World",
            Some(ACCENT_RED),
            true,
            false,
            HitAct::EditButton(38),
        );

        // Bottom footer: Cancel | Save
        let btn_w = ((iw - gap) * 0.5).floor();
        self.draw_title_pill_btn(
            batch,
            bx,
            by,
            [ix, foot_y, btn_w, foot_h],
            "Cancel",
            None,
            true,
            false,
            HitAct::EditButton(36),
        );
        self.draw_title_pill_btn(
            batch,
            bx,
            by,
            [ix + btn_w + gap, foot_y, iw - btn_w - gap, foot_h],
            "Save",
            if can_save { Some(ACCENT_GREEN) } else { None },
            can_save,
            false,
            HitAct::EditButton(35),
        );
    }

    fn draw_bottom_title_select(
        &mut self,
        batch: &mut HudBatch,
        bx: f32,
        by: f32,
        bw: f32,
        bh: f32,
    ) {
        let outer_pad = 6.0;
        let panel_pad = 8.0;
        let recess_pad = 7.0;
        let sb_w = 5.0;
        let sb_gap = 4.0;
        let (ox, oy, ow, oh) = (
            bx + outer_pad,
            by + outer_pad,
            (bw - outer_pad * 2.0).max(120.0),
            (bh - outer_pad * 2.0).max(100.0),
        );
        self.draw_title_lce_panel(batch, [ox, oy, ow, oh]);

        let ix = ox + panel_pad;
        let iw = (ow - panel_pad * 2.0).max(80.0);

        // Pinned Header inside outer panel: [< Back]  Singleplayer  [+ New]
        let hdr_y = oy + panel_pad;
        let hdr_h = 18.0;
        self.draw_title_pill_btn(
            batch,
            bx,
            by,
            [ix, hdr_y, 50.0, hdr_h],
            "< Back",
            None,
            true,
            false,
            HitAct::BackToMain,
        );
        let hdr = lang::get_or("menu.singleplayer", "Singleplayer");
        let (hdr_fit, hs) = self.fit_text_width(&hdr, (iw - 110.0).max(40.0), 1.0);
        let hw = HudBatch::text_width(&self.gui.atlas, &hdr_fit) * hs;
        batch.text_scaled(
            &self.gui.atlas,
            &hdr_fit,
            ix + (iw - hw) * 0.5,
            hdr_y + (hdr_h - 8.0 * hs) * 0.5,
            hs,
            rgba(52, 52, 56, 255),
            false,
        );
        self.draw_title_pill_btn(
            batch,
            bx,
            by,
            [ix + iw - 52.0, hdr_y, 52.0, hdr_h],
            "+ New",
            Some(ACCENT_GREEN),
            true,
            false,
            HitAct::SelectCreate,
        );

        let dock_h = 19.0;
        let dock_y = oy + oh - dock_h - panel_pad;
        let recess_y = hdr_y + hdr_h + 5.0;
        let recess_h = (dock_y - 5.0 - recess_y).max(40.0);
        self.draw_title_lce_recess(batch, [ix, recess_y, iw, recess_h]);

        let list_x = ix + recess_pad;
        let list_y = recess_y + recess_pad;
        let list_w = (iw - recess_pad * 2.0 - sb_w - sb_gap).max(40.0);
        let list_h = (recess_h - recess_pad * 2.0).max(24.0);

        let worlds_snapshot: Vec<(WorldEntry, bool)> = if let Some(title) = self.title.as_ref()
            && let Mode::Select { worlds, selected } = &title.mode
        {
            worlds
                .iter()
                .enumerate()
                .map(|(i, w)| (w.clone(), *selected == Some(i)))
                .collect()
        } else {
            Vec::new()
        };

        let row_h = 28.0;
        let row_gap = 3.0;
        let row_step = row_h + row_gap;
        let content_h = if worlds_snapshot.is_empty() {
            0.0
        } else {
            (worlds_snapshot.len() as f32 * row_step - row_gap).max(0.0)
        };
        let max_scroll = (content_h - list_h).max(0.0);
        self.shulkds_title.max_scroll = max_scroll;
        self.shulkds_title.world_scroll = self.shulkds_title.world_scroll.clamp(0.0, max_scroll);
        self.shulkds_title.scroll_rect = Some([ix - bx, recess_y - by, iw, recess_h]);

        let clip_start = batch.vertices.len();
        if worlds_snapshot.is_empty() {
            self.draw_stone_panel(batch, [list_x, list_y, list_w, 38.0]);
            let msg = "No worlds saved — tap + New";
            let (mf, ms) = self.fit_text_width(msg, list_w - 10.0, 0.85);
            let mw = HudBatch::text_width(&self.gui.atlas, &mf) * ms;
            batch.text_scaled(
                &self.gui.atlas,
                &mf,
                list_x + (list_w - mw) * 0.5,
                list_y + 15.0,
                ms,
                TEXT_MUTED,
                true,
            );
        } else {
            for (i, (world, is_sel)) in worlds_snapshot.iter().enumerate() {
                let ry = list_y + i as f32 * row_step - self.shulkds_title.world_scroll;
                if ry + row_h <= list_y || ry >= list_y + list_h {
                    continue;
                }
                let focus_ord = self
                    .shulkds_title
                    .hits
                    .iter()
                    .filter(|h| h.focusable)
                    .count();
                if self.shulkds_title.pending_row_focus == Some(i) {
                    self.shulkds_title.focus_idx = focus_ord;
                    self.shulkds_title.pending_row_focus = None;
                }
                let focused = self.shulkds_title.focus_idx == focus_ord;
                let r = [list_x, ry, list_w, row_h];
                self.shulkds_title.hits.push(HitItem {
                    rect: Self::clipped_list_hit_rect(r, bx, by, list_y, list_h),
                    act: HitAct::SelectRow(i),
                    enabled: true,
                    focusable: true,
                });
                let (_, m_col) = Self::game_mode_badge(world.game_mode, world.hardcore);
                let hovered = self.hit_under_pointer([r[0] - bx, r[1] - by, r[2], r[3]]);
                self.draw_official_button(batch, r, true, focused, hovered, *is_sel, false);
                batch.fill(
                    &self.gui.atlas,
                    list_x + 2.0,
                    ry + 2.0,
                    3.0,
                    row_h - 4.0,
                    m_col,
                );

                let icon_sz = 20.0;
                if let Some(title) = self.title.as_ref() {
                    title.draw_world_icon_at(
                        &self.gui.atlas,
                        batch,
                        world,
                        i % horizon_client::hud::WORLD_ICON_SLOTS,
                        list_x + 8.0,
                        ry + 4.0,
                        icon_sz,
                    );
                }
                let tx = list_x + 33.0;
                let avail = (list_x + list_w - 6.0 - tx).max(30.0);
                let (wname, ws) = self.fit_text_width(&world.name, avail, 0.94);
                batch.text_scaled(
                    &self.gui.atlas,
                    &wname,
                    tx,
                    ry + 4.0,
                    ws,
                    if focused || *is_sel {
                        rgba(255, 255, 160, 255)
                    } else {
                        TEXT_WHITE
                    },
                    true,
                );
                let (m_lbl, _) = Self::game_mode_badge(world.game_mode, world.hardcore);
                let sub = format!(
                    "{m_lbl} · {}",
                    if world.version.is_empty() {
                        horizon_core::VANILLA_VERSION
                    } else {
                        &world.version
                    }
                );
                let (sub_fit, ss) = self.fit_text_width(&sub, avail, 0.78);
                batch.text_scaled(
                    &self.gui.atlas,
                    &sub_fit,
                    tx,
                    ry + 16.0,
                    ss,
                    TEXT_MUTED,
                    true,
                );
            }
        }
        batch.clip_since(clip_start, list_x, list_y, list_x + list_w, list_y + list_h);

        // Inset stone scrollbar inside recess
        let sb_x = ix + iw - recess_pad - sb_w;
        self.draw_title_scrollbar(
            batch,
            [sb_x, list_y, sb_w, list_h],
            self.shulkds_title.world_scroll,
            max_scroll,
        );

        // Pinned Action dock inside outer panel: [Play World] [Edit] [Copy] [Del]
        let sel_world = worlds_snapshot.iter().find(|(_, s)| *s).map(|(w, _)| w);
        let can_play = sel_world.is_some_and(WorldEntry::can_play);
        let can_edit = sel_world.is_some_and(WorldEntry::can_edit);
        let play_lbl = if sel_world.is_some_and(|w| w.corrupted) {
            "Recover"
        } else {
            "Play World"
        };

        let d_gap = 4.0;
        let small_w = ((iw - d_gap * 3.0) * 0.175).floor().clamp(34.0, 52.0);
        let play_w = (iw - small_w * 3.0 - d_gap * 3.0).max(60.0);
        self.draw_title_pill_btn(
            batch,
            bx,
            by,
            [ix, dock_y, play_w, dock_h],
            play_lbl,
            Some(ACCENT_GREEN),
            can_play,
            false,
            HitAct::SelectPlay,
        );
        self.draw_title_pill_btn(
            batch,
            bx,
            by,
            [ix + play_w + d_gap, dock_y, small_w, dock_h],
            "Edit",
            None,
            can_edit,
            false,
            HitAct::SelectEdit,
        );
        self.draw_title_pill_btn(
            batch,
            bx,
            by,
            [
                ix + play_w + d_gap + small_w + d_gap,
                dock_y,
                small_w,
                dock_h,
            ],
            "Copy",
            None,
            can_edit,
            false,
            HitAct::SelectCopy,
        );
        self.draw_title_pill_btn(
            batch,
            bx,
            by,
            [
                ix + play_w + d_gap + (small_w + d_gap) * 2.0,
                dock_y,
                small_w,
                dock_h,
            ],
            "Del",
            Some(ACCENT_RED),
            sel_world.is_some(),
            false,
            HitAct::SelectDelete,
        );
    }

    fn draw_bottom_title_create(
        &mut self,
        batch: &mut HudBatch,
        bx: f32,
        by: f32,
        bw: f32,
        bh: f32,
    ) {
        let on_top_osk = self.shulkds_title.top_create_origin.is_some();
        let outer_pad = if on_top_osk { 0.0 } else { 6.0 };
        let panel_pad = 8.0;
        let recess_pad = 6.0;
        let (ox, oy, ow, oh) = (
            bx + outer_pad,
            by + outer_pad,
            (bw - outer_pad * 2.0).max(120.0),
            (bh - outer_pad * 2.0).max(100.0),
        );
        if !on_top_osk {
            self.draw_title_lce_panel(batch, [ox, oy, ow, oh]);
        }

        let ix = ox + panel_pad;
        let iw = (ow - panel_pad * 2.0).max(80.0);

        let selection = self
            .title
            .as_mut()
            .and_then(|t| t.focused_field_selection())
            .map(|(c, _)| c);
        let (name, seed, creative, focus, options) = if let Some(title) = self.title.as_ref()
            && let Mode::Create {
                name,
                seed,
                creative,
                focus,
                options,
            } = &title.mode
        {
            (
                name.clone(),
                seed.clone(),
                *creative,
                *focus,
                options.clone(),
            )
        } else {
            return;
        };

        // Top tabs inside outer panel: [<] [Game] [World] [More]
        let hdr_y = oy + panel_pad;
        let hdr_h = 18.0;
        let back_w = 26.0;
        self.draw_title_pill_btn(
            batch,
            bx,
            by,
            [ix, hdr_y, back_w, hdr_h],
            "<",
            None,
            true,
            false,
            HitAct::CreateButton(22),
        );
        let tab_area_x = ix + back_w + 4.0;
        let tab_area_w = (iw - back_w - 4.0).max(60.0);
        let tab_w = ((tab_area_w - 6.0) / 3.0).floor();
        let tab_labels = ["Game", "World", "More"];
        for (ti, lbl) in tab_labels.iter().enumerate() {
            let tw = if ti == 2 {
                tab_area_w - (tab_w + 3.0) * 2.0
            } else {
                tab_w
            };
            self.draw_title_pill_btn(
                batch,
                bx,
                by,
                [tab_area_x + ti as f32 * (tab_w + 3.0), hdr_y, tw, hdr_h],
                lbl,
                if options.tab == ti {
                    Some(ACCENT_GREEN)
                } else {
                    None
                },
                true,
                options.tab == ti,
                HitAct::CreateTab(ti),
            );
        }

        let dock_h = 19.0;
        let dock_y = oy + oh - dock_h - panel_pad;
        let recess_y = hdr_y + hdr_h + 5.0;
        let recess_h = (dock_y - 5.0 - recess_y).max(60.0);
        self.draw_title_lce_recess(batch, [ix, recess_y, iw, recess_h]);

        let fx = ix + recess_pad;
        let fw = (iw - recess_pad * 2.0).max(60.0);
        let body_y = recess_y + recess_pad;
        let body_h = (recess_h - recess_pad * 2.0).max(44.0);
        let row_h = ((body_h - 24.0) / 4.0).floor().clamp(12.0, 24.0);

        match options.tab {
            0 => {
                let lbl_h = 9.0;
                let row_gap = 3.0;
                let g_row_h = ((body_h - lbl_h - row_gap * 3.0) / 4.0)
                    .floor()
                    .clamp(12.0, 24.0);
                let content_h = 4.0 * g_row_h + lbl_h + row_gap * 3.0;
                let y0 = body_y + ((body_h - content_h) * 0.5).floor().max(0.0);
                // World Name field (tap focuses & triggers keyboard)
                batch.text_scaled(
                    &self.gui.atlas,
                    "World Name",
                    fx + 1.0,
                    y0,
                    0.78,
                    TEXT_WHITE,
                    true,
                );
                let name_y = y0 + lbl_h;
                let name_rect = [fx, name_y, fw, g_row_h];
                self.shulkds_title.hits.push(HitItem {
                    rect: [
                        name_rect[0] - bx,
                        name_rect[1] - by,
                        name_rect[2],
                        name_rect[3],
                    ],
                    act: HitAct::CreateFocusField(0),
                    enabled: true,
                    focusable: true,
                });
                self.draw_text_field_box(batch, name_rect, focus == 0);
                let show_name_caret = focus == 0
                    && self.shulkds_text_caret_shown()
                    && (self.started.elapsed().as_millis() / 450) % 2 == 0;
                let disp = format_text_with_caret(
                    &name,
                    (focus == 0).then_some(selection).flatten(),
                    show_name_caret,
                );
                let (d_fit, ds) = self.fit_text_width(&disp, fw - 12.0, 0.92);
                batch.text_scaled(
                    &self.gui.atlas,
                    &d_fit,
                    fx + 6.0,
                    name_y + (g_row_h - 8.0 * ds) * 0.5,
                    ds,
                    TEXT_WHITE,
                    true,
                );

                // Game Mode 3-way selector
                let mode_y = name_y + g_row_h + row_gap;
                let mw = ((fw - 6.0) / 3.0).floor();
                let mw2 = fw - (mw + 3.0) * 2.0;
                self.draw_title_pill_btn(
                    batch,
                    bx,
                    by,
                    [fx, mode_y, mw, g_row_h],
                    "Survival",
                    Some(ACCENT_GREEN),
                    true,
                    !creative && !options.hardcore,
                    HitAct::CreateMode(false, false),
                );
                self.draw_title_pill_btn(
                    batch,
                    bx,
                    by,
                    [fx + mw + 3.0, mode_y, mw, g_row_h],
                    "Hardcore",
                    Some(ACCENT_RED),
                    true,
                    options.hardcore,
                    HitAct::CreateMode(false, true),
                );
                self.draw_title_pill_btn(
                    batch,
                    bx,
                    by,
                    [fx + (mw + 3.0) * 2.0, mode_y, mw2, g_row_h],
                    "Creative",
                    Some(ACCENT_AMBER),
                    true,
                    creative && !options.hardcore,
                    HitAct::CreateMode(true, false),
                );

                // Difficulty 4-way selector
                let diff_y = mode_y + g_row_h + row_gap;
                let dw = ((fw - 9.0) / 4.0).floor();
                let cur_diff = options.difficulty();
                let d_labels = ["Peaceful", "Easy", "Normal", "Hard"];
                for (di, dl) in d_labels.iter().enumerate() {
                    let w_col = if di == 3 { fw - (dw + 3.0) * 3.0 } else { dw };
                    self.draw_title_pill_btn(
                        batch,
                        bx,
                        by,
                        [fx + di as f32 * (dw + 3.0), diff_y, w_col, g_row_h],
                        dl,
                        None,
                        !options.hardcore,
                        cur_diff == di,
                        HitAct::CreateDifficulty(di),
                    );
                }

                // Allow Commands toggle
                let cmd_y = diff_y + g_row_h + row_gap;
                let cmd_on = options.commands(creative);
                let cmd_lbl = if cmd_on {
                    "Allow Commands: ON"
                } else {
                    "Allow Commands: OFF"
                };
                self.draw_title_pill_btn(
                    batch,
                    bx,
                    by,
                    [fx, cmd_y, fw, g_row_h],
                    cmd_lbl,
                    Some(ACCENT_BLUE),
                    !options.hardcore,
                    cmd_on,
                    HitAct::CreateButton(24),
                );
            }
            1 => {
                // World Type + Customize
                let content_h = 3.0 * row_h + 22.0;
                let wt_y = body_y + ((body_h - content_h) * 0.5).floor().max(0.0);
                let preset_lbl = format!(
                    "World Type: {}",
                    Self::world_preset_label(options.world_type)
                );
                let has_cust = matches!(
                    options.world_type,
                    WorldPreset::Flat | WorldPreset::SingleBiomeSurface
                );
                if has_cust {
                    let cust_w = 68.0;
                    self.draw_title_pill_btn(
                        batch,
                        bx,
                        by,
                        [fx, wt_y, fw - cust_w - 4.0, row_h],
                        &preset_lbl,
                        Some(ACCENT_BLUE),
                        true,
                        false,
                        HitAct::CreateButton(25),
                    );
                    self.draw_title_pill_btn(
                        batch,
                        bx,
                        by,
                        [fx + fw - cust_w, wt_y, cust_w, row_h],
                        "Customize",
                        Some(ACCENT_AMBER),
                        true,
                        false,
                        HitAct::CreateButton(26),
                    );
                } else {
                    self.draw_title_pill_btn(
                        batch,
                        bx,
                        by,
                        [fx, wt_y, fw, row_h],
                        &preset_lbl,
                        Some(ACCENT_BLUE),
                        true,
                        false,
                        HitAct::CreateButton(25),
                    );
                }

                // Seed input
                let slbl_y = wt_y + row_h + 6.0;
                batch.text_scaled(
                    &self.gui.atlas,
                    "Seed for the World Generator",
                    fx + 1.0,
                    slbl_y,
                    0.80,
                    TEXT_WHITE,
                    true,
                );
                let seed_y = slbl_y + 10.0;
                let seed_rect = [fx, seed_y, fw, row_h];
                self.shulkds_title.hits.push(HitItem {
                    rect: [
                        seed_rect[0] - bx,
                        seed_rect[1] - by,
                        seed_rect[2],
                        seed_rect[3],
                    ],
                    act: HitAct::CreateFocusField(1),
                    enabled: true,
                    focusable: true,
                });
                self.draw_text_field_box(batch, seed_rect, focus == 1);
                let caret_active = focus == 1 && self.shulkds_text_caret_shown();
                let show_seed_caret =
                    caret_active && (self.started.elapsed().as_millis() / 450) % 2 == 0;
                let s_disp = if seed.is_empty() && !caret_active {
                    "Leave blank for random seed".to_owned()
                } else {
                    format_text_with_caret(
                        &seed,
                        (focus == 1).then_some(selection).flatten(),
                        show_seed_caret,
                    )
                };
                let s_col = if seed.is_empty() && !caret_active {
                    TEXT_MUTED
                } else {
                    TEXT_WHITE
                };
                let (s_fit, ss) = self.fit_text_width(&s_disp, fw - 12.0, 0.90);
                batch.text_scaled(
                    &self.gui.atlas,
                    &s_fit,
                    fx + 6.0,
                    seed_y + (row_h - 8.0 * ss) * 0.5,
                    ss,
                    s_col,
                    true,
                );

                // Structures & Bonus Chest
                let sw_y = seed_y + row_h + 6.0;
                let sw_w = ((fw - 4.0) * 0.5).floor();
                self.draw_title_pill_btn(
                    batch,
                    bx,
                    by,
                    [fx, sw_y, sw_w, row_h],
                    if options.structures {
                        "Structures: ON"
                    } else {
                        "Structures: OFF"
                    },
                    Some(ACCENT_GREEN),
                    true,
                    options.structures,
                    HitAct::CreateButton(27),
                );
                self.draw_title_pill_btn(
                    batch,
                    bx,
                    by,
                    [fx + sw_w + 4.0, sw_y, fw - sw_w - 4.0, row_h],
                    if options.bonus_chest() {
                        "Bonus Chest: ON"
                    } else {
                        "Bonus Chest: OFF"
                    },
                    Some(ACCENT_AMBER),
                    !options.hardcore,
                    options.bonus_chest(),
                    HitAct::CreateButton(28),
                );
            }
            _ => {
                // More tab: Game Rules, Data Packs, Experiments
                let btn_h = ((body_h - 12.0) / 3.0).floor().clamp(18.0, 26.0);
                let content_h = btn_h * 3.0 + 8.0;
                let y0 = body_y + ((body_h - content_h) * 0.5).floor().max(0.0);
                self.draw_title_pill_btn(
                    batch,
                    bx,
                    by,
                    [fx, y0, fw, btn_h],
                    "Game Rules...",
                    Some(ACCENT_BLUE),
                    true,
                    false,
                    HitAct::CreateButton(29),
                );
                self.draw_title_pill_btn(
                    batch,
                    bx,
                    by,
                    [fx, y0 + 3.0 + btn_h, fw, btn_h],
                    "Data Packs...",
                    Some(ACCENT_GREEN),
                    true,
                    false,
                    HitAct::CreateButton(31),
                );
                self.draw_title_pill_btn(
                    batch,
                    bx,
                    by,
                    [fx, y0 + 6.0 + btn_h * 2.0, fw, btn_h],
                    "Experiments...",
                    Some(ACCENT_AMBER),
                    true,
                    false,
                    HitAct::CreateButton(30),
                );
            }
        }

        // Bottom Create / Cancel dock inside outer panel
        let cw = ((iw - 5.0) * 0.68).floor();
        self.draw_title_pill_btn(
            batch,
            bx,
            by,
            [ix, dock_y, cw, dock_h],
            "Create New World",
            Some(ACCENT_GREEN),
            true,
            false,
            HitAct::CreateButton(21),
        );
        self.draw_title_pill_btn(
            batch,
            bx,
            by,
            [ix + cw + 5.0, dock_y, iw - cw - 5.0, dock_h],
            "Cancel",
            Some(ACCENT_RED),
            true,
            false,
            HitAct::CreateButton(22),
        );
    }

    fn draw_bottom_title_multiplayer(
        &mut self,
        batch: &mut HudBatch,
        bx: f32,
        by: f32,
        bw: f32,
        bh: f32,
    ) {
        let outer_pad = 6.0;
        let panel_pad = 8.0;
        let recess_pad = 7.0;
        let sb_w = 5.0;
        let sb_gap = 4.0;
        let (ox, oy, ow, oh) = (
            bx + outer_pad,
            by + outer_pad,
            (bw - outer_pad * 2.0).max(120.0),
            (bh - outer_pad * 2.0).max(100.0),
        );
        self.draw_title_lce_panel(batch, [ox, oy, ow, oh]);

        let ix = ox + panel_pad;
        let iw = (ow - panel_pad * 2.0).max(80.0);

        let hdr_y = oy + panel_pad;
        let hdr_h = 18.0;
        self.draw_title_pill_btn(
            batch,
            bx,
            by,
            [ix, hdr_y, 50.0, hdr_h],
            "< Back",
            None,
            true,
            false,
            HitAct::BackToMain,
        );
        let hdr = lang::get_or("menu.multiplayer", "Multiplayer");
        let (hdr_fit, hs) = self.fit_text_width(&hdr, (iw - 148.0).max(40.0), 1.0);
        let hw = HudBatch::text_width(&self.gui.atlas, &hdr_fit) * hs;
        batch.text_scaled(
            &self.gui.atlas,
            &hdr_fit,
            ix + 52.0 + ((iw - 146.0).max(40.0) - hw) * 0.5,
            hdr_y + (hdr_h - 8.0 * hs) * 0.5,
            hs,
            rgba(52, 52, 56, 255),
            false,
        );
        self.draw_title_pill_btn(
            batch,
            bx,
            by,
            [ix + iw - 92.0, hdr_y, 44.0, hdr_h],
            "Refresh",
            None,
            true,
            false,
            HitAct::MpButton(45),
        );
        self.draw_title_pill_btn(
            batch,
            bx,
            by,
            [ix + iw - 44.0, hdr_y, 44.0, hdr_h],
            "+ Add",
            Some(ACCENT_GREEN),
            true,
            false,
            HitAct::MpButton(42),
        );

        let dock_h = 19.0;
        let dock_y = oy + oh - dock_h - panel_pad;
        let promo_h = BISECT_BANNER_H;
        let promo_y = dock_y - 4.0 - promo_h;
        let recess_y = hdr_y + hdr_h + 5.0;
        let recess_h = (promo_y - 4.0 - recess_y).max(40.0);
        self.draw_title_lce_recess(batch, [ix, recess_y, iw, recess_h]);

        let list_x = ix + recess_pad;
        let list_y = recess_y + recess_pad;
        let list_w = (iw - recess_pad * 2.0 - sb_w - sb_gap).max(40.0);
        let list_h = (recess_h - recess_pad * 2.0).max(24.0);

        let (summaries, sel, saved_count) = if let Some(title) = self.title.as_ref()
            && let Mode::Multiplayer(screen) = &title.mode
        {
            (
                screen.list_summaries(),
                screen.selected_row(),
                screen.saved_server_count(),
            )
        } else {
            (Vec::new(), None, 0)
        };

        let row_h = 28.0;
        let row_gap = 3.0;
        let row_step = row_h + row_gap;
        let featured_block_h = FEATURED_ROW_H + FEATURED_ROW_GAP;
        let rows_h = if summaries.is_empty() {
            32.0
        } else {
            (summaries.len() as f32 * row_step - row_gap).max(0.0)
        };
        let content_h = featured_block_h + rows_h;
        let max_scroll = (content_h - list_h).max(0.0);
        self.shulkds_title.max_scroll = max_scroll;
        self.shulkds_title.server_scroll = self.shulkds_title.server_scroll.clamp(0.0, max_scroll);
        self.shulkds_title.scroll_rect = Some([ix - bx, recess_y - by, iw, recess_h]);

        let clip_start = batch.vertices.len();
        let fy = list_y - self.shulkds_title.server_scroll;
        if fy + FEATURED_ROW_H > list_y && fy < list_y + list_h {
            self.draw_featured_server_card(
                batch,
                bx,
                by,
                [list_x, fy, list_w, FEATURED_ROW_H],
                list_y,
                list_h,
            );
        }
        let rows_y = list_y + featured_block_h - self.shulkds_title.server_scroll;
        if summaries.is_empty() {
            if rows_y + 32.0 > list_y && rows_y < list_y + list_h {
                self.draw_stone_panel(batch, [list_x, rows_y, list_w, 32.0]);
                let msg = "No saved servers yet - tap + Add or Direct";
                let (mf, ms) = self.fit_text_width(msg, list_w - 10.0, 0.80);
                let mw = HudBatch::text_width(&self.gui.atlas, &mf) * ms;
                batch.text_scaled(
                    &self.gui.atlas,
                    &mf,
                    list_x + (list_w - mw) * 0.5,
                    rows_y + 12.0,
                    ms,
                    TEXT_MUTED,
                    true,
                );
            }
        } else {
            for (i, srv) in summaries.iter().enumerate() {
                let ry = rows_y + i as f32 * row_step;
                if ry + row_h <= list_y || ry >= list_y + list_h {
                    continue;
                }
                let is_sel = sel == Some(i);
                let focus_ord = self
                    .shulkds_title
                    .hits
                    .iter()
                    .filter(|h| h.focusable)
                    .count();
                if self.shulkds_title.pending_row_focus == Some(i) {
                    self.shulkds_title.focus_idx = focus_ord;
                    self.shulkds_title.pending_row_focus = None;
                }
                let focused = self.shulkds_title.focus_idx == focus_ord;
                let r = [list_x, ry, list_w, row_h];
                self.shulkds_title.hits.push(HitItem {
                    rect: Self::clipped_list_hit_rect(r, bx, by, list_y, list_h),
                    act: HitAct::MpRow(i),
                    enabled: true,
                    focusable: true,
                });
                let accent = if srv.is_lan {
                    ACCENT_GREEN
                } else if srv.online {
                    ACCENT_BLUE
                } else if srv.pinging {
                    ACCENT_AMBER
                } else {
                    ACCENT_RED
                };
                let hovered = self.hit_under_pointer([r[0] - bx, r[1] - by, r[2], r[3]]);
                self.draw_official_button(batch, r, true, focused, hovered, is_sel, false);
                batch.fill(
                    &self.gui.atlas,
                    list_x + 2.0,
                    ry + 2.0,
                    3.0,
                    row_h - 4.0,
                    accent,
                );

                if let Some(title) = self.title.as_ref()
                    && let Mode::Multiplayer(screen) = &title.mode
                {
                    screen.draw_row_icon(&self.gui.atlas, batch, i, list_x + 8.0, ry + 4.0, 20.0);
                }

                let right_txt = if srv.is_lan {
                    "LAN".to_owned()
                } else if let Some((on, max)) = srv.players {
                    format!("{on}/{max}")
                } else if srv.pinging {
                    "...".to_owned()
                } else {
                    "Off".to_owned()
                };
                let rtw = HudBatch::text_width(&self.gui.atlas, &right_txt) * 0.80;
                batch.text_scaled(
                    &self.gui.atlas,
                    &right_txt,
                    list_x + list_w - rtw - 6.0,
                    ry + 4.0,
                    0.80,
                    accent,
                    true,
                );

                let tx = list_x + 33.0;
                let avail = (list_x + list_w - rtw - 10.0 - tx).max(30.0);
                let (sn_fit, ss) = self.fit_text_width(&srv.name, avail, 0.94);
                batch.text_scaled(
                    &self.gui.atlas,
                    &sn_fit,
                    tx,
                    ry + 4.0,
                    ss,
                    if focused || is_sel {
                        rgba(255, 255, 160, 255)
                    } else {
                        TEXT_WHITE
                    },
                    true,
                );
                let (m_fit, ms) = self.fit_text_width(
                    &srv.motd.replace('\n', " "),
                    (list_w - 39.0).max(30.0),
                    0.76,
                );
                batch.text_scaled(&self.gui.atlas, &m_fit, tx, ry + 16.0, ms, TEXT_MUTED, true);
            }
        }
        batch.clip_since(clip_start, list_x, list_y, list_x + list_w, list_y + list_h);

        let sb_x = ix + iw - recess_pad - sb_w;
        self.draw_title_scrollbar(
            batch,
            [sb_x, list_y, sb_w, list_h],
            self.shulkds_title.server_scroll,
            max_scroll,
        );

        self.draw_bisect_promo_banner(batch, bx, by, [ix, promo_y, iw, promo_h]);

        // Pinned Dock inside outer panel: [Join Server] [Direct] [Edit] [Del]
        let has_sel = sel.is_some();
        let saved_sel = sel.is_some_and(|i| i < saved_count);
        let d_gap = 4.0;
        let small_w = ((iw - d_gap * 3.0) * 0.19).floor().clamp(36.0, 54.0);
        let join_w = (iw - small_w * 3.0 - d_gap * 3.0).max(56.0);
        self.draw_title_pill_btn(
            batch,
            bx,
            by,
            [ix, dock_y, join_w, dock_h],
            "Join Server",
            Some(ACCENT_GREEN),
            has_sel,
            false,
            HitAct::MpButton(40),
        );
        self.draw_title_pill_btn(
            batch,
            bx,
            by,
            [ix + join_w + d_gap, dock_y, small_w, dock_h],
            "Direct",
            Some(ACCENT_BLUE),
            true,
            false,
            HitAct::MpButton(41),
        );
        self.draw_title_pill_btn(
            batch,
            bx,
            by,
            [
                ix + join_w + d_gap + small_w + d_gap,
                dock_y,
                small_w,
                dock_h,
            ],
            "Edit",
            None,
            saved_sel,
            false,
            HitAct::MpButton(43),
        );
        self.draw_title_pill_btn(
            batch,
            bx,
            by,
            [
                ix + join_w + d_gap + (small_w + d_gap) * 2.0,
                dock_y,
                small_w,
                dock_h,
            ],
            "Del",
            Some(ACCENT_RED),
            saved_sel,
            false,
            HitAct::MpButton(44),
        );
    }

    fn draw_featured_server_card(
        &mut self,
        batch: &mut HudBatch,
        bx: f32,
        by: f32,
        rect: [f32; 4],
        list_y: f32,
        list_h: f32,
    ) {
        let [x, y, w, h] = rect;
        let focus_ord = self
            .shulkds_title
            .hits
            .iter()
            .filter(|hi| hi.focusable)
            .count();
        let focused = self.shulkds_title.focus_idx == focus_ord;
        let hit_rect = Self::clipped_list_hit_rect(rect, bx, by, list_y, list_h);
        self.shulkds_title.hits.push(HitItem {
            rect: hit_rect,
            act: HitAct::MpFeaturedJoin,
            enabled: true,
            focusable: true,
        });
        let hovered = self.hit_under_pointer([x - bx, y - by, w, h]);
        let pressed = hovered && self.shulkds_title.pointer_down;
        let active = focused || hovered;

        let t = self.started.elapsed().as_secs_f32();
        let pulse = 0.5 + 0.5 * (t * 2.6).sin();
        let a = &self.gui.atlas;

        // Soft pulsing purple outer glow halo.
        let glow_outer = (26.0 + 30.0 * pulse + if active { 28.0 } else { 0.0 }) as u8;
        let glow_inner = (52.0 + 48.0 * pulse + if active { 40.0 } else { 0.0 }) as u8;
        batch.fill(
            a,
            x - 2.0,
            y - 2.0,
            w + 4.0,
            h + 4.0,
            rgba(156, 76, 240, glow_outer),
        );
        batch.fill(
            a,
            x - 1.0,
            y - 1.0,
            w + 2.0,
            h + 2.0,
            rgba(198, 120, 255, glow_inner),
        );

        // Deep royal/shulker purple layered card body.
        let dark_border = rgba(26, 8, 44, 255);
        batch.fill(a, x, y, w, h, dark_border);
        let ix = x + 1.0;
        let iy = y + 1.0;
        let iw = (w - 2.0).max(0.0);
        let ih = (h - 2.0).max(0.0);
        let band_h = (ih / 4.0).ceil();
        let bands = if pressed {
            [
                rgba(52, 22, 86, 250),
                rgba(42, 16, 72, 250),
                rgba(32, 12, 56, 250),
                rgba(24, 9, 44, 252),
            ]
        } else if active {
            [
                rgba(98, 44, 152, 248),
                rgba(76, 32, 124, 248),
                rgba(56, 22, 96, 250),
                rgba(40, 14, 72, 252),
            ]
        } else {
            [
                rgba(74, 32, 120, 246),
                rgba(56, 22, 94, 246),
                rgba(40, 15, 70, 248),
                rgba(28, 10, 52, 250),
            ]
        };
        for (idx, col) in bands.iter().enumerate() {
            let by_band = iy + idx as f32 * band_h;
            let bh_band = (iy + ih - by_band).clamp(0.0, band_h);
            if bh_band > 0.0 {
                batch.fill(a, ix, by_band, iw, bh_band, *col);
            }
        }

        // Subtle sweeping diagonal glossy slash across the card.
        let sweep_phase = (t * 0.30).rem_euclid(1.45) - 0.22;
        let slant = 16.0;
        let slash_base_x = ix + sweep_phase * (iw + slant) - slant * 0.5;
        let outer_w = 22.0;
        let core_w = 8.0;
        let step_h = 2.0;
        let mut sy = iy;
        while sy < iy + ih {
            let sh = (iy + ih - sy).min(step_h);
            let frac = (sy - iy) / ih.max(1.0);
            let row_x = slash_base_x + (1.0 - frac) * slant;
            let sx0 = row_x.max(ix);
            let sx1 = (row_x + outer_w).min(ix + iw);
            if sx1 > sx0 {
                batch.fill(a, sx0, sy, sx1 - sx0, sh, rgba(226, 178, 255, 18));
            }
            let cx0 = (row_x + (outer_w - core_w) * 0.5).max(ix);
            let cx1 = (row_x + (outer_w + core_w) * 0.5).min(ix + iw);
            if cx1 > cx0 {
                batch.fill(a, cx0, sy, cx1 - cx0, sh, rgba(245, 224, 255, 24));
            }
            sy += step_h;
        }

        // Floating purple portal/end-rod pixel particles drifting upward inside the card.
        const PARTICLE_COUNT: usize = 14;
        for i in 0..PARTICLE_COUNT {
            let seed = i as f32;
            let speed = 0.22 + ((i * 37) % 19) as f32 * 0.015;
            let prog = (t * speed + seed * 0.293).rem_euclid(1.0);
            let px_frac = ((i * 73 + 17) % 97) as f32 / 97.0;
            let drift = (t * 0.9 + seed * 1.7).sin() * 4.5;
            let px = ix + 4.0 + px_frac * (iw - 8.0).max(1.0) + drift;
            let py = iy + ih - 2.0 - prog * (ih - 4.0).max(1.0);
            let fade = (prog * std::f32::consts::PI).sin().max(0.0);
            let twinkle = 0.65 + 0.35 * (t * (3.2 + (i % 5) as f32 * 0.7) + seed * 2.3).sin();
            let alpha = (fade * twinkle * 225.0).clamp(0.0, 255.0) as u8;
            if alpha < 22 || px < ix + 1.0 || px > ix + iw - 2.0 {
                continue;
            }
            let p_col = match i % 3 {
                0 => rgba(255, 232, 255, alpha),
                1 => rgba(210, 134, 255, alpha),
                _ => rgba(168, 92, 255, alpha),
            };
            let sz = if i % 4 == 0 && fade > 0.55 { 2.0 } else { 1.0 };
            let px_f = px.floor();
            let py_f = py.floor();
            batch.fill(a, px_f, py_f, sz, sz, p_col);
            if sz >= 2.0 && fade > 0.75 {
                let glint = (alpha as f32 * 0.45) as u8;
                let g_col = rgba(255, 240, 255, glint);
                batch.fill(a, px_f - 1.0, py_f, 1.0, 1.0, g_col);
                batch.fill(a, px_f + 2.0, py_f, 1.0, 1.0, g_col);
                batch.fill(a, px_f, py_f - 1.0, 1.0, 1.0, g_col);
                batch.fill(a, px_f, py_f + 2.0, 1.0, 1.0, g_col);
            }
        }

        // Crisp glowing purple border & inner top bevel.
        let edge_col = if active {
            rgba(238, 200, 255, 255)
        } else {
            let r = (164.0 + 46.0 * pulse) as u8;
            let g = (88.0 + 40.0 * pulse) as u8;
            let b = (232.0 + 23.0 * pulse) as u8;
            rgba(r, g, b, 255)
        };
        batch.fill(a, x, y, w, 1.0, edge_col);
        batch.fill(a, x, y + h - 1.0, w, 1.0, edge_col);
        batch.fill(a, x, y, 1.0, h, edge_col);
        batch.fill(a, x + w - 1.0, y, 1.0, h, edge_col);
        batch.fill(a, ix, iy, iw, 1.0, rgba(235, 198, 255, 110));
        // Corner sparkle pixels.
        let corner_col = rgba(255, 232, 255, (180.0 + 75.0 * pulse) as u8);
        batch.fill(a, x, y, 2.0, 1.0, corner_col);
        batch.fill(a, x, y, 1.0, 2.0, corner_col);
        batch.fill(a, x + w - 2.0, y, 2.0, 1.0, corner_col);
        batch.fill(a, x + w - 1.0, y, 1.0, 2.0, corner_col);

        // Left framed Shulk featured icon (`shulkds/featured_server_icon`, instant with no flicker).
        let icon_box = 30.0;
        let icon_x = x + 7.0;
        let icon_y = y + (h - icon_box) * 0.5 + if pressed { 1.0 } else { 0.0 };
        batch.fill(a, icon_x - 1.0, icon_y - 1.0, icon_box + 2.0, icon_box + 2.0, edge_col);
        batch.fill(a, icon_x, icon_y, icon_box, icon_box, rgba(28, 10, 48, 255));
        let featured_ping = if let Some(title) = self.title.as_ref()
            && let Mode::Multiplayer(screen) = &title.mode
        {
            screen.ensure_ping_icon(FEATURED_SERVER_ADDR);
            screen.ping_for_address(FEATURED_SERVER_ADDR)
        } else {
            None
        };
        if a.sprites.contains_key("shulkds/featured_server_icon") {
            batch.sprite_scaled(
                a,
                "shulkds/featured_server_icon",
                icon_x,
                icon_y,
                icon_box,
                icon_box,
                u32::MAX,
            );
        } else {
            let icon_sprite = ["item/shulker_shell", "item/amethyst_shard", "item/ender_eye"]
                .into_iter()
                .find(|s| a.sprites.contains_key(*s));
            if let Some(sp) = icon_sprite {
                batch.sprite_scaled(
                    a,
                    sp,
                    icon_x + 3.0,
                    icon_y + 3.0,
                    icon_box - 6.0,
                    icon_box - 6.0,
                    u32::MAX,
                );
            }
        }

        // Subtle twinkling lavender cross-sparkles matching the starry icon.
        let sparkles: [(f32, f32, f32); 4] = [
            (0.24, 0.22, 0.0),
            (0.56, 0.16, 1.7),
            (0.72, 0.78, 3.1),
            (0.42, 0.84, 4.4),
        ];
        for (fx, fy, phase) in sparkles {
            let tw = 0.5 + 0.5 * (t * 3.1 + phase).sin();
            let alpha = (60.0 + 150.0 * tw) as u8;
            let sx = (x + w * fx).round();
            let sy = (y + h * fy).round();
            let col = rgba(238, 206, 255, alpha);
            batch.fill(a, sx - 1.0, sy, 3.0, 1.0, col);
            batch.fill(a, sx, sy - 1.0, 1.0, 3.0, col);
        }

        // Right direct-join pill button.
        let join_w = 42.0;
        let join_h = 18.0;
        let join_x = x + w - join_w - 7.0;
        let join_y = y + (h - join_h) * 0.5 + if pressed { 1.0 } else { 0.0 };
        let j_bg = if active {
            rgba(182, 102, 255, 255)
        } else {
            rgba(136, 62, 212, 255)
        };
        let j_bd = rgba(242, 212, 255, 255);
        batch.fill(a, join_x, join_y, join_w, join_h, j_bd);
        batch.fill(a, join_x + 1.0, join_y + 1.0, join_w - 2.0, join_h - 2.0, j_bg);
        batch.fill(
            a,
            join_x + 1.0,
            join_y + 1.0,
            join_w - 2.0,
            1.0,
            rgba(255, 232, 255, 160),
        );
        let j_lbl = "JOIN >";
        let jtw = HudBatch::text_width(a, j_lbl) * 0.78;
        batch.text_scaled(
            a,
            j_lbl,
            join_x + (join_w - jtw) * 0.5,
            join_y + (join_h - 8.0 * 0.78) * 0.5,
            0.78,
            TEXT_WHITE,
            true,
        );

        // Center title, badge, and server address.
        let tx = icon_x + icon_box + 8.0;
        let avail = (join_x - 6.0 - tx).max(40.0);
        let press_off = if pressed { 1.0 } else { 0.0 };

        let badge = "FEATURED";
        let bw = HudBatch::text_width(a, badge) * 0.62 + 6.0;
        let badge_y = y + 6.0 + press_off;
        batch.fill(a, tx, badge_y, bw, 9.0, rgba(196, 118, 255, 235));
        batch.fill(a, tx + 1.0, badge_y + 1.0, bw - 2.0, 7.0, rgba(64, 24, 108, 245));
        batch.text_scaled(
            a,
            badge,
            tx + 3.0,
            badge_y + 2.0,
            0.62,
            rgba(244, 212, 255, 255),
            true,
        );

        let (dot_col, status_chip, subline) = match &featured_ping {
            Some(horizon_client::multiplayer::Ping::Ok {
                motd,
                players,
                ms,
                ..
            }) => {
                let chip = match players {
                    Some((n, m)) => format!("{n}/{m} · {ms}ms"),
                    None => format!("{ms}ms"),
                };
                let raw = motd.plain().replace('\n', " ");
                let clean = raw.split_whitespace().collect::<Vec<_>>().join(" ");
                let sub = if clean.is_empty() {
                    "Survival · Custom Enchants · Homes".to_owned()
                } else {
                    clean
                };
                (rgba(96, 232, 128, 255), chip, sub)
            }
            Some(horizon_client::multiplayer::Ping::Pinging) | None => (
                rgba(216, 172, 255, 255),
                "Connecting...".to_owned(),
                "Survival · Custom Enchants · Homes".to_owned(),
            ),
            _ => (
                rgba(232, 96, 96, 255),
                "Offline".to_owned(),
                FEATURED_SERVER_ADDR.to_owned(),
            ),
        };
        let chip_x = tx + bw + 5.0;
        let chip_avail = (join_x - 6.0 - chip_x).max(20.0);
        batch.fill(a, chip_x, badge_y + 2.5, 4.0, 4.0, dot_col);
        let (chip_fit, chip_sc) = self.fit_text_width(&status_chip, chip_avail - 7.0, 0.65);
        batch.text_scaled(
            a,
            &chip_fit,
            chip_x + 6.5,
            badge_y + 1.8,
            chip_sc,
            rgba(238, 228, 255, 255),
            true,
        );

        let (name_fit, ns) = self.fit_text_width(FEATURED_SERVER_NAME, avail, 1.05);
        batch.text_scaled(
            a,
            &name_fit,
            tx,
            y + 18.0 + press_off,
            ns,
            if active {
                rgba(255, 244, 180, 255)
            } else {
                TEXT_WHITE
            },
            true,
        );

        let (addr_fit, as_s) = self.fit_text_width(&subline, avail, 0.72);
        batch.text_scaled(
            a,
            &addr_fit,
            tx,
            y + 30.5 + press_off,
            as_s,
            rgba(222, 192, 255, 255),
            true,
        );
    }

    fn draw_bisect_promo_banner(
        &mut self,
        batch: &mut HudBatch,
        bx: f32,
        by: f32,
        rect: [f32; 4],
    ) {
        let [x, y, w, h] = rect;
        let focus_ord = self
            .shulkds_title
            .hits
            .iter()
            .filter(|hi| hi.focusable)
            .count();
        let focused = self.shulkds_title.focus_idx == focus_ord;
        self.shulkds_title.hits.push(HitItem {
            rect: [x - bx, y - by, w, h],
            act: HitAct::MpBisectPromo,
            enabled: true,
            focusable: true,
        });
        let hovered = self.hit_under_pointer([x - bx, y - by, w, h]);
        let pressed = hovered && self.shulkds_title.pointer_down;
        let active = focused || hovered;

        let a = &self.gui.atlas;
        let border = if active {
            rgba(128, 242, 255, 255)
        } else {
            rgba(46, 198, 218, 225)
        };
        let bg = if pressed {
            rgba(12, 34, 42, 250)
        } else if active {
            rgba(22, 56, 68, 248)
        } else {
            rgba(14, 38, 48, 245)
        };
        batch.fill(a, x, y, w, h, border);
        batch.fill(a, x + 1.0, y + 1.0, (w - 2.0).max(0.0), (h - 2.0).max(0.0), bg);
        batch.fill(
            a,
            x + 1.0,
            y + 1.0,
            (w - 2.0).max(0.0),
            1.0,
            rgba(112, 232, 245, 90),
        );

        let press_off = if pressed { 1.0 } else { 0.0 };
        // Compact BisectHosting cyan diamond badge.
        let icon_x = x + 5.0;
        let icon_y = y + (h - 10.0) * 0.5 + press_off;
        batch.fill(a, icon_x, icon_y, 10.0, 10.0, rgba(36, 208, 224, 255));
        batch.fill(a, icon_x + 2.0, icon_y + 2.0, 6.0, 6.0, rgba(14, 38, 48, 255));
        batch.fill(a, icon_x + 4.0, icon_y + 4.0, 2.0, 2.0, rgba(140, 248, 255, 255));

        // Right code pill.
        let pill_txt = "CODE: SHULK >";
        let pill_s = 0.68;
        let pill_w = HudBatch::text_width(a, pill_txt) * pill_s + 8.0;
        let pill_h = h - 6.0;
        let pill_x = x + w - pill_w - 4.0;
        let pill_y = y + 3.0 + press_off;
        batch.fill(a, pill_x, pill_y, pill_w, pill_h, rgba(64, 218, 236, 245));
        batch.fill(
            a,
            pill_x + 1.0,
            pill_y + 1.0,
            pill_w - 2.0,
            pill_h - 2.0,
            rgba(16, 62, 78, 255),
        );
        batch.text_scaled(
            a,
            pill_txt,
            pill_x + 4.0,
            pill_y + (pill_h - 8.0 * pill_s) * 0.5,
            pill_s,
            rgba(220, 252, 255, 255),
            true,
        );

        let tx = icon_x + 14.0;
        let avail = (pill_x - 5.0 - tx).max(40.0);
        let promo = "BisectHosting: 25% off your own server!";
        let (p_fit, ps) = self.fit_text_width(promo, avail, 0.76);
        batch.text_scaled(
            a,
            &p_fit,
            tx,
            y + (h - 8.0 * ps) * 0.5 + press_off,
            ps,
            if active {
                rgba(255, 248, 196, 255)
            } else {
                rgba(232, 248, 252, 255)
            },
            true,
        );
    }

    fn draw_bottom_title_warning(
        &mut self,
        batch: &mut HudBatch,
        bx: f32,
        by: f32,
        bw: f32,
        bh: f32,
    ) {
        let checked = self
            .title
            .as_ref()
            .is_some_and(|t| matches!(t.mode, Mode::MultiplayerWarning { check: true }));
        let outer_pad = 6.0;
        let panel_pad = 8.0;
        let recess_pad = 7.0;
        let (ox, oy, ow, oh) = (
            bx + outer_pad,
            by + outer_pad,
            (bw - outer_pad * 2.0).max(120.0),
            (bh - outer_pad * 2.0).max(100.0),
        );
        self.draw_title_lce_panel(batch, [ox, oy, ow, oh]);
        let ix = ox + panel_pad;
        let iw = (ow - panel_pad * 2.0).max(80.0);

        let hdr = "Third-Party Online Play";
        let (hf, hs) = self.fit_text_width(hdr, iw, 1.0);
        let hw = HudBatch::text_width(&self.gui.atlas, &hf) * hs;
        batch.text_scaled(
            &self.gui.atlas,
            &hf,
            ix + (iw - hw) * 0.5,
            oy + panel_pad + 4.0,
            hs,
            rgba(52, 52, 56, 255),
            false,
        );

        let dock_h = 19.0;
        let dock_y = oy + oh - dock_h - panel_pad;
        let recess_y = oy + panel_pad + 22.0;
        let recess_h = (dock_y - 6.0 - recess_y).max(40.0);
        self.draw_title_lce_recess(batch, [ix, recess_y, iw, recess_h]);

        let chk_lbl = if checked {
            "[x] Do not show this screen again"
        } else {
            "[ ] Do not show this screen again"
        };
        let chk_h = 22.0;
        let chk_y = recess_y + ((recess_h - chk_h) * 0.5).floor();
        self.draw_title_pill_btn(
            batch,
            bx,
            by,
            [
                ix + recess_pad,
                chk_y,
                (iw - recess_pad * 2.0).max(60.0),
                chk_h,
            ],
            chk_lbl,
            Some(ACCENT_AMBER),
            true,
            checked,
            HitAct::WarningCheck,
        );

        let btn_w = ((iw - 5.0) * 0.5).floor();
        self.draw_title_pill_btn(
            batch,
            bx,
            by,
            [ix, dock_y, btn_w, dock_h],
            "Proceed",
            Some(ACCENT_GREEN),
            true,
            false,
            HitAct::WarningProceed,
        );
        self.draw_title_pill_btn(
            batch,
            bx,
            by,
            [ix + btn_w + 5.0, dock_y, iw - btn_w - 5.0, dock_h],
            "Back",
            Some(ACCENT_RED),
            true,
            false,
            HitAct::WarningBack,
        );
    }

    fn draw_bottom_title_options(
        &mut self,
        batch: &mut HudBatch,
        bx: f32,
        by: f32,
        bw: f32,
        bh: f32,
    ) {
        let pad = 8.0;
        let ix = bx + pad;
        let iw = (bw - pad * 2.0).max(80.0);
        batch.text_scaled(
            &self.gui.atlas,
            "OPTIONS QUICK-JUMP",
            ix + 2.0,
            by + 10.0,
            1.0,
            ACCENT_SILVER,
            true,
        );

        let cur = self.ui.options.page();
        let dock_h = 18.0;
        let dock_y = by + bh - dock_h - 8.0;
        let grid_y0 = by + 26.0;
        let avail_h = (dock_y - 7.0 - grid_y0).max(76.0);
        let gap = 5.0;
        let col_w = ((iw - gap) * 0.5).floor();
        let col2_w = iw - col_w - gap;
        let row_h = ((avail_h - gap * 3.0) / 4.0).floor().clamp(16.0, 34.0);
        let grid_total_h = row_h * 4.0 + gap * 3.0;
        let grid_y = grid_y0 + ((avail_h - grid_total_h) * 0.5).floor().max(0.0);

        let pages = [
            ("Video Settings", Page::Video, ACCENT_BLUE),
            ("Music & Sounds", Page::Sound, ACCENT_AMBER),
            ("Controls", Page::Controls, ACCENT_GREEN),
            ("Language", Page::Language, ACCENT_SILVER),
            ("Resource Packs", Page::Packs, ACCENT_AMBER),
            ("Mods", Page::Mods, ACCENT_VIOLET),
            ("Horizon / ShulkDS", Page::Horizon, ACCENT_GREEN),
            ("Extras", Page::Extras, ACCENT_BLUE),
        ];
        for (i, &(lbl, page, accent)) in pages.iter().enumerate() {
            let r = i / 2;
            let c = i % 2;
            let px = ix + if c == 0 { 0.0 } else { col_w + gap };
            let pw = if c == 0 { col_w } else { col2_w };
            let py = grid_y + r as f32 * (row_h + gap);
            self.draw_title_pill_btn(
                batch,
                bx,
                by,
                [px, py, pw, row_h],
                lbl,
                Some(accent),
                true,
                cur == page,
                HitAct::OptionsPage(page),
            );
        }
        self.draw_title_pill_btn(
            batch,
            bx,
            by,
            [ix, dock_y, iw, dock_h],
            "Done / Back",
            Some(ACCENT_GREEN),
            true,
            false,
            HitAct::OptionsDone,
        );
    }

    fn draw_bottom_title_modal(
        &mut self,
        batch: &mut HudBatch,
        bx: f32,
        by: f32,
        bw: f32,
        bh: f32,
    ) {
        let name = match self.title.as_ref().map(|t| &t.mode) {
            Some(Mode::Edit { .. }) => "Edit World",
            Some(Mode::Delete { .. }) => "Delete World",
            Some(Mode::Account(_)) => "Account & Profile",
            Some(Mode::CreateFlat { .. }) => "Superflat Customization",
            Some(Mode::CreateBuffet { .. }) => "Single Biome Picker",
            Some(Mode::Multiplayer(MpScreen::Edit { .. })) => "Server Details",
            Some(Mode::Multiplayer(MpScreen::Direct { .. })) => "Direct Connection",
            Some(Mode::Multiplayer(MpScreen::Friend { .. })) => "Join a Friend",
            Some(Mode::Multiplayer(MpScreen::ConfirmDelete { .. })) => "Delete Server",
            Some(Mode::Multiplayer(MpScreen::Disconnected { .. })) => "Disconnected",
            _ => "Menu Dialog",
        };
        let outer_pad = 6.0;
        let panel_pad = 8.0;
        let recess_pad = 7.0;
        let (ox, oy, ow, oh) = (
            bx + outer_pad,
            by + outer_pad,
            (bw - outer_pad * 2.0).max(120.0),
            (bh - outer_pad * 2.0).max(100.0),
        );
        self.draw_title_lce_panel(batch, [ox, oy, ow, oh]);
        let ix = ox + panel_pad;
        let iw = (ow - panel_pad * 2.0).max(80.0);

        let (nf, ns) = self.fit_text_width(name, iw, 1.0);
        let nw = HudBatch::text_width(&self.gui.atlas, &nf) * ns;
        batch.text_scaled(
            &self.gui.atlas,
            &nf,
            ix + (iw - nw) * 0.5,
            oy + panel_pad + 4.0,
            ns,
            rgba(52, 52, 56, 255),
            false,
        );

        let text_focused = self.title.as_mut().is_some_and(|t| t.text_focused());
        let dock_h = 19.0;
        let back_y = oy + oh - dock_h - panel_pad;
        let extra_btn_reserve = if text_focused { dock_h + 4.0 } else { 0.0 };
        let recess_y = oy + panel_pad + 20.0;
        let recess_h = (back_y - extra_btn_reserve - 6.0 - recess_y).max(40.0);
        self.draw_title_lce_recess(batch, [ix, recess_y, iw, recess_h]);

        let card_x = ix + recess_pad;
        let card_w = (iw - recess_pad * 2.0).max(60.0);
        let card_h = (recess_h - recess_pad * 2.0).max(28.0);
        let card_y = recess_y + recess_pad;
        self.draw_stone_panel(batch, [card_x, card_y, card_w, card_h]);
        let sub = match self.title.as_ref().map(|t| &t.mode) {
            Some(Mode::Delete { .. } | Mode::Multiplayer(MpScreen::ConfirmDelete { .. })) => {
                "Confirm or cancel on the top screen"
            }
            Some(Mode::Multiplayer(MpScreen::Disconnected { .. })) => {
                "Return to the server list on the top screen"
            }
            _ => "Complete edits on the top screen",
        };
        let (sf, ss) = self.fit_text_width(sub, card_w - 12.0, 0.88);
        let sw = HudBatch::text_width(&self.gui.atlas, &sf) * ss;
        batch.text_scaled(
            &self.gui.atlas,
            &sf,
            card_x + (card_w - sw) * 0.5,
            card_y + (card_h - 8.0 * ss) * 0.5,
            ss,
            TEXT_WHITE,
            true,
        );

        if text_focused {
            self.draw_title_pill_btn(
                batch,
                bx,
                by,
                [ix, back_y - dock_h - 4.0, iw, dock_h],
                "Open Keyboard",
                Some(ACCENT_GREEN),
                true,
                false,
                HitAct::ModalOpenKeyboard,
            );
        }
        self.draw_title_pill_btn(
            batch,
            bx,
            by,
            [ix, back_y, iw, dock_h],
            "< Back",
            Some(ACCENT_SILVER),
            true,
            false,
            HitAct::ModalBack,
        );
    }

    // -------------------------------------------------------------------------
    // Bottom Pointer Input & Actuation
    // -------------------------------------------------------------------------

    pub(super) fn handle_shulkds_title_pointer(
        &mut self,
        norm_x: f32,
        norm_y: f32,
        action: BottomPointerAction,
    ) {
        let rect = self.shulkds_bottom_gui_rect();
        let lx = norm_x.clamp(0.0, 1.0) * rect.width;
        let ly = norm_y.clamp(0.0, 1.0) * rect.height;
        self.shulkds_title.pointer_pos = Some((lx, ly));

        match action {
            BottomPointerAction::Down {
                button: PointerButton::Primary,
            } => {
                self.shulkds_title.pointer_down = true;
                self.shulkds.dashboard.pointer_down = true;
                self.shulkds_title.drag_moved = false;
                self.shulkds_title.drag_last_y = ly;
                if let Some(idx) = self.shulkds_title.hits.iter().position(|h| {
                    h.focusable
                        && lx >= h.rect[0]
                        && lx <= h.rect[0] + h.rect[2]
                        && ly >= h.rect[1]
                        && ly <= h.rect[1] + h.rect[3]
                }) {
                    self.shulkds_title.focus_idx = self.shulkds_title.hits[..idx]
                        .iter()
                        .filter(|h| h.focusable)
                        .count();
                }
                self.shulkds_title.drag_start_y = self.shulkds_title.scroll_rect.and_then(|sr| {
                    (lx >= sr[0] && lx <= sr[0] + sr[2] && ly >= sr[1] && ly <= sr[1] + sr[3])
                        .then_some(ly)
                });
            }
            BottomPointerAction::Down { .. } => {}
            BottomPointerAction::Move => {
                if !self.shulkds_title.pointer_down
                    && let Some(idx) = self.shulkds_title.hits.iter().position(|h| {
                        h.enabled
                            && h.focusable
                            && lx >= h.rect[0]
                            && lx <= h.rect[0] + h.rect[2]
                            && ly >= h.rect[1]
                            && ly <= h.rect[1] + h.rect[3]
                    })
                {
                    let new_focus = self.shulkds_title.hits[..idx]
                        .iter()
                        .filter(|h| h.focusable)
                        .count();
                    if new_focus != self.shulkds_title.focus_idx {
                        self.shulkds_title.focus_idx = new_focus;
                        self.audio.play_ui_focus();
                    }
                }
                if self.shulkds_title.pointer_down
                    && let Some(start_y) = self.shulkds_title.drag_start_y
                {
                    let dy = ly - self.shulkds_title.drag_last_y;
                    self.shulkds_title.drag_last_y = ly;
                    if (ly - start_y).abs() > 6.0 {
                        self.shulkds_title.drag_moved = true;
                    }
                    if self.shulkds_title.drag_moved {
                        let max = self.shulkds_title.max_scroll;
                        match self.current_title_kind() {
                            Some(BottomTitleKind::Select) => {
                                self.shulkds_title.world_scroll =
                                    (self.shulkds_title.world_scroll - dy).clamp(0.0, max);
                            }
                            Some(BottomTitleKind::MultiplayerList) => {
                                self.shulkds_title.server_scroll =
                                    (self.shulkds_title.server_scroll - dy).clamp(0.0, max);
                            }
                            _ => {}
                        }
                    }
                }
            }
            BottomPointerAction::Up {
                button: PointerButton::Primary,
            } => {
                let was_down = self.shulkds_title.pointer_down;
                let was_drag = self.shulkds_title.drag_moved;
                self.shulkds_title.pointer_down = false;
                self.shulkds_title.pointer_pos = None;
                self.shulkds.dashboard.pointer_down = false;
                self.shulkds_title.drag_start_y = None;
                self.shulkds_title.drag_moved = false;
                if was_down && !was_drag {
                    let hit = self.shulkds_title.hits.iter().position(|h| {
                        h.enabled
                            && lx >= h.rect[0]
                            && lx <= h.rect[0] + h.rect[2]
                            && ly >= h.rect[1]
                            && ly <= h.rect[1] + h.rect[3]
                    });
                    if let Some(idx) = hit {
                        let act = self.shulkds_title.hits[idx].act;
                        if !matches!(act, HitAct::CreateFocusField(_)) {
                            self.dismiss_soft_keyboard();
                        }
                        self.shulkds_title.focus_idx = self.shulkds_title.hits[..idx]
                            .iter()
                            .filter(|h| h.focusable)
                            .count();
                        self.execute_shulkds_title_hit(act);
                    } else {
                        self.dismiss_soft_keyboard();
                    }
                }
            }
            BottomPointerAction::Up { .. } => {
                self.shulkds_title.pointer_down = false;
                self.shulkds_title.pointer_pos = None;
                self.shulkds.dashboard.pointer_down = false;
                self.shulkds_title.drag_start_y = None;
                self.shulkds_title.drag_moved = false;
            }
            BottomPointerAction::Scroll { delta_y } => {
                let max = self.shulkds_title.max_scroll;
                match self.current_title_kind() {
                    Some(BottomTitleKind::Select) => {
                        self.shulkds_title.world_scroll =
                            (self.shulkds_title.world_scroll - delta_y * 18.0).clamp(0.0, max);
                    }
                    Some(BottomTitleKind::MultiplayerList) => {
                        self.shulkds_title.server_scroll =
                            (self.shulkds_title.server_scroll - delta_y * 18.0).clamp(0.0, max);
                    }
                    _ => {}
                }
            }
        }
    }

    fn execute_shulkds_title_hit(&mut self, act: HitAct) {
        if matches!(
            act,
            HitAct::BackToMain | HitAct::WarningBack | HitAct::OptionsDone | HitAct::ModalBack
        ) {
            self.audio.play_ui_back();
        } else {
            self.audio.play_button_click();
        }
        match act {
            HitAct::MainSingleplayer => {
                if let Some(title) = self.title.as_mut() {
                    title.enter_singleplayer();
                }
            }
            HitAct::MainMultiplayer => {
                if let Some(title) = self.title.as_mut() {
                    title.open_multiplayer();
                }
            }
            HitAct::MainFriends => {
                if let Some(title) = self.title.as_mut() {
                    title.open_friends();
                }
            }
            HitAct::MainOptions => self.shulkds_title.pending_action = Some(Action::Options),
            HitAct::MainLanguage => self.shulkds_title.pending_action = Some(Action::Language),
            HitAct::MainAccess => self.shulkds_title.pending_action = Some(Action::Accessibility),
            HitAct::MainCredits => self.shulkds_title.pending_action = Some(Action::Credits),
            HitAct::MainShulkSettings => self.open_options_at(true, Page::Horizon),
            HitAct::MainQuit => self.shulkds_title.pending_action = Some(Action::Quit),
            HitAct::MainProfile => {
                if accounts::in_game() {
                    if let Some(title) = self.title.as_mut() {
                        title.open_account();
                    }
                } else {
                    self.open_options_at(true, Page::Skin);
                }
            }
            HitAct::BackToMain => {
                if let Some(title) = self.title.as_mut() {
                    title.mode = Mode::Main;
                }
            }
            HitAct::SelectRow(idx) => {
                let mut should_play = false;
                if let Some(title) = self.title.as_mut()
                    && let Mode::Select { worlds, selected } = &mut title.mode
                {
                    if *selected == Some(idx) && worlds.get(idx).is_some_and(WorldEntry::can_play) {
                        should_play = true;
                    } else if idx < worlds.len() {
                        *selected = Some(idx);
                    }
                }
                if should_play && let Some(title) = self.title.as_mut() {
                    let action = title.play_selected_world();
                    if action != Action::None {
                        self.shulkds_title.pending_action = Some(action);
                    }
                }
            }
            HitAct::SelectPlay => {
                if let Some(title) = self.title.as_mut() {
                    let action = title.play_selected_world();
                    if action != Action::None {
                        self.shulkds_title.pending_action = Some(action);
                    }
                }
            }
            HitAct::SelectCreate => {
                if let Some(title) = self.title.as_mut() {
                    title.begin_create_world();
                }
            }
            HitAct::SelectEdit => {
                if let Some(title) = self.title.as_mut() {
                    title.edit_selected_world();
                }
            }
            HitAct::SelectCopy => {
                if let Some(title) = self.title.as_mut() {
                    title.recreate_selected_world();
                }
            }
            HitAct::SelectDelete => {
                if let Some(title) = self.title.as_mut() {
                    title.delete_selected_world();
                }
            }
            HitAct::CreateTab(t) => {
                if let Some(title) = self.title.as_mut() {
                    title.select_create_tab_index(t);
                }
            }
            HitAct::CreateFocusField(f) => {
                if let Some(title) = self.title.as_mut() {
                    title.set_create_focus(f);
                }
                self.request_field_soft_keyboard();
            }
            HitAct::CreateMode(cre, hc) => {
                if let Some(title) = self.title.as_mut() {
                    title.set_create_game_mode(cre, hc);
                }
            }
            HitAct::CreateDifficulty(d) => {
                if let Some(title) = self.title.as_mut() {
                    title.set_create_difficulty(d);
                }
            }
            HitAct::CreateButton(id) => {
                if let Some(title) = self.title.as_mut() {
                    let action = title.trigger_create_button(id);
                    if action != Action::None {
                        self.shulkds_title.pending_action = Some(action);
                    }
                }
            }
            HitAct::MpFeaturedJoin => {
                self.shulkds_title.pending_action = Some(Action::Connect {
                    address: FEATURED_SERVER_ADDR.to_owned(),
                    lan: false,
                });
            }
            HitAct::MpBisectPromo => {
                super::packs::open_uri(BISECT_URL);
            }
            HitAct::MpRow(idx) => {
                let mut should_join = false;
                if let Some(title) = self.title.as_mut()
                    && let Mode::Multiplayer(screen) = &mut title.mode
                {
                    if screen.selected_row() == Some(idx) {
                        should_join = true;
                    } else {
                        screen.set_selected_row(Some(idx));
                    }
                }
                if should_join && let Some(title) = self.title.as_mut() {
                    let saves = title.saves.clone();
                    if let Mode::Multiplayer(screen) = &mut title.mode
                        && let MpOutcome::Connect { address, lan } =
                            screen.trigger_list_button(40, &saves)
                    {
                        self.shulkds_title.pending_action = Some(Action::Connect { address, lan });
                    }
                }
            }
            HitAct::MpButton(id) => {
                if let Some(title) = self.title.as_mut() {
                    let saves = title.saves.clone();
                    if let Mode::Multiplayer(screen) = &mut title.mode {
                        match screen.trigger_list_button(id, &saves) {
                            MpOutcome::Connect { address, lan } => {
                                self.shulkds_title.pending_action =
                                    Some(Action::Connect { address, lan });
                            }
                            MpOutcome::Back => title.mode = Mode::Main,
                            MpOutcome::None => {}
                        }
                    }
                }
            }
            HitAct::WarningCheck => {
                if let Some(title) = self.title.as_mut()
                    && let Mode::MultiplayerWarning { check } = &mut title.mode
                {
                    *check = !*check;
                }
            }
            HitAct::WarningProceed => {
                if let Some(title) = self.title.as_mut() {
                    title.trigger_warning_button(70);
                }
            }
            HitAct::WarningBack => {
                if let Some(title) = self.title.as_mut() {
                    title.trigger_warning_button(71);
                }
            }
            HitAct::OptionsPage(page) => {
                self.open_options_at(true, page);
            }
            HitAct::OptionsDone => {
                let _ = self.options_key(KeyCode::Escape, None);
            }
            HitAct::ModalBack => {
                if let Some(title) = self.title.as_mut() {
                    title.escape();
                }
            }
            HitAct::ModalOpenKeyboard => {
                self.request_field_soft_keyboard();
            }
            HitAct::EditFocusName => {
                if let Some(title) = self.title.as_mut()
                    && let Mode::Edit { focused, .. } = &mut title.mode
                {
                    *focused = true;
                }
                self.request_field_soft_keyboard();
            }
            HitAct::EditButton(id) => {
                if let Some(title) = self.title.as_mut() {
                    title.shulkds_edit_button(id);
                }
            }
            HitAct::UpdateAction(idx) => {
                self.shulkds_update_act(idx as usize);
            }
        }
    }

    pub(super) fn handle_top_create_click(&mut self, cursor: (f32, f32)) -> bool {
        let Some((ox, oy)) = self.shulkds_title.top_create_origin else {
            return false;
        };
        let lx = cursor.0 - ox;
        let ly = cursor.1 - oy;
        let hit = self
            .shulkds_title
            .hits
            .iter()
            .rev()
            .find(|h| {
                let [hx, hy, hw, hh] = h.rect;
                lx >= hx && ly >= hy && lx < hx + hw && ly < hy + hh
            })
            .cloned();
        let Some(hit) = hit else {
            return false;
        };
        if hit.enabled {
            self.execute_shulkds_title_hit(hit.act);
        }
        true
    }

    fn draw_bottom_title_update(
        &mut self,
        batch: &mut HudBatch,
        bx: f32,
        by: f32,
        bw: f32,
        bh: f32,
        upd: &ShulkdsUpdateView,
    ) {
        let outer_pad = 6.0;
        let panel_pad = 8.0;
        let recess_pad = 7.0;
        let (ox, oy, ow, oh) = (
            bx + outer_pad,
            by + outer_pad,
            (bw - outer_pad * 2.0).max(120.0),
            (bh - outer_pad * 2.0).max(100.0),
        );
        self.draw_title_lce_panel(batch, [ox, oy, ow, oh]);
        let ix = ox + panel_pad;
        let iw = (ow - panel_pad * 2.0).max(80.0);

        let (t_fit, ts) = self.fit_text_width(&upd.stage_title, iw, 1.0);
        let tw = HudBatch::text_width(&self.gui.atlas, &t_fit) * ts;
        batch.text_scaled(
            &self.gui.atlas,
            &t_fit,
            ix + (iw - tw) * 0.5,
            oy + panel_pad + 3.0,
            ts,
            rgba(52, 52, 56, 255),
            false,
        );

        let btn_h = 20.0;
        let btn_y = oy + oh - panel_pad - btn_h;
        let recess_y = oy + panel_pad + 19.0;
        let recess_h = (btn_y - 6.0 - recess_y).max(40.0);
        self.draw_title_lce_recess(batch, [ix, recess_y, iw, recess_h]);

        let card_x = ix + recess_pad;
        let card_y = recess_y + recess_pad;
        let card_w = (iw - recess_pad * 2.0).max(60.0);
        let card_h = (recess_h - recess_pad * 2.0).max(28.0);
        self.draw_stone_panel(batch, [card_x, card_y, card_w, card_h]);

        let inner_w = (card_w - 14.0).max(40.0);
        let msg_text = horizon_client::text::Text::literal(upd.body.clone());
        let body_lines: Vec<String> = self
            .gui
            .atlas
            .font
            .split(&msg_text, inner_w / 0.82)
            .into_iter()
            .take(5)
            .map(|l| l.plain())
            .collect();

        let mut ly = card_y + 8.0;
        for line in &body_lines {
            batch.text_scaled(
                &self.gui.atlas,
                line,
                card_x + 7.0,
                ly,
                0.82,
                TEXT_WHITE,
                true,
            );
            ly += 10.0;
        }
        if let Some(frac) = upd.progress {
            let py = (card_y + card_h - 12.0).min(card_y + card_h - 8.0);
            batch.fill(
                &self.gui.atlas,
                card_x + 7.0,
                py,
                inner_w,
                6.0,
                rgba(16, 18, 22, 255),
            );
            if frac > 0.0 {
                batch.fill(
                    &self.gui.atlas,
                    card_x + 7.0,
                    py,
                    (inner_w * frac).max(6.0),
                    6.0,
                    ACCENT_GREEN,
                );
            }
        }

        let n = upd.buttons.len().max(1);
        let gap = 5.0;
        let each_w = ((iw - gap * (n as f32 - 1.0)) / n as f32).floor();
        for (i, label) in upd.buttons.iter().enumerate() {
            let x = ix + i as f32 * (each_w + gap);
            let w = if i + 1 == n { ix + iw - x } else { each_w };
            let accent = if i == 0 && n > 1 {
                Some(ACCENT_GREEN)
            } else if i == 1 && n == 3 {
                Some(ACCENT_AMBER)
            } else {
                Some(ACCENT_RED)
            };
            self.draw_title_pill_btn(
                batch,
                bx,
                by,
                [x, btn_y, w, btn_h],
                label,
                accent,
                true,
                false,
                HitAct::UpdateAction(i as u8),
            );
        }
    }

    pub(super) fn trigger_check_updates(&mut self) {
        if self.title.is_none() {
            return;
        }
        #[cfg(target_os = "android")]
        self.check_updates_now();
        #[cfg(not(target_os = "android"))]
        {
            self.shulkds
                .dashboard
                .set_status("Updates require an Android build");
        }
    }

    #[cfg(not(target_os = "android"))]
    pub(super) fn shulkds_update_modal_view(&self) -> Option<ShulkdsUpdateView> {
        None
    }

    #[cfg(not(target_os = "android"))]
    pub(super) fn shulkds_update_sig(&self) -> u64 {
        0
    }

    #[cfg(not(target_os = "android"))]
    pub(super) fn shulkds_update_act(&mut self, _button: usize) {}

    pub(super) fn shulkds_title_pad_button(
        &mut self,
        _event_loop: &dyn EventLoopCtl,
        button: Button,
    ) -> Result<bool> {
        let Some(kind) = self.current_title_kind() else {
            return Ok(false);
        };
        // Clear stale touch/mouse hover so only the controller-focused button highlights.
        self.shulkds_title.pointer_pos = None;
        let mut focusables: Vec<(usize, [f32; 4], HitAct)> = Vec::new();
        let mut ord = 0usize;
        for h in &self.shulkds_title.hits {
            if h.focusable {
                if h.enabled {
                    focusables.push((ord, h.rect, h.act));
                }
                ord += 1;
            }
        }
        match button {
            Button::East => {
                if let Some(upd) = self.shulkds_update_modal_view() {
                    let cancel_idx = upd.buttons.len().saturating_sub(1);
                    self.shulkds_update_act(cancel_idx);
                    return Ok(true);
                }
                let _ = self.dismiss_soft_keyboard();
                match kind {
                    BottomTitleKind::Main => {}
                    BottomTitleKind::Create => {
                        self.execute_shulkds_title_hit(HitAct::CreateButton(22))
                    }
                    BottomTitleKind::Edit => self.execute_shulkds_title_hit(HitAct::EditButton(36)),
                    _ => self.execute_shulkds_title_hit(HitAct::ModalBack),
                }
                Ok(true)
            }
            Button::LeftBumper if kind == BottomTitleKind::Create => {
                if let Some(title) = self.title.as_mut()
                    && let Mode::Create { options, .. } = &title.mode
                {
                    let prev = (options.tab + 2) % 3;
                    title.select_create_tab_index(prev);
                    self.audio.play_ui_scroll();
                }
                Ok(true)
            }
            Button::RightBumper if kind == BottomTitleKind::Create => {
                if let Some(title) = self.title.as_mut()
                    && let Mode::Create { options, .. } = &title.mode
                {
                    let next = (options.tab + 1) % 3;
                    title.select_create_tab_index(next);
                    self.audio.play_ui_scroll();
                }
                Ok(true)
            }
            Button::DPadUp | Button::DPadDown | Button::DPadLeft | Button::DPadRight => {
                if focusables.is_empty() {
                    return Ok(true);
                }
                let Some(cur_pos) = focusables
                    .iter()
                    .position(|(o, _, _)| *o == self.shulkds_title.focus_idx)
                else {
                    self.shulkds_title.focus_idx = focusables[0].0;
                    self.audio.play_ui_focus();
                    return Ok(true);
                };
                let (_, cur_rect, cur_act) = focusables[cur_pos];

                if matches!(button, Button::DPadUp | Button::DPadDown) {
                    let list_h = self.shulkds_title.scroll_rect.map_or(120.0, |sr| sr[3]);
                    let max_scroll = self.shulkds_title.max_scroll;
                    match cur_act {
                        HitAct::SelectRow(idx) if kind == BottomTitleKind::Select => {
                            let total = self.title.as_ref().map_or(0, |t| match &t.mode {
                                Mode::Select { worlds, .. } => worlds.len(),
                                _ => 0,
                            });
                            let step = if button == Button::DPadDown && idx + 1 < total {
                                Some(idx + 1)
                            } else if button == Button::DPadUp && idx > 0 {
                                Some(idx - 1)
                            } else {
                                None
                            };
                            if let Some(next_idx) = step {
                                if let Some(title) = self.title.as_mut()
                                    && let Mode::Select { selected, .. } = &mut title.mode
                                {
                                    *selected = Some(next_idx);
                                }
                                let row_top = next_idx as f32 * 34.0;
                                let row_bot = row_top + 30.0;
                                if row_bot > self.shulkds_title.world_scroll + list_h {
                                    self.shulkds_title.world_scroll =
                                        (row_bot - list_h).clamp(0.0, max_scroll);
                                } else if row_top < self.shulkds_title.world_scroll {
                                    self.shulkds_title.world_scroll =
                                        row_top.clamp(0.0, max_scroll);
                                }
                                self.shulkds_title.pending_row_focus = Some(next_idx);
                                self.audio.play_ui_focus();
                                return Ok(true);
                            }
                        }
                        HitAct::MpFeaturedJoin if kind == BottomTitleKind::MultiplayerList => {
                            let total = self.title.as_ref().map_or(0, |t| match &t.mode {
                                Mode::Multiplayer(screen) => screen.list_summaries().len(),
                                _ => 0,
                            });
                            if button == Button::DPadDown && total > 0 {
                                if let Some(title) = self.title.as_mut()
                                    && let Mode::Multiplayer(screen) = &mut title.mode
                                {
                                    screen.set_selected_row(Some(0));
                                }
                                let featured_block_h = FEATURED_ROW_H + FEATURED_ROW_GAP;
                                let row_bot = featured_block_h + 28.0;
                                if row_bot > self.shulkds_title.server_scroll + list_h {
                                    self.shulkds_title.server_scroll =
                                        (row_bot - list_h).clamp(0.0, max_scroll);
                                }
                                self.shulkds_title.pending_row_focus = Some(0);
                                self.audio.play_ui_focus();
                                return Ok(true);
                            }
                        }
                        HitAct::MpRow(idx) if kind == BottomTitleKind::MultiplayerList => {
                            let total = self.title.as_ref().map_or(0, |t| match &t.mode {
                                Mode::Multiplayer(screen) => screen.list_summaries().len(),
                                _ => 0,
                            });
                            let step = if button == Button::DPadDown && idx + 1 < total {
                                Some(idx + 1)
                            } else if button == Button::DPadUp && idx > 0 {
                                Some(idx - 1)
                            } else {
                                None
                            };
                            if let Some(next_idx) = step {
                                if let Some(title) = self.title.as_mut()
                                    && let Mode::Multiplayer(screen) = &mut title.mode
                                {
                                    screen.set_selected_row(Some(next_idx));
                                }
                                let featured_block_h = FEATURED_ROW_H + FEATURED_ROW_GAP;
                                let row_top = featured_block_h + next_idx as f32 * 31.0;
                                let row_bot = row_top + 28.0;
                                if row_bot > self.shulkds_title.server_scroll + list_h {
                                    self.shulkds_title.server_scroll =
                                        (row_bot - list_h).clamp(0.0, max_scroll);
                                } else if row_top < self.shulkds_title.server_scroll {
                                    self.shulkds_title.server_scroll =
                                        row_top.clamp(0.0, max_scroll);
                                }
                                self.shulkds_title.pending_row_focus = Some(next_idx);
                                self.audio.play_ui_focus();
                                return Ok(true);
                            } else if button == Button::DPadUp && idx == 0 {
                                self.shulkds_title.server_scroll = 0.0;
                            }
                        }
                        _ => {}
                    }
                }

                let rects: Vec<[f32; 4]> = focusables.iter().map(|(_, r, _)| *r).collect();
                if let Some(next_pos) =
                    horizon_client::gamepad::focus_step_rect(cur_rect, button, &rects)
                {
                    let (next_ord, _, next_act) = focusables[next_pos];
                    self.shulkds_title.pointer_pos = None;
                    self.shulkds_title.focus_idx = next_ord;
                    match next_act {
                        HitAct::SelectRow(idx) => {
                            if let Some(title) = self.title.as_mut()
                                && let Mode::Select { worlds, selected } = &mut title.mode
                                && idx < worlds.len()
                            {
                                *selected = Some(idx);
                            }
                        }
                        HitAct::MpRow(idx) => {
                            if let Some(title) = self.title.as_mut()
                                && let Mode::Multiplayer(screen) = &mut title.mode
                            {
                                screen.set_selected_row(Some(idx));
                            }
                        }
                        _ => {}
                    }
                    self.audio.play_ui_focus();
                }
                Ok(true)
            }
            Button::South => {
                let target = focusables
                    .iter()
                    .find(|(o, _, _)| *o == self.shulkds_title.focus_idx)
                    .map(|(_, _, act)| *act);
                if let Some(act) = target {
                    self.execute_shulkds_title_hit(act);
                }
                Ok(true)
            }
            _ => Ok(false),
        }
    }
}

fn format_text_with_caret(text: &str, cursor: Option<usize>, show_caret: bool) -> String {
    if !show_caret {
        return text.to_owned();
    }
    let char_len = text.chars().count();
    let idx = cursor.unwrap_or(char_len).min(char_len);
    let byte_idx = text.char_indices().nth(idx).map_or(text.len(), |(b, _)| b);
    let mut out = String::with_capacity(text.len() + 1);
    out.push_str(&text[..byte_idx]);
    out.push('|');
    out.push_str(&text[byte_idx..]);
    out
}

fn detail_modal_requests_keyboard(tag: u8, text_focused: bool) -> bool {
    tag == 6 && text_focused
}

#[cfg(target_os = "android")]
fn is_dev_build() -> bool {
    crate::android::package_id()
        .as_deref()
        .is_some_and(|id| id.ends_with(".dev"))
}

#[cfg(test)]
mod tests {
    use super::{detail_modal_requests_keyboard, format_text_with_caret};

    #[test]
    fn detail_modal_preserves_keyboard_only_with_focused_field() {
        assert!(detail_modal_requests_keyboard(6, true));
        assert!(!detail_modal_requests_keyboard(6, false));
        assert!(!detail_modal_requests_keyboard(1, true));
    }

    #[test]
    fn caret_inserts_at_cursor_character_index() {
        assert_eq!(
            format_text_with_caret("New World", Some(3), true),
            "New| World"
        );
        assert_eq!(
            format_text_with_caret("New World", None, true),
            "New World|"
        );
        assert_eq!(
            format_text_with_caret("New World", Some(3), false),
            "New World"
        );
        assert_eq!(format_text_with_caret("über", Some(2), true), "üb|er");
    }
}

#[cfg(not(target_os = "android"))]
fn is_dev_build() -> bool {
    false
}
