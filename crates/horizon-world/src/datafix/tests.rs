use super::*;
use crate::nbt::parse_snbt;

fn snbt(s: &str) -> Tag {
    parse_snbt(s).unwrap().0
}

#[test]
fn current_data_is_left_alone() {
    let mut tag = snbt("{DataVersion: 5141, Status: \"minecraft:full\"}");
    let before = tag.clone();
    update_chunk(&mut tag, "minecraft:overworld", Some("minecraft:noise"));
    assert_eq!(tag, before);
}

#[test]
fn item_stacks_of_1_20_take_components() {
    let mut player = snbt(
        "{DataVersion: 3465, Inventory: [{Slot: 0b, id: \"minecraft:diamond_sword\", Count: 1b, \
         tag: {Damage: 5, display: {Name: '{\"text\":\"Blade\"}'}}}]}",
    );
    update_player(&mut player);
    let stack = &dynamic::stream(player.get("Inventory"))[0];
    assert_eq!(
        dynamic::as_str(stack.get("id")).as_deref(),
        Some("minecraft:diamond_sword")
    );
    assert_eq!(stack.get("count"), Some(&Tag::Int(1)));
    let components = stack.get("components").expect("components");
    assert_eq!(components.get("minecraft:damage"), Some(&Tag::Int(5)));
    assert_eq!(
        components.get("minecraft:custom_name"),
        Some(&Tag::compound([("text", dynamic::string("Blade"))]))
    );
}

#[test]
fn level_data_of_1_20_moves_to_the_new_fields() {
    let mut level = snbt(
        "{DataVersion: 3465, Difficulty: 3b, DifficultyLocked: 1b, hardcore: 0b, SpawnX: 1, SpawnY: 64, SpawnZ: -3, \
         SpawnAngle: 90.0f, GameRules: {doFireTick: \"false\", keepInventory: \"true\", randomTickSpeed: \"5\"}}",
    );
    update(Ty::Level, &mut level, 3465, CURRENT);
    let settings = level
        .get("difficulty_settings")
        .expect("difficulty settings");
    assert_eq!(
        dynamic::as_str(settings.get("difficulty")).as_deref(),
        Some("hard")
    );
    assert_eq!(settings.get("locked"), Some(&Tag::Byte(1)));
    let rules = level.get("game_rules").expect("game rules");
    assert_eq!(rules.get("minecraft:keep_inventory"), Some(&Tag::Byte(1)));
    assert_eq!(rules.get("minecraft:random_tick_speed"), Some(&Tag::Int(5)));
    assert_eq!(
        rules.get("minecraft:fire_spread_radius_around_player"),
        Some(&Tag::Int(0))
    );
    assert_eq!(
        level.get("spawn").and_then(|s| s.get("pos")),
        Some(&Tag::IntArray(vec![1, 64, -3]))
    );
}

#[test]
fn block_states_take_their_new_field_names() {
    let mut chunk = snbt(
        "{DataVersion: 4903, Status: \"minecraft:full\", sections: [{Y: 0b, block_states: \
         {palette: [{Name: \"minecraft:chain\", Properties: {axis: \"y\"}}]}}]}",
    );
    update_chunk(&mut chunk, "minecraft:the_nether", Some("minecraft:noise"));
    let section = &dynamic::stream(chunk.get("sections"))[0];
    let state = &dynamic::stream(section.get("block_states").and_then(|b| b.get("palette")))[0];
    assert_eq!(
        dynamic::as_str(state.get("id")).as_deref(),
        Some("minecraft:chain")
    );
    assert!(state.get("properties").is_some());
    assert_eq!(chunk.get("DataVersion"), Some(&Tag::Int(CURRENT)));
}

#[test]
fn move_noise_biomes_updates_chunk_status_and_retrogen() {
    let mut full = snbt(
        "{Status: \"minecraft:full\", sections: [{biomes: {palette: [\"minecraft:plains\"]}}]}",
    );
    update(Ty::Chunk, &mut full, 5023, 5136);
    assert_eq!(
        full.get("status"),
        Some(&dynamic::string("minecraft:noise_biomes"))
    );
    assert!(full.get("Status").is_none());
    assert_eq!(
        full.get("retrogen"),
        Some(&snbt(
            "{statuses_to_rerun: [\"minecraft:biomes\"], target_status: \"minecraft:full\"}",
        ))
    );
    let section = &dynamic::stream(full.get("sections"))[0];
    assert_eq!(
        section.get("noise_biomes"),
        Some(&snbt("{palette: [\"minecraft:plains\"]}")),
    );
    assert!(section.get("biomes").is_none());

    let mut empty = snbt(
        "{Status: \"minecraft:structure_starts\", sections: [{biomes: {palette: [\"minecraft:plains\"]}}]}",
    );
    update(Ty::Chunk, &mut empty, 5023, 5136);
    assert_eq!(
        empty.get("status"),
        Some(&dynamic::string("minecraft:structure_starts"))
    );
    assert!(empty.get("retrogen").is_none());

    let mut existing = snbt(
        "{Status: \"minecraft:full\", below_zero_retrogen: {target_status: \"minecraft:full\"}}",
    );
    update(Ty::Chunk, &mut existing, 5023, 5136);
    assert_eq!(
        existing.get("status"),
        Some(&dynamic::string("minecraft:noise_biomes"))
    );
    assert_eq!(
        existing.get("retrogen"),
        Some(&snbt(
            "{target_status: \"minecraft:full\", statuses_to_rerun: [\"minecraft:biomes\"], has_below_zero_retrogen: 1b}",
        )),
    );
}

/// `MoveNoiseBiomesFix.renameBiomesToNoiseBiomes`: 26.3's `biomes` stage is 26.4's
/// `noise_biomes`, which has no biomes to rerun, so no retrogen is added.
#[test]
fn a_chunk_saved_at_the_biomes_stage_moves_to_noise_biomes_without_retrogen() {
    let mut chunk = snbt("{Status: \"biomes\"}");
    update(Ty::Chunk, &mut chunk, 5023, 5136);
    assert_eq!(chunk, snbt("{status: \"minecraft:noise_biomes\"}"));
}

#[test]
fn blending_data_5122_uses_the_new_chunk_fields() {
    let mut chunk =
        snbt("{status: \"minecraft:features\", __context: {dimension: \"minecraft:overworld\"}}");
    update(Ty::Chunk, &mut chunk, 5116, 5136);
    assert_eq!(
        chunk.get("blending_data"),
        Some(&snbt("{min_section: -4, max_section: 20}")),
    );

    let mut retrogen = snbt(
        "{status: \"minecraft:noise_biomes\", retrogen: {target_status: \"minecraft:full\", has_below_zero_retrogen: 1b}, __context: {dimension: \"minecraft:overworld\"}}",
    );
    update(Ty::Chunk, &mut retrogen, 5116, 5136);
    assert_eq!(
        retrogen.get("blending_data"),
        Some(&snbt("{min_section: 0, max_section: 16}")),
    );
}

#[test]
fn fluid_tick_names_drop_the_flowing_variants() {
    let mut chunk = snbt(
        "{fluid_ticks: [{i: \"minecraft:flowing_water\"}, {i: \"flowing_lava\"}, {i: \"water\"}], UpgradeData: {neighbor_fluid_ticks: [{i: \"minecraft:flowing_water\"}]}}",
    );
    update(Ty::Chunk, &mut chunk, 5122, 5136);
    assert_eq!(
        chunk.get("fluid_ticks"),
        Some(&snbt(
            "[{i: \"minecraft:water\"}, {i: \"minecraft:lava\"}, {i: \"minecraft:water\"}]"
        )),
    );
    assert_eq!(
        chunk
            .get("UpgradeData")
            .and_then(|d| d.get("neighbor_fluid_ticks")),
        Some(&snbt("[{i: \"minecraft:water\"}]")),
    );
}

#[test]
fn default_component_sounds_are_added_without_overwriting_values() {
    let mut components = snbt(
        "{\"minecraft:equippable\": {equip_sound: \"custom:equip\"}, \"minecraft:consumable\": {}}",
    );
    update(Ty::DataComponents, &mut components, 5123, 5136);
    assert_eq!(
        components.get("minecraft:equippable"),
        Some(&snbt(
            "{equip_sound: \"custom:equip\", shearing_sound: \"minecraft:item.shears.snip\"}",
        )),
    );
    assert_eq!(
        components.get("minecraft:consumable"),
        Some(&snbt("{sound: \"minecraft:entity.generic.eat\"}")),
    );
}

/// V5121 types an ice ball's `Item` as an item stack, so 5125 reaches its components.
#[test]
fn an_ice_ball_s_item_gets_the_default_component_sounds() {
    let mut ice_ball = snbt(
        "{id: \"minecraft:ice_ball\", Item: {id: \"minecraft:snowball\", count: 1, components: {\"minecraft:consumable\": {}}}}",
    );
    update(Ty::Entity, &mut ice_ball, 5121, 5136);
    assert_eq!(
        ice_ball.get("Item").and_then(|i| i.get("components")),
        Some(&snbt(
            "{\"minecraft:consumable\": {sound: \"minecraft:entity.generic.eat\"}}"
        )),
    );
}

#[test]
fn legacy_entities_follow_the_26_4_fixers() {
    // Expected values read from vanilla 26.4's EntityCatSplitFix, EntityZombieVillagerTypeFix and
    // ParticleUnflatteningFix (the 26.3 versions dropped Trusting, started zombie types at the profession
    // and kept an upper-case particle id without its namespace).
    let upgrade = |old, s: &str| {
        let mut entity = snbt(s);
        update(Ty::Entity, &mut entity, old, 5136);
        entity
    };
    let ocelot = upgrade(
        1343,
        "{id: \"minecraft:ocelot\", CatType: 0, OwnerUUID: \"x\"}",
    );
    assert_eq!(ocelot.get("Trusting"), Some(&Tag::Byte(1)));
    let wild = upgrade(1343, "{id: \"minecraft:ocelot\", CatType: 0}");
    assert!(wild.get("Trusting").is_none());

    let zombie = upgrade(
        184,
        "{id: \"Zombie\", IsVillager: 1b, VillagerProfession: 2}",
    );
    assert_eq!(
        zombie.get("id"),
        Some(&snbt("\"minecraft:zombie_villager\""))
    );
    assert_eq!(
        dynamic::as_str(zombie.get("VillagerData").and_then(|d| d.get("profession"))).as_deref(),
        Some("minecraft:cleric")
    );
    let invalid = upgrade(
        184,
        "{id: \"Zombie\", IsVillager: 1b, VillagerProfession: 9}",
    );
    assert_eq!(invalid.get("id"), Some(&snbt("\"minecraft:zombie\"")));

    let cloud = upgrade(
        1343,
        "{id: \"minecraft:area_effect_cloud\", Particle: \"mobSpell\"}",
    );
    assert_eq!(
        dynamic::as_str(cloud.get("custom_particle").and_then(|p| p.get("type"))).as_deref(),
        Some("minecraft:mobSpell")
    );
}

/// `ClearLevelChunkHeightmapsFix` (5138) drops the four stored heightmaps and keeps the worldgen ones.
#[test]
fn chunk_heightmaps_saved_before_5138_are_cleared() {
    let mut chunk = snbt(
        "{Heightmaps: {WORLD_SURFACE: [L; 1L], OCEAN_FLOOR: [L; 2L], MOTION_BLOCKING: [L; 3L], MOTION_BLOCKING_NO_LEAVES: [L; 4L], WORLD_SURFACE_WG: [L; 5L], OCEAN_FLOOR_WG: [L; 6L]}}",
    );
    update(Ty::Chunk, &mut chunk, 5136, 5141);
    assert_eq!(
        chunk,
        snbt("{Heightmaps: {WORLD_SURFACE_WG: [L; 5L], OCEAN_FLOOR_WG: [L; 6L]}}"),
    );

    let mut newer = snbt("{Heightmaps: {WORLD_SURFACE: [L; 1L]}}");
    update(Ty::Chunk, &mut newer, 5138, 5141);
    assert_eq!(newer, snbt("{Heightmaps: {WORLD_SURFACE: [L; 1L]}}"));

    let mut none = snbt("{status: \"minecraft:full\"}");
    update(Ty::Chunk, &mut none, 5136, 5141);
    assert_eq!(none, snbt("{status: \"minecraft:full\"}"));
}
