use super::*;
use std::collections::VecDeque;
use std::time::Instant;

use crate::creature::Player;
use crate::creature::PlayerEconomy;
use crate::creature::PlayerInventory;
use crate::creature::PlayerSkills;
use crate::creature::PlayerSocial;
use crate::creature::{CreatureBase, Outfit};
use tfs_rust_common::PlayerGuid;
use tfs_rust_common::Position;
use tfs_rust_common::enums::{CombatType, Direction, SkullType};

fn minimal_player(next_action_until: Option<u64>) -> Player {
    Player {
        base: CreatureBase {
            name: "t".into(),
            position: Position::new(0, 0, 7),
            direction: Direction::North,
            health: 100,
            max_health: 100,
            outfit: Outfit::default(),
            speed: 220,
            base_speed: 220,
            var_speed: 0,
            skull: SkullType::None,
            drunkenness: 0,
            active_conditions: Vec::new(),
            walk_queue: VecDeque::new(),
            walk_destinations: VecDeque::new(),
            last_step: None,
            last_step_cost: 1,
            last_step_ground_speed: 150,
            next_wakeup: None,
            last_step_server_ms: None,
            earliest_walk_server_ms: 0,
            earliest_spell_server_ms: 0,
            earliest_multiuse_server_ms: 0,
            cancel_next_walk: false,
            force_update_follow_path: false,
            walk_update_ticks: 0,
            is_updating_path: false,
            has_follow_path: false,
            movement_blocked: false,
            stairhop_blocked_until: None,
            follow_target: None,
            attack_target: None,
            attack_target_wire: 0,
            master: None,
            master_is_player: false,
            summoned_creatures: 0,
            damage_map: Default::default(),
            last_hit_by: None,
            last_damage_type: CombatType::Physical,
            poison_damage_origin: None,
            fire_damage_origin: None,
            energy_damage_origin: None,
            earliest_attack_ms: 0,
            latest_attack_round: 0,
            earliest_defend_ms: 0,
            last_defend_ms: 0,
            learning_points: 0,
            todo: Default::default(),
            chase_mode: Default::default(),
            last_auto_walk_armed_ms: u64::MAX,
            drop_loot: true,
            skill_loss: true,
            is_dead: false,
            logging_out: false,
            logout_allowed: false,
        },
        account_id: 1,
        guid: PlayerGuid::new(1),
        account_type: 1,
        group_id: 1,
        set_max_speed: false,
        sex: crate::creature::PlayerSex::Male,
        vocation_id: 1,
        vocation_profile: crate::creature::vocation::VocationProfile::none_vocation(),
        level: 50,
        experience: 0,
        mana: 100,
        max_mana: 100,
        capacity: 100,
        inventory: PlayerInventory::default(),
        skills: PlayerSkills::with_levels(10, 10, 10, 10, 10, 10, 10, 10),
        economy: PlayerEconomy {
            balance: 0,
            soul: 100,
        },
        social: PlayerSocial::default(),
        town_id: 1,
        premium_ends_at: 0,
        stamina_minutes: 0,
        stamina_rest_ms: 0,
        stamina_hunt_ms: 0,
        offline_training_ms: 0,
        riding: Default::default(),
        spell_cooldown_end: HashMap::new(),
        spell_group_cooldown_end: HashMap::new(),
        operating_system: 0,
        otclient_v8: 0,
        ghost_mode: false,
        lastip: 0,
        equipment_slots: std::array::from_fn(|_| None),
        inventory_weight: 0,
        items_light: crate::creature::LightMix::default(),
        internal_light: crate::creature::LightInfo::default(),
        inventory_abilities: [false; 11],
        dact_skills: [0; 7],
        mdact_skills: [0; 7],
        last_combat_weapons: Default::default(),
        var_stats: [0; 4],
        condition_suppressions: 0,
        shop_owner: None,
        shop_items: Vec::new(),
        shop_messages: tfs_rust_content::npcs::NpcShopMessages::default(),
        shop_bag_item_id: 1988,
        shop_bag_price: 0,
        shop_told: None,
        vip_list: Vec::new(),
        outfits: Vec::new(),
        health_hidden: false,
        last_activity: Instant::now(),
        last_command_round: 0,
        last_action_round: 0,
        food_remaining: 0,
        item_regen_interval: 0,
        soul_cycle: 0,
        soul_count: 0,
        soul_max_count: 0,
        earliest_logout_round: 0,
        attacked_players: Vec::new(),
        former_attacked_players: Vec::new(),
        aggressor: false,
        former_aggressor: false,
        former_logout_round: 0,
        playerkiller_end: 0,
        murder_timestamps: [0; 20],
        last_ping_sent: Instant::now(),
        last_pong_at: Instant::now(),
        next_action_until,
        walk_action: None,
        depot_chests: HashMap::new(),
        depot_lockers: HashMap::new(),
        inbox_root: None,
        store_inbox_root: None,
        last_depot_id: -1,
        persist: None,
        fist_defense: 0,
        fist_attack: 0,
        attack_mode: Default::default(),
        secure_mode: false,
        earliest_protection_zone_round: 0,
        client_icons: 0,
        client_skills: None,
        talk_guard: Default::default(),
        blessings: 0,
        exact_lethal_blow: false,
        amulet_of_loss_saved: false,
        death_unjustified: Default::default(),
        registered_creature_events: Default::default(),
        skill_rate_carry: Default::default(),
    }
}

// Phase 4: `can_cast_instant_blocks_while_next_action_in_future` deleted — the 1098
// `nextAction` gate was removed; both eras use `EarliestSpellTime` (covered by the 772
// test below).

#[test]
fn can_cast_instant_772_blocks_on_earliest_spell_time() {
    let spell = SpellDefinition {
        id: 1,
        level: 1,
        mana: 0,
        soul: 0,
        cooldown_ticks: 0,
        group_id: 0,
        group_cooldown_ticks: 0,
        vocation_mask: 0xFFFF_FFFF,
    };
    let now_tick: u64 = 1_000;
    let mut p = minimal_player(None);
    p.base.earliest_spell_server_ms = now_tick + 500;
    assert_eq!(
        can_cast_instant(&p, &spell, now_tick),
        Err(SpellFailReason::NextAction)
    );
    p.base.earliest_spell_server_ms = now_tick;
    assert!(can_cast_instant(&p, &spell, now_tick).is_ok());
}

fn fake_cid(n: u64) -> CreatureId {
    CreatureId::from(slotmap::KeyData::from_ffi(n))
}

#[test]
fn attack_rune_target_is_the_oldest_non_self() {
    let (caster, a, b) = (fake_cid(1), fake_cid(2), fake_cid(3));
    let pick = |tile: &[CreatureId]| attack_rune_tile_target(caster, tile);
    assert_eq!(pick(&[caster, a, b]), Some(a));
    assert_eq!(pick(&[b, caster, a]), Some(b));
    assert_eq!(pick(&[caster]), Some(caster));
    assert_eq!(pick(&[]), None);
}

#[test]
fn healing_rune_target_prefers_the_caster_or_the_top() {
    let (caster, a, b) = (fake_cid(1), fake_cid(2), fake_cid(3));
    let pick =
        |tile: &[CreatureId], seed, prefer| healing_rune_tile_target(caster, tile, seed, prefer);
    assert_eq!(pick(&[caster, a], Some(a), true), Some(caster));
    assert_eq!(pick(&[caster, a], None, false), Some(a), "7.4: the top");
    assert_eq!(
        pick(&[a, caster], None, false),
        Some(caster),
        "on top yourself"
    );
    for prefer in [true, false] {
        assert_eq!(pick(&[a, b], Some(a), prefer), Some(a), "the one used on");
        assert_eq!(pick(&[a, b], None, prefer), Some(b), "a map click: the top");
        assert_eq!(pick(&[], Some(a), prefer), None);
    }
}

#[test]
fn rune_magic_level_ok_respects_required_and_all_spells() {
    assert!(!rune_magic_level_ok(4, 15, false));
    assert!(rune_magic_level_ok(15, 15, false));
    assert!(rune_magic_level_ok(0, 15, true));
    assert_eq!(required_rune_magic_level(15, 4), 15);
    assert_eq!(required_rune_magic_level(0, 4), 4);
}
