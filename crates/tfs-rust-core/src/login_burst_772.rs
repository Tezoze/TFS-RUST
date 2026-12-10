//! 7.72 login burst, in the order `TPlayer::TPlayer` sends it (`crplayer.cc:197-221`):
//! `SendInitGame` + `SendRights`, `SendFullScreen`, `GraphicalEffect(EFFECT_ENERGY)`,
//! `LoadInventory` (`0x78` for each filled slot only), `NotifyChangeInventory`
//! (`SendPlayerData`), `SendAmbiente`, `AnnounceChangedCreature(LIGHT)`,
//! `SendPlayerSkills`, `SyncState` (`0xA2` only when the state is not zero),
//! `SendBuddies`. The login message comes from the `onLogin` script.
//!
//! Queues only: 7.72 sends it all at the end of the beat (`main.cc:455`).

use tfs_rust_common::ConnId;
use tfs_rust_net::outgoing::{send_extended_opcode, send_magic_effect};
use tfs_rust_net::outgoing_extra::send_world_light;

use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::login_out::{build_initial_map_packet, enqueue_inventory_item};
use tfs_rust_common::PlayerGuid;

/// `EFFECT_ENERGY` as the 7.72 client numbers it.
const EFFECT_ENERGY: u8 = 11;

pub(crate) fn enqueue_login_burst_772(
    world: &mut GameWorld,
    conn_id: ConnId,
    creature_id: CreatureId,
) {
    let (pid, pos, equipment_slots, vip_list, with_desc_inv, is_otclient, account_type, group_id) = {
        let Some(p) = world.creatures.player(creature_id) else {
            return;
        };
        let is_otclient =
            p.otclient_v8 != 0 || p.operating_system >= tfs_rust_common::CLIENTOS_OTCLIENT_LINUX;
        (
            p.guid,
            p.base.position,
            p.equipment_slots,
            p.vip_list.clone(),
            p.item_with_description(),
            is_otclient,
            p.account_type,
            p.group_id,
        )
    };

    // OTCv8 extended-opcode preamble, only for OTClient (not part of the 7.72 server).
    if is_otclient {
        world.enqueue_outgoing(conn_id, send_extended_opcode(0, "").into_bytes());
    }

    // `SendInitGame` (`0x0A`) then `SendRights` (`0x0B`).
    let server_beat = world.mechanics.profile.beat_ms.min(u32::from(u16::MAX)) as u16;
    let can_report_bugs = account_type >= 2;
    world.enqueue_encoded(
        conn_id,
        world
            .codec
            .encode_self_appear_login(pid.get(), server_beat, can_report_bugs, false),
    );
    let access = world
        .groups
        .groups
        .get(&group_id)
        .is_some_and(|group| group.access);
    let rights = if access {
        tfs_rust_net::codec::BanishmentRights::access_group()
    } else {
        tfs_rust_net::codec::BanishmentRights::default()
    };
    world.enqueue_encoded(conn_id, tfs_rust_net::codec::Codec772.encode_rights(rights));

    // `SendFullScreen` (`0x64`).
    let mut known = world.take_known_creatures_for_send(conn_id);
    world.reconcile_known_creatures_for_send(conn_id, &mut known);
    let map_bytes = build_initial_map_packet(world, creature_id, pos, &mut known);
    world.commit_known_creatures_after_send(conn_id, &known);
    world.replace_client_bodies_with_viewport(conn_id, creature_id);
    world.enqueue_outgoing(conn_id, map_bytes);

    // `GraphicalEffect(CrObject, EFFECT_ENERGY)`: spectators already got it when the
    // player was placed; this is the player's own copy.
    world.enqueue_outgoing(conn_id, send_magic_effect(pos, EFFECT_ENERGY).into_bytes());

    // `LoadInventory`: `SendSetInventory` only for slots that hold an object.
    for (idx, item_id) in equipment_slots.iter().take(10).enumerate() {
        if let Some(item_id) = *item_id {
            let slot = idx as u8 + 1;
            enqueue_inventory_item(world, conn_id, slot, item_id, with_desc_inv);
        }
    }

    world.update_player_items_light(creature_id, true);

    // `NotifyChangeInventory` ends with `SendPlayerData` (`cract.cc:1747`).
    world.send_player_stats(creature_id);

    // `SendAmbiente` then `AnnounceChangedCreature(CREATURE_LIGHT_CHANGED)` to every
    // spectator, the player included.
    let (wl_level, wl_color) = world.current_world_light();
    world.enqueue_outgoing(
        conn_id,
        send_world_light(wl_level, wl_color, false).into_bytes(),
    );
    world.change_creature_light(creature_id);

    world.send_player_skills(creature_id);

    // Saved conditions come back before `SyncState` reads them.
    world.reapply_persisted_condition_effects(creature_id);
    // `SyncState`: the client starts at state 0 and gets `0xA2` only when it differs.
    world.send_player_icons(creature_id);

    // `SendBuddies`.
    for e in &vip_list {
        let online = world
            .player_by_guid
            .contains_key(&PlayerGuid::new(e.player_id));
        let pkt = world.codec.encode_vip_entry(
            e.player_id,
            &e.name,
            &e.description,
            e.icon,
            e.notify,
            u8::from(online),
        );
        world.enqueue_encoded(conn_id, pkt);
    }

    world.auto_open_containers_on_login(conn_id, creature_id);
}
