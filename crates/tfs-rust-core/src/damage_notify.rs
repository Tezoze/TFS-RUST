//! What a hit that takes hit points sends, in the order 7.72 `TCreature::Damage`
//! sends it (`crmain.cc:690-876`):
//! 1. `TSkillHitpoints::Set`: `SendPlayerData` to a player victim, then
//!    `AnnounceChangedCreature(HEALTH)` (`crskill.cc:679-697`);
//! 2. the hit effect, the damage text, then the blood pool (`crmain.cc:763-774`);
//! 3. a player victim's "You lose N hitpoints ..." message and `SendPlayerData`
//!    (`crmain.cc:777-788`);
//! 4. after any death, `AnnounceChangedCreature(HEALTH)` again (`crmain.cc:875`).

use tfs_rust_common::Position;
use tfs_rust_common::enums::CombatType;
use tfs_rust_net::Codec;
use tfs_rust_net::codec::wire::{AnimatedTextWire, CombatDamageNotifyWire, CreatureHealthWire};

use crate::combat::CombatDamage;
use crate::creature::{CreatureKind, damage_text_color};
use crate::game_world::GameWorld;
use crate::ids::CreatureId;

/// 7.72 `COLOR_*` (`enums.hh:119-125`) for the damage text of typed damage.
const COLOR_LIGHTGREEN: u8 = 30;
const COLOR_LIGHTBLUE: u8 = 35;
const COLOR_RED: u8 = 180;
const COLOR_ORANGE: u8 = 198;
/// The 8.x element colours (Ice, Holy, Death only exist from 8.1). Last-resort
/// source: TFS 8.60 `TEXTCOLOR_TEAL/YELLOW/DARKRED` (`const.h`, `game.cpp`
/// `combatGetTypeInfo`).
const COLOR_TEAL: u8 = 143;
const COLOR_YELLOW: u8 = 210;
const COLOR_DARKRED: u8 = 108;

impl GameWorld {
    /// `TSkillHitpoints::Set` after a hit: player data to the victim, then the
    /// health bar to everyone who sees it.
    pub(crate) fn damage_announce_hitpoints(&mut self, target: CreatureId) {
        if self.creatures.player(target).is_some() {
            self.send_player_stats(target);
        }
        self.announce_creature_health(target);
    }

    /// `AnnounceChangedCreature(CREATURE_HEALTH_CHANGED)` with `TCreature::GetHealth`
    /// (`crmain.cc:466-474`).
    pub(crate) fn announce_creature_health(&mut self, target: CreatureId) {
        let Some(kind) = self.creatures.get(target) else {
            return;
        };
        let base = kind.base();
        let percent = crate::login_out::health_percent(base.health, base.max_health.max(1));
        let pos = base.position;
        let packet = self
            .codec
            .encode_creature_health(&CreatureHealthWire {
                creature_id: crate::login_out::creature_wire_id(target, kind),
                health_percent: percent,
            })
            .into_bytes();
        self.mark_outdated_where_unseen(target);
        self.broadcast_announce_changed(pos, packet);
    }

    /// `AnnounceChangedCreature` fan-out (`operate.cc:61-90`): only connections in
    /// game state hear it, so a player whose connection `Die()`d gets no more
    /// health bars, his own included.
    pub(crate) fn broadcast_announce_changed(&mut self, pos: Position, packet: Vec<u8>) {
        let packet = std::sync::Arc::<[u8]>::from(packet);
        let conns = self.spectator_conns(pos);
        for conn in conns {
            if self.sessions.dead.contains(&conn) {
                continue;
            }
            self.enqueue_outgoing(conn, std::sync::Arc::clone(&packet));
        }
    }

    /// Hit effect, damage text and (physical, blood or slime) pool.
    pub(crate) fn damage_hit_visuals(
        &mut self,
        attacker: Option<CreatureId>,
        target: CreatureId,
        damage: &CombatDamage,
        hp_damage: i32,
    ) {
        let Some(pos) = self.creatures.get(target).map(|k| k.position()) else {
            return;
        };
        let primary = damage.primary.0;
        let blood = self.creature_blood_type(target);
        let text_color = match primary {
            CombatType::Physical => damage_text_color(blood),
            CombatType::Earth => COLOR_LIGHTGREEN,
            CombatType::Fire => COLOR_ORANGE,
            CombatType::Energy | CombatType::Drown => COLOR_LIGHTBLUE,
            CombatType::Ice => COLOR_TEAL,
            CombatType::Holy => COLOR_YELLOW,
            CombatType::Death => COLOR_DARKRED,
            _ => COLOR_RED,
        };
        if primary == CombatType::Physical {
            self.broadcast_magic_effect(pos, crate::creature::physical_hit_effect(blood));
        } else if let Some(effect) = crate::combat::combat_type_hit_effect(primary) {
            self.broadcast_magic_effect(pos, effect);
        }
        if damage.secondary.1 < 0
            && damage.secondary.0 != CombatType::Physical
            && let Some(effect) = crate::combat::combat_type_hit_effect(damage.secondary.0)
        {
            self.broadcast_magic_effect(pos, effect);
        }
        self.broadcast_number(attacker, target, pos, text_color, hp_damage as u32);
        if primary == CombatType::Physical {
            self.create_blood_pool(blood, pos);
        }
    }

    /// The number of a hit over `target`. 10.98 has no `0x84`: each spectator gets it in a
    /// `0xB4` line (23 dealt, 27 others'); the victim's own comes with
    /// [`Self::damage_victim_message`].
    fn broadcast_number(
        &mut self,
        attacker: Option<CreatureId>,
        target: CreatureId,
        pos: Position,
        color: u8,
        value: u32,
    ) {
        let Codec::V1098(codec) = self.codec else {
            let text = self.codec.encode_animated_text(&AnimatedTextWire {
                pos,
                color,
                text: value.to_string(),
            });
            self.broadcast_to_spectators(pos, text.into_bytes());
            return;
        };
        const DAMAGE_DEALT: u8 = 23;
        const DAMAGE_OTHERS: u8 = 27;
        let Some(name) = self.creature_talk_name(target) else {
            return;
        };
        let mut chars = name.chars();
        let name: String = chars
            .next()
            .map_or_default(|c| c.to_uppercase().chain(chars).collect());
        let points = if value == 1 { "hitpoint" } else { "hitpoints" };
        for conn in self.spectator_conns(pos) {
            let viewer = self.sessions.conn_to_creature.get(&conn).copied();
            if viewer == Some(target) {
                continue;
            }
            let packet = if viewer.is_some() && viewer == attacker {
                let text = format!("{name} loses {value} {points} due to your attack.");
                codec.encode_number_message(DAMAGE_DEALT, pos, value, color, &text)
            } else {
                let text = format!("{name} loses {value} {points}.");
                codec.encode_number_message(DAMAGE_OTHERS, pos, value, color, &text)
            };
            self.enqueue_outgoing(conn, packet.into_bytes());
        }
    }

    /// Mana that `target` loses: the number over the player and the status line `text`.
    /// On 10.98 both are one `0xB4` (43), and nobody else gets it.
    pub(crate) fn mana_loss_number(
        &mut self,
        target: CreatureId,
        pos: Position,
        value: i32,
        text: &str,
    ) {
        const COLOR_BLUE: u8 = 5; // `crmain.cc:671`
        const MANA: u8 = 43;
        if let Codec::V1098(codec) = self.codec {
            if let Some(conn) = self.conn_for_creature(target) {
                let value = value.max(0) as u32;
                let packet = codec.encode_number_message(MANA, pos, value, COLOR_BLUE, text);
                self.enqueue_outgoing(conn, packet.into_bytes());
            }
            return;
        }
        let number = self.codec.encode_animated_text(&AnimatedTextWire {
            pos,
            color: COLOR_BLUE,
            text: value.to_string(),
        });
        self.broadcast_to_spectators(pos, number.into_bytes());
    }

    /// A player victim's loss message, then `SendPlayerData`.
    pub(crate) fn damage_victim_message(
        &mut self,
        attacker: Option<CreatureId>,
        target: CreatureId,
        hp_damage: i32,
        text_color: u8,
    ) {
        if !self.creatures.player(target).is_some() {
            return;
        }
        let Some(conn) = self.conn_for_creature(target) else {
            return;
        };
        let Some(pos) = self.creatures.get(target).map(|k| k.position()) else {
            return;
        };
        let plural = if hp_damage != 1 { "s" } else { "" };
        let text = match self.mechanics.profile.damage_text_format {
            crate::formulas::DamageTextFormat::AttackerAttribution => {
                match attacker.and_then(|a| self.creature_talk_name(a)) {
                    Some(name) => {
                        format!("You lose {hp_damage} hitpoint{plural} due to an attack by {name}.")
                    }
                    None => format!("You lose {hp_damage} hitpoint{plural}."),
                }
            }
            crate::formulas::DamageTextFormat::SimpleLoss => {
                format!("You lose {hp_damage} hitpoint{plural}.")
            }
        };
        let packet = self
            .codec
            .encode_combat_damage_text_message(&CombatDamageNotifyWire {
                pos,
                damage: hp_damage as u32,
                damage_color: text_color,
                text,
            });
        self.enqueue_encoded(conn, packet);
        self.send_player_stats(target);
    }

    /// The text colour `damage_hit_visuals` uses, for the loss message.
    pub(crate) fn damage_text_color_for(&self, target: CreatureId, primary: CombatType) -> u8 {
        match primary {
            CombatType::Physical => damage_text_color(self.creature_blood_type(target)),
            CombatType::Earth => COLOR_LIGHTGREEN,
            CombatType::Fire => COLOR_ORANGE,
            CombatType::Energy | CombatType::Drown => COLOR_LIGHTBLUE,
            CombatType::Ice => COLOR_TEAL,
            CombatType::Holy => COLOR_YELLOW,
            CombatType::Death => COLOR_DARKRED,
            _ => COLOR_RED,
        }
    }

    /// 7.72 `TCreature::Name`: a monster's name carries its article ("a rat",
    /// `crnonpl.cc:2030-2035`); players and NPCs use their plain name.
    pub(crate) fn creature_talk_name(&self, cid: CreatureId) -> Option<String> {
        match self.creatures.get(cid)? {
            CreatureKind::Monster(m) => Some(
                self.monsters_db
                    .monsters
                    .get(&m.base.name.to_lowercase())
                    .map(|t| t.name_description.clone())
                    .filter(|d| !d.is_empty())
                    .unwrap_or_else(|| m.base.name.clone()),
            ),
            other @ (CreatureKind::Player(_) | CreatureKind::Npc(_)) => {
                Some(other.base().name.clone())
            }
        }
    }
}
