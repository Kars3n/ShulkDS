//! Play with Friends: Horizon's own sharing of the open world behind an
//! invite code (`game/friends.rs`). The pause menu's Friends button, the icon
//! vanilla's PauseScreen already has, opens it. It is drawn the way a mod adds
//! a screen to vanilla: the menu background, a centred title and text,
//! vanilla's buttons and Done in the footer.
use crate::{
    hud::{HudAtlas, HudBatch, rgba},
    multiplayer::wrap,
    text::Text,
    ui,
};

/// The English title: the fallback of [`title`], and what the screen's widgets are named by.
pub const TITLE: &str = "Play with Friends";
/// A string of this screen: the language table's, or the English text.
fn tr(key: &str, english: &str) -> String {
    crate::lang::get_or(key, english)
}
/// The title in the current language.
pub fn title() -> String {
    tr("horizon.friends.title", TITLE)
}
/// What the screen shows (game/friends.rs fills it).
#[derive(Clone, Debug, Default)]
pub struct FriendsView {
    /// A singleplayer world (not a server): sharing is offered.
    pub shown: bool,
    pub sharing: bool,
    pub code: Option<String>,
    /// Who can join and what to do when friends on the internet can't (or,
    /// before the code, what the game is doing).
    pub status: String,
    /// Friends on the internet can reach the host.
    pub reachable: bool,
    /// Where the troubleshooting is, when they can't.
    pub help: Option<String>,
    /// The players in the world besides the host.
    pub guests: Vec<String>,
    pub notice: Option<String>,
    /// The code was just copied.
    pub copied: bool,
    /// The classic full invite code was just copied.
    pub copied_classic: bool,
    /// Optional short/custom code registered via the Cloudflare Worker.
    pub short_code: Option<String>,
    /// Optional error from the short-code service (falls back to full invite code).
    pub short_error: Option<String>,
}

/// A button's action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Share,
    Copy,
    CopyClassic,
    Stop,
    /// Open the troubleshooting page.
    Help,
    Done,
}

fn grey() -> u32 {
    if crate::hud::shulkds_ui_active() {
        rgba(208, 208, 214, 255)
    } else {
        rgba(160, 160, 160, 255)
    }
}
const WHITE: u32 = u32::MAX;
fn hint() -> String {
    tr(
        "horizon.friends.hint",
        "Friends can join from the Multiplayer or Friends menu while this world is open.",
    )
}

struct Button {
    x: f32,
    y: f32,
    w: f32,
    label: String,
    action: Action,
    active: bool,
}

/// Stone card bounds `(ox, oy, card_w, card_h, scx, scy, scw, sch, foot_y)` for the Legacy4J themed screen.
fn themed_bounds(w: f32, h: f32) -> (f32, f32, f32, f32, f32, f32, f32, f32, f32) {
    let panel_pad = 9.0;
    let recess_pad = 6.0;
    let card_w = (w - 32.0).clamp(290.0, 384.0);
    let card_h = (h - 20.0).clamp(186.0, 238.0);
    let ox = ((w - card_w) * 0.5).floor();
    let oy = ((h - card_h) * 0.5).floor();
    let ix = ox + panel_pad;
    let iw = (card_w - panel_pad * 2.0).max(160.0);
    let foot_y = oy + card_h - panel_pad - 20.0;
    let ry = oy + panel_pad + 15.0;
    let rh = (foot_y - 6.0 - ry).max(76.0);
    let scx = ix + recess_pad;
    let scy = ry + recess_pad;
    let scw = (iw - recess_pad * 2.0).max(60.0);
    let sch = (rh - recess_pad * 2.0).max(40.0);
    (ox, oy, card_w, card_h, scx, scy, scw, sch, foot_y)
}

/// The centred lines (text, colour, y), optional invite code box `(x, y, w, h)`, divider `y`, and buttons.
fn layout(
    atlas: &HudAtlas,
    (w, h): (f32, f32),
    view: &FriendsView,
) -> (
    Vec<(String, u32, f32)>,
    Option<[f32; 4]>,
    Option<f32>,
    Vec<Button>,
) {
    let themed = crate::hud::shulkds_ui_active() && atlas.sprites.contains_key("legacy/tiles/panel");
    let (_, _, _, _, _, scy, scw, sch, foot_y) = themed_bounds(w, h);
    let width = if themed {
        (scw - 24.0).max(100.0)
    } else {
        (w - 40.0).min(310.0)
    };
    let cx = (w / 2.0).floor();
    let mut lines = Vec::new();
    let mut code_box = None;
    let mut divider_y = None;
    let mut y = if themed { scy + 9.0 } else { 40.0 };
    let add = |lines: &mut Vec<(String, u32, f32)>, text: &str, color: u32, y: &mut f32| {
        for line in wrap(text, width, atlas) {
            lines.push((line, color, *y));
            *y += 10.0;
        }
    };
    let mut buttons = Vec::new();
    if view.sharing {
        lines.push((
            tr("horizon.multiplayer.invite_code", "Invite Code"),
            if themed { WHITE } else { grey() },
            y,
        ));
        y += 12.0;
        let box_w = if themed {
            (scw - 20.0).max(120.0)
        } else {
            width
        };
        let code_wrap_w = if themed {
            (box_w - 18.0).max(80.0)
        } else {
            width
        };
        let box_top = y - 2.0;
        if themed {
            y += 4.0;
        }
        match &view.short_code {
            Some(short) => {
                lines.push((short.clone(), rgba(255, 240, 148, 255), y));
                y += 10.0;
            }
            None => match &view.code {
                Some(code) => {
                    for line in code_lines(atlas, code, code_wrap_w) {
                        lines.push((line, rgba(255, 240, 148, 255), y));
                        y += 10.0;
                    }
                }
                None => add(&mut lines, &view.status, WHITE, &mut y),
            },
        }
        let box_bottom = if themed { y + 4.0 } else { y + 3.0 };
        if themed {
            code_box = Some([
                cx - box_w * 0.5,
                box_top,
                box_w,
                (box_bottom - box_top).max(18.0),
            ]);
            y = box_bottom + 7.0;
        } else {
            y += 6.0;
        }
        let btn_gap = 6.0;
        if themed && view.short_code.is_some() {
            let btn_w = ((box_w - btn_gap * 2.0) / 3.0).floor();
            let total_w = btn_w * 3.0 + btn_gap * 2.0;
            let bx = cx - total_w * 0.5;
            buttons.push(Button {
                x: bx,
                y,
                w: btn_w,
                label: if view.copied {
                    tr("horizon.friends.copied", "Copied!")
                } else {
                    tr("horizon.friends.copy_short", "Copy Short")
                },
                action: Action::Copy,
                active: true,
            });
            buttons.push(Button {
                x: bx + btn_w + btn_gap,
                y,
                w: btn_w,
                label: if view.copied_classic {
                    tr("horizon.friends.copied", "Copied!")
                } else {
                    tr("horizon.friends.copy_classic", "Copy Classic")
                },
                action: Action::CopyClassic,
                active: view.code.is_some(),
            });
            buttons.push(Button {
                x: bx + (btn_w + btn_gap) * 2.0,
                y,
                w: btn_w,
                label: tr("horizon.friends.stop_sharing", "Stop"),
                action: Action::Stop,
                active: true,
            });
        } else {
            let btn_w = if themed {
                ((box_w - btn_gap) * 0.5).floor().min(148.0)
            } else {
                150.0
            };
            buttons.push(Button {
                x: cx - btn_w - btn_gap * 0.5,
                y,
                w: btn_w,
                label: if view.copied {
                    tr("horizon.friends.copied", "Copied!")
                } else {
                    tr("horizon.friends.copy_code", "Copy Code")
                },
                action: Action::Copy,
                active: view.code.is_some(),
            });
            buttons.push(Button {
                x: cx + btn_gap * 0.5,
                y,
                w: btn_w,
                label: tr("horizon.friends.stop_sharing", "Stop Sharing"),
                action: Action::Stop,
                active: true,
            });
        }
        y += if themed { 26.0 } else { 30.0 };
        if themed {
            divider_y = Some(y);
            y += 7.0;
        }
        if view.code.is_some() {
            let status_text = if themed && view.reachable && !view.status.contains("Short code") {
                tr(
                    "horizon.friends.reachable_short",
                    "Your world is open. Friends can join using the code above.",
                )
            } else {
                view.status.clone()
            };
            let tint = if view.reachable {
                rgba(116, 224, 138, 255)
            } else {
                rgba(248, 200, 102, 255)
            };
            add(&mut lines, &status_text, tint, &mut y);
            y += 3.0;
        }
        let here = if view.guests.is_empty() {
            tr("horizon.friends.none_yet", "Players in world: None")
        } else {
            tr("horizon.friends.here_now", "Players in world: %s").replacen(
                "%s",
                &view.guests.join(", "),
                1,
            )
        };
        add(
            &mut lines,
            &here,
            if themed { WHITE } else { grey() },
            &mut y,
        );
        if let Some(err) = &view.short_error {
            add(&mut lines, err, rgba(255, 160, 140, 255), &mut y);
        }
        if let Some(notice) = &view.notice {
            add(&mut lines, notice, rgba(255, 220, 140, 255), &mut y);
        }
        let subtext = if themed && view.short_code.is_some() {
            tr(
                "horizon.friends.short_classic_note",
                "Short codes use the ShulkDS service. Use Copy Classic for Starling or Horizon.",
            )
        } else {
            hint()
        };
        let bottom_limit = if themed { scy + sch - 5.0 } else { h - 33.0 };
        if y + 4.0 + 10.0 * wrap(&subtext, width, atlas).len() as f32 <= bottom_limit {
            y += 4.0;
            add(&mut lines, &subtext, grey(), &mut y);
        }
    } else {
        y += if themed { 12.0 } else { 0.0 };
        add(
            &mut lines,
            &tr(
                "horizon.friends.share_intro",
                "Open this world to friends using an invite code.",
            ),
            WHITE,
            &mut y,
        );
        y += 6.0;
        add(
            &mut lines,
            &tr(
                "horizon.friends.share_sub",
                "Friends can join directly from the Multiplayer or Friends menu while this world is open.",
            ),
            grey(),
            &mut y,
        );
        if themed {
            divider_y = Some(y + 10.0);
            y += 24.0;
        } else {
            y += 10.0;
        }
        let btn_w = if themed {
            196.0_f32.min(scw - 24.0)
        } else {
            200.0
        };
        buttons.push(Button {
            x: cx - btn_w * 0.5,
            y,
            w: btn_w,
            label: tr("horizon.friends.start_sharing", "Start Sharing"),
            action: Action::Share,
            active: view.shown,
        });
    }
    // Footer buttons sit cleanly inside the outer panel on the themed screen.
    let footer_y = if themed { foot_y } else { h - 27.0 };
    if view.sharing && view.help.is_some() {
        let fw = if themed {
            ((scw - 8.0) * 0.5).floor().min(150.0)
        } else {
            150.0
        };
        buttons.push(Button {
            x: cx - fw - 4.0,
            y: footer_y,
            w: fw,
            label: tr("horizon.friends.troubleshooting", "Troubleshooting..."),
            action: Action::Help,
            active: true,
        });
        buttons.push(Button {
            x: cx + 4.0,
            y: footer_y,
            w: fw,
            label: "gui.done".to_owned(),
            action: Action::Done,
            active: true,
        });
    } else {
        let fw = if themed { 168.0_f32.min(scw) } else { 200.0 };
        buttons.push(Button {
            x: cx - fw * 0.5,
            y: footer_y,
            w: fw,
            label: "gui.done".to_owned(),
            action: Action::Done,
            active: true,
        });
    }
    (lines, code_box, divider_y, buttons)
}
/// The code's groups packed into lines of at most `width`.
fn code_lines(atlas: &HudAtlas, code: &str, width: f32) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for group in code.split('-') {
        match lines.last_mut() {
            Some(l) if HudBatch::text_width(atlas, &format!("{l}-{group}")) <= width => {
                l.push('-');
                l.push_str(group);
            }
            _ => lines.push(group.to_owned()),
        }
    }
    lines
}
fn label(key: &str) -> Text {
    if key.starts_with("gui.") {
        Text::translate(key, &[])
    } else {
        Text::literal(key)
    }
}
pub fn draw(
    batch: &mut HudBatch,
    atlas: &HudAtlas,
    cursor: (f32, f32),
    view: &FriendsView,
    in_world: bool,
) {
    let (w, h) = (batch.width, batch.height);
    if crate::hud::shulkds_ui_active() && atlas.sprites.contains_key("legacy/tiles/panel") {
        batch.fill(atlas, 0.0, 0.0, w, h, rgba(0, 0, 0, 118));
        let panel_pad = 9.0;
        let recess_pad = 6.0;
        let (ox, oy, card_w, card_h, scx, scy, scw, sch, _) = themed_bounds(w, h);
        ui::nine_slice_scaled(
            batch,
            atlas,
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

        let ix = ox + panel_pad;
        let iw = (card_w - panel_pad * 2.0).max(160.0);
        let title_text = Text::literal(title());
        let tw = atlas.font.width_text(&title_text);
        batch.text_styled(
            atlas,
            &title_text,
            ((w - tw) / 2.0).floor(),
            oy + panel_pad + 2.0,
            rgba(52, 52, 56, 255),
            false,
        );

        let ry = scy - recess_pad;
        let rh = sch + recess_pad * 2.0;
        if atlas.sprites.contains_key("legacy/tiles/panel_recess") {
            ui::nine_slice_scaled(
                batch,
                atlas,
                "legacy/tiles/panel_recess",
                24,
                24,
                [8; 4],
                ix,
                ry,
                iw,
                rh,
                u32::MAX,
            );
        }

        let dark_border = rgba(22, 22, 24, 255);
        let stone_fill = rgba(42, 42, 46, 255);
        let stone_bevel = rgba(78, 78, 84, 255);
        batch.fill(atlas, scx, scy, scw, sch, stone_fill);
        batch.fill(atlas, scx, scy, scw, 1.0, dark_border);
        batch.fill(atlas, scx, scy + sch - 1.0, scw, 1.0, dark_border);
        batch.fill(atlas, scx, scy, 1.0, sch, dark_border);
        batch.fill(atlas, scx + scw - 1.0, scy, 1.0, sch, dark_border);
        batch.fill(atlas, scx + 1.0, scy + 1.0, scw - 2.0, 1.0, stone_bevel);
        batch.fill(atlas, scx + 1.0, scy + 1.0, 1.0, sch - 2.0, stone_bevel);

        let (lines, code_box, divider_y, buttons) = layout(atlas, (w, h), view);
        if let Some([bx, by, bw, bh]) = code_box {
            let box_fill = rgba(18, 18, 22, 255);
            let box_border = if view.copied || view.copied_classic {
                rgba(92, 214, 118, 255)
            } else {
                rgba(116, 116, 128, 255)
            };
            batch.fill(atlas, bx, by, bw, bh, box_fill);
            batch.fill(atlas, bx, by, bw, 1.0, box_border);
            batch.fill(atlas, bx, by + bh - 1.0, bw, 1.0, box_border);
            batch.fill(atlas, bx, by, 1.0, bh, box_border);
            batch.fill(atlas, bx + bw - 1.0, by, 1.0, bh, box_border);
        }
        if let Some(dy) = divider_y {
            batch.fill(
                atlas,
                scx + 14.0,
                dy,
                (scw - 28.0).max(20.0),
                1.0,
                rgba(72, 72, 82, 255),
            );
        }
        let clip_start = batch.vertices.len();
        for (line, color, y) in lines {
            if y < scy + 2.0 || y + 9.0 > scy + sch - 2.0 {
                continue;
            }
            let lw = HudBatch::text_width(atlas, &line);
            batch.text(atlas, &line, ((w - lw) / 2.0).floor(), y, color, true);
        }
        batch.clip_since(
            clip_start,
            scx + 2.0,
            scy + 2.0,
            scx + scw - 2.0,
            scy + sch - 2.0,
        );

        for b in buttons {
            let hover = b.active && ui::hovered(cursor, b.x, b.y, b.w, 20.0);
            ui::button(
                batch,
                atlas,
                b.x,
                b.y,
                b.w,
                20.0,
                &label(&b.label),
                b.active,
                hover,
            );
        }
        return;
    }
    ui::menu_background(batch, atlas, 0.0, 0.0, w, h, in_world);
    let title = Text::literal(title());
    let tw = atlas.font.width_text(&title);
    batch.text_styled(atlas, &title, ((w - tw) / 2.0).floor(), 15.0, WHITE, true);
    let (lines, _, _, buttons) = layout(atlas, (w, h), view);
    for (line, color, y) in lines {
        let lw = HudBatch::text_width(atlas, &line);
        batch.text(atlas, &line, ((w - lw) / 2.0).floor(), y, color, true);
    }
    for b in buttons {
        let hover = b.active && ui::hovered(cursor, b.x, b.y, b.w, 20.0);
        ui::button(
            batch,
            atlas,
            b.x,
            b.y,
            b.w,
            20.0,
            &label(&b.label),
            b.active,
            hover,
        );
    }
}
/// The button under a click, if it is active.
pub fn click(
    atlas: &HudAtlas,
    size: (f32, f32),
    cursor: (f32, f32),
    view: &FriendsView,
) -> Option<Action> {
    layout(atlas, size, view)
        .3
        .into_iter()
        .find(|b| b.active && ui::hovered(cursor, b.x, b.y, b.w, 20.0))
        .map(|b| b.action)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn atlas() -> HudAtlas {
        HudAtlas::build(std::path::Path::new("/nonexistent/horizon-test-assets")).unwrap()
    }

    #[test]
    fn share_then_copy_and_stop() {
        let atlas = atlas();
        let size = (427.0, 240.0);
        let idle = FriendsView {
            shown: true,
            ..FriendsView::default()
        };
        let (_, _, _, buttons) = layout(&atlas, size, &idle);
        let share = buttons.iter().find(|b| b.action == Action::Share).unwrap();
        assert_eq!(
            click(&atlas, size, (share.x + 1.0, share.y + 1.0), &idle),
            Some(Action::Share)
        );
        let sharing = FriendsView {
            shown: true,
            sharing: true,
            status: "Finding how friends can reach you…".into(),
            ..FriendsView::default()
        };
        let (_, _, _, buttons) = layout(&atlas, size, &sharing);
        let copy = buttons.iter().find(|b| b.action == Action::Copy).unwrap();
        assert!(!copy.active, "nothing to copy before the code");
        let with_code = FriendsView {
            code: Some("0B33K-Q405Q-1Z5CV-X6NHY-R12N0-VK8T1-60N00-RA134-952PE-1HA08-910P0-K5M01-ST1NB-JDTB6-K4W1P-0".into()),
            status: "Friends on your network or VPN can join. For friends on the internet: turn on UPnP on your router, or forward TCP port 25580 to 10.0.0.2, or use a relay, or a VPN such as Tailscale or ZeroTier (the code already holds your VPN address).".into(),
            help: Some("https://example.invalid/help".into()),
            ..sharing
        };
        let (lines, _, _, buttons) = layout(&atlas, size, &with_code);
        assert!(
            lines.iter().all(|(_, _, y)| y + 9.0 <= size.1 - 27.0),
            "the text stays above the footer"
        );
        for action in [Action::Copy, Action::Stop, Action::Help, Action::Done] {
            let b = buttons.iter().find(|b| b.action == action).unwrap();
            assert_eq!(
                click(&atlas, size, (b.x + 1.0, b.y + 1.0), &with_code),
                Some(action)
            );
        }
    }

    #[test]
    fn a_server_offers_no_sharing() {
        let atlas = atlas();
        let view = FriendsView::default();
        let (_, _, _, buttons) = layout(&atlas, (427.0, 240.0), &view);
        let share = buttons.iter().find(|b| b.action == Action::Share).unwrap();
        assert!(!share.active);
    }
}
