//! Horizon's optional extras (minimap, lighting, inventory tools): their
//! settings, kept in `horizon-extras.txt` next to `options.txt` so that file
//! stays exactly vanilla's, and the logic behind them. Every extra is off by
//! default; see `docs/extras.md`. Horizon's own switches outside the Extras page
//! (No AI, Agent Control, Discord Rich Presence) are kept here too.
use std::{collections::VecDeque, fs, path::Path};

pub const FILE: &str = "horizon-extras.txt";
/// The name the options screen uses while the sort key waits for a key.
pub const SORT_KEY: &str = "horizon.sort";

/// The minimap's sizes in GUI pixels, and its zooms in blocks per pixel.
pub const MINIMAP_SIZES: [(u8, &str); 3] = [(64, "Small"), (96, "Medium"), (128, "Large")];
pub const MINIMAP_ZOOMS: [f32; 4] = [0.5, 1.0, 2.0, 4.0];

/// A screen corner for an overlay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}
impl Corner {
    pub const ALL: [Corner; 4] = [
        Corner::TopLeft,
        Corner::TopRight,
        Corner::BottomLeft,
        Corner::BottomRight,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Corner::TopLeft => "top_left",
            Corner::TopRight => "top_right",
            Corner::BottomLeft => "bottom_left",
            Corner::BottomRight => "bottom_right",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Corner::TopLeft => "Top left",
            Corner::TopRight => "Top right",
            Corner::BottomLeft => "Bottom left",
            Corner::BottomRight => "Bottom right",
        }
    }
    fn parse(s: &str, default: Corner) -> Corner {
        Self::ALL
            .into_iter()
            .find(|c| c.name() == s)
            .unwrap_or(default)
    }
    pub fn top(self) -> bool {
        matches!(self, Corner::TopLeft | Corner::TopRight)
    }
    pub fn left(self) -> bool {
        matches!(self, Corner::TopLeft | Corner::BottomLeft)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Extras {
    pub fullbright: bool,
    /// Held, dropped and burning light sources light their surroundings (`dynamic_light`).
    pub dynamic_lights: bool,
    pub zoom: bool,
    /// A vanilla key name (`key.keyboard.z`).
    pub zoom_key: String,
    /// The zoom the key starts at.
    pub zoom_level: u8,
    /// Ease through vanilla's FOV easing (as the spyglass does).
    pub zoom_smooth: bool,
    /// Divide mouse turning by the zoom.
    pub zoom_sensitivity: bool,
    /// The FPS counter and keystrokes extras are official mods now: their
    /// old settings stay here, kept as they were.
    pub fps: bool,
    pub fps_corner: Corner,
    /// Also show the minimum and 1% low.
    pub fps_lows: bool,
    pub keystrokes: bool,
    pub keystrokes_corner: Corner,
    /// Clicks per second under the mouse buttons.
    pub keystrokes_cps: bool,
    /// The official mods once installed for the extras they replace, by mod
    /// id (`movedToMods`).
    pub moved: Vec<String>,
    pub minimap: bool,
    pub minimap_corner: Corner,
    /// Side in GUI pixels (`MINIMAP_SIZES`).
    pub minimap_size: u8,
    pub minimap_round: bool,
    /// Blocks per pixel (`MINIMAP_ZOOMS`).
    pub minimap_zoom: f32,
    /// Turn with the player (forward up) instead of north up.
    pub minimap_rotate: bool,
    /// Retry lost multiplayer connections (`reconnect`).
    pub auto_reconnect: bool,
    /// Positional sounds leave a few static sound channels free for UI sounds
    /// and others played to the listener (`sound_engine::HEARD_RESERVE`).
    pub ui_sound_reserve: bool,
    /// The player's own name tag over its model in third person.
    pub own_name_tag: bool,
    /// No particles from breaking or mining a block (other particles stay).
    pub hide_block_particles: bool,
    /// Mouse Tweaks-style drags in the inventory and storage containers.
    pub mouse_tweaks: bool,
    /// With them, the wheel over a slot moves its items one at a time.
    pub mouse_tweaks_wheel: bool,
    /// Sort buttons on the inventory and chest-like containers.
    pub sort: bool,
    /// A vanilla key name: sorts the part under the cursor.
    pub sort_key: String,
    /// A new chat line slides in from the left while it fades in (`Chat::layout`).
    pub chat_animation: bool,
    /// The indicator bar at the left of a chat line (on by default, as vanilla).
    pub chat_indicator: bool,
    /// No AI: every AI feature hidden and off (`horizon_core::no_ai`; the launcher writes it too).
    pub no_ai: bool,
    /// Agents may control the game the player starts: it opens its control socket for
    /// horizon-ctl and MCP clients (off by default; an agent's own launch always opens it).
    pub agent_control: bool,
    /// F3+R and F3+E start/stop a repro recording and write its bundle (off by
    /// default: a recording copies the world).
    pub repro_keys: bool,
    /// "Playing Horizon" on the player's Discord profile (`discord_presence`; on by default).
    pub discord_presence: bool,
    /// Another controller can join P1's world (`splitscreen`, off by default).
    pub splitscreen: bool,
    /// Two players in one window: 0 auto (side by side when wider than tall), 1 side by side,
    /// 2 top and bottom (`splitscreenTwo`).
    pub splitscreen_two: u8,
    /// Three players on a screen: 0 one wide on top, 1 one tall on the left, 2 side by side
    /// (`splitscreenThree`).
    pub splitscreen_three: u8,
    /// Splitscreen: each player's name in the corner of their view (`splitscreenNames`).
    pub splitscreen_names: bool,
    /// The wheel over a cycle button in the settings changes it (`CycleButton.mouseScrolled`,
    /// on by default as vanilla); off, the wheel only scrolls the list.
    pub wheel_cycles_settings: bool,
    /// The built-in music tracks the Music page turned off (sound ids): they
    /// leave every pool they play in (`musicOff`, empty by default: vanilla's
    /// random selection).
    pub music_off: Vec<String>,
    /// The Music page: the Music... button on Music & Sounds, playing a
    /// built-in track and leaving the off ones out (`musicPage`, off by
    /// default: vanilla plays exactly as before).
    pub music_page: bool,
    /// Cosmetics (`horizon_cosmetics`, off unless enabled): the player's own, and the other
    /// players' (`cosmeticsMine`, `cosmeticsOthers`; both on by default).
    pub cosmetics_mine: bool,
    pub cosmetics_others: bool,
    /// ShulkDS: where the gameplay hotbar appears (`bottom`, `top`, or `classic`).
    pub shulkds_hotbar: crate::dual_screen::HotbarPosition,
    /// ShulkDS: tapping the bottom hotbar on the Inventory tab quick-switches the held slot;
    /// hotbar items can only be moved or replaced by dragging and dropping.
    pub shulkds_hotbar_drag_only: bool,
    /// ShulkDS: use the classic manual 2x2 / 3x3 crafting grid + recipe book instead of Console crafting.
    pub shulkds_classic_crafting: bool,
    /// ShulkDS: open the classic top-screen survival/creative inventory instead of bottom/Legacy4J menus.
    pub shulkds_classic_inventory: bool,
    /// ShulkDS: check GitHub releases for new ShulkDS updates on launch.
    pub shulkds_auto_updates: bool,
    /// ShulkDS: low-power sleep behavior when closing a clamshell dual-screen device.
    pub shulkds_lid_sleep: crate::dual_screen::LidSleepMode,
    /// ShulkDS: optional dark gray theme across menus, panels, and Legacy4J UIs.
    pub shulkds_dark_mode: bool,
    /// ShulkDS: selectable title-screen panorama background.
    pub shulkds_panorama: ShulkdsPanorama,
    /// ShulkDS: selectable tiled block texture on the bottom screen.
    pub shulkds_backdrop: ShulkdsBackdrop,
    /// The buttons under Quick Options' sliders, two to a row; no two the same.
    pub quick_buttons: [QuickButton; 6],
}

/// What one of the six buttons under Quick Options' sliders does (the bottom screen's tab).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum QuickButton {
    Fsr,
    FrameGeneration,
    ReachAround,
    Camera,
    Hotbar,
    LidSleep,
    DarkMode,
    DragOnlyHotbar,
    Fullbright,
    DynamicLights,
    ClassicCrafting,
    ClassicInventory,
}
impl QuickButton {
    pub const ALL: [Self; 12] = [
        Self::Fsr,
        Self::FrameGeneration,
        Self::ReachAround,
        Self::Camera,
        Self::Hotbar,
        Self::LidSleep,
        Self::DarkMode,
        Self::DragOnlyHotbar,
        Self::Fullbright,
        Self::DynamicLights,
        Self::ClassicCrafting,
        Self::ClassicInventory,
    ];
    pub const DEFAULT: [Self; 6] = [
        Self::Fsr,
        Self::FrameGeneration,
        Self::ReachAround,
        Self::Camera,
        Self::Hotbar,
        Self::LidSleep,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::Fsr => "fsr",
            Self::FrameGeneration => "frameGeneration",
            Self::ReachAround => "reachAround",
            Self::Camera => "camera",
            Self::Hotbar => "hotbar",
            Self::LidSleep => "lidSleep",
            Self::DarkMode => "darkMode",
            Self::DragOnlyHotbar => "dragOnlyHotbar",
            Self::Fullbright => "fullbright",
            Self::DynamicLights => "dynamicLights",
            Self::ClassicCrafting => "classicCrafting",
            Self::ClassicInventory => "classicInventory",
        }
    }
    /// The extra it switches, for those that are one.
    pub fn extra(self) -> Option<Item> {
        Some(match self {
            Self::DarkMode => Item::ShulkdsDarkMode,
            Self::DragOnlyHotbar => Item::ShulkdsHotbarDragOnly,
            Self::Fullbright => Item::Fullbright,
            Self::DynamicLights => Item::DynamicLights,
            Self::ClassicCrafting => Item::ShulkdsClassicCrafting,
            Self::ClassicInventory => Item::ShulkdsClassicInventory,
            Self::Hotbar => Item::ShulkdsHotbar,
            Self::LidSleep => Item::ShulkdsLidSleep,
            Self::Fsr | Self::FrameGeneration | Self::ReachAround | Self::Camera => return None,
        })
    }
    pub fn label(self) -> String {
        match self {
            Self::Fsr => "FSR 1.0".into(),
            Self::FrameGeneration => "Frame Generation".into(),
            Self::ReachAround => {
                crate::lang::get_or("horizon.options.reach_around", "Reach-Around")
            }
            Self::Camera => "Camera".into(),
            _ => self.extra().map(Item::caption_text).unwrap_or_default(),
        }
    }
    /// Six different ones from the file: an unknown or repeated name takes a default not used.
    fn parse_all(value: &str) -> [Self; 6] {
        let mut picked: Vec<Option<Self>> = Vec::new();
        for name in value.split(',').take(6) {
            let button = Self::ALL.into_iter().find(|b| b.name() == name.trim());
            picked.push(button.filter(|b| !picked.contains(&Some(*b))));
        }
        picked.resize(6, None);
        for at in 0..6 {
            if picked[at].is_none() {
                picked[at] = Self::DEFAULT
                    .into_iter()
                    .chain(Self::ALL)
                    .find(|b| !picked.contains(&Some(*b)));
            }
        }
        std::array::from_fn(|at| picked[at].unwrap_or(Self::DEFAULT[at]))
    }
}

/// Selectable tiled block texture behind the bottom-screen dashboard and menus.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ShulkdsBackdrop {
    #[default]
    Dirt,
    Stone,
    Cobblestone,
    StoneBricks,
    Deepslate,
    DeepslateBricks,
    OakPlanks,
    SprucePlanks,
    DarkOakPlanks,
    Netherrack,
    Obsidian,
    EndStone,
    PurpurBlock,
}

impl ShulkdsBackdrop {
    pub const ALL: &'static [Self] = &[
        Self::Dirt,
        Self::Stone,
        Self::Cobblestone,
        Self::StoneBricks,
        Self::Deepslate,
        Self::DeepslateBricks,
        Self::OakPlanks,
        Self::SprucePlanks,
        Self::DarkOakPlanks,
        Self::Netherrack,
        Self::Obsidian,
        Self::EndStone,
        Self::PurpurBlock,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Dirt => "dirt",
            Self::Stone => "stone",
            Self::Cobblestone => "cobblestone",
            Self::StoneBricks => "stone_bricks",
            Self::Deepslate => "deepslate",
            Self::DeepslateBricks => "deepslate_bricks",
            Self::OakPlanks => "oak_planks",
            Self::SprucePlanks => "spruce_planks",
            Self::DarkOakPlanks => "dark_oak_planks",
            Self::Netherrack => "netherrack",
            Self::Obsidian => "obsidian",
            Self::EndStone => "end_stone",
            Self::PurpurBlock => "purpur_block",
        }
    }

    pub fn sprite(self) -> &'static str {
        match self {
            Self::Dirt => "block/dirt",
            Self::Stone => "block/stone",
            Self::Cobblestone => "block/cobblestone",
            Self::StoneBricks => "block/stone_bricks",
            Self::Deepslate => "block/deepslate",
            Self::DeepslateBricks => "block/deepslate_bricks",
            Self::OakPlanks => "block/oak_planks",
            Self::SprucePlanks => "block/spruce_planks",
            Self::DarkOakPlanks => "block/dark_oak_planks",
            Self::Netherrack => "block/netherrack",
            Self::Obsidian => "block/obsidian",
            Self::EndStone => "block/end_stone",
            Self::PurpurBlock => "block/purpur_block",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Dirt => "Dirt",
            Self::Stone => "Stone",
            Self::Cobblestone => "Cobblestone",
            Self::StoneBricks => "Stone Bricks",
            Self::Deepslate => "Deepslate",
            Self::DeepslateBricks => "Deepslate Bricks",
            Self::OakPlanks => "Oak Planks",
            Self::SprucePlanks => "Spruce Planks",
            Self::DarkOakPlanks => "Dark Oak Planks",
            Self::Netherrack => "Netherrack",
            Self::Obsidian => "Obsidian",
            Self::EndStone => "End Stone",
            Self::PurpurBlock => "Purpur Block",
        }
    }

    pub fn parse(value: &str) -> Self {
        Self::ALL
            .iter()
            .copied()
            .find(|b| b.name().eq_ignore_ascii_case(value.trim()))
            .unwrap_or(Self::Dirt)
    }

    pub fn cycle(self, back: bool) -> Self {
        let idx = Self::ALL.iter().position(|&b| b == self).unwrap_or(0);
        let len = Self::ALL.len();
        let next = if back {
            (idx + len - 1) % len
        } else {
            (idx + 1) % len
        };
        Self::ALL[next]
    }
}

/// Selectable title-screen background panorama in ShulkDS Settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ShulkdsPanorama {
    ShulkdsEnd,
    #[default]
    Vanilla,
    Classic,
    ConsoleTu1,
    ConsoleTu5,
    ConsoleTu12,
    ConsoleTu19,
    ConsoleTu31,
    ConsoleTu46,
    ConsoleTu69,
    Aquatic,
    Village,
    BuzzyBees,
    Nether,
    CavesCliffs1,
    CavesCliffs2,
    TheWild,
    TrailsTales,
    TrickyTrials,
}

impl ShulkdsPanorama {
    pub const ALL: &'static [Self] = &[
        Self::ShulkdsEnd,
        Self::Vanilla,
        Self::Classic,
        Self::ConsoleTu1,
        Self::ConsoleTu5,
        Self::ConsoleTu12,
        Self::ConsoleTu19,
        Self::ConsoleTu31,
        Self::ConsoleTu46,
        Self::ConsoleTu69,
        Self::Aquatic,
        Self::Village,
        Self::BuzzyBees,
        Self::Nether,
        Self::CavesCliffs1,
        Self::CavesCliffs2,
        Self::TheWild,
        Self::TrailsTales,
        Self::TrickyTrials,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::ShulkdsEnd => "shulkds_end",
            Self::Vanilla => "vanilla",
            Self::Classic => "classic",
            Self::ConsoleTu1 => "console_tu1",
            Self::ConsoleTu5 => "console_tu5",
            Self::ConsoleTu12 => "console_tu12",
            Self::ConsoleTu19 => "console_tu19",
            Self::ConsoleTu31 => "console_tu31",
            Self::ConsoleTu46 => "console_tu46",
            Self::ConsoleTu69 => "console_tu69",
            Self::Aquatic => "aquatic",
            Self::Village => "village",
            Self::BuzzyBees => "buzzy_bees",
            Self::Nether => "nether",
            Self::CavesCliffs1 => "caves_cliffs_1",
            Self::CavesCliffs2 => "caves_cliffs_2",
            Self::TheWild => "the_wild",
            Self::TrailsTales => "trails_tales",
            Self::TrickyTrials => "tricky_trials",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::ShulkdsEnd => "The End",
            Self::Vanilla => "Vanilla",
            Self::Classic => "Classic",
            Self::ConsoleTu1 => "Console TU1",
            Self::ConsoleTu5 => "Console TU5",
            Self::ConsoleTu12 => "Console TU12",
            Self::ConsoleTu19 => "Console TU19",
            Self::ConsoleTu31 => "Console TU31",
            Self::ConsoleTu46 => "Console TU46",
            Self::ConsoleTu69 => "Console TU69",
            Self::Aquatic => "Aquatic",
            Self::Village => "Village",
            Self::BuzzyBees => "Buzzy Bees",
            Self::Nether => "Nether",
            Self::CavesCliffs1 => "Caves & Cliffs I",
            Self::CavesCliffs2 => "Caves & Cliffs II",
            Self::TheWild => "The Wild",
            Self::TrailsTales => "Trails & Tales",
            Self::TrickyTrials => "Tricky Trials",
        }
    }

    pub fn parse(value: &str) -> Self {
        Self::ALL
            .iter()
            .copied()
            .find(|p| p.name().eq_ignore_ascii_case(value.trim()))
            .unwrap_or(Self::ShulkdsEnd)
    }

    pub fn cycle(self, back: bool) -> Self {
        let idx = Self::ALL.iter().position(|&p| p == self).unwrap_or(0);
        let len = Self::ALL.len();
        let next = if back {
            (idx + len - 1) % len
        } else {
            (idx + 1) % len
        };
        Self::ALL[next]
    }
}
impl Default for Extras {
    fn default() -> Self {
        Self {
            fullbright: false,
            dynamic_lights: false,
            zoom: false,
            zoom_key: "key.keyboard.z".into(),
            zoom_level: 4,
            zoom_smooth: true,
            zoom_sensitivity: true,
            fps: false,
            fps_corner: Corner::TopLeft,
            fps_lows: false,
            keystrokes: false,
            keystrokes_corner: Corner::TopLeft,
            keystrokes_cps: true,
            moved: Vec::new(),
            minimap: false,
            minimap_corner: Corner::TopRight,
            minimap_size: 96,
            minimap_round: false,
            minimap_zoom: 1.0,
            minimap_rotate: false,
            auto_reconnect: false,
            ui_sound_reserve: false,
            own_name_tag: false,
            hide_block_particles: false,
            mouse_tweaks: false,
            mouse_tweaks_wheel: true,
            sort: false,
            sort_key: "key.keyboard.unknown".into(),
            chat_animation: false,
            chat_indicator: true,
            no_ai: false,
            agent_control: false,
            repro_keys: false,
            discord_presence: true,
            splitscreen: false,
            splitscreen_two: 0,
            splitscreen_three: 0,
            splitscreen_names: true,
            wheel_cycles_settings: true,
            music_off: Vec::new(),
            music_page: false,
            cosmetics_mine: true,
            cosmetics_others: true,
            shulkds_hotbar: crate::dual_screen::HotbarPosition::BottomScreenBottom,
            shulkds_hotbar_drag_only: false,
            shulkds_classic_crafting: false,
            shulkds_classic_inventory: false,
            shulkds_auto_updates: true,
            shulkds_lid_sleep: crate::dual_screen::LidSleepMode::Pause,
            shulkds_dark_mode: false,
            shulkds_panorama: ShulkdsPanorama::Vanilla,
            shulkds_backdrop: ShulkdsBackdrop::Dirt,
            quick_buttons: QuickButton::DEFAULT,
        }
    }
}
fn bool_text(v: bool) -> &'static str {
    if v { "true" } else { "false" }
}
impl Extras {
    pub fn load(dir: &Path) -> Self {
        fs::read_to_string(dir.join(FILE))
            .map(|t| Self::parse(&t))
            .unwrap_or_default()
    }
    pub fn parse(text: &str) -> Self {
        let mut e = Self::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once(':') else {
                continue;
            };
            let value = value.trim();
            let flag = |d: bool| match value {
                "true" => true,
                "false" => false,
                _ => d,
            };
            match key.trim() {
                "fullbright" => e.fullbright = flag(e.fullbright),
                "dynamicLights" => e.dynamic_lights = flag(e.dynamic_lights),
                "zoom" => e.zoom = flag(e.zoom),
                "zoomKey" if value.starts_with("key.") => e.zoom_key = value.to_owned(),
                "zoomLevel" => {
                    if let Ok(v) = value.parse::<u8>() {
                        e.zoom_level = v.clamp(2, 10);
                    }
                }
                "zoomSmooth" => e.zoom_smooth = flag(e.zoom_smooth),
                "zoomSensitivity" => e.zoom_sensitivity = flag(e.zoom_sensitivity),
                "fps" => e.fps = flag(e.fps),
                "fpsCorner" => e.fps_corner = Corner::parse(value, e.fps_corner),
                "fpsLows" => e.fps_lows = flag(e.fps_lows),
                "keystrokes" => e.keystrokes = flag(e.keystrokes),
                "keystrokesCorner" => {
                    e.keystrokes_corner = Corner::parse(value, e.keystrokes_corner)
                }
                "keystrokesCps" => e.keystrokes_cps = flag(e.keystrokes_cps),
                "movedToMods" => {
                    e.moved = value
                        .split(',')
                        .map(str::trim)
                        .filter(|id| !id.is_empty())
                        .map(str::to_owned)
                        .collect()
                }
                "minimap" => e.minimap = flag(e.minimap),
                "minimapCorner" => e.minimap_corner = Corner::parse(value, e.minimap_corner),
                "minimapSize" => {
                    if let Some(&(v, _)) = MINIMAP_SIZES.iter().find(|s| s.0.to_string() == value) {
                        e.minimap_size = v;
                    }
                }
                "minimapShape" => e.minimap_round = value == "round",
                "minimapZoom" => {
                    if let Some(&z) = MINIMAP_ZOOMS.iter().find(|z| z.to_string() == value) {
                        e.minimap_zoom = z;
                    }
                }
                "minimapRotate" => e.minimap_rotate = flag(e.minimap_rotate),
                "autoReconnect" => e.auto_reconnect = flag(e.auto_reconnect),
                "uiSoundReserve" => e.ui_sound_reserve = flag(e.ui_sound_reserve),
                "ownNameTag" => e.own_name_tag = flag(e.own_name_tag),
                "hideBlockParticles" => e.hide_block_particles = flag(e.hide_block_particles),
                "mouseTweaks" => e.mouse_tweaks = flag(e.mouse_tweaks),
                "mouseTweaksWheel" => e.mouse_tweaks_wheel = flag(e.mouse_tweaks_wheel),
                "sort" => e.sort = flag(e.sort),
                "sortKey" if value.starts_with("key.") => e.sort_key = value.to_owned(),
                "chatAnimation" => e.chat_animation = flag(e.chat_animation),
                "chatIndicator" => e.chat_indicator = flag(e.chat_indicator),
                horizon_core::no_ai::KEY => e.no_ai = flag(e.no_ai),
                "agentControl" => e.agent_control = flag(e.agent_control),
                "reproKeys" => e.repro_keys = flag(e.repro_keys),
                "discordPresence" => e.discord_presence = flag(e.discord_presence),
                "splitscreen" => e.splitscreen = flag(e.splitscreen),
                "splitscreenTwo" => e.splitscreen_two = value.parse().unwrap_or(0).min(2),
                "splitscreenThree" => e.splitscreen_three = value.parse().unwrap_or(0).min(2),
                "splitscreenNames" => e.splitscreen_names = flag(e.splitscreen_names),
                "wheelCyclesSettings" => e.wheel_cycles_settings = flag(e.wheel_cycles_settings),
                "musicOff" => {
                    e.music_off = value
                        .split(',')
                        .map(str::trim)
                        .filter(|id| !id.is_empty())
                        .map(str::to_owned)
                        .collect()
                }
                "musicPage" => e.music_page = flag(e.music_page),
                "cosmeticsMine" => e.cosmetics_mine = flag(e.cosmetics_mine),
                "cosmeticsOthers" => e.cosmetics_others = flag(e.cosmetics_others),
                "shulkdsHotbar" => {
                    e.shulkds_hotbar = crate::dual_screen::HotbarPosition::parse(value);
                }
                "shulkdsHotbarDragOnly" => {
                    e.shulkds_hotbar_drag_only = flag(e.shulkds_hotbar_drag_only);
                }
                "shulkdsClassicCrafting" => {
                    e.shulkds_classic_crafting = flag(e.shulkds_classic_crafting);
                }
                "shulkdsClassicInventory" => {
                    e.shulkds_classic_inventory = flag(e.shulkds_classic_inventory);
                }
                "shulkdsAutoUpdates" => e.shulkds_auto_updates = flag(e.shulkds_auto_updates),
                "shulkdsLidSleep" => {
                    e.shulkds_lid_sleep = crate::dual_screen::LidSleepMode::parse(value);
                }
                "shulkdsDarkMode" => e.shulkds_dark_mode = flag(e.shulkds_dark_mode),
                "shulkdsPanorama" => e.shulkds_panorama = ShulkdsPanorama::parse(value),
                "shulkdsBackdrop" => e.shulkds_backdrop = ShulkdsBackdrop::parse(value),
                "quickButtons" => e.quick_buttons = QuickButton::parse_all(value),
                _ => {}
            }
        }
        e
    }
    pub fn serialize(&self) -> String {
        format!(
            "fullbright:{}\ndynamicLights:{}\nzoom:{}\nzoomKey:{}\nzoomLevel:{}\nzoomSmooth:{}\nzoomSensitivity:{}\nfps:{}\nfpsCorner:{}\nfpsLows:{}\nkeystrokes:{}\nkeystrokesCorner:{}\nkeystrokesCps:{}\nmovedToMods:{}\nminimap:{}\nminimapCorner:{}\nminimapSize:{}\nminimapShape:{}\nminimapZoom:{}\nminimapRotate:{}\nautoReconnect:{}\nuiSoundReserve:{}\nownNameTag:{}\nhideBlockParticles:{}\nmouseTweaks:{}\nmouseTweaksWheel:{}\nsort:{}\nsortKey:{}\nchatAnimation:{}\nchatIndicator:{}\n{}:{}\nagentControl:{}\nreproKeys:{}\ndiscordPresence:{}\nsplitscreen:{}\nsplitscreenTwo:{}\nsplitscreenThree:{}\nsplitscreenNames:{}\nwheelCyclesSettings:{}\nmusicOff:{}\nmusicPage:{}\ncosmeticsMine:{}\ncosmeticsOthers:{}\nshulkdsHotbar:{}\nshulkdsHotbarDragOnly:{}\nshulkdsClassicCrafting:{}\nshulkdsClassicInventory:{}\nshulkdsAutoUpdates:{}\nshulkdsLidSleep:{}\nshulkdsDarkMode:{}\nshulkdsPanorama:{}\nshulkdsBackdrop:{}\nquickButtons:{}\n",
            bool_text(self.fullbright),
            bool_text(self.dynamic_lights),
            bool_text(self.zoom),
            self.zoom_key,
            self.zoom_level,
            bool_text(self.zoom_smooth),
            bool_text(self.zoom_sensitivity),
            bool_text(self.fps),
            self.fps_corner.name(),
            bool_text(self.fps_lows),
            bool_text(self.keystrokes),
            self.keystrokes_corner.name(),
            bool_text(self.keystrokes_cps),
            self.moved.join(","),
            bool_text(self.minimap),
            self.minimap_corner.name(),
            self.minimap_size,
            if self.minimap_round {
                "round"
            } else {
                "square"
            },
            self.minimap_zoom,
            bool_text(self.minimap_rotate),
            bool_text(self.auto_reconnect),
            bool_text(self.ui_sound_reserve),
            bool_text(self.own_name_tag),
            bool_text(self.hide_block_particles),
            bool_text(self.mouse_tweaks),
            bool_text(self.mouse_tweaks_wheel),
            bool_text(self.sort),
            self.sort_key,
            bool_text(self.chat_animation),
            bool_text(self.chat_indicator),
            horizon_core::no_ai::KEY,
            bool_text(self.no_ai),
            bool_text(self.agent_control),
            bool_text(self.repro_keys),
            bool_text(self.discord_presence),
            bool_text(self.splitscreen),
            self.splitscreen_two,
            self.splitscreen_three,
            bool_text(self.splitscreen_names),
            bool_text(self.wheel_cycles_settings),
            self.music_off.join(","),
            bool_text(self.music_page),
            bool_text(self.cosmetics_mine),
            bool_text(self.cosmetics_others),
            self.shulkds_hotbar.name(),
            bool_text(self.shulkds_hotbar_drag_only),
            bool_text(self.shulkds_classic_crafting),
            bool_text(self.shulkds_classic_inventory),
            bool_text(self.shulkds_auto_updates),
            self.shulkds_lid_sleep.name(),
            bool_text(self.shulkds_dark_mode),
            self.shulkds_panorama.name(),
            self.shulkds_backdrop.name(),
            self.quick_buttons.map(QuickButton::name).join(","),
        )
    }
    /// Binds the extra key `name` (`SORT_KEY`); false for
    /// another name (a vanilla mapping).
    pub fn set_key(&mut self, name: &str, value: String) -> bool {
        match name {
            SORT_KEY => self.sort_key = value,
            _ => return false,
        }
        true
    }
    /// Written only once something differs from the defaults, so a vanilla
    /// setup gains no file.
    pub fn save(&self, dir: &Path) {
        let path = dir.join(FILE);
        if *self == Self::default() && !path.exists() {
            return;
        }
        let _ = fs::write(path, self.serialize());
    }
}

/// The field-of-view modifier target `Camera.tickFov` eases toward: vanilla's
/// (`getFieldOfViewModifier`) divided by a mod's zoom (`native_zoom`). A
/// zoom of 1 leaves it as is.
pub fn fov_target(vanilla: f32, zoom: f32) -> f32 {
    if zoom == 1.0 { vanilla } else { vanilla / zoom }
}
/// Frame times over the last few seconds: frames per second, the minimum
/// and the 1% low, recomputed twice a second.
pub struct FpsCounter {
    /// (end time in seconds, frame milliseconds), oldest first.
    frames: VecDeque<(f64, f32)>,
    shown: FpsReading,
    computed_at: f64,
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FpsReading {
    pub fps: u32,
    pub min: u32,
    pub low: u32,
}
/// Seconds the minimum and 1% low look back.
const LOW_WINDOW: f64 = 5.0;
impl Default for FpsCounter {
    fn default() -> Self {
        Self {
            frames: VecDeque::new(),
            shown: FpsReading::default(),
            computed_at: f64::NEG_INFINITY,
        }
    }
}
impl FpsCounter {
    /// A frame that ended at `now` (seconds) and took `ms`.
    pub fn record(&mut self, now: f64, ms: f32) {
        self.frames.push_back((now, ms));
        while self
            .frames
            .front()
            .is_some_and(|&(t, _)| now - t > LOW_WINDOW)
        {
            self.frames.pop_front();
        }
        if now - self.computed_at >= 0.5 {
            self.computed_at = now;
            self.shown = self.compute(now);
        }
    }
    fn compute(&self, now: f64) -> FpsReading {
        let fps = self.frames.iter().filter(|&&(t, _)| now - t < 1.0).count() as u32;
        let mut times: Vec<f32> = self.frames.iter().map(|f| f.1).collect();
        if times.is_empty() {
            return FpsReading::default();
        }
        times.sort_by(|a, b| b.total_cmp(a));
        let to_fps = |ms: f32| (1000.0 / ms.max(0.001)).round() as u32;
        // The 1% low: the frame rate of the 99th percentile frame time.
        let low = times[(times.len() - 1) / 100];
        FpsReading {
            fps,
            min: to_fps(times[0]),
            low: to_fps(low),
        }
    }
    pub fn reading(&self) -> FpsReading {
        self.shown
    }
    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

/// Clicks of one button in the last second.
#[derive(Default)]
pub struct Cps {
    clicks: VecDeque<f64>,
}
impl Cps {
    pub fn click(&mut self, now: f64) {
        self.clicks.push_back(now);
        self.forget(now);
    }
    fn forget(&mut self, now: f64) {
        while self.clicks.front().is_some_and(|&t| now - t >= 1.0) {
            self.clicks.pop_front();
        }
    }
    pub fn per_second(&mut self, now: f64) -> usize {
        self.forget(now);
        self.clicks.len()
    }
}
/// Two players sharing a window (`splitscreen_two`): halves this way.
pub const SPLIT_TWO: [&str; 3] = ["Auto", "Side by side", "Top and bottom"];
/// Three players sharing a window (`splitscreen_three`).
pub const SPLIT_THREE: [&str; 3] = ["One wide on top", "One tall on the left", "Side by side"];

/// The settings the Extras page shows, one per row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    Fullbright,
    DynamicLights,
    OwnNameTag,
    HideBlockParticles,
    AutoReconnect,
    UiSoundReserve,
    /// The Music... page on Music & Sounds (`Music page`).
    MusicPage,
    MouseTweaks,
    MouseTweaksWheel,
    Sort,
    SortKey,
    /// A new chat line slides in and fades in (`Chat::layout`).
    ChatAnimation,
    /// The coloured bar at the left of a chat line.
    ChatIndicator,
    /// Not on the Extras page: Horizon Settings shows No AI, its AI Agent page Agent Control.
    NoAi,
    AgentControl,
    /// On the Horizon Settings page.
    DiscordPresence,
    /// On the AI Agent page, next to Agent Control: the F3 recording shortcuts.
    ReproKeys,
    /// On the Splitscreen settings page.
    Splitscreen,
    WheelCyclesSettings,
    /// Shown only while cosmetics are enabled (`horizon_cosmetics::enabled`).
    CosmeticsMine,
    CosmeticsOthers,
    /// ShulkDS dual-screen & update options.
    ShulkdsHotbar,
    ShulkdsHotbarDragOnly,
    ShulkdsClassicCrafting,
    ShulkdsClassicInventory,
    ShulkdsAutoUpdates,
    ShulkdsLidSleep,
    ShulkdsDarkMode,
    ShulkdsPanorama,
    ShulkdsBackdrop,
    /// Which button is at this place in Quick Options (0 to 5), on a phone's Dual Screen page.
    QuickButton(u8),
}
/// The Extras page: headers (language keys) and items.
pub fn rows() -> Vec<Result<Item, &'static str>> {
    use Item::*;
    let mut rows = vec![
        Err("horizon.extras.header.shulkds"),
        Ok(ShulkdsDarkMode),
        Ok(ShulkdsHotbar),
        Ok(ShulkdsHotbarDragOnly),
        Ok(ShulkdsLidSleep),
        Ok(ShulkdsClassicCrafting),
        Ok(ShulkdsClassicInventory),
        Ok(ShulkdsAutoUpdates),
        Ok(ShulkdsPanorama),
        Ok(ShulkdsBackdrop),
        Err("horizon.extras.header.lighting"),
        Ok(Fullbright),
        Ok(DynamicLights),
        Err("horizon.extras.header.third_person"),
        Ok(OwnNameTag),
        Err("horizon.extras.header.particles"),
        Ok(HideBlockParticles),
        Err("horizon.extras.header.inventory"),
        Ok(MouseTweaks),
        Ok(MouseTweaksWheel),
        Ok(Sort),
        Ok(SortKey),
        Err("horizon.extras.header.chat"),
        Ok(ChatAnimation),
        Ok(ChatIndicator),
        Err("horizon.extras.header.multiplayer"),
        Ok(AutoReconnect),
        Err("horizon.extras.header.sound"),
        Ok(UiSoundReserve),
        Ok(MusicPage),
        Err("horizon.extras.header.menus"),
        Ok(WheelCyclesSettings),
    ];
    if horizon_cosmetics::enabled() {
        rows.extend([
            Err("horizon.extras.header.cosmetics"),
            Ok(CosmeticsMine),
            Ok(CosmeticsOthers),
        ]);
    }
    rows
}
/// A phone's Gameplay & Extras page. The look of the two screens is on Dual Screen and the updates
/// are on About & Support, so neither is here again; nor is what needs a scroll wheel.
pub fn phone_rows() -> Vec<Result<Item, &'static str>> {
    use Item::*;
    let mut out = Vec::new();
    for row in rows() {
        match row {
            Err("horizon.extras.header.shulkds" | "horizon.extras.header.menus")
            | Ok(ShulkdsDarkMode | ShulkdsHotbar | ShulkdsHotbarDragOnly | ShulkdsLidSleep)
            | Ok(ShulkdsClassicCrafting | ShulkdsClassicInventory)
            | Ok(ShulkdsAutoUpdates | ShulkdsPanorama | ShulkdsBackdrop)
            | Ok(MouseTweaksWheel | WheelCyclesSettings | MusicPage) => {}
            Err("horizon.extras.header.inventory") => {
                out.extend([row, Ok(ShulkdsClassicCrafting), Ok(ShulkdsClassicInventory)])
            }
            row => out.push(row),
        }
    }
    out
}
impl Item {
    /// The language key of the caption (`horizon.*`, assets/horizon/lang).
    pub fn caption_key(self) -> &'static str {
        match self {
            Item::Fullbright => "horizon.extras.fullbright",
            Item::DynamicLights => "horizon.extras.dynamic_lights",
            Item::OwnNameTag => "horizon.extras.own_name_tag",
            Item::HideBlockParticles => "horizon.extras.hide_block_particles",
            Item::AutoReconnect => "horizon.extras.auto_reconnect",
            Item::UiSoundReserve => "horizon.extras.ui_sound_reserve",
            Item::MusicPage => "horizon.extras.music_page",
            Item::MouseTweaks => "horizon.extras.mouse_tweaks",
            Item::MouseTweaksWheel => "horizon.extras.mouse_tweaks_wheel",
            Item::Sort => "horizon.extras.sort",
            Item::SortKey => "horizon.extras.sort_key",
            Item::NoAi => "horizon.extras.no_ai",
            Item::AgentControl => "horizon.extras.agent_control",
            Item::ReproKeys => "horizon.extras.repro_keys",
            Item::DiscordPresence => "horizon.extras.discord_presence",
            Item::Splitscreen => "horizon.extras.splitscreen",
            Item::ChatAnimation => "horizon.extras.chat_animation",
            Item::ChatIndicator => "horizon.extras.chat_indicator",
            Item::WheelCyclesSettings => "horizon.extras.wheel_cycles_settings",
            Item::CosmeticsMine => "horizon.extras.cosmetics_mine",
            Item::CosmeticsOthers => "horizon.extras.cosmetics_others",
            Item::ShulkdsHotbar => "horizon.extras.shulkds_hotbar",
            Item::ShulkdsHotbarDragOnly => "horizon.extras.shulkds_hotbar_drag_only",
            Item::ShulkdsClassicCrafting => "horizon.extras.shulkds_classic_crafting",
            Item::ShulkdsClassicInventory => "horizon.extras.shulkds_classic_inventory",
            Item::ShulkdsAutoUpdates => "horizon.extras.shulkds_auto_updates",
            Item::ShulkdsLidSleep => "horizon.extras.shulkds_lid_sleep",
            Item::ShulkdsDarkMode => "horizon.extras.shulkds_dark_mode",
            Item::ShulkdsPanorama => "horizon.extras.shulkds_panorama",
            Item::ShulkdsBackdrop => "horizon.extras.shulkds_backdrop",
            Item::QuickButton(0) => "cavernds.quick_button.1",
            Item::QuickButton(1) => "cavernds.quick_button.2",
            Item::QuickButton(2) => "cavernds.quick_button.3",
            Item::QuickButton(3) => "cavernds.quick_button.4",
            Item::QuickButton(4) => "cavernds.quick_button.5",
            Item::QuickButton(_) => "cavernds.quick_button.6",
        }
    }
    /// The language key of the description shown as the row's tooltip.
    pub fn description_key(self) -> &'static str {
        match self {
            Item::Fullbright => "horizon.extras.fullbright.tooltip",
            Item::DynamicLights => "horizon.extras.dynamic_lights.tooltip",
            Item::OwnNameTag => "horizon.extras.own_name_tag.tooltip",
            Item::HideBlockParticles => "horizon.extras.hide_block_particles.tooltip",
            Item::AutoReconnect => "horizon.extras.auto_reconnect.tooltip",
            Item::UiSoundReserve => "horizon.extras.ui_sound_reserve.tooltip",
            Item::MusicPage => "horizon.extras.music_page.tooltip",
            Item::MouseTweaks => "horizon.extras.mouse_tweaks.tooltip",
            Item::MouseTweaksWheel => "horizon.extras.mouse_tweaks_wheel.tooltip",
            Item::Sort => "horizon.extras.sort.tooltip",
            Item::SortKey => "horizon.extras.sort_key.tooltip",
            Item::NoAi => "horizon.extras.no_ai.tooltip",
            Item::AgentControl => "horizon.extras.agent_control.tooltip",
            Item::ReproKeys => "horizon.extras.repro_keys.tooltip",
            Item::DiscordPresence => "horizon.extras.discord_presence.tooltip",
            Item::Splitscreen => "horizon.extras.splitscreen.tooltip",
            Item::ChatAnimation => "horizon.extras.chat_animation.tooltip",
            Item::ChatIndicator => "horizon.extras.chat_indicator.tooltip",
            Item::WheelCyclesSettings => "horizon.extras.wheel_cycles_settings.tooltip",
            Item::CosmeticsMine => "horizon.extras.cosmetics_mine.tooltip",
            Item::CosmeticsOthers => "horizon.extras.cosmetics_others.tooltip",
            Item::ShulkdsHotbar => "horizon.extras.shulkds_hotbar.tooltip",
            Item::ShulkdsHotbarDragOnly => "horizon.extras.shulkds_hotbar_drag_only.tooltip",
            Item::ShulkdsClassicCrafting => "horizon.extras.shulkds_classic_crafting.tooltip",
            Item::ShulkdsClassicInventory => "horizon.extras.shulkds_classic_inventory.tooltip",
            Item::ShulkdsAutoUpdates => "horizon.extras.shulkds_auto_updates.tooltip",
            Item::ShulkdsLidSleep => "horizon.extras.shulkds_lid_sleep.tooltip",
            Item::ShulkdsDarkMode => "horizon.extras.shulkds_dark_mode.tooltip",
            Item::ShulkdsPanorama => "horizon.extras.shulkds_panorama.tooltip",
            Item::ShulkdsBackdrop => "horizon.extras.shulkds_backdrop.tooltip",
            Item::QuickButton(_) => "cavernds.quick_button.tooltip",
        }
    }
    /// The caption in the current language (English when the key is missing).
    pub fn caption_text(self) -> String {
        crate::lang::get_or(self.caption_key(), self.caption())
    }
    /// The description in the current language (English when the key is missing).
    pub fn description_text(self) -> String {
        crate::lang::get_or(self.description_key(), self.description())
    }
    /// The English caption: the fallback of [`Item::caption_text`], and the text of
    /// `horizon.extras.*` in en_us.json.
    pub fn caption(self) -> &'static str {
        match self {
            Item::Fullbright => "Fullbright",
            Item::DynamicLights => "Dynamic lights",
            Item::OwnNameTag => "Own name tag",
            Item::HideBlockParticles => "Hide block-break particles",
            Item::AutoReconnect => "Auto-reconnect",
            Item::UiSoundReserve => "Keep channels for UI sounds",
            Item::MusicPage => "Music page",
            Item::MouseTweaks => "Mouse Tweaks controls",
            Item::MouseTweaksWheel => "Scroll wheel moves items",
            Item::Sort => "Sort buttons",
            Item::SortKey => "Sort key",
            Item::ChatAnimation => "Smooth chat",
            Item::ChatIndicator => "Message indicator",
            Item::NoAi => "No AI",
            Item::AgentControl => "Agent Control",
            Item::ReproKeys => "Recording shortcuts",
            Item::DiscordPresence => "Discord Rich Presence",
            Item::Splitscreen => "Splitscreen",
            Item::WheelCyclesSettings => "Scroll wheel changes settings",
            Item::CosmeticsMine => "My cosmetics",
            Item::CosmeticsOthers => "Other players' cosmetics",
            Item::ShulkdsHotbar => "Hotbar Position",
            Item::ShulkdsHotbarDragOnly => "Drag-Only Hotbar",
            Item::ShulkdsClassicCrafting => "Classic Crafting",
            Item::ShulkdsClassicInventory => "Classic Inventory",
            Item::ShulkdsAutoUpdates => "Auto Updates",
            Item::ShulkdsLidSleep => "Lid Sleep Mode",
            Item::ShulkdsDarkMode => "Dark Mode",
            Item::ShulkdsPanorama => "Title Panorama",
            Item::ShulkdsBackdrop => "Bottom Backdrop",
            Item::QuickButton(0) => "Quick Button 1",
            Item::QuickButton(1) => "Quick Button 2",
            Item::QuickButton(2) => "Quick Button 3",
            Item::QuickButton(3) => "Quick Button 4",
            Item::QuickButton(4) => "Quick Button 5",
            Item::QuickButton(_) => "Quick Button 6",
        }
    }
    /// The switch this setting belongs to: it does nothing while that is off.
    pub fn parent(self) -> Option<Item> {
        use Item::*;
        Some(match self {
            UiSoundReserve => return None,
            MouseTweaksWheel => MouseTweaks,
            SortKey => Sort,
            ChatIndicator => ChatAnimation,
            Fullbright
            | DynamicLights
            | OwnNameTag
            | HideBlockParticles
            | MouseTweaks
            | Sort
            | AutoReconnect
            | NoAi
            | AgentControl
            | ReproKeys
            | DiscordPresence
            | Splitscreen
            | ChatAnimation
            | WheelCyclesSettings
            | MusicPage
            | CosmeticsMine
            | CosmeticsOthers
            | ShulkdsHotbar
            | ShulkdsHotbarDragOnly
            | ShulkdsClassicCrafting
            | ShulkdsClassicInventory
            | ShulkdsAutoUpdates
            | ShulkdsLidSleep
            | ShulkdsDarkMode
            | ShulkdsPanorama
            | ShulkdsBackdrop
            | QuickButton(_) => {
                return None;
            }
        })
    }
    /// The English description: the fallback of [`Item::description_text`].
    pub fn description(self) -> &'static str {
        match self {
            Item::Fullbright => "Show blocks and entities at full light, even in dark areas.",
            Item::DynamicLights => {
                "Torches and other light sources held, dropped or on fire light the blocks around them."
            }
            Item::OwnNameTag => {
                "Shows your name above your head in third person, as other players see it. Hidden when the server hides your team's names or you're invisible."
            }
            Item::HideBlockParticles => {
                "Hides the debris particles that burst from a broken block and crumble off the one you mine. Other particles stay."
            }
            Item::AutoReconnect => {
                "Rejoins a server after a lost connection or a restart, never after a kick or ban."
            }
            Item::UiSoundReserve => {
                "Sounds in the world leave 16 of the 247 sound channels free, so a flood of them (a big explosion) can't silence menu clicks."
            }
            Item::MusicPage => {
                "Music & Sounds gets a Music... page: play any built-in track now, or turn one off so the game stops picking it. Nothing changes until you turn a track off."
            }
            Item::MouseTweaks => {
                "Right-drag places one per slot, left-drag gathers the held item, Shift + left-drag moves every slot."
            }
            Item::MouseTweaksWheel => {
                "Down sends one item of the slot to the other side, up brings one back."
            }
            Item::Sort => {
                "Sorts the inventory, chests, barrels, ender chests and shulker boxes in creative tab order, merging stacks."
            }
            Item::SortKey => {
                "Sorts the part under the cursor. Click, then press a key; Escape unbinds it."
            }
            Item::ChatAnimation => {
                "A new chat line slides in from the left while it fades in, instead of appearing whole."
            }
            Item::ChatIndicator => "The coloured bar at the left of a chat line.",
            Item::NoAi => {
                "Hides and turns off every AI feature: agent control, horizon-ctl and the MCP servers. The launcher's switch too."
            }
            Item::DiscordPresence => {
                "Shows Playing Horizon on your Discord profile while Discord runs: menus, single player or multiplayer, the dimension and the time played. Never a world's name or a server's address."
            }
            Item::Splitscreen => {
                "In a world, another controller can join as a new player: press A when it asks, then pick a profile and where to play."
            }
            Item::AgentControl => {
                "Your own AI agent can play this game through horizon-ctl or an MCP client, on this device only."
            }
            Item::ReproKeys => {
                "F3+R starts or stops a repro recording and F3+E writes its bundle. Off by default: a recording copies the world."
            }
            Item::CosmeticsMine => {
                "Shows the cosmetics you wear on your own player, in third person and the inventory."
            }
            Item::CosmeticsOthers => {
                "Shows the cosmetics other players wear. Off, the game never asks what they wear."
            }
            Item::WheelCyclesSettings => {
                "The scroll wheel over a button in the settings changes its value, as in vanilla. Off, the wheel only scrolls the list."
            }
            Item::ShulkdsHotbar => {
                "Choose where the gameplay hotbar appears: bottom of the bottom screen, top of the bottom screen, or classic under the XP bar on the top screen."
            }
            Item::ShulkdsHotbarDragOnly => {
                "Only replace or move hotbar items by dragging and dropping. Tapping the bottom hotbar on the Inventory tab quick-switches your held item instead."
            }
            Item::ShulkdsClassicCrafting => {
                "Use the classic Java manual 2x2 and 3x3 crafting grid with the recipe book instead of the Console Edition tabbed crafting menu."
            }
            Item::ShulkdsClassicInventory => {
                "Open the classic Survival and Creative inventory menus on the top screen when pressing Y/E instead of the bottom-screen touch inventory and Console Creative catalog."
            }
            Item::ShulkdsAutoUpdates => {
                "Check GitHub Releases when CavernDS starts and prompt to download and install new updates."
            }
            Item::ShulkdsLidSleep => {
                "Put CavernDS into low-power sleep when closing your clamshell handheld: wake onto the Pause menu, resume straight into gameplay like a 3DS, or turn lid sleep off."
            }
            Item::ShulkdsDarkMode => {
                "Use dark gray panels, tabs, and menus across all CavernDS UIs instead of light gray."
            }
            Item::ShulkdsPanorama => {
                "Choose the rotating background panorama shown on the title screen."
            }
            Item::ShulkdsBackdrop => {
                "Choose the tiled block texture behind the bottom-screen dashboard and menus."
            }
            Item::QuickButton(_) => {
                "What this button in Quick Options does. The buttons sit two to a row, and each choice is used once."
            }
        }
    }
    /// The frame-time cost the main switch of an extra shows.
    pub fn cost(self) -> Option<crate::graphics_style::Cost> {
        use crate::graphics_style::Cost;
        match self {
            Item::Fullbright => Some(Cost::None),
            Item::UiSoundReserve => Some(Cost::None),
            Item::MusicPage => Some(Cost::None),
            Item::DynamicLights => Some(Cost::Low),
            Item::ChatAnimation => Some(Cost::None),
            Item::OwnNameTag
            | Item::HideBlockParticles
            | Item::AutoReconnect
            | Item::MouseTweaks
            | Item::Sort
            | Item::Splitscreen
            | Item::WheelCyclesSettings
            | Item::ShulkdsHotbar
            | Item::ShulkdsHotbarDragOnly
            | Item::ShulkdsClassicCrafting
            | Item::ShulkdsClassicInventory
            | Item::ShulkdsAutoUpdates
            | Item::ShulkdsLidSleep
            | Item::ShulkdsDarkMode
            | Item::ShulkdsPanorama
            | Item::ShulkdsBackdrop => Some(Cost::None),
            Item::CosmeticsMine | Item::CosmeticsOthers => Some(Cost::Low),
            _ => None,
        }
    }
    /// On/off items and their value.
    pub fn switch(self, e: &Extras) -> Option<bool> {
        Some(match self {
            Item::Fullbright => e.fullbright,
            Item::DynamicLights => e.dynamic_lights,
            Item::OwnNameTag => e.own_name_tag,
            Item::HideBlockParticles => e.hide_block_particles,
            Item::AutoReconnect => e.auto_reconnect,
            Item::UiSoundReserve => e.ui_sound_reserve,
            Item::MusicPage => e.music_page,
            Item::MouseTweaks => e.mouse_tweaks,
            Item::MouseTweaksWheel => e.mouse_tweaks_wheel,
            Item::Sort => e.sort,
            Item::ChatAnimation => e.chat_animation,
            Item::ChatIndicator => e.chat_indicator,
            Item::NoAi => e.no_ai,
            Item::AgentControl => e.agent_control,
            Item::ReproKeys => e.repro_keys,
            Item::DiscordPresence => e.discord_presence,
            Item::Splitscreen => e.splitscreen,
            Item::WheelCyclesSettings => e.wheel_cycles_settings,
            Item::CosmeticsMine => e.cosmetics_mine,
            Item::CosmeticsOthers => e.cosmetics_others,
            Item::ShulkdsHotbarDragOnly => e.shulkds_hotbar_drag_only,
            Item::ShulkdsClassicCrafting => e.shulkds_classic_crafting,
            Item::ShulkdsClassicInventory => e.shulkds_classic_inventory,
            Item::ShulkdsAutoUpdates => e.shulkds_auto_updates,
            Item::ShulkdsDarkMode => e.shulkds_dark_mode,
            _ => return None,
        })
    }
    /// The value of the other items, as their button shows it.
    pub fn value(self, e: &Extras) -> String {
        match self {
            Item::SortKey => crate::keybinds::display_name(&e.sort_key).plain(),
            Item::ShulkdsHotbar => {
                crate::lang::get_or(e.shulkds_hotbar.label_key(), e.shulkds_hotbar.short_label())
            }
            Item::ShulkdsLidSleep => crate::lang::get_or(
                e.shulkds_lid_sleep.label_key(),
                e.shulkds_lid_sleep.short_label(),
            ),
            Item::ShulkdsPanorama => e.shulkds_panorama.label().to_owned(),
            Item::ShulkdsBackdrop => e.shulkds_backdrop.label().to_owned(),
            Item::QuickButton(at) => e.quick_buttons[usize::from(at).min(5)].label(),
            other => match other.switch(e) {
                Some(true) => crate::lang::get_or("On", "On"),
                _ => crate::lang::get_or("Off", "Off"),
            },
        }
    }
    /// A click (`_back` for the right button: every item left is a switch,
    /// so both flip it). The sort key binds instead.
    pub fn cycle(self, e: &mut Extras, back: bool) {
        match self {
            Item::Fullbright => e.fullbright = !e.fullbright,
            Item::DynamicLights => e.dynamic_lights = !e.dynamic_lights,
            Item::OwnNameTag => e.own_name_tag = !e.own_name_tag,
            Item::HideBlockParticles => e.hide_block_particles = !e.hide_block_particles,
            Item::AutoReconnect => e.auto_reconnect = !e.auto_reconnect,
            Item::UiSoundReserve => e.ui_sound_reserve = !e.ui_sound_reserve,
            Item::MusicPage => e.music_page = !e.music_page,
            Item::MouseTweaks => e.mouse_tweaks = !e.mouse_tweaks,
            Item::MouseTweaksWheel => e.mouse_tweaks_wheel = !e.mouse_tweaks_wheel,
            Item::Sort => e.sort = !e.sort,
            Item::ChatAnimation => e.chat_animation = !e.chat_animation,
            Item::ChatIndicator => e.chat_indicator = !e.chat_indicator,
            Item::NoAi => e.no_ai = !e.no_ai,
            Item::AgentControl => e.agent_control = !e.agent_control,
            Item::ReproKeys => e.repro_keys = !e.repro_keys,
            Item::DiscordPresence => e.discord_presence = !e.discord_presence,
            Item::Splitscreen => e.splitscreen = !e.splitscreen,
            Item::WheelCyclesSettings => e.wheel_cycles_settings = !e.wheel_cycles_settings,
            Item::CosmeticsMine => e.cosmetics_mine = !e.cosmetics_mine,
            Item::CosmeticsOthers => e.cosmetics_others = !e.cosmetics_others,
            Item::ShulkdsHotbar => e.shulkds_hotbar = e.shulkds_hotbar.cycle(back),
            Item::ShulkdsHotbarDragOnly => {
                e.shulkds_hotbar_drag_only = !e.shulkds_hotbar_drag_only;
            }
            Item::ShulkdsClassicCrafting => {
                e.shulkds_classic_crafting = !e.shulkds_classic_crafting
            }
            Item::ShulkdsClassicInventory => {
                e.shulkds_classic_inventory = !e.shulkds_classic_inventory;
            }
            Item::ShulkdsAutoUpdates => e.shulkds_auto_updates = !e.shulkds_auto_updates,
            Item::ShulkdsLidSleep => e.shulkds_lid_sleep = e.shulkds_lid_sleep.cycle(back),
            Item::ShulkdsDarkMode => e.shulkds_dark_mode = !e.shulkds_dark_mode,
            Item::ShulkdsPanorama => e.shulkds_panorama = e.shulkds_panorama.cycle(back),
            Item::ShulkdsBackdrop => e.shulkds_backdrop = e.shulkds_backdrop.cycle(back),
            // The next one that none of the six is.
            Item::QuickButton(at) => {
                let at = usize::from(at).min(5);
                let all = QuickButton::ALL;
                let now = all
                    .iter()
                    .position(|b| *b == e.quick_buttons[at])
                    .unwrap_or(0);
                let free = (1..all.len())
                    .map(|n| all[(now + if back { all.len() - n } else { n }) % all.len()])
                    .find(|b| !e.quick_buttons.contains(b));
                if let Some(next) = free {
                    e.quick_buttons[at] = next;
                }
            }
            Item::SortKey => {}
        }
    }
    /// The key name the options screen waits on for a key item.
    pub fn key_name(self) -> Option<&'static str> {
        match self {
            Item::SortKey => Some(SORT_KEY),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_buttons_stay_six_different_ones() {
        let different = |b: &[QuickButton; 6]| (1..6).all(|i| !b[..i].contains(&b[i]));
        let mut e = Extras::default();
        for step in 0..40u8 {
            Item::QuickButton(step % 6).cycle(&mut e, step % 4 == 3);
            assert!(different(&e.quick_buttons), "{:?}", e.quick_buttons);
            assert_eq!(Extras::parse(&e.serialize()), e);
        }
        // Forward, then back, is where it was.
        let before = e.clone();
        Item::QuickButton(2).cycle(&mut e, false);
        assert_ne!(e, before);
        Item::QuickButton(2).cycle(&mut e, true);
        assert_eq!(e, before);
        let odd = Extras::parse("quickButtons:camera,camera,nothing,fsr\n").quick_buttons;
        assert!(different(&odd));
        assert_eq!((odd[0], odd[3]), (QuickButton::Camera, QuickButton::Fsr));
    }

    #[test]
    fn everything_is_off_by_default_and_round_trips() {
        let d = Extras::default();
        assert!(!d.fullbright && !d.dynamic_lights);
        assert!(!d.zoom && !d.fps && !d.keystrokes && !d.minimap && !d.auto_reconnect);
        assert!(!d.mouse_tweaks && !d.sort && !d.own_name_tag && !d.ui_sound_reserve);
        assert!(!d.hide_block_particles);
        assert!(!d.music_page && d.music_off.is_empty());
        assert!(d.discord_presence && d.wheel_cycles_settings);
        assert_eq!(Extras::parse(""), d);
        assert_eq!(Extras::parse(&d.serialize()), d);
        let mut e = d.clone();
        Item::Fullbright.cycle(&mut e, false);
        assert_eq!(Item::Fullbright.switch(&e), Some(true));
        Item::DynamicLights.cycle(&mut e, false);
        assert_eq!(Item::DynamicLights.switch(&e), Some(true));
        assert_eq!(Extras::parse(&e.serialize()), e);
        e.zoom = true;
        e.zoom_key = "key.keyboard.c".into();
        e.zoom_level = 6;
        e.fps_corner = Corner::BottomRight;
        e.keystrokes = true;
        e.keystrokes_cps = false;
        e.moved = vec!["fps_overlay".into(), "keystrokes".into()];
        e.minimap = true;
        e.minimap_size = 128;
        e.minimap_round = true;
        e.minimap_zoom = 0.5;
        e.minimap_rotate = true;
        e.minimap_corner = Corner::BottomLeft;
        e.auto_reconnect = true;
        Item::OwnNameTag.cycle(&mut e, false);
        assert_eq!(Item::OwnNameTag.switch(&e), Some(true));
        assert_eq!(Item::HideBlockParticles.switch(&e), Some(false));
        Item::HideBlockParticles.cycle(&mut e, false);
        assert!(e.hide_block_particles);
        assert_eq!(Item::HideBlockParticles.switch(&e), Some(true));
        let only = Extras::parse("hideBlockParticles:true\n");
        assert!(only.hide_block_particles && !only.own_name_tag);
        e.mouse_tweaks = true;
        e.mouse_tweaks_wheel = false;
        e.sort = true;
        e.sort_key = "key.keyboard.r".into();
        e.chat_animation = true;
        e.chat_indicator = false;
        e.discord_presence = false;
        assert!(!e.splitscreen);
        Item::Splitscreen.cycle(&mut e, false);
        assert_eq!(Item::Splitscreen.switch(&e), Some(true));
        Item::WheelCyclesSettings.cycle(&mut e, false);
        assert_eq!(Item::WheelCyclesSettings.switch(&e), Some(false));
        e.music_off = vec![
            "minecraft:music/game/calm1".into(),
            "minecraft:music.menu".into(),
        ];
        assert!(!e.music_page);
        Item::MusicPage.cycle(&mut e, false);
        assert_eq!(Item::MusicPage.switch(&e), Some(true));
        assert_eq!(Extras::parse(&e.serialize()), e);
    }

    #[test]
    fn bad_lines_keep_defaults() {
        let e = Extras::parse("zoom:maybe\nzoomLevel:99\nfpsCorner:middle\nzoomKey:z\nnoise");
        assert!(!e.zoom);
        assert_eq!(e.zoom_level, 10);
        assert_eq!(e.fps_corner, Corner::TopLeft);
        assert_eq!(e.zoom_key, "key.keyboard.z");
    }

    #[test]
    fn a_mods_zoom_eases_like_the_spyglass() {
        // Camera.tickFov halves the distance to the target each tick.
        let mut camera = crate::camera::Camera::default();
        camera.tick(None, 1.0);
        for _ in 0..30 {
            camera.tick(None, 1.0);
        }
        let target = fov_target(1.0, 4.0);
        camera.tick(None, target);
        let first = camera.calculate_fov(1.0, 70, 1.0, None, Default::default(), false);
        assert!((first - 70.0 * 0.625).abs() < 1e-3, "{first}");
        for _ in 0..30 {
            camera.tick(None, target);
        }
        let settled = camera.calculate_fov(1.0, 70, 1.0, None, Default::default(), false);
        assert!((settled - 70.0 / 4.0).abs() < 1e-3, "{settled}");
        // Deeper than the 0.1 floor stops there, as vanilla clamps.
        for _ in 0..30 {
            camera.tick(None, fov_target(1.0, 20.0));
        }
        let floor = camera.calculate_fov(1.0, 70, 1.0, None, Default::default(), false);
        assert!((floor - 7.0).abs() < 1e-3, "{floor}");
    }

    #[test]
    fn fps_counter_reports_rate_minimum_and_low() {
        let mut c = FpsCounter::default();
        let mut t = 0.0;
        // Two seconds at 100 fps with one 50 ms hitch.
        for i in 0..200 {
            let ms = if i == 150 { 50.0 } else { 10.0 };
            t += f64::from(ms) / 1000.0;
            c.record(t, ms);
        }
        c.computed_at = f64::NEG_INFINITY;
        c.record(t + 0.01, 10.0);
        let r = c.reading();
        assert!((95..=101).contains(&r.fps), "{r:?}");
        assert_eq!(r.min, 20);
        assert_eq!(r.low, 100, "one frame in 200 is under the 1% mark");
        // Hitches beyond 1% of frames pull the 1% low down.
        let mut c = FpsCounter::default();
        let mut t = 0.0;
        for i in 0..100 {
            let ms = if i % 25 == 0 { 40.0 } else { 10.0 };
            t += f64::from(ms) / 1000.0;
            c.record(t, ms);
        }
        c.computed_at = f64::NEG_INFINITY;
        c.record(t, 10.0);
        assert_eq!(c.reading().low, 25);
    }

    #[test]
    fn old_frames_leave_the_window() {
        let mut c = FpsCounter::default();
        c.record(0.0, 100.0);
        for i in 1..=700 {
            c.record(f64::from(i) / 100.0, 10.0);
        }
        assert_eq!(c.reading().min, 100, "the 100 ms frame is 7 s old");
    }

    #[test]
    fn cps_counts_the_last_second() {
        let mut cps = Cps::default();
        for i in 0..10 {
            cps.click(f64::from(i) * 0.1);
        }
        assert_eq!(cps.per_second(0.95), 10);
        assert_eq!(cps.per_second(1.25), 7);
        assert_eq!(cps.per_second(3.0), 0);
    }

    #[test]
    fn items_cycle_through_their_values() {
        let mut e = Extras::default();
        Item::Sort.cycle(&mut e, true);
        assert_eq!(Item::Sort.value(&e), "On");
        // The minimap's old keys still parse, for the move to its mod.
        assert_eq!(
            Extras::parse("minimapSize:7\nminimapZoom:3").minimap_zoom,
            1.0
        );
        for item in rows().into_iter().flatten() {
            assert!(!item.caption().is_empty() && !item.description().is_empty());
        }
    }

    #[test]
    fn shulkds_extras_default_and_round_trip() {
        let mut e = Extras::default();
        assert_eq!(
            e.shulkds_hotbar,
            crate::dual_screen::HotbarPosition::BottomScreenBottom
        );
        assert!(!e.shulkds_hotbar_drag_only);
        assert!(!e.shulkds_dark_mode);
        assert!(!e.shulkds_classic_crafting);
        assert!(!e.shulkds_classic_inventory);
        assert!(e.shulkds_auto_updates);
        assert_eq!(e.shulkds_lid_sleep, crate::dual_screen::LidSleepMode::Pause);

        Item::ShulkdsHotbar.cycle(&mut e, false);
        assert_eq!(
            e.shulkds_hotbar,
            crate::dual_screen::HotbarPosition::BottomScreenTop
        );
        Item::ShulkdsHotbar.cycle(&mut e, false);
        assert_eq!(
            e.shulkds_hotbar,
            crate::dual_screen::HotbarPosition::TopScreenClassic
        );
        Item::ShulkdsLidSleep.cycle(&mut e, false);
        assert_eq!(
            e.shulkds_lid_sleep,
            crate::dual_screen::LidSleepMode::InstantResume
        );
        Item::ShulkdsHotbarDragOnly.cycle(&mut e, false);
        Item::ShulkdsClassicCrafting.cycle(&mut e, false);
        Item::ShulkdsClassicInventory.cycle(&mut e, false);
        Item::ShulkdsAutoUpdates.cycle(&mut e, false);
        assert!(e.shulkds_hotbar_drag_only);
        assert!(e.shulkds_classic_crafting);
        assert!(e.shulkds_classic_inventory);
        assert!(!e.shulkds_auto_updates);
        assert_eq!(Extras::parse(&e.serialize()), e);
    }
}
