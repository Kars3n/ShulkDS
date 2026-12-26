//! The Advancements screen (`AdvancementsScreen`, `AdvancementTab`,
//! `AdvancementWidget`): one tab per displayed root, the tree laid out by
//! `TreeNodePosition`, dragged or scrolled inside the 252x140 window, with
//! the progress tooltip of the hovered advancement.
use super::{Game, Screen, advancements::text_of};
use horizon_client::{
    advancements::{Frame, Tree},
    hud::HudBatch,
    items::ItemStack,
    text::{Style, Text},
    ui,
};
use std::{sync::Arc, time::Instant};

const INSIDE_W: i32 = 234;
const INSIDE_H: i32 = 113;
const FOOTER: f32 = 33.0;
/// The roots in the order the tabs appear.
const TAB_ORDER: [&str; 5] = [
    "minecraft:story/root",
    "minecraft:nether/root",
    "minecraft:end/root",
    "minecraft:adventure/root",
    "minecraft:husbandry/root",
];
/// `AdvancementTabType`: (kind, width, height, max).
const TAB_TYPES: [(Side, f32, f32, usize); 4] = [
    (Side::Above, 28.0, 32.0, 8),
    (Side::Below, 28.0, 32.0, 8),
    (Side::Left, 32.0, 28.0, 5),
    (Side::Right, 32.0, 28.0, 5),
];
#[derive(Clone, Copy, PartialEq)]
enum Side {
    Above,
    Below,
    Left,
    Right,
}
fn tab_type(mut index: usize) -> Option<((Side, f32, f32, usize), usize)> {
    for t in TAB_TYPES {
        if index < t.3 {
            return Some((t, index));
        }
        index -= t.3;
    }
    None
}
/// Tab position relative to the window (`getX`/`getY`).
fn tab_pos((side, w, h, _): (Side, f32, f32, usize), i: usize) -> (f32, f32) {
    let i = i as f32;
    match side {
        Side::Above => ((w + 4.0) * i, -h + 4.0),
        Side::Below => ((w + 4.0) * i, 136.0),
        Side::Left => (-w + 4.0, h * i),
        Side::Right => (248.0, h * i),
    }
}
fn tab_sprite((side, ..): (Side, f32, f32, usize), i: usize, max: usize, selected: bool) -> String {
    let (first, middle, last) = match side {
        Side::Above => ("above_left", "above_middle", "above_right"),
        Side::Below => ("below_left", "below_middle", "below_right"),
        Side::Left => ("left_top", "left_middle", "left_bottom"),
        Side::Right => ("right_top", "right_middle", "right_bottom"),
    };
    let part = if i == 0 {
        first
    } else if i == max - 1 {
        last
    } else {
        middle
    };
    let sel = if selected { "_selected" } else { "" };
    format!("gui/sprites/advancements/tab_{part}{sel}")
}
fn icon_offset(side: Side) -> (f32, f32) {
    match side {
        Side::Above => (6.0, 9.0),
        Side::Below => (6.0, 6.0),
        Side::Left => (10.0, 5.0),
        Side::Right => (6.0, 5.0),
    }
}
fn frame_sprite(frame: Frame, obtained: bool) -> &'static str {
    match (frame, obtained) {
        (Frame::Task, true) => "gui/sprites/advancements/task_frame_obtained",
        (Frame::Task, false) => "gui/sprites/advancements/task_frame_unobtained",
        (Frame::Goal, true) => "gui/sprites/advancements/goal_frame_obtained",
        (Frame::Goal, false) => "gui/sprites/advancements/goal_frame_unobtained",
        (Frame::Challenge, true) => "gui/sprites/advancements/challenge_frame_obtained",
        (Frame::Challenge, false) => "gui/sprites/advancements/challenge_frame_unobtained",
    }
}
fn box_sprite(obtained: bool) -> &'static str {
    if obtained {
        "gui/sprites/advancements/box_obtained"
    } else {
        "gui/sprites/advancements/box_unobtained"
    }
}
/// The layout of the loaded tree, cached per tree.
struct Cache {
    tree: Arc<Tree>,
    kids: Vec<Vec<usize>>,
    /// Widget pixel position (`x * 28`, `y * 27`).
    pos: Vec<Option<(i32, i32)>>,
    /// True when positions came from the server packet (`self.adv.tree`).
    server: bool,
}
#[derive(Clone, Copy)]
struct AdvLayout {
    card_x: f32,
    card_y: f32,
    card_w: f32,
    card_h: f32,
    tab_x0: f32,
    tab_y: f32,
    tab_w: f32,
    tab_h: f32,
    recess_x: f32,
    recess_y: f32,
    recess_w: f32,
    recess_h: f32,
    ix: f32,
    iy: f32,
    inside_w: i32,
    inside_h: i32,
    done_x: f32,
    done_y: f32,
    done_w: f32,
    done_h: f32,
    legacy: bool,
}
impl AdvLayout {
    fn for_size(w: f32, h: f32, legacy: bool) -> Self {
        if !legacy {
            let (left, top) = window(w, h);
            return Self {
                card_x: left,
                card_y: top,
                card_w: 252.0,
                card_h: 140.0,
                tab_x0: left,
                tab_y: top,
                tab_w: 28.0,
                tab_h: 32.0,
                recess_x: left + 9.0,
                recess_y: top + 18.0,
                recess_w: INSIDE_W as f32,
                recess_h: INSIDE_H as f32,
                ix: left + 9.0,
                iy: top + 18.0,
                inside_w: INSIDE_W,
                inside_h: INSIDE_H,
                done_x: (w / 2.0 - 100.0).floor(),
                done_y: h - FOOTER + 6.0,
                done_w: 200.0,
                done_h: 20.0,
                legacy: false,
            };
        }
        let card_w = (w - 28.0).clamp(260.0, 380.0).floor();
        let card_h = (h - 20.0).clamp(164.0, 244.0).floor();
        let card_x = ((w - card_w) * 0.5).floor();
        let card_y = ((h - card_h) * 0.5).floor();
        let pad = 8.0;
        let inner_x = card_x + pad;
        let inner_w = card_w - pad * 2.0;
        let tab_y = card_y + 20.0;
        let tab_h = 20.0;
        let recess_x = inner_x;
        let recess_y = tab_y + tab_h + 4.0;
        let recess_w = inner_w;
        let done_w = 200.0f32.min(inner_w).floor();
        let done_h = 20.0;
        let done_x = (card_x + (card_w - done_w) * 0.5).floor();
        let done_y = card_y + card_h - pad - done_h;
        let recess_h = (done_y - 6.0 - recess_y).max(60.0).floor();
        let ix = recess_x + 5.0;
        let iy = recess_y + 5.0;
        let inside_w = (recess_w - 10.0).max(80.0).floor() as i32;
        let inside_h = (recess_h - 10.0).max(40.0).floor() as i32;
        Self {
            card_x,
            card_y,
            card_w,
            card_h,
            tab_x0: inner_x,
            tab_y,
            tab_w: 28.0,
            tab_h,
            recess_x,
            recess_y,
            recess_w,
            recess_h,
            ix,
            iy,
            inside_w,
            inside_h,
            done_x,
            done_y,
            done_w,
            done_h,
            legacy: true,
        }
    }
    fn legacy_tab_rect(&self, n: usize, count: usize) -> (f32, f32, f32, f32) {
        let count = count.max(1);
        let gap = 3.0;
        let avail = self.recess_w - gap * (count.saturating_sub(1) as f32);
        let tw = (avail / count as f32).clamp(22.0, 48.0).floor();
        let total = tw * count as f32 + gap * (count.saturating_sub(1) as f32);
        let x0 = self.tab_x0 + ((self.recess_w - total) * 0.5).floor();
        (x0 + (tw + gap) * n as f32, self.tab_y, tw, self.tab_h)
    }
}
#[derive(Default)]
pub(super) struct AdvUi {
    cache: Option<Cache>,
    /// Local resources tree used in ShulkDS mode when the server has not yet
    /// sent all vanilla root tabs (e.g. a fresh world with 0 earned advancements).
    fallback_tree: Option<Arc<Tree>>,
    /// The selected tab's root advancement (kept between openings).
    tab: Option<usize>,
    /// Scroll of the selected tab; `None` until centred.
    scroll: Option<(f64, f64)>,
    fade: f32,
    hovered: Option<usize>,
    /// The cursor at the last drag step while the left button is down.
    drag: Option<(f32, f32)>,
    scrolling: bool,
    /// Console-style virtual cursor position inside the Advancements screen (GUI pixels).
    pad_cursor: Option<(f32, f32)>,
    last_mouse: (f32, f32),
    from_pause: bool,
    last_frame: Option<Instant>,
}
/// What the current frame shows: tabs, the visible widgets of the
/// selected one (tree order) and its bounds.
struct View {
    tabs: Vec<usize>,
    widgets: Vec<usize>,
    parent: Vec<Option<usize>>,
    bounds: (i32, i32, i32, i32),
}
fn window(w: f32, h: f32) -> (f32, f32) {
    (((w - 252.0) / 2.0).floor(), ((h - 140.0) / 2.0).floor())
}
impl Game<'_> {
    pub(super) fn open_advancements(&mut self, from_pause: bool) {
        self.load_advancements();
        let tab = self.adv_ui.tab;
        self.adv_ui = AdvUi {
            cache: self.adv_ui.cache.take(),
            tab,
            from_pause,
            ..Default::default()
        };
        self.screen = Screen::Advancements;
        self.capture(false);
    }
    pub(super) fn close_advancements(&mut self) {
        if self.adv_ui.from_pause {
            self.screen = Screen::Paused;
        } else {
            self.screen = Screen::Playing;
            self.capture(true);
        }
    }
    fn adv_layout(&self, w: f32, h: f32) -> AdvLayout {
        let legacy =
            self.use_legacy_gui() && self.gui.atlas.sprites.contains_key("legacy/tiles/panel");
        AdvLayout::for_size(w, h, legacy)
    }
    fn adv_display_tree(&mut self) -> (Arc<Tree>, bool) {
        let legacy = self.use_legacy_gui();
        if !legacy {
            return (self.adv.tree.clone(), self.adv.positions.is_some());
        }
        // Check if the active tree already has all 5 vanilla root tabs.
        let server_roots = TAB_ORDER
            .iter()
            .filter(|id| self.adv.tree.by_id.contains_key(**id))
            .count();
        if server_roots >= TAB_ORDER.len() {
            return (self.adv.tree.clone(), self.adv.positions.is_some());
        }
        let fallback = if let Some(t) = &self.adv_ui.fallback_tree {
            t.clone()
        } else {
            let overlay = self.pack_files();
            let t = Tree::shared(&self.options.resources.join("data"), &overlay);
            self.adv_ui.fallback_tree = Some(t.clone());
            t
        };
        if !fallback.list.is_empty() {
            (fallback, false)
        } else {
            (self.adv.tree.clone(), self.adv.positions.is_some())
        }
    }
    fn adv_cache(&mut self) {
        let (tree, server) = self.adv_display_tree();
        if self
            .adv_ui
            .cache
            .as_ref()
            .is_some_and(|c| Arc::ptr_eq(&c.tree, &tree) && c.server == server)
        {
            return;
        }
        let kids = tree.children();
        // A server's advancements come placed (`DisplayInfo` x, y).
        let pos = if server {
            self.adv
                .positions
                .as_ref()
                .map(|p| {
                    p.iter()
                        .map(|&(x, y)| Some(((x * 28.0).floor() as i32, (y * 27.0).floor() as i32)))
                        .collect()
                })
                .unwrap_or_else(|| {
                    tree.layout()
                        .into_iter()
                        .map(|p| p.map(|(x, y)| (x * 28, (y * 27.0).floor() as i32)))
                        .collect()
                })
        } else {
            tree.layout()
                .into_iter()
                .map(|p| p.map(|(x, y)| (x * 28, (y * 27.0).floor() as i32)))
                .collect()
        };
        self.adv_ui.cache = Some(Cache {
            tree,
            kids,
            pos,
            server,
        });
    }
    fn adv_done(&self, i: usize) -> bool {
        let tree = self
            .adv_ui
            .cache
            .as_ref()
            .map_or(&self.adv.tree, |c| &c.tree);
        tree.list
            .get(i)
            .is_some_and(|a| self.adv.progress.done(a))
    }
    fn adv_active_tree(&self) -> Arc<Tree> {
        self.adv_ui
            .cache
            .as_ref()
            .map_or_else(|| self.adv.tree.clone(), |c| c.tree.clone())
    }
    fn adv_view(&mut self) -> View {
        self.adv_cache();
        let Some(c) = self.adv_ui.cache.as_ref() else {
            return View {
                tabs: Vec::new(),
                widgets: Vec::new(),
                parent: Vec::new(),
                bounds: (0, 0, 0, 0),
            };
        };
        let tree = &c.tree;
        let legacy = self.use_legacy_gui();
        // A server sends only what the player may see; in ShulkDS mode show
        // all non-hidden advancements so every tab is browsable from day one.
        let visible = if c.server {
            vec![true; tree.list.len()]
        } else if legacy {
            (0..tree.list.len())
                .map(|i| {
                    let a = &tree.list[i];
                    a.display.as_ref().is_some_and(|d| !d.hidden || self.adv.progress.done(a))
                })
                .collect()
        } else {
            tree.visible(&c.kids, |i| self.adv.progress.done(&tree.list[i]))
        };
        // AdvancementTab.create: a displayed root with a background.
        let mut tabs: Vec<usize> = (0..tree.list.len())
            .filter(|&i| {
                let a = &tree.list[i];
                a.parent.is_none()
                    && visible[i]
                    && a.display.as_ref().is_some_and(|d| d.background.is_some())
            })
            .collect();
        tabs.sort_by_key(|&i| {
            let id = &tree.list[i].id;
            (
                TAB_ORDER
                    .iter()
                    .position(|r| r == id)
                    .unwrap_or(TAB_ORDER.len()),
                id.clone(),
            )
        });
        tabs.truncate(26);
        let tab = self
            .adv_ui
            .tab
            .filter(|t| tabs.contains(t))
            .or_else(|| tabs.first().copied());
        let mut parent = vec![None; tree.list.len()];
        let mut widgets = Vec::new();
        let mut bounds = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
        if let Some(t) = tab {
            // Tree order from the root, nearest displayed ancestor as parent.
            let mut stack = vec![(t, None::<usize>)];
            while let Some((i, up)) = stack.pop() {
                let shown = visible[i] && tree.list[i].display.is_some() && c.pos[i].is_some();
                let next = if shown {
                    parent[i] = up;
                    widgets.push(i);
                    let (x, y) = c.pos[i].unwrap_or_default();
                    bounds.0 = bounds.0.min(x);
                    bounds.1 = bounds.1.min(y);
                    bounds.2 = bounds.2.max(x + 28);
                    bounds.3 = bounds.3.max(y + 27);
                    Some(i)
                } else {
                    up
                };
                for &k in c.kids[i].iter().rev() {
                    stack.push((k, next));
                }
            }
        }
        self.adv_ui.tab = tab;
        View {
            tabs,
            widgets,
            parent,
            bounds,
        }
    }
    fn adv_scroll_by(&mut self, view: &View, lay: AdvLayout, dx: f64, dy: f64) {
        let (min_x, min_y, max_x, max_y) = view.bounds;
        let Some((sx, sy)) = self.adv_ui.scroll.as_mut() else {
            return;
        };
        if max_x - min_x > lay.inside_w {
            *sx = (*sx + dx).clamp(f64::from(-(max_x - lay.inside_w)), 0.0);
        }
        if max_y - min_y > lay.inside_h {
            *sy = (*sy + dy).clamp(f64::from(-(max_y - lay.inside_h)), 0.0);
        }
    }
    /// `AdvancementWidget`'s title lines, description lines and width.
    fn adv_widget_text(&self, i: usize) -> (Vec<Text>, Vec<Text>, f32) {
        let font = &self.gui.atlas.font;
        let tree = self.adv_active_tree();
        let Some(a) = tree.list.get(i) else {
            return (Vec::new(), Vec::new(), 0.0);
        };
        let Some(d) = &a.display else {
            return (Vec::new(), Vec::new(), 0.0);
        };
        let title = font.split(&text_of(&d.title), 163.0);
        let title_w = title
            .iter()
            .map(|l| font.width_text(l))
            .fold(0.0f32, f32::max)
            .max(80.0);
        let n = a.requirements.len();
        let progress_w = if n <= 1 {
            0.0
        } else {
            let t = Text::translate(
                "advancements.progress",
                &[Text::literal(n.to_string()), Text::literal(n.to_string())],
            );
            font.width_text(&t) + 8.0
        };
        let mut longest = 29.0 + title_w + progress_w;
        let color = match d.frame {
            Frame::Challenge => 0xAA00AA,
            _ => 0x55FF55,
        };
        let desc = text_of(&d.description).with_style(&Style::color(color));
        // findOptimalLines.
        let mut best: Option<(f32, Vec<Text>)> = None;
        for margin in [0.0, 10.0, -10.0, 25.0, -25.0] {
            let lines = font.split(&desc, longest - margin);
            let widest = lines.iter().map(|l| font.width_text(l)).fold(0.0, f32::max);
            let distance = (widest - longest).abs();
            if distance <= 10.0 {
                best = Some((distance, lines));
                break;
            }
            if best.as_ref().is_none_or(|(d, _)| distance < *d) {
                best = Some((distance, lines));
            }
        }
        let desc = best.map(|b| b.1).unwrap_or_default();
        for l in &desc {
            longest = longest.max(font.width_text(l));
        }
        (title, desc, longest + 3.0 + 5.0)
    }
    pub(super) fn draw_advancements(&mut self, batch: &mut HudBatch) {
        horizon_client::widgets::begin_screen(|| {
            horizon_client::widgets::ScreenInfo::new(
                "advancements",
                super::screen_info::tr("gui.advancements", &[]),
            )
        });
        let (w, h) = (batch.width, batch.height);
        let lay = self.adv_layout(w, h);
        let legacy = lay.legacy;
        let dark = horizon_client::hud::shulkds_dark_mode();
        let rgba = |r: u8, g: u8, b: u8, a: u8| u32::from_le_bytes([r, g, b, a]);
        let view = self.adv_view();
        let (ix, iy) = (lay.ix, lay.iy);
        let (inside_w, inside_h) = (lay.inside_w as f32, lay.inside_h as f32);
        // Keep bounds properly centered inside the viewport (even when narrower than inside_w/inside_h).
        if self.adv_ui.scroll.is_none() && !view.widgets.is_empty() {
            let (min_x, min_y, max_x, max_y) = view.bounds;
            let tree_w = max_x - min_x;
            let tree_h = max_y - min_y;
            let sx = if tree_w <= lay.inside_w {
                f64::from((lay.inside_w - tree_w) / 2 - min_x)
            } else {
                f64::from(-(max_x + min_x) / 2 + lay.inside_w / 2)
                    .clamp(f64::from(-(max_x - lay.inside_w)), 0.0)
            };
            let sy = if tree_h <= lay.inside_h {
                f64::from((lay.inside_h - tree_h) / 2 - min_y)
            } else {
                f64::from(-(max_y + min_y) / 2 + lay.inside_h / 2)
                    .clamp(f64::from(-(max_y - lay.inside_h)), 0.0)
            };
            self.adv_ui.scroll = Some((sx, sy));
        }
        // Sync console virtual cursor when mouse moves; otherwise initialize near viewport center.
        if self.cursor != self.adv_ui.last_mouse {
            self.adv_ui.last_mouse = self.cursor;
            if legacy {
                self.adv_ui.pad_cursor = Some(self.cursor);
            }
        } else if legacy && self.adv_ui.pad_cursor.is_none() {
            self.adv_ui.pad_cursor = Some((ix + inside_w * 0.5, iy + inside_h * 0.5));
        }
        let hover_cursor = if legacy {
            self.adv_ui.pad_cursor.unwrap_or(self.cursor)
        } else {
            self.cursor
        };
        let (sx, sy) = self.adv_ui.scroll.unwrap_or_default();
        let (sx, sy) = (sx.floor() as i32, sy.floor() as i32);
        self.adv_tick_hover(&view, lay, sx, sy, hover_cursor);
        let atlas = &self.gui.atlas;
        let tree = self.adv_active_tree();
        let tab = self.adv_ui.tab;
        if legacy {
            batch.fill(atlas, 0.0, 0.0, w, h, rgba(0, 0, 0, 128));
            ui::nine_slice_scaled(
                batch,
                atlas,
                "legacy/tiles/panel",
                24,
                24,
                [8; 4],
                lay.card_x,
                lay.card_y,
                lay.card_w,
                lay.card_h,
                u32::MAX,
            );
            let title = tab.and_then(|t| tree.list[t].display.as_ref()).map_or_else(
                || Text::translate("gui.advancements", &[]),
                |d| text_of(&d.title),
            );
            let title_str = title.plain();
            let tw = HudBatch::text_width(atlas, &title_str);
            let title_col = if dark {
                rgba(230, 232, 238, 255)
            } else {
                rgba(54, 54, 58, 255)
            };
            batch.text(
                atlas,
                &title_str,
                (lay.card_x + (lay.card_w - tw) * 0.5).floor(),
                lay.card_y + 7.0,
                title_col,
                false,
            );
            if atlas.sprites.contains_key("legacy/tiles/panel_recess") {
                ui::nine_slice_scaled(
                    batch,
                    atlas,
                    "legacy/tiles/panel_recess",
                    24,
                    24,
                    [8; 4],
                    lay.recess_x,
                    lay.recess_y,
                    lay.recess_w,
                    lay.recess_h,
                    u32::MAX,
                );
            }
            // Recessed tab bar buttons with item icons.
            if view.tabs.len() > 1 {
                for (n, &t) in view.tabs.iter().enumerate() {
                    let (tx, ty, tw, th) = lay.legacy_tab_rect(n, view.tabs.len());
                    let selected = Some(t) == tab;
                    let hover = ui::hovered(self.cursor, tx, ty, tw, th);
                    ui::button(
                        batch,
                        &self.gui.atlas,
                        tx,
                        ty,
                        tw,
                        th,
                        &Text::literal(""),
                        true,
                        selected || hover,
                    );
                    if selected {
                        batch.fill(
                            &self.gui.atlas,
                            tx + 2.0,
                            ty + th - 2.0,
                            tw - 4.0,
                            1.0,
                            ui::FOCUS_TEXT,
                        );
                    }
                    if let Some(d) = &tree.list[t].display {
                        let icon = ItemStack::new(&d.icon, 1);
                        self.draw_item(
                            batch,
                            &icon,
                            (tx + (tw - 16.0) * 0.5).floor(),
                            (ty + (th - 16.0) * 0.5).floor(),
                        );
                    }
                }
            }
        } else {
            ui::menu_background(batch, atlas, 0.0, 0.0, w, h, true);
            let title = Text::translate("gui.advancements", &[]);
            let tw = atlas.font.width_text(&title);
            batch.text_styled(
                atlas,
                &title,
                ((w - tw) / 2.0).floor(),
                12.0,
                u32::MAX,
                true,
            );
        }
        let atlas = &self.gui.atlas;
        // The inside.
        match tab {
            None => {
                batch.fill(atlas, ix, iy, inside_w, inside_h, 0xFF00_0000);
                let mid = ix + inside_w * 0.5;
                for (key, y) in [
                    ("advancements.empty", iy + inside_h * 0.5 - 4.0),
                    ("advancements.sad_label", iy + inside_h - 12.0),
                ] {
                    let t = Text::translate(key, &[]);
                    let tw = atlas.font.width_text(&t);
                    batch.text_styled(atlas, &t, (mid - tw / 2.0).floor(), y, u32::MAX, true);
                }
            }
            Some(root) => {
                let start = batch.vertices.len();
                let bg = tree.list[root]
                    .display
                    .as_ref()
                    .and_then(|d| d.background.clone())
                    .unwrap_or_default();
                let bg = bg.strip_prefix("minecraft:").unwrap_or(&bg).to_owned();
                let (l, t) = ((sx % 16) as f32, (sy % 16) as f32);
                let cols = (lay.inside_w / 16) + 2;
                let rows = (lay.inside_h / 16) + 2;
                for x in -1..=cols {
                    for y in -1..=rows {
                        batch.sprite_scaled(
                            atlas,
                            &bg,
                            ix + l + 16.0 * x as f32,
                            iy + t + 16.0 * y as f32,
                            16.0,
                            16.0,
                            u32::MAX,
                        );
                    }
                }
                if legacy {
                    batch.fill(atlas, ix, iy, inside_w, inside_h, rgba(0, 0, 0, 64));
                }
                let all = self
                    .adv_ui
                    .cache
                    .as_ref()
                    .map(|c| c.pos.clone())
                    .unwrap_or_default();
                let pos = |i: usize| all.get(i).copied().flatten().unwrap_or_default();
                let (ox, oy) = (ix as i32 + sx, iy as i32 + sy);
                for background in [true, false] {
                    let col = if background { 0xFF00_0000 } else { u32::MAX };
                    let hline = |batch: &mut HudBatch, x0: i32, x1: i32, y: i32| {
                        let (a, b) = (x0.min(x1), x0.max(x1));
                        batch.fill(atlas, a as f32, y as f32, (b + 1 - a) as f32, 1.0, col);
                    };
                    let vline = |batch: &mut HudBatch, x: i32, y0: i32, y1: i32| {
                        let (a, b) = (y0.min(y1), y0.max(y1));
                        if b > a + 1 {
                            batch.fill(
                                atlas,
                                x as f32,
                                (a + 1) as f32,
                                1.0,
                                (b - a - 1) as f32,
                                col,
                            );
                        }
                    };
                    for &i in &view.widgets {
                        let Some(p) = view.parent[i] else {
                            continue;
                        };
                        let (px, py) = pos(p);
                        let (mx, my) = pos(i);
                        let dep_x = ox + px + 13;
                        let split_x = ox + px + 26 + 4;
                        let dep_y = oy + py + 13;
                        let (my_x, my_y) = (ox + mx + 13, oy + my + 13);
                        if background {
                            hline(batch, split_x, dep_x, dep_y - 1);
                            hline(batch, split_x + 1, dep_x, dep_y);
                            hline(batch, split_x, dep_x, dep_y + 1);
                            hline(batch, my_x, split_x - 1, my_y - 1);
                            hline(batch, my_x, split_x - 1, my_y);
                            hline(batch, my_x, split_x - 1, my_y + 1);
                            vline(batch, split_x - 1, my_y, dep_y);
                            vline(batch, split_x + 1, my_y, dep_y);
                        } else {
                            hline(batch, split_x, dep_x, dep_y);
                            hline(batch, my_x, split_x, my_y);
                            vline(batch, split_x, my_y, dep_y);
                        }
                    }
                }
                for &i in &view.widgets {
                    let a = &tree.list[i];
                    let Some(d) = &a.display else { continue };
                    let done = self.adv_done(i);
                    if d.hidden && !done {
                        continue;
                    }
                    let (x, y) = pos(i);
                    let (x, y) = ((ox + x) as f32, (oy + y) as f32);
                    let atlas = &self.gui.atlas;
                    batch.sprite_scaled(
                        atlas,
                        frame_sprite(d.frame, done),
                        x + 3.0,
                        y,
                        26.0,
                        26.0,
                        u32::MAX,
                    );
                    let icon = ItemStack::new(&d.icon, 1);
                    self.draw_item(batch, &icon, x + 8.0, y + 5.0);
                }
                batch.clip_since(start, ix, iy, ix + inside_w, iy + inside_h);
            }
        }
        // The window, tabs and title.
        let atlas = &self.gui.atlas;
        if legacy {
            let border = rgba(22, 22, 24, 255);
            batch.fill(atlas, ix - 1.0, iy - 1.0, inside_w + 2.0, 1.0, border);
            batch.fill(atlas, ix - 1.0, iy + inside_h, inside_w + 2.0, 1.0, border);
            batch.fill(atlas, ix - 1.0, iy - 1.0, 1.0, inside_h + 2.0, border);
            batch.fill(atlas, ix + inside_w, iy - 1.0, 1.0, inside_h + 2.0, border);
        } else {
            let (left, top) = (lay.card_x, lay.card_y);
            batch.sprite_region(
                atlas,
                "gui/advancements/window",
                [left, top, 252.0, 140.0],
                256.0,
                256.0,
            );
            if view.tabs.len() > 1 {
                for (n, &t) in view.tabs.iter().enumerate() {
                    let Some((ty, i)) = tab_type(n) else { continue };
                    let (x, y) = tab_pos(ty, i);
                    let sprite = tab_sprite(ty, i, ty.3, Some(t) == tab);
                    batch.sprite_scaled(
                        &self.gui.atlas,
                        &sprite,
                        left + x,
                        top + y,
                        ty.1,
                        ty.2,
                        u32::MAX,
                    );
                }
                for (n, &t) in view.tabs.iter().enumerate() {
                    let Some((ty, i)) = tab_type(n) else { continue };
                    let (x, y) = tab_pos(ty, i);
                    let (dx, dy) = icon_offset(ty.0);
                    if let Some(d) = &tree.list[t].display {
                        let icon = ItemStack::new(&d.icon, 1);
                        self.draw_item(batch, &icon, left + x + dx, top + y + dy);
                    }
                }
            }
            let atlas = &self.gui.atlas;
            let title = tab.and_then(|t| tree.list[t].display.as_ref()).map_or_else(
                || Text::translate("gui.advancements", &[]),
                |d| text_of(&d.title),
            );
            batch.text_styled(atlas, &title, left + 8.0, top + 6.0, 0xFF40_4040, false);
        }
        // Tooltips.
        let atlas = &self.gui.atlas;
        if tab.is_some() {
            let alpha = (self.adv_ui.fade * 255.0).floor() as u32;
            batch.fill(atlas, ix, iy, inside_w, inside_h, alpha << 24);
            if let Some(i) = self.adv_ui.hovered {
                self.adv_draw_hover(batch, i, lay, sx, sy, w);
            }
        }
        // Done.
        let atlas = &self.gui.atlas;
        let hover = ui::hovered(self.cursor, lay.done_x, lay.done_y, lay.done_w, lay.done_h);
        ui::button(
            batch,
            atlas,
            lay.done_x,
            lay.done_y,
            lay.done_w,
            lay.done_h,
            &Text::translate("gui.done", &[]),
            true,
            hover,
        );
        // Tab tooltips: the tab title under the cursor.
        if view.tabs.len() > 1 {
            for (n, &t) in view.tabs.iter().enumerate() {
                let hit = if legacy {
                    let (x, y, tw, th) = lay.legacy_tab_rect(n, view.tabs.len());
                    ui::hovered(hover_cursor, x, y, tw, th)
                } else {
                    let Some((ty, i)) = tab_type(n) else { continue };
                    let (x, y) = tab_pos(ty, i);
                    let (x, y) = (lay.card_x + x, lay.card_y + y);
                    let (cx, cy) = self.cursor;
                    cx > x && cx < x + ty.1 && cy > y && cy < y + ty.2
                };
                if hit {
                    if let Some(d) = &tree.list[t].display {
                        ui::tooltip(batch, &self.gui.atlas, &[text_of(&d.title)], hover_cursor);
                    }
                    break;
                }
            }
        }
        // Console inventory-style virtual cursor on top in ShulkDS mode.
        if legacy
            && let Some((cx, cy)) = self.adv_ui.pad_cursor
            && self.gui.atlas.sprites.contains_key("shulkds/virtual_mouse")
        {
            ui::blit_sprite(
                batch,
                &self.gui.atlas,
                "shulkds/virtual_mouse",
                cx - 8.0,
                cy - 8.0,
                16.0,
                16.0,
                u32::MAX,
            );
        }
    }
    /// `AdvancementTab.tick`, run per frame at the tick rate's pace.
    fn adv_tick_hover(&mut self, view: &View, lay: AdvLayout, sx: i32, sy: i32, cursor: (f32, f32)) {
        let now = Instant::now();
        let ticks = self
            .adv_ui
            .last_frame
            .map_or(0.0, |t| (now - t).as_secs_f32() * 20.0)
            .min(5.0);
        self.adv_ui.last_frame = Some(now);
        let mx = (cursor.0 - lay.ix).floor() as i32;
        let my = (cursor.1 - lay.iy).floor() as i32;
        let tree = self.adv_active_tree();
        let mut hovered = None;
        if mx > 0 && mx < lay.inside_w && my > 0 && my < lay.inside_h {
            for &i in &view.widgets {
                let hidden = tree.list[i]
                    .display
                    .as_ref()
                    .is_some_and(|d| d.hidden);
                if hidden && !self.adv_done(i) {
                    continue;
                }
                let Some((x, y)) = self.adv_ui.cache.as_ref().and_then(|c| c.pos[i]) else {
                    continue;
                };
                let (x0, y0) = (sx + x, sy + y);
                if mx >= x0 && mx <= x0 + 26 && my >= y0 && my <= y0 + 26 {
                    hovered = Some(i);
                    break;
                }
            }
        }
        if hovered.is_some() {
            self.adv_ui.hovered = hovered;
            self.adv_ui.fade = (self.adv_ui.fade + 0.06 * ticks).clamp(0.0, 0.3);
        } else {
            self.adv_ui.hovered = None;
            self.adv_ui.fade = (self.adv_ui.fade - 0.12 * ticks).clamp(0.0, 1.0);
        }
    }
    /// `AdvancementWidget.extractHover`, in GUI pixels.
    #[allow(clippy::too_many_arguments)]
    fn adv_draw_hover(
        &mut self,
        batch: &mut HudBatch,
        i: usize,
        lay: AdvLayout,
        sx: i32,
        sy: i32,
        screen_w: f32,
    ) {
        let (ix, iy, left) = (lay.ix, lay.iy, lay.card_x);
        let (title, desc, width) = self.adv_widget_text(i);
        let tree = self.adv_active_tree();
        let Some(a) = tree.list.get(i) else { return };
        let Some(d) = &a.display else { return };
        let Some((wx, wy)) = self.adv_ui.cache.as_ref().and_then(|c| c.pos[i]) else {
            return;
        };
        let width = width as i32;
        let (x, y) = (sx + wx, sy + wy);
        let title_bar_h = 9 * title.len() as i32 + 9 + 8;
        let title_top = y + (26 - title_bar_h) / 2;
        let title_bottom = title_top + title_bar_h;
        let desc_text_h = desc.len() as i32 * 9;
        let desc_h = 6 + desc_text_h;
        let left_side = left as i32 + x + width + 26 >= screen_w as i32;
        let (got, total) = self.adv.progress.counts(a);
        let progress = (total > 1 && !a.criteria.is_empty()).then(|| {
            Text::translate(
                "advancements.progress",
                &[
                    Text::literal(got.to_string()),
                    Text::literal(total.to_string()),
                ],
            )
        });
        let atlas = &self.gui.atlas;
        let progress_w = progress.as_ref().map_or(0.0, |t| atlas.font.width_text(t)) as i32;
        let top_side = title_bottom + desc_h >= lay.inside_h;
        let amount = if a.criteria.is_empty() || total == 0 {
            0.0
        } else {
            got as f32 / total as f32
        };
        let mut first_w = (amount * width as f32).floor() as i32;
        let (first, second, icon_frame) = if amount >= 1.0 {
            first_w = width / 2;
            (true, true, true)
        } else if first_w < 2 {
            first_w = width / 2;
            (false, false, false)
        } else if first_w > width - 2 {
            first_w = width / 2;
            (true, true, false)
        } else {
            (true, false, false)
        };
        let second_w = width - first_w;
        let title_left = if left_side { x - width + 26 + 6 } else { x };
        let bg_h = title_bar_h + desc_h;
        let f = |v: i32| v as f32;
        if !desc.is_empty() {
            let by = if top_side {
                title_bottom - bg_h
            } else {
                title_top
            };
            ui::nine_slice(
                batch,
                atlas,
                "gui/sprites/advancements/title_box",
                ix + f(title_left),
                iy + f(by),
                f(width),
                f(bg_h),
                u32::MAX,
            );
        }
        if first != second {
            for (sprite, src_x, at, w) in [
                (box_sprite(first), 0, title_left, first_w),
                (
                    box_sprite(second),
                    200 - second_w,
                    title_left + first_w,
                    second_w,
                ),
            ] {
                let start = batch.vertices.len();
                ui::nine_slice(
                    batch,
                    atlas,
                    sprite,
                    ix + f(at - src_x),
                    iy + f(title_top),
                    200.0,
                    f(title_bar_h),
                    u32::MAX,
                );
                batch.clip_since(
                    start,
                    ix + f(at),
                    iy + f(title_top),
                    ix + f(at + w),
                    iy + f(title_bottom),
                );
            }
        } else {
            ui::nine_slice(
                batch,
                atlas,
                box_sprite(first),
                ix + f(title_left),
                iy + f(title_top),
                f(width),
                f(title_bar_h),
                u32::MAX,
            );
        }
        batch.sprite_scaled(
            atlas,
            frame_sprite(d.frame, icon_frame),
            ix + f(x + 3),
            iy + f(y),
            26.0,
            26.0,
            u32::MAX,
        );
        let desc_left = title_left + 5;
        let lines = |batch: &mut HudBatch, lines: &[Text], x: i32, y: i32, color: u32| {
            for (n, l) in lines.iter().enumerate() {
                batch.text_styled(atlas, l, ix + f(x), iy + f(y + n as i32 * 9), color, true);
            }
        };
        let (title_x, progress_x) = if left_side {
            (desc_left, x - progress_w)
        } else {
            (x + 32, x + width - progress_w - 5)
        };
        lines(batch, &title, title_x, title_top + 9, u32::MAX);
        if let Some(p) = &progress {
            batch.text_styled(
                atlas,
                p,
                ix + f(progress_x),
                iy + f(title_top + 9),
                u32::MAX,
                true,
            );
        }
        let desc_y = if top_side {
            title_top - desc_text_h + 1
        } else {
            title_bottom
        };
        lines(batch, &desc, desc_left, desc_y, 0xFF00_FF00);
        let icon = ItemStack::new(&d.icon, 1);
        self.draw_item(batch, &icon, ix + f(x + 8), iy + f(y + 5));
    }
    fn adv_cycle_tab(&mut self, dir: i32) {
        let view = self.adv_view();
        if view.tabs.len() <= 1 {
            return;
        }
        let cur = self
            .adv_ui
            .tab
            .and_then(|t| view.tabs.iter().position(|&r| r == t))
            .unwrap_or(0);
        let next = ((cur as i32 + dir).rem_euclid(view.tabs.len() as i32)) as usize;
        self.adv_ui.tab = Some(view.tabs[next]);
        self.adv_ui.scroll = None;
        self.adv_ui.hovered = None;
        self.audio.play_button_click();
    }
    fn adv_move_pad_cursor(&mut self, lay: AdvLayout, dx: f32, dy: f32) {
        let view = self.adv_view();
        let (mut cx, mut cy) = self
            .adv_ui
            .pad_cursor
            .unwrap_or((lay.ix + lay.inside_w as f32 * 0.5, lay.iy + lay.inside_h as f32 * 0.5));
        let (ix0, iy0) = (lay.ix + 8.0, lay.iy + 8.0);
        let (ix1, iy1) = (lay.ix + lay.inside_w as f32 - 8.0, lay.iy + lay.inside_h as f32 - 8.0);
        cx += dx;
        cy += dy;
        let mut pan_x = 0.0;
        let mut pan_y = 0.0;
        if cx < ix0 {
            pan_x = f64::from(ix0 - cx);
            cx = ix0;
        } else if cx > ix1 {
            pan_x = f64::from(ix1 - cx);
            cx = ix1;
        }
        if cy < iy0 {
            pan_y = f64::from(iy0 - cy);
            cy = iy0;
        } else if cy > iy1 {
            pan_y = f64::from(iy1 - cy);
            cy = iy1;
        }
        if pan_x != 0.0 || pan_y != 0.0 {
            self.adv_scroll_by(&view, lay, pan_x, pan_y);
        }
        self.adv_ui.pad_cursor = Some((cx, cy));
    }
    pub(super) fn pad_advancements_button(
        &mut self,
        button: horizon_client::gamepad::Button,
    ) -> bool {
        use horizon_client::gamepad::Button;
        if self.screen != Screen::Advancements || self.title.is_some() {
            return false;
        }
        let (w, h) = self.gui_size();
        let lay = self.adv_layout(w, h);
        match button {
            Button::LeftBumper => {
                self.adv_cycle_tab(-1);
                true
            }
            Button::RightBumper => {
                self.adv_cycle_tab(1);
                true
            }
            Button::DPadLeft => {
                if lay.legacy {
                    self.adv_move_pad_cursor(lay, -20.0, 0.0);
                } else {
                    let view = self.adv_view();
                    self.adv_scroll_by(&view, lay, 24.0, 0.0);
                }
                true
            }
            Button::DPadRight => {
                if lay.legacy {
                    self.adv_move_pad_cursor(lay, 20.0, 0.0);
                } else {
                    let view = self.adv_view();
                    self.adv_scroll_by(&view, lay, -24.0, 0.0);
                }
                true
            }
            Button::DPadUp => {
                if lay.legacy {
                    self.adv_move_pad_cursor(lay, 0.0, -20.0);
                } else {
                    let view = self.adv_view();
                    self.adv_scroll_by(&view, lay, 0.0, 24.0);
                }
                true
            }
            Button::DPadDown => {
                if lay.legacy {
                    self.adv_move_pad_cursor(lay, 0.0, 20.0);
                } else {
                    let view = self.adv_view();
                    self.adv_scroll_by(&view, lay, 0.0, -24.0);
                }
                true
            }
            _ => false,
        }
    }
    /// A left button press or release.
    pub(super) fn advancements_mouse(&mut self, pressed: bool, _size: [u32; 2]) {
        if !pressed {
            self.adv_ui.drag = None;
            self.adv_ui.scrolling = false;
            return;
        }
        let (w, h) = self.gui_size();
        let lay = self.adv_layout(w, h);
        if ui::hovered(self.cursor, lay.done_x, lay.done_y, lay.done_w, lay.done_h) {
            self.audio
                .play("minecraft:ui.button.click", None, 0.25, 1.0);
            self.close_advancements();
            return;
        }
        let view = self.adv_view();
        for (n, &t) in view.tabs.iter().enumerate() {
            let hit = if lay.legacy {
                let (x, y, tw, th) = lay.legacy_tab_rect(n, view.tabs.len());
                ui::hovered(self.cursor, x, y, tw, th)
            } else {
                let Some((ty, i)) = tab_type(n) else { continue };
                let (x, y) = tab_pos(ty, i);
                let (x, y) = (lay.card_x + x, lay.card_y + y);
                let (cx, cy) = self.cursor;
                cx > x && cx < x + ty.1 && cy > y && cy < y + ty.2
            };
            if hit {
                if self.adv_ui.tab != Some(t) {
                    self.adv_ui.tab = Some(t);
                    self.adv_ui.scroll = None;
                    self.adv_ui.hovered = None;
                    self.audio.play_button_click();
                }
                return;
            }
        }
        self.adv_ui.drag = Some(self.cursor);
    }
    /// `mouseDragged` with the left button: the first step starts
    /// scrolling, later ones move the tree.
    pub(super) fn advancements_drag(&mut self) {
        let Some(last) = self.adv_ui.drag else {
            return;
        };
        let (dx, dy) = (self.cursor.0 - last.0, self.cursor.1 - last.1);
        self.adv_ui.drag = Some(self.cursor);
        if !self.adv_ui.scrolling {
            self.adv_ui.scrolling = true;
            return;
        }
        let (w, h) = self.gui_size();
        let lay = self.adv_layout(w, h);
        let view = self.adv_view();
        self.adv_scroll_by(&view, lay, f64::from(dx), f64::from(dy));
    }
    pub(super) fn advancements_scroll(&mut self, x: f32, y: f32) {
        let (w, h) = self.gui_size();
        let lay = self.adv_layout(w, h);
        let view = self.adv_view();
        self.adv_scroll_by(&view, lay, f64::from(x) * 16.0, f64::from(y) * 16.0);
    }
}
