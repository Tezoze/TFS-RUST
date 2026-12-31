//! Player chat dispatch — `Game::playerSay` and the per-talk-type handlers.
//!
//! Mirrors `game_world/spectators.rs`'s `impl GameWorld` extension-file pattern.
//! Houses the chat-related `Game::player*` methods (`playerSay`, `playerWhisper`,
//! `playerYell`, `playerSpeakTo`, `playerBroadcastMessage`, channel lifecycle, and
//! the flood/mute tick hooks) per `tasks/chat-system-plan.md` §2.3.
//!
//! CH-1 lands only `player_say`'s `TALKTYPE_SAY` arm + the `playerSaySpell` stub;
//! the other arms are `warn!`-logged stubs filled in by CH-2/CH-3/CH-4/CH-5.
// C++ reference: `Game::playerSay` — `gameserver/src/game.cpp:3208-3281`;
// 772 `Talk` / `RecordTalk` / `RecordMessage` — `operate.cc`, `crplayer.cc`.

use std::time::Instant;

use tfs_rust_common::ConnId;
use tfs_rust_common::enums::ConditionType;
use tfs_rust_common::enums::WorldType;

use crate::chat::talk::{
    addressed_too_many_text, check_for_muting, muted_now_text, muted_still_text, record_message,
    record_talk, stamp_trade_channel, trade_channel_blocked,
};
use crate::chat::{CHANNEL_GUILD, CHANNEL_TRADE};
use crate::combat::{apply_condition, set_dot_damage_origin};
use crate::condition::{ActiveCondition, ConditionData};
use crate::creature::CreatureKind;
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::player::flags::{
    PLAYER_FLAG_CAN_BROADCAST, PLAYER_FLAG_CAN_TALK_RED_PRIVATE, PLAYER_FLAG_CANNOT_BE_MUTED,
    PLAYER_FLAG_CANNOT_USE_SPELLS, PLAYER_FLAG_HAS_INFINITE_MANA, PLAYER_FLAG_HAS_INFINITE_SOUL,
    PLAYER_FLAG_HAS_NO_EXHAUSTION, PLAYER_FLAG_IGNORE_PROTECTION_ZONE,
    PLAYER_FLAG_IGNORE_SPELL_CHECK,
};
use crate::return_value::ReturnValue;
use crate::spell::support_772::SupportPrep772;
use tfs_rust_common::PlayerGuid;
use tfs_rust_content::spell_rule::{HealFriendRule, SpellRule};
use tfs_rust_content::spells::InstantSpellDef;
use tfs_rust_lua::{ScriptError, ScriptResult};
use tfs_rust_net::ChannelOpenWire;
use tfs_rust_net::outgoing_extra;
use tfs_rust_net::{PrivateMessageWire, ToChannelWire};

/// `SpeakClasses` byte values — `gameserver/src/const.h:61-77`.
///
/// These are the **server-side** speak classes that `Game::playerSay` switches on.
/// The incoming client byte in `SayPayload::speak_class` is the same enum (the 772
/// client sends these values directly; see `protocolgame.cpp:924` `parseSay`).
const TALKTYPE_SAY: u8 = 1;
const TALKTYPE_WHISPER: u8 = 2;
const TALKTYPE_YELL: u8 = 3;
const TALKTYPE_PRIVATE: u8 = 4;
const TALKTYPE_PRIVATE_FROM: u8 = 4; // Outgoing private message (to receiver)
const TALKTYPE_CHANNEL_Y: u8 = 5;
const TALKTYPE_RVR_CHANNEL: u8 = 6;
const TALKTYPE_RVR_ANSWER: u8 = 7;
const TALKTYPE_RVR_CONTINUE: u8 = 8;
const TALKTYPE_BROADCAST: u8 = 9;
const TALKTYPE_CHANNEL_R1: u8 = 10;
const TALKTYPE_PRIVATE_RED: u8 = 11;
const TALKTYPE_PRIVATE_RED_TO: u8 = 11; // Incoming red private
const TALKTYPE_PRIVATE_RED_FROM: u8 = 11; // Outgoing red private (to receiver)
const TALKTYPE_CHANNEL_O: u8 = 12;
const TALKTYPE_CHANNEL_R2: u8 = 14;
/// 772 `TALK_ANONYMOUS_BROADCAST` / `TALK_ANONYMOUS_MESSAGE` (`enums.hh`).
const TALKTYPE_ANONYMOUS_BROADCAST: u8 = 13;
const TALKTYPE_ANONYMOUS_MESSAGE: u8 = 15;
/// 7.72 `Talk`: `EarliestYellRound = RoundNr + 30`.
const YELL_DELAY_ROUNDS: u32 = 30;

/// Mana a spoken spell costs: per level, plus a share of the caster's whole mana or a fixed cost.
fn spoken_mana_cost(spell: &InstantSpellDef, level: i32, max_mana: i32) -> u32 {
    let [level, max_mana] = [level, max_mana].map(|v| u32::try_from(v).unwrap_or(0));
    let cost = if spell.mana_percent > 0 {
        max_mana.saturating_mul(spell.mana_percent) / 100
    } else {
        spell.mana
    };
    cost.saturating_add(level.saturating_mul(spell.mana_per_level))
}

impl GameWorld {
    /// `creature:say(text[, type[, ghost[, target[, position]]]])` — E5. Viewport broadcast only,
    /// from `at` instead of the speaker's tile, to `target` alone if there is one.
    /// Must not call [`Self::player_say`] (that path parses spells).
    /// TFS `luaCreatureSay` → `Game::internalCreatureSay`; 772 `Talk` (`TALK_SAY=1`).
    pub fn lua_script_player_say(
        &mut self,
        creature_u64: u64,
        text: String,
        speak_type: u8,
        target_u64: Option<u64>,
        at: Option<tfs_rust_common::Position>,
    ) -> ScriptResult<()> {
        let cid = self
            .resolve_creature_u64(creature_u64)
            .ok_or_else(|| "say: creature not found".to_string())?;
        let target = match target_u64 {
            Some(id) => Some(
                self.resolve_creature_u64(id)
                    .ok_or_else(|| "say: target not found".to_string())?,
            ),
            None => None,
        };
        self.broadcast_creature_say_from(cid, speak_type, &text, at, target);
        Ok(())
    }

    /// 772 `CTalk` — `receiving.cc:901-903`: `ToDoTalk` + `ToDoStart`.
    ///
    /// No upfront `ToDoClear` (unlike `CGoDirection`). [`Self::creature_todo_add`]
    /// clears only when `LockToDo` is already set (pending Go → snapback).
    /// `Talk()` / spells run on the next `MoveCreatures` drain (`cract.cc:848-856`).
    pub fn player_request_say(
        &mut self,
        cid: CreatureId,
        speak_class: u8,
        channel_id: u16,
        receiver: &str,
        text: &str,
    ) {
        if !self.creatures.player(cid).is_some() {
            return;
        }
        if self.is_line_to_no_channel(speak_class, channel_id) {
            return;
        }
        let Some(speak_class) = self.ctalk_mode(cid, speak_class, receiver, text) else {
            return;
        };
        // 7.72 `CTalk`: no channel call reaches the request queue (`receiving.c:326`).
        if matches!(
            speak_class,
            TALKTYPE_CHANNEL_Y | TALKTYPE_CHANNEL_R1 | TALKTYPE_CHANNEL_R2
        ) && channel_id == crate::chat::CHANNEL_RULE_REP
        {
            return;
        }
        // `TALK_PLAYER_ANSWER` goes to the processing gamemaster (`receiving.c:340`).
        let mut addressee = receiver.to_string();
        if speak_class == TALKTYPE_RVR_CONTINUE {
            let Some(gamemaster) = self.player_answer_addressee_772(cid) else {
                return;
            };
            addressee = gamemaster;
        }
        // `TALK_GAMEMASTER_REQUEST` never reaches `ToDoTalk` (`receiving.c:356`).
        if speak_class == TALKTYPE_RVR_CHANNEL {
            self.gamemaster_request_772(cid, text);
            return;
        }
        let _ = self.creature_todo_add(
            cid,
            crate::creature::todo::CreatureAction::Talk {
                text: text.to_string(),
                speak_class,
                channel_id,
                addressee,
                check_spamming: true,
                npc_partner: None,
            },
        );
        // `ToDoStart` clamps Delay < 1 to 1 (`cract.cc:1016-1018`); `TDTalk` has no
        // `CalculateDelay` arm (default 0).
        self.todo_start_from_action(cid, 1);
    }

    /// 7.72 `CTalk` drops a line for a channel number past `GetNumberOfChannels` before
    /// every other check.
    fn is_line_to_no_channel(&self, speak_class: u8, channel_id: u16) -> bool {
        matches!(
            speak_class,
            TALKTYPE_CHANNEL_Y | TALKTYPE_CHANNEL_R1 | TALKTYPE_CHANNEL_R2
        ) && channel_id >= self.chat.next_private_channel_id
            && self.chat.get_channel(channel_id).is_none()
    }

    /// 7.72 `CTalk` mode checks (`chat/talk_mode_772.rs`) before the line is queued; the
    /// yell level knob keeps its premium bypass.
    fn ctalk_mode(&mut self, cid: CreatureId, mode: u8, receiver: &str, text: &str) -> Option<u8> {
        let yell_level = if self.settings.chat.yell_allow_premium && self.player_is_premium(cid) {
            0
        } else {
            self.settings.chat.yell_minimum_level as i32
        };
        self.talk_mode_772(cid, mode, receiver, text, yell_level)
    }

    /// TFS `Game::playerSay` — `gameserver/src/game.cpp:3208-3281`.
    ///
    /// Top-level chat dispatch: idle reset → spell/talkaction check → mute check →
    /// GM `/`-prefix check → flood buffer tick → per-type switch. CH-1 implements
    /// only the `TALKTYPE_SAY` arm (viewport broadcast via `broadcast_creature_say_viewport`);
    /// the remaining arms are stubs landed by CH-2 (whisper/yell), CH-3 (private/broadcast),
    /// CH-4 (channels), and CH-5 (flood/mute).
    pub fn player_say(
        &mut self,
        conn_id: ConnId,
        cid: CreatureId,
        speak_class: u8,
        channel_id: u16,
        receiver: &str,
        text: &str,
    ) {
        if self.is_line_to_no_channel(speak_class, channel_id) {
            return;
        }
        let Some(speak_class) = self.ctalk_mode(cid, speak_class, receiver, text) else {
            return;
        };
        if let Some(rv) = self.player_talk(conn_id, cid, speak_class, channel_id, receiver, text)
            && let Some(conn) = self.conn_for_creature(cid)
        {
            self.send_cancel_message(conn, rv);
        }
    }

    /// [`Self::player_say`] without the result: `Some` is what 7.72 `Talk` throws, which
    /// the player's ToDo `Execute` catch handles (`cract.c`: yield, or wait 1000 ms when
    /// exhausted, then `SendResult`).
    pub(crate) fn player_talk(
        &mut self,
        conn_id: ConnId,
        cid: CreatureId,
        speak_class: u8,
        channel_id: u16,
        receiver: &str,
        text: &str,
    ) -> Option<ReturnValue> {
        // C++ `Player* player = getPlayerByID(playerId); if (!player) return None;`
        let is_player = self.creatures.player(cid).is_some();
        if !is_player {
            return None;
        }

        // C++ `player->resetIdleTime();` — `player.cpp`. Mirrors `walk/mod.rs` inline reset.
        if let Some(p) = self.creatures.player_mut(cid) {
            p.last_activity = Instant::now();
        }

        // `CTalk`: a line for a channel the player is not in is said aloud.
        let speak_class = if self.codec.version() == tfs_rust_common::ProtocolVersion::V772
            && matches!(
                speak_class,
                TALKTYPE_CHANNEL_Y | TALKTYPE_CHANNEL_R1 | TALKTYPE_CHANNEL_R2
            )
            && !self.chat.is_user_in_channel(channel_id, cid)
        {
            TALKTYPE_SAY
        } else {
            speak_class
        };

        // 8.2 NPC channel: only the NPCs hear the line (`npc/channel.rs`).
        if speak_class == tfs_rust_net::talk_modes::TALK_TO_NPC {
            self.player_talk_to_npcs(cid, text);
            return None;
        }

        // Pack talkactions run first (TFS `TalkActions::playerSaySpell`); `onSay` returning
        // false consumes the line.
        let talkaction = crate::lua::scope::fire_talkaction(self, cid, text);
        if !matches!(
            talkaction,
            crate::event_dispatcher::TalkActionResult::NotMatched
        ) {
            crate::analytics::security::record_gm_command(self, cid, text);
        }
        if matches!(talkaction, crate::event_dispatcher::TalkActionResult::Break) {
            return None;
        }

        // 772 `Talk` (`operate.c`): `CheckForMuting` on muteable modes comes before
        // `CheckForSpell`, so a muted player casts nothing. Guild / private / party
        // channels stay speakable while muted.
        if self.speak_is_muteable(speak_class, channel_id) {
            let mute_seconds = self.player_is_muted(cid);
            if mute_seconds > 0 {
                self.send_player_failure_text(cid, &muted_still_text(mute_seconds));
                return None;
            }
        }

        // C++ `if (playerSaySpell(player, type, text)) return None;` — `game.cpp:3219`.
        if self.player_say_spell(cid, speak_class, text) {
            return None;
        }

        // C++ `if (!text.empty() && text.front() == '/' && player->isAccessPlayer()) return None;`
        // — `game.cpp:3229-3231`. GM `/`-prefix commands are handled by the talkaction
        // layer (CH-6); for access players the line is consumed and never broadcast.
        if !text.is_empty() && text.as_bytes()[0] == b'/' && self.player_is_access_player(cid) {
            return None;
        }

        // C++ `switch (type)` — `game.cpp:3235-3280`.
        match speak_class {
            TALKTYPE_SAY => {
                if self.player_record_talk_and_maybe_mute(cid) {
                    return None;
                }
                self.broadcast_creature_say_viewport(cid, TALKTYPE_SAY, text);
                crate::npc::deliver_npc_say_stimuli(self, cid, text);
            }
            TALKTYPE_WHISPER => {
                // C++ `playerWhisper(player, text)` — `game.cpp:3240-3241, 3400-3422`.
                self.player_whisper(cid, text);
            }
            TALKTYPE_YELL => {
                // C++ `playerYell(player, text)` — `game.cpp:3244-3245, 3424-3453`.
                return self.player_yell(cid, text);
            }
            TALKTYPE_PRIVATE | TALKTYPE_PRIVATE_RED => {
                // C++ `playerSpeakTo(player, type, receiver, text)` — `game.cpp:3557`.
                return self.player_speak_to(cid, speak_class, receiver, text);
            }
            TALKTYPE_RVR_ANSWER | TALKTYPE_RVR_CONTINUE => {
                // 7.72 `TALK_GAMEMASTER_ANSWER` / `TALK_PLAYER_ANSWER` (`operate.c:1557`).
                return self.gamemaster_talk_772(cid, speak_class, receiver, text);
            }
            TALKTYPE_CHANNEL_O | TALKTYPE_CHANNEL_Y | TALKTYPE_CHANNEL_R1 | TALKTYPE_CHANNEL_R2 => {
                self.player_talk_to_channel(cid, speak_class, channel_id, text);
            }
            TALKTYPE_BROADCAST => {
                // C++ `playerBroadcastMessage(player, text)` — `game.cpp:3567`.
                self.player_broadcast_message(cid, text);
            }
            TALKTYPE_ANONYMOUS_BROADCAST => {
                crate::chat::anonymous_talk::anonymous_broadcast(self, text);
            }
            TALKTYPE_ANONYMOUS_MESSAGE => {
                return crate::chat::anonymous_talk::anonymous_message(self, cid, receiver, text);
            }
            other => {
                tracing::warn!(conn_id = conn_id.0, cid = ?cid, speak_class = other, "player_say unknown speak class");
            }
        }
        None
    }

    /// TFS `InstantSpell::canCast` learn/vocation arm (`spells.cpp:617-627`).
    /// 772 `SpellKnown` (`crplayer.cc:1130`) / GetSpellbook (`magic.cc:3830`).
    ///
    /// `config.lua` `learnSpells`: true → persist `player_spells` (NPC `TeachSpell`);
    /// house `al*` / level 0 skip. false → vocation map only (`needLearn` ignored).
    /// Does **not** honor `IGNORE_SPELL_CHECK` — GetSpellbook never dumps ALL_SPELLS.
    pub(crate) fn player_knows_instant(&self, cid: CreatureId, spell: &InstantSpellDef) -> bool {
        if self.config.get_bool("learnSpells").unwrap_or(false) {
            if !crate::spell::learn::spoken_spell_requires_learn(spell) {
                return true;
            }
            return self
                .creatures
                .get(cid)
                .and_then(|k| match k {
                    CreatureKind::Player(p) => p.persist.as_ref(),
                    CreatureKind::Monster(_) | CreatureKind::Npc(_) => None,
                })
                .is_some_and(|b| crate::spell::learn::persist_knows_spell(&b.spells, spell));
        }
        spell.vocations.is_empty() || self.has_vocation(cid, &spell.vocations)
    }

    /// Whether the player's vocation is one of `names`.
    pub(crate) fn has_vocation(&self, cid: CreatureId, names: &[String]) -> bool {
        let voc_id = match self.creatures.get(cid) {
            Some(CreatureKind::Player(p)) => p.vocation_id,
            _ => return false,
        };
        let voc_name = self
            .vocations
            .vocations
            .get(&(voc_id as u16))
            .map_or("", |v| v.name.as_str());
        names.iter().any(|v| v.eq_ignore_ascii_case(voc_name))
    }

    /// TFS `Game::playerSaySpell` — `gameserver/src/game.cpp:3375-3398`.
    ///
    /// Word-based spell / talkaction dispatch. Returns `true` when the text was
    /// consumed (spell cast or talkaction fired) and the caller must **not** proceed
    /// to the talk-type switch; `false` when the text is plain chat.
    ///
    /// PC-3a: spellword dispatch seam. Looks up `text` in the `SpellRegistry` (instant
    /// spells only), checks vocation/level/mana gates, and on success deducts mana/soul,
    /// applies spell exhaustion (`EarliestSpellTime`), blocks aggressive spells in PZ,
    /// and dispatches the `onCastSpell` Lua callback via `fire_on_cast_spell`.
    ///
    /// C++ reference:
    /// - 772 `CastSpell` — `magic.cc:3387-3407` (exhaustion + PZ check).
    /// - 772 `CheckMana` — `magic.cc:731-774` (mana/soul deduction + exhaustion set).
    /// - 772 `BlockLogout` — `crmain.cc:433-457` (PZ lock on aggressive cast).
    /// - 772 `SendResult` — `sending.cc:325-336` (status messages).
    /// - 1098 `InstantSpell::playerCastInstant` — `spells.cpp`.
    pub(crate) fn player_say_spell(
        &mut self,
        cid: CreatureId,
        _speak_class: u8,
        text: &str,
    ) -> bool {
        // Talkactions ran in `player_say`, before the mute check.
        // Look up the spell by matching player-typed text against registered
        // spell words. C++ `Spells::getInstantSpell` — `spells.cpp:223-251`.
        // This handles comma-separated registered words (e.g. `"ex,evo, vis, lux"`)
        // matched against space-separated player input (e.g. `"exevo vis lux"`),
        // plus parameter extraction for spells with `hasParam`/`hasPlayerNameParam`.
        let Some((spell, param)) = self.spells.get_instant_spell(text) else {
            // If a talkaction matched but returned `Continue`, the text is not a
            // spell — return `false` so the caller proceeds to the `/`-prefix
            // access-player drop (line 3229 in C++).
            // 7.72 house spells (`magic.cc` CharacterRightSpell 71-74) have no file; a spell
            // file with their words takes over.
            return self.house_spell_772(cid, text);
        };
        let spell = spell.clone();

        // TFS `Spell::playerSpellCheck` — `spells.cpp:553-651`.
        // 772: `CheckSpellbook` / `CheckMana` — `magic.cc:613-774` (ALL_SPELLS / UNLIMITED_MANA).
        // Failures use `SendResult` / `sendCancelMessage` → `TALK_FAILURE_MESSAGE` /
        // `MESSAGE_STATUS_SMALL` via `send_cancel_message` — **not** `TALK_STATUS_MESSAGE`
        // (which OTC shows in the console/chat).
        let flags = self.player_group_flags(cid);
        if crate::player_flags::has_player_flag(flags, PLAYER_FLAG_CANNOT_USE_SPELLS) {
            // Silent consume — TFS returns false with no cancel text; `TALKACTION_FAILED`.
            return true;
        }
        let ignore_spell_check =
            crate::player_flags::has_player_flag(flags, PLAYER_FLAG_IGNORE_SPELL_CHECK);
        let infinite_mana =
            crate::player_flags::has_player_flag(flags, PLAYER_FLAG_HAS_INFINITE_MANA);
        let infinite_soul =
            crate::player_flags::has_player_flag(flags, PLAYER_FLAG_HAS_INFINITE_SOUL);
        let no_exhaustion =
            crate::player_flags::has_player_flag(flags, PLAYER_FLAG_HAS_NO_EXHAUSTION);

        let (player_level, player_maglevel, player_mana, player_max_mana, player_soul) =
            match self.creatures.get(cid) {
                Some(CreatureKind::Player(p)) => (
                    p.level,
                    p.skills.maglevel,
                    p.mana,
                    p.max_mana,
                    p.economy.soul,
                ),
                _ => return false,
            };
        let mana_cost = spoken_mana_cost(&spell, player_level, player_max_mana);

        if !ignore_spell_check {
            // Learn gate before vocation — TFS `isInstant() && isLearnable()` then
            // `hasLearnedInstantSpell`; else vocation map (`spells.cpp:617-627`).
            // 772: `CheckSpellbook` → `SPELLUNKNOWN` (`magic.cc:613-621`).
            // IGNORE_SPELL_CHECK / ALL_SPELLS skips this for CAST only — GetSpellbook
            // still uses `player_knows_instant` (GM dump does not fill the book).
            if !self.player_knows_instant(cid, &spell) {
                let fail = if self.config.get_bool("learnSpells").unwrap_or(false) {
                    ReturnValue::YouNeedToLearnThisSpell
                } else {
                    ReturnValue::YourVocationCannotUseThisSpell
                };
                self.send_spell_fail(cid, fail);
                return true;
            }
        }

        // 772 `CheckAccount` — `magic.cc:625-640`. No `ALL_SPELLS` bypass.
        if spell.is_premium && !self.player_is_premium(cid) {
            self.send_spell_fail(cid, ReturnValue::YouNeedPremiumAccount);
            return true;
        }

        if !ignore_spell_check {
            if player_level < spell.level as i32 {
                self.send_spell_fail(cid, ReturnValue::NotEnoughLevel);
                return true;
            }
            if player_maglevel < spell.magic_level as i32 {
                self.send_spell_fail(cid, ReturnValue::NotEnoughMagicLevel);
                return true;
            }
        }

        // 8.4 Protector, Swift Foot and Sharpshooter forbid some spells while they last.
        if self.spell_buff_blocks(cid, spell.is_aggressive) {
            self.send_spell_fail(cid, ReturnValue::NotPossible);
            return true;
        }

        // Exhaustion — 772 `CastSpell` `magic.cc:3399-3401` (outside spellbook/vocation
        // gates; only `HasNoExhaustion` / `NO_EXHAUSTION` skips). Was wrongly nested under
        // `IgnoreSpellCheck`, and `spell.cooldown == 0` made `delay_spell_ms` a no-op.
        // TFS `:group` / `:groupCooldown` is an additive map gate (not a second 772 clock).
        let server_ms = self.clock.server_ms;
        let spell_groups = self.mechanics.profile.spell_groups;
        let exhaust_group = spell_exhaust_group(spell.group, spell.is_aggressive);
        let cooldown = self.spell_cooldowns.of_words(&spell.words).cloned();
        if let Some(cooldown) = &cooldown {
            if !no_exhaustion && !self.spell_cooldown_over(cid, cooldown) {
                self.send_spell_fail(cid, ReturnValue::YouAreExhausted);
                return true;
            }
        } else if !no_exhaustion && spell_groups {
            // 8.1: only the spell's own group clock blocks it.
            if !self.spell_group_ready(cid, exhaust_group, server_ms) {
                self.send_spell_fail(cid, ReturnValue::YouAreExhausted);
                return true;
            }
        } else if !no_exhaustion {
            let spell_ready = self
                .creatures
                .get(cid)
                .is_none_or(|k| k.base().spell_ready_at(server_ms));
            if !spell_ready {
                self.send_spell_fail(cid, ReturnValue::YouAreExhausted);
                return true;
            }
            if spell.group != 0 {
                let group_blocked = self.creatures.get(cid).is_some_and(|k| {
                    matches!(k, CreatureKind::Player(p) if p
                        .spell_group_cooldown_end
                        .get(&spell.group)
                        .is_some_and(|&t| server_ms < t))
                });
                if group_blocked {
                    self.send_spell_fail(cid, ReturnValue::YouAreExhausted);
                    return true;
                }
            }
        }

        // Aggressive spell in PZ — 772 `CastSpell` `magic.cc:3403-3407`: after EXHAUSTED,
        // skipped only by `ATTACK_EVERYWHERE` (TFS `IgnoreProtectionZone`).
        if spell.is_aggressive
            && !crate::player_flags::has_player_flag(flags, PLAYER_FLAG_IGNORE_PROTECTION_ZONE)
        {
            let player_pos = self.creatures.get(cid).map_or_default(|k| k.position());
            let in_pz = self
                .map
                .get_tile(player_pos)
                .is_some_and(|t| t.body().zone == tfs_rust_common::enums::ZoneType::Protection);
            if in_pz {
                self.send_spell_fail(cid, ReturnValue::ActionNotPermittedInProtectionZone);
                return true;
            }
        }

        // 8.41 attack delay, 8.5 black skull, 8.53 stacking (`pvp_rules.rs`).
        let spell_target = if spell.need_target {
            self.creatures.get(cid).and_then(|k| k.base().attack_target)
        } else {
            None
        };
        if let Some(rv) = self.pvp_cast_refusal(
            cid,
            spell.is_aggressive,
            !spell.need_target || spell_target.is_none(),
            spell_target,
            &spell.name,
        ) {
            self.send_spell_fail(cid, rv);
            return true;
        }

        // 772 `RuneSpell`: no blank rune in either hand → `MAGICITEM`, nothing spent.
        if crate::conjure::reagent_missing(self, cid, spell.reagent) {
            self.send_spell_fail(cid, ReturnValue::YouNeedAMagicItemToCastSpell);
            return true;
        }

        // 7.72 spells throw their own checks before `CheckMana`, after the `ComputeDamage` roll
        // of those that have one (`magic.cc:3411-3600`): a refused cast spends nothing and says
        // nothing, but still draws the roll.
        let roll = match &spell.rule {
            Some(SpellRule::Damage(damage)) => Some(damage.variation),
            Some(SpellRule::HealFriend(HealFriendRule::Roll { variation, .. })) => Some(*variation),
            _ => crate::combat::corpus_spells::roll_before_mana_check(&spell.words),
        };
        let refuse = |world: &mut Self, reason: ReturnValue| {
            if let Some(variation) = roll {
                let _ = world.parity_random(-variation, variation);
            }
            world.send_spell_fail(cid, reason);
        };
        let prep = match &spell.rule {
            Some(rule) => match self.spoken_rule_precheck(rule, cid, &param) {
                Ok(prep) => prep,
                Err(rv) => {
                    refuse(self, rv);
                    return true;
                }
            },
            None => SupportPrep772::default(),
        };
        let mana_cost = prep.mana.unwrap_or(mana_cost);

        // 8.1 targeted instants: the caster's attack target, before any mana is spent.
        let spell_target = match self.instant_spell_target(cid, &spell) {
            Ok(target) => target,
            Err(rv) => {
                self.send_spell_fail(cid, rv);
                return true;
            }
        };

        // Mana / soul — 772 `CheckMana` (`magic.cc:731-774`) runs inside the spell's
        // handler, after the exhaustion and PZ checks and after the handler's
        // `ComputeDamage` roll (`magic.cc:3411-3600`): a refused cast still draws it.
        if !ignore_spell_check
            && ((!infinite_mana && player_mana < mana_cost as i32)
                || (!infinite_soul && player_soul < spell.soul as i32))
        {
            let fail = if !infinite_mana && player_mana < mana_cost as i32 {
                ReturnValue::NotEnoughMana
            } else {
                ReturnValue::NotEnoughSoul
            };
            refuse(self, fail);
            return true;
        }

        // Deduct mana + soul and train magic level — 772 `CheckMana` `magic.cc:753-767`
        // (skipped under `UNLIMITED_MANA` / TFS `HasInfiniteMana` / `HasInfiniteSoul`).
        self.spell_spend_mana(cid, mana_cost, spell.soul);

        // Exhaustion set — 772 `CheckMana` Delay + TFS groupCooldown knob.
        let cooldown_ms = if spell_groups {
            spell_group_exhaust_ms(spell.group, spell.group_cooldown, spell.is_aggressive)
        } else {
            self.spell_exhaust_delay_ms(spell.cooldown)
        };
        if cooldown.is_some() {
            // Starts once the spell has worked (below).
        } else if spell_groups {
            if !no_exhaustion {
                self.player_apply_spell_group_exhaust(cid, exhaust_group, cooldown_ms);
                self.attack_spell_delays_swing(cid, exhaust_group, cooldown_ms);
            }
        } else {
            self.player_apply_spell_exhaust_ms(cid, cooldown_ms);
        }
        if !spell_groups
            && spell.group != 0
            && spell.group_cooldown > 0
            && !no_exhaustion
            && let Some(p) = self.creatures.player_mut(cid)
        {
            let end = server_ms.saturating_add(u64::from(spell.group_cooldown));
            p.spell_group_cooldown_end
                .entry(spell.group)
                .and_modify(|t| *t = (*t).max(end))
                .or_insert(end);
        }

        // PC-3a: Dispatch the `onCastSpell` Lua callback.
        // C++ reference: 772 spell execution is hardcoded per `SpellNr` switch
        // (`magic.cc:3411+`); 1098 uses `InstantSpell::castSpell` → Lua callback.
        // We dispatch via `fire_on_cast_spell` which calls the Lua runtime's
        // `call_on_cast_spell` → the spell's `onCastSpell(creature, variant)`
        // function, which in turn calls `combat:execute(creature, variant)`.
        let has_param = spell.has_param || spell.has_player_name_param;
        // 7.72 `Talk` takes the speaker's coordinates before the spell runs.
        let talk_pos = self.creatures.get(cid).map(|k| k.position());
        let native = spell
            .rule
            .as_ref()
            .and_then(|rule| self.cast_spoken_rule(rule, cid, &param, prep));
        // 7.72 `Heal`, `Shielding`, `Enlight`... take the caster, not the caster's field.
        self.script_env.combat_only_target = spell.is_self_target.then_some(cid);
        let callback_success = match (native, spell_target) {
            (Some(ok), _) => ok,
            (None, Some(target)) => {
                crate::lua::scope::fire_on_cast_spell_at(self, &spell.words, cid, target)
            }
            (None, None) => crate::lua::scope::fire_on_cast_spell(
                self,
                &spell.words,
                cid,
                spell.need_direction,
                has_param,
                &param,
            ),
        };
        self.script_env.combat_only_target = None;
        if let Some(cooldown) = cooldown.filter(|_| callback_success) {
            self.start_spell_cooldown(cid, &cooldown);
        }
        // Aggressive spoken spells — 772 `CastSpell` end `BlockLogout(60, false)`
        // (`magic.cc:3636-3638`), after the spell's own effects, so its `CheckState`
        // icons follow them. Logout / swords yes; PZ-entry lock only when damage hits a
        // *player* (`combat_execute_with_stimulus` → `Target->Type == PLAYER`).
        // A refused cast threw before that line, so it blocks nothing (`magic.c:2963`).
        if spell.is_aggressive && callback_success {
            self.player_block_logout_infight(cid, false);
        }
        tracing::debug!(
            ?cid,
            spell_words = %spell.words,
            mana_cost,
            soul_cost = spell.soul,
            cooldown_ms,
            callback_success,
            "PC-3a spell cast"
        );

        // A cast the spell itself refused (native arm or `onCastSpell` returning false)
        // is a failed cast: 7.72 `CheckForSpell` catches the handler's error and returns
        // `-SpellType`, and `Talk` returns without saying anything (`magic.c:3245-3250`,
        // `operate.c:1518-1519`). Nobody sees the words; NPCs do not hear them.
        if !callback_success {
            return true;
        }

        // Successful cast: `Talk` continues as `TALK_SAY` with the player's original text
        // (not the comma-separated `spell.words`), so spectators see exactly what was typed
        // and NPCs in range hear it (`operate.c:1518-1520`).
        // 8.6 unified spell text: only the spell's words (and its quoted parameter) show
        // (TibiaWiki "Updates/8.6" rev 320953).
        let said = if self.mechanics.profile.unified_spell_text {
            unified_spell_text(&spell, &param)
        } else {
            text.to_string()
        };
        self.broadcast_creature_say_from(cid, TALKTYPE_SAY, &said, talk_pos, None);
        crate::npc::deliver_npc_say_stimuli(self, cid, &said);

        true // Text consumed — chat broadcast already done above.
    }

    /// The creature an instant spell with `needTarget` is cast at: the caster's attack
    /// target, alive, on the same floor, within the spell's range and in sight. With
    /// `needDirection` too (the 8.1 strikes) no target falls back to the facing tile
    /// (`Ok(None)`). Spells naming a player (`exura sio`) and self spells are not
    /// targeted here. Last-resort source for the two refusals: TFS 8.60
    /// `InstantSpell::playerCastInstant`.
    fn instant_spell_target(
        &self,
        cid: CreatureId,
        spell: &tfs_rust_content::spells::InstantSpellDef,
    ) -> Result<Option<CreatureId>, ReturnValue> {
        if !spell.need_target
            || spell.has_param
            || spell.has_player_name_param
            || spell.is_self_target
        {
            return Ok(None);
        }
        let target = self
            .creatures
            .get(cid)
            .and_then(|k| k.base().attack_target)
            .filter(|&t| self.creatures.get(t).is_some_and(|k| k.base().health > 0));
        let Some(target) = target else {
            return if spell.need_direction {
                Ok(None)
            } else {
                Err(ReturnValue::YouCanOnlyUseItOnCreatures)
            };
        };
        let from = self.creatures.get(cid).map(|k| k.position());
        let to = self.creatures.get(target).map(|k| k.position());
        let (Some(from), Some(to)) = (from, to) else {
            return Err(ReturnValue::CreatureIsNotReachable);
        };
        let dx = (i32::from(from.x) - i32::from(to.x)).abs();
        let dy = (i32::from(from.y) - i32::from(to.y)).abs();
        let in_range = spell.range < 0 || (dx <= spell.range && dy <= spell.range);
        if from.z != to.z || !in_range || !self.map.is_sight_clear(from, to) {
            return Err(ReturnValue::CreatureIsNotReachable);
        }
        Ok(Some(target))
    }

    /// 8.4 (news 890): in group mode an attack spell or rune holds the next weapon swing
    /// for its exhaust (the swing waits for the spell clock); healing and support do not.
    pub(crate) fn attack_spell_delays_swing(&mut self, cid: CreatureId, group: u8, delay_ms: u64) {
        if group != SPELL_GROUP_ATTACK || !self.mechanics.profile.attack_spells_delay_swing {
            return;
        }
        let now = self.clock.server_ms;
        if let Some(p) = self.creatures.player_mut(cid) {
            p.base.delay_spell_ms(now, delay_ms);
        }
    }

    /// 8.1 group clock check: true when `group`'s exhaustion has run out.
    pub(crate) fn spell_group_ready(&self, cid: CreatureId, group: u8, server_ms: u64) -> bool {
        !self.creatures.get(cid).is_some_and(|k| {
            matches!(k, CreatureKind::Player(p) if p
                .spell_group_cooldown_end
                .get(&group)
                .is_some_and(|&t| server_ms < t))
        })
    }

    /// 8.1 group clock set: `group` is exhausted for `delay_ms` from now.
    /// Skipped when the player has `HasNoExhaustion`.
    pub(crate) fn player_apply_spell_group_exhaust(
        &mut self,
        cid: CreatureId,
        group: u8,
        delay_ms: u64,
    ) {
        if delay_ms == 0
            || self.player_has_flag(cid, crate::player_flags::PLAYER_FLAG_HAS_NO_EXHAUSTION)
        {
            return;
        }
        let end = self.clock.server_ms.saturating_add(delay_ms);
        if let Some(p) = self.creatures.player_mut(cid) {
            p.spell_group_cooldown_end
                .entry(group)
                .and_modify(|t| *t = (*t).max(end))
                .or_insert(end);
        }
    }

    /// 772 `CheckMana` Delay when Lua omits `:cooldown()` / cooldown is 0.
    /// Open PvP / NoPvp worlds: 2000 ms; optional-PvP enforced: 1000 ms
    /// (`magic.cc` MassCombat / AngleCombat callers). Explicit `:cooldown(n)` wins.
    pub(crate) fn spell_exhaust_delay_ms(&self, spell_cooldown: u32) -> u64 {
        if spell_cooldown > 0 {
            return u64::from(spell_cooldown);
        }
        match self.settings.pvp.world_type {
            WorldType::PvpEnforced => 1000,
            WorldType::Pvp | WorldType::NoPvp => 2000,
        }
    }

    /// TFS `Game::playerRequestChannels` — `game.cpp:3490-3502`.
    ///
    /// Sends the channel list dialog to the player. Includes guild/party channels
    /// if the player has membership, and private channels where they are owner/invited.
    ///
    /// C++ reference: `src/game.cpp` `Game::playerRequestChannels`.
    pub fn player_request_channels(&mut self, conn_id: ConnId, cid: CreatureId) {
        let Some(player) = self.creatures.player(cid) else {
            return;
        };

        let player_guid = player.guid;
        let guild_name = player.social.guild_name.clone();
        let mut channel_list = self
            .chat
            .get_channel_list(Some(player_guid), Some(guild_name.as_str()));
        // 7.72 `SendChannels` lists every `ChannelAvailable` channel: the restricted ones
        // (Gamemaster, Tutor, Rule Violations) when their `canJoin` lets the player in.
        let restricted: Vec<(u16, String)> = self
            .chat
            .normal_channels
            .iter()
            .filter(|(_, ch)| !ch.public_channel)
            .map(|(id, ch)| (*id, ch.name.clone()))
            .collect();
        for (id, name) in restricted {
            if crate::lua::scope::fire_channel_can_join(self, id, cid) {
                channel_list.push((id, name));
            }
        }
        channel_list.sort_by_key(|(id, _)| *id);
        // 7.72 `SendChannels`: a premium player without an own channel is offered one
        // first (`MayOpenChannel`, 0xFFFF "Private Chat Channel").
        if self.may_open_own_channel_772(cid) {
            channel_list.insert(
                0,
                (
                    crate::chat::CHANNEL_PRIVATE,
                    "Private Chat Channel".to_string(),
                ),
            );
        }
        let msg = outgoing_extra::send_channels_dialog_full(&channel_list);

        self.sessions
            .outgoing
            .entry(conn_id)
            .or_default()
            .push(msg.into_bytes().into());
    }

    /// TFS `Game::playerOpenChannel` — `game.cpp:3490-3502`.
    ///
    /// Opens a channel: runs `canJoin` hook (if present), adds user to channel,
    /// runs `onJoin` hook (if present), and sends the channel ack.
    ///
    /// C++ reference: `src/game.cpp` `Game::playerOpenChannel`; `chat.cpp` `ChatChannel::executeCanJoinEvent`.
    pub fn player_open_channel(&mut self, conn_id: ConnId, cid: CreatureId, channel_id: u16) {
        let Some(channel) = self.chat.get_channel(channel_id) else {
            return;
        };

        let mut channel_name = channel.name.clone();
        let is_public = channel.public_channel;
        let (player_guid, guild_name) = match self.creatures.get(cid) {
            Some(CreatureKind::Player(player)) => (player.guid, player.social.guild_name.clone()),
            _ => return,
        };
        // 7.72 `ChannelAvailable(GUILD_CHANNEL)` needs a guild; `GetChannelName` is its name.
        if channel_id == crate::chat::CHANNEL_GUILD {
            if guild_name.is_empty() {
                return;
            }
            channel_name = guild_name;
        }

        // Private channel: owner or invite. Other channels fall through to canJoin.
        if !is_public && self.chat.get_private_channel(channel_id).is_some() {
            let is_owner = self
                .chat
                .get_private_channel(channel_id)
                .is_some_and(|pc| pc.owner == player_guid);
            let is_invited = self
                .chat
                .get_private_channel(channel_id)
                .is_some_and(|pc| pc.invited.contains(&player_guid));

            if !is_owner && !is_invited {
                return;
            }
        }

        // 7.72 `CJoinChannel`: the moderator joining gets `SendOpenOwnChannel`.
        if self.own_channel_of(cid) == Some(channel_id) {
            self.chat.add_user_to_channel(channel_id, cid);
            self.send_open_own_channel(conn_id, channel_id);
            return;
        }
        if !crate::lua::scope::fire_channel_can_join(self, channel_id, cid) {
            return;
        }

        self.chat.add_user_to_channel(channel_id, cid);
        crate::lua::scope::fire_channel_on_join(self, channel_id, cid);

        // 7.72 `CJoinChannel(REQUEST_QUEUE)`: `0xAE` and the waiting requests. The 10.98
        // client has neither the requests nor their packets.
        if channel_id == crate::chat::CHANNEL_RULE_REP && self.codec.version().raw() < 1098 {
            self.send_request_queue_772(cid);
            return;
        }

        // Send channel ack (use codec version for era correctness)
        let wire = ChannelOpenWire {
            channel_id,
            name: channel_name,
            users: Vec::new(),   // 772 ignores this
            invited: Vec::new(), // 772 ignores this
        };
        let msg = self.codec.encode_channel_open(&wire);
        self.sessions
            .outgoing
            .entry(conn_id)
            .or_default()
            .push(msg.into_bytes().into());
    }

    /// TFS `Game::playerCloseChannel` — `game.cpp:3490-3502`.
    ///
    /// Closes a channel: runs `onLeave` hook (if present) and removes user from channel.
    ///
    /// C++ reference: `src/game.cpp` `Game::playerCloseChannel`; `chat.cpp` `ChatChannel::executeOnLeaveEvent`.
    pub fn player_close_channel(&mut self, cid: CreatureId, channel_id: u16) {
        // 7.72 `LeaveChannel(.., true)`: the moderator leaving closes their own channel.
        if self.leave_own_channel_772(cid, channel_id) {
            return;
        }
        if self.chat.is_user_in_channel(channel_id, cid) {
            crate::lua::scope::fire_channel_on_leave(self, channel_id, cid);
        }
        self.chat.leave_channel(channel_id, cid);
    }

    /// TFS `Chat::talkToChannel` — `chat.cpp:107-117`.
    ///
    /// Talks to a channel: checks membership, runs `onSpeak` hook (if present),
    /// and fans out the message to all channel members.
    ///
    /// C++ reference: `src/chat.cpp` `Chat::talkToChannel`; `chat.cpp` `ChatChannel::executeOnSpeakEvent`.
    pub fn player_talk_to_channel(
        &mut self,
        cid: CreatureId,
        mut speak_class: u8,
        channel_id: u16,
        text: &str,
    ) {
        let Some(player) = self.creatures.player(cid) else {
            return;
        };

        let speaker_guid = player.guid;
        let speaker_level = player.level;
        let speaker_name = player.base.name.clone();
        let speaker_guild_name = player.social.guild_name.clone();

        if self.chat.get_channel(channel_id).is_none() {
            return;
        }
        if !self.chat.is_user_in_channel(channel_id, cid) {
            return;
        }

        let channel_users: Vec<CreatureId> = self
            .chat
            .get_channel(channel_id)
            .map_or_default(|ch| ch.users.iter().copied().collect());

        let _ = speaker_guid;

        // Trade id 5 — corpus `EarliestTradeChannelRound + 120` (`operate.cc:2263-2270`).
        if channel_id == CHANNEL_TRADE {
            let round_nr = self.clock.round_nr;
            let blocked = match self.creatures.get(cid) {
                Some(CreatureKind::Player(p)) => trade_channel_blocked(&p.talk_guard, round_nr),
                _ => false,
            };
            if blocked {
                self.send_player_failure_text(cid, "You may only place one offer in two minutes.");
                return;
            }
            if let Some(p) = self.creatures.player_mut(cid) {
                stamp_trade_channel(&mut p.talk_guard, round_nr);
            }
        }

        if self.speak_is_muteable(TALKTYPE_CHANNEL_Y, channel_id)
            && self.player_record_talk_and_maybe_mute(cid)
        {
            return;
        }

        match crate::lua::scope::fire_channel_on_speak(self, channel_id, cid, speak_class, text) {
            crate::chat::hooks::ChannelSpeakResult::Cancel => return,
            crate::chat::hooks::ChannelSpeakResult::Keep => {}
            crate::chat::hooks::ChannelSpeakResult::Retype(speak_type) => {
                speak_class = speak_type;
            }
        }

        let mut recipients: Vec<ConnId> = Vec::new();
        if channel_id == CHANNEL_GUILD {
            for member in channel_users {
                let same_guild = match self.creatures.get(member) {
                    Some(CreatureKind::Player(p)) => {
                        !speaker_guild_name.is_empty() && p.social.guild_name == speaker_guild_name
                    }
                    _ => false,
                };
                if same_guild
                    && let Some(conn) = self.sessions.creature_to_conn.get(&member).copied()
                {
                    recipients.push(conn);
                }
            }
        } else if channel_id == crate::chat::CHANNEL_PARTY
            && self.codec.version().caps().party_channel
        {
            let party = self.player_party_id(cid);
            recipients = channel_users
                .iter()
                .filter(|&&m| party.is_some() && self.player_party_id(m) == party)
                .filter_map(|m| self.sessions.creature_to_conn.get(m).copied())
                .collect();
        } else {
            recipients = channel_users
                .iter()
                .filter_map(|m| self.sessions.creature_to_conn.get(m).copied())
                .collect();
        }

        // Fan out to all channel members through the era-aware codec. `sendToChannel` differs by
        // era: 1098 writes `name + u16 level + type + …`, 772 omits the `level` field
        // (`gameserver/src/protocolgame.cpp:1442`). Writing the 1098 layout to a 772 client shifts
        // the speak-type byte, which the client reads as an invalid message mode.
        let statement_id =
            self.log_player_speech(cid, i32::from(speak_class), i32::from(channel_id), text);
        for conn_id in recipients {
            let wire_statement = match self.sessions.conn_to_creature.get(&conn_id).copied() {
                Some(listener) => {
                    let logged = self.log_listener(statement_id, listener);
                    // `Talk` (`operate.c`): lines in the public channels and Tutor carry their
                    // id to everyone. From 8.56 `log_listener` decides.
                    if !self.codec.version().caps().statement_reports
                        && matches!(channel_id, 2 | 4..=7)
                    {
                        statement_id
                    } else {
                        logged
                    }
                }
                None => 0,
            };
            let wire = ToChannelWire {
                speaker_name: Some(speaker_name.clone()),
                level: speaker_level as u16,
                speak_type: speak_class,
                channel_id,
                text: text.to_string(),
            };
            let msg = self.codec.encode_to_channel(wire_statement, &wire);
            self.enqueue_outgoing(conn_id, msg.into_bytes());
        }
    }

    /// 7.72 `COpenChannel` → `OpenChannel` (`chat/own_channel_772.rs`).
    pub fn player_create_private_channel(&mut self, conn_id: ConnId, cid: CreatureId) {
        self.open_own_channel_772(conn_id, cid);
    }

    /// 772 `OpenChannel` invite (`operate.cc:3654-3669`).
    pub fn player_channel_invite(&mut self, cid: CreatureId, target_name: &str) {
        self.channel_invite_772(cid, target_name);
    }

    /// 772 `OpenChannel` exclude (`operate.cc:3743-3747`).
    pub fn player_channel_exclude(&mut self, cid: CreatureId, target_name: &str) {
        self.channel_exclude_772(cid, target_name);
    }

    /// TFS `Game::playerOpenPrivateChannel` — `game.cpp` (~3490).
    /// 772 VIP "Message" / channel list: client `0x9A` + name → `sendOpenPrivateChannel` `0xAD`.
    /// This is the **tell window**, not an owned `PrivateChatChannel` (`0xAA` / `0xB2`).
    pub fn player_open_private_channel(
        &mut self,
        conn_id: ConnId,
        cid: CreatureId,
        receiver_name: &str,
    ) {
        self.open_private_chat_772(conn_id, cid, receiver_name.trim());
    }

    /// TFS `Game::playerWhisper` — `gameserver/src/game.cpp:3400-3422`.
    ///
    /// Spectators within 1 tile (Chebyshev ≤1 in X **and** Y) receive the real text;
    /// beyond that they receive `"pspsps"`. The fan-out + per-viewer distance garbling
    /// is delegated to [`Self::broadcast_creature_whisper`].
    fn player_whisper(&mut self, cid: CreatureId, text: &str) {
        if text.is_empty() {
            return;
        }
        if self.player_record_talk_and_maybe_mute(cid) {
            return;
        }
        self.broadcast_creature_whisper(cid, TALKTYPE_WHISPER, text);
    }

    /// 7.72 `Talk` yell arm (`operate.c`): `RoundNr < EarliestYellRound` throws
    /// `EXHAUSTED`, else the next yell waits 30 rounds and the text goes upper case; then
    /// `RecordTalk` and the 30-field broadcast. The level gate ran in `talk_mode_772`.
    fn player_yell(&mut self, cid: CreatureId, text: &str) -> Option<ReturnValue> {
        let round_nr = self.clock.round_nr;
        let no_exhaust = self.player_has_flag(cid, PLAYER_FLAG_HAS_NO_EXHAUSTION);
        let exhausted = match self.creatures.player_mut(cid) {
            Some(p) if !no_exhaust && round_nr < p.talk_guard.earliest_yell_round => true,
            Some(p) => {
                p.talk_guard.earliest_yell_round = round_nr.saturating_add(YELL_DELAY_ROUNDS);
                false
            }
            None => return None,
        };
        if exhausted {
            return Some(ReturnValue::YouAreExhausted);
        }
        if self.player_record_talk_and_maybe_mute(cid) {
            return None;
        }
        let upper = ascii_uppercase(text);
        self.broadcast_creature_yell(cid, TALKTYPE_YELL, &upper);
        None
    }

    /// TFS `Game::playerSpeakTo` — `src/game.cpp:3654-3678`.
    ///
    /// Private message (tell) to another player by name. Resolves target via
    /// `player_by_name`, downgrades `TALKTYPE_PRIVATE_RED_TO` to `TALKTYPE_PRIVATE_FROM`
    /// unless the sender has `PlayerFlag_CanTalkRedPrivate` or is a GM, checks ghost-mode
    /// visibility, and sends confirmation/failure via `MESSAGE_STATUS_SMALL`.
    fn player_speak_to(
        &mut self,
        cid: CreatureId,
        speak_class: u8,
        receiver: &str,
        text: &str,
    ) -> Option<ReturnValue> {
        let speaker_conn = self.conn_for_creature(cid)?;

        let receiver = receiver.trim();
        if receiver.is_empty() {
            return None;
        }

        // 7.72 `Talk` (`operate.c`) runs `RecordTalk` before `IdentifyPlayer`, so a
        // message to nobody still counts towards muting.
        if self.player_record_talk_and_maybe_mute(cid) {
            return None;
        }

        // 7.72 `IdentifyPlayer(Addressee, false, …)`: a trailing `~` matches a name prefix;
        // no player throws `PLAYERNOTONLINE`, several `NAMEAMBIGUOUS`.
        let target_cid = match self.identify_player_772(receiver) {
            Ok(t) => t,
            Err(rv) => return Some(rv),
        };

        let (target_ghost_mode, speaker_name, speaker_level, target_guid, speaker_target_name) =
            match (self.creatures.get(target_cid), self.creatures.get(cid)) {
                (Some(CreatureKind::Player(target)), Some(CreatureKind::Player(speaker))) => (
                    target.ghost_mode,
                    speaker.base.name.clone(),
                    speaker.level,
                    target.guid,
                    target.base.name.clone(),
                ),
                _ => return None,
            };

        if !self.player_has_flag(cid, PLAYER_FLAG_CANNOT_BE_MUTED) {
            let round_nr = self.clock.round_nr;
            let muting = match self.creatures.get_mut(cid) {
                Some(CreatureKind::Player(p)) => {
                    record_message(&mut p.talk_guard, target_guid.get(), round_nr)
                }
                _ => 0,
            };
            if muting > 0 {
                self.send_player_failure_text(cid, &addressed_too_many_text(muting));
                return None;
            }
        }

        // C++ `if (type == TALKTYPE_PRIVATE_RED_TO && (player->hasFlag(PlayerFlag_CanTalkRedPrivate) || player->getAccountType() >= ACCOUNT_TYPE_GAMEMASTER))`
        // — `game.cpp:3663-3667`. Downgrade to normal private unless sender has flag or an access group (the GM check).
        let actual_speak_class = if speak_class == TALKTYPE_PRIVATE_RED_TO
            && (self.player_has_flag(cid, PLAYER_FLAG_CAN_TALK_RED_PRIVATE)
                || self.player_is_access_player(cid))
        {
            TALKTYPE_PRIVATE_RED_FROM
        } else {
            TALKTYPE_PRIVATE_FROM
        };

        // C++ `toPlayer->sendPrivateMessage(player, type, text);` — `game.cpp:3669`.
        // Era-aware codec: 772 `sendPrivateMessage` omits the `u16 level` field that 1098 writes
        // after the name (`gameserver/src/protocolgame.cpp:1465`).
        if let Some(target_conn) = self.conn_for_creature(target_cid) {
            let statement_id = self.log_player_speech(cid, i32::from(actual_speak_class), 0, text);
            self.log_listener(statement_id, cid);
            let wire_statement = self.log_listener(statement_id, target_cid);
            let wire = PrivateMessageWire {
                speaker_name: Some(speaker_name),
                level: speaker_level as u16,
                speak_type: actual_speak_class,
                text: text.to_string(),
            };
            let msg = self.codec.encode_private_message(wire_statement, &wire);
            self.enqueue_outgoing(target_conn, msg.into_bytes());

            // C++ `toPlayer->onCreatureSay(player, type, text);` — `game.cpp:3670`.
            // Event hook for future talkactions/creaturescripts (CH-6).
            self.events
                .on_creature_say(cid, target_cid, actual_speak_class, text);
        }

        // C++ ghost-mode visibility check — `game.cpp:3672-3676`.
        // If target is in ghost mode and sender cannot see ghosts, report "not online".
        if target_ghost_mode && !self.player_can_see_ghost_mode(cid, target_cid) {
            use tfs_rust_net::outgoing_extra::send_text_message_simple;
            self.enqueue_outgoing(
                speaker_conn,
                send_text_message_simple(
                    self.codec.failure_message_type(),
                    "A player with this name is not online.",
                )
                .into_bytes(),
            );
        } else {
            use tfs_rust_net::outgoing_extra::send_text_message_simple;
            self.enqueue_outgoing(
                speaker_conn,
                send_text_message_simple(
                    self.codec.failure_message_type(),
                    &format!("Message sent to {speaker_target_name}."),
                )
                .into_bytes(),
            );
        }
        None
    }

    /// TFS `Game::playerBroadcastMessage` — `src/game.cpp:1898-1910`.
    ///
    /// GM broadcast to all online players. Requires `PlayerFlag_CanBroadcast`. Sends
    /// `TALKTYPE_BROADCAST` to every online player via `sendPrivateMessage`.
    fn player_broadcast_message(&mut self, cid: CreatureId, text: &str) {
        // C++ `if (!player->hasFlag(PlayerFlag_CanBroadcast))` — `game.cpp:1900-1902`.
        if !self.player_has_flag(cid, PLAYER_FLAG_CAN_BROADCAST) {
            if let Some(conn) = self.conn_for_creature(cid) {
                use tfs_rust_net::outgoing_extra::send_text_message_simple;
                self.enqueue_outgoing(
                    conn,
                    send_text_message_simple(
                        self.codec.failure_message_type(),
                        "You are not allowed to broadcast.",
                    )
                    .into_bytes(),
                );
            }
            return;
        }

        let (speaker_name, speaker_level) = match self.creatures.get(cid) {
            Some(CreatureKind::Player(speaker)) => (speaker.base.name.clone(), speaker.level),
            _ => return,
        };

        // C++ `std::cout << "> " << player->getName() << " broadcasted: \"" << text << "\"." << std::endl;`
        // — `game.cpp:1904`. Console log for audit trail.
        tracing::info!(player = %speaker_name, "broadcasted: \"{}\"", text);

        // C++ `for (const auto& it : players) { it.second->sendPrivateMessage(player, TALKTYPE_BROADCAST, text); }`
        // — `game.cpp:1906-1908`. Fan-out to all online players via the era-aware codec (772 omits
        // the `u16 level` field, `gameserver/src/protocolgame.cpp:1465`).
        let statement_id = self.log_player_speech(cid, i32::from(TALKTYPE_BROADCAST), 0, text);
        for target_conn in self.broadcast_recipient_conns() {
            let listener = self.sessions.conn_to_creature.get(&target_conn).copied();
            let wire_statement =
                listener.map_or(0, |listener| self.log_listener(statement_id, listener));
            let wire = PrivateMessageWire {
                speaker_name: Some(speaker_name.clone()),
                level: speaker_level as u16,
                speak_type: TALKTYPE_BROADCAST,
                text: text.to_string(),
            };
            let msg = self.codec.encode_private_message(wire_statement, &wire);
            self.enqueue_outgoing(target_conn, msg.into_bytes());
        }
    }

    /// C++ `Player::canSeeGhostMode` — `src/player.cpp:729-732`.
    ///
    /// Returns `true` if the viewer can see the target in ghost mode. Access players
    /// (GMs) can always see ghosts; regular players cannot.
    fn player_can_see_ghost_mode(&self, viewer_cid: CreatureId, _target_cid: CreatureId) -> bool {
        self.player_is_access_player(viewer_cid)
    }

    /// 772 `TalkMuteable` (`operate.cc:2220-2227`) — public pack channels plus
    /// say/whisper/yell/PM. Guild and private channels are not talk-muteable.
    fn speak_is_muteable(&self, speak_class: u8, channel_id: u16) -> bool {
        match speak_class {
            TALKTYPE_SAY | TALKTYPE_WHISPER | TALKTYPE_YELL | TALKTYPE_PRIVATE
            | TALKTYPE_PRIVATE_RED => true,
            TALKTYPE_CHANNEL_O | TALKTYPE_CHANNEL_Y | TALKTYPE_CHANNEL_R1 | TALKTYPE_CHANNEL_R2 => {
                channel_id != CHANNEL_GUILD && self.chat.normal_channels.contains_key(&channel_id)
            }
            _ => false,
        }
    }

    /// `TPlayer::RecordTalk` — returns true when this talk tripped mute (do not broadcast).
    fn player_record_talk_and_maybe_mute(&mut self, cid: CreatureId) -> bool {
        if self.player_has_flag(cid, PLAYER_FLAG_CANNOT_BE_MUTED) {
            return false;
        }
        let server_ms = self.clock.server_ms;
        let round_nr = self.clock.round_nr;
        let muting = match self.creatures.get_mut(cid) {
            Some(CreatureKind::Player(p)) => record_talk(&mut p.talk_guard, server_ms, round_nr),
            _ => 0,
        };
        if muting > 0 {
            self.send_player_failure_text(cid, &muted_now_text(muting));
            true
        } else {
            false
        }
    }

    pub(crate) fn send_player_failure_text(&mut self, cid: CreatureId, text: &str) {
        if let Some(conn) = self.conn_for_creature(cid) {
            crate::analytics::security::note_refusal(self, conn);
            let msg =
                outgoing_extra::send_text_message_simple(self.codec.failure_message_type(), text);
            self.enqueue_outgoing(conn, msg.into_bytes());
        }
    }

    /// 772 `CheckForMuting` plus pack `CONDITION_MUTED` (Lua can still apply it).
    fn player_is_muted(&self, cid: CreatureId) -> u32 {
        if self.player_has_flag(cid, PLAYER_FLAG_CANNOT_BE_MUTED) {
            return 0;
        }

        let Some(p) = self.creatures.player(cid) else {
            return 0;
        };

        let from_round = check_for_muting(&p.talk_guard, self.clock.round_nr);
        let mut max_ticks = 0i32;
        for cond in &p.base.active_conditions {
            if cond.ctype == ConditionType::Muted
                && let ConditionData::Generic { ticks } = cond.data
                && ticks > max_ticks
            {
                max_ticks = ticks;
            }
        }
        from_round.max((max_ticks / 1000) as u32)
    }
    // ---- LUA-3 / LUA-4: helpers behind the Lua ScriptHost writes ----

    /// Spell / talk cancel — `SendResult` (`sending.cc:285-357`) /
    /// `Player::sendCancelMessage` (`protocolgame.cpp`). Uses
    /// [`failure_message_type`](tfs_rust_net::codec::ProtocolCodec::failure_message_type)
    /// so 772 clients get `TALK_FAILURE_MESSAGE` (status bar), not
    /// `TALK_STATUS_MESSAGE` (console/chat).
    fn send_spell_fail(&mut self, cid: CreatureId, rv: ReturnValue) {
        // 7.72 `CheckForSpell` catch: `EFFECT_POFF` first, then `SendResult`
        // (`magic.cc:4032-4046`).
        if let Some(pos) = self.creatures.get(cid).map(|k| k.position()) {
            self.broadcast_magic_effect(pos, 3u8);
        }
        if let Some(conn) = self.conn_for_creature(cid) {
            self.send_cancel_message(conn, rv);
        }
    }

    /// Send a status-style text message to a single player creature
    /// (`SendMessage(conn, TALK_STATUS_MESSAGE, ...)` — `crcombat.cc:674-676`,
    /// `enums.hh:672`). Used by the melee poison-on-hit path (M10) to notify a
    /// player target: "You are poisoned.". No-op if the creature has no
    /// connection (NPC/monster target) or is no longer online.
    pub(crate) fn send_player_status_message(&mut self, cid: CreatureId, text: &str) {
        if let Some(conn) = self.conn_for_creature(cid) {
            let msg =
                outgoing_extra::send_text_message_simple(self.codec.status_message_type(), text);
            self.enqueue_outgoing(conn, msg.into_bytes());
        }
    }

    /// `player:sendCancelMessage(text)` — LUA-3. Enqueues a
    /// `MESSAGE_STATUS_SMALL` text message to the player's connection.
    /// C++ reference: `protocolgame.cpp` `sendTextMessage(MESSAGE_STATUS_SMALL, text)`.
    pub(crate) fn send_cancel_message_to(
        &mut self,
        cid: CreatureId,
        text: String,
    ) -> ScriptResult<()> {
        self.creatures
            .get(cid)
            .map(|_| ())
            .ok_or(ScriptError::CreatureNotFound)?;
        if let Some(conn) = self.conn_for_creature(cid) {
            let msg =
                outgoing_extra::send_text_message_simple(self.codec.failure_message_type(), &text);
            self.enqueue_outgoing(conn, msg.into_bytes());
        }
        Ok(())
    }

    /// `player:addCondition(condition)` — LUA-4 / PC-3a Phase 3.
    /// C++ reference: `luascript.cpp:2117` `Creature::addCondition`;
    /// `condition.cpp` `Condition::addCondition` merge rules.
    ///
    /// Full [`tfs_rust_lua::ConditionApplySpec`] → [`ActiveCondition`] via
    /// [`active_condition_from_apply_spec`].
    pub fn lua_script_player_add_condition(
        &mut self,
        creature_u64: u64,
        spec: tfs_rust_lua::ConditionApplySpec,
    ) -> ScriptResult<()> {
        let cid = self
            .resolve_creature_u64(creature_u64)
            .ok_or(ScriptError::CreatureNotFound)?;
        let ctype = condition_type_from_lua(spec.ctype);
        // `CONDITION_PARAM_OWNERGUID` names the player who harms `cid` (`poison_arrow.lua`).
        if spec.owner_guid > 0
            && crate::protection_level::condition_is_harmful(ctype)
            && self
                .player_by_guid
                .get(&PlayerGuid::new(spec.owner_guid as u32))
                .is_some_and(|&owner| self.protection_level_blocks(owner, cid))
        {
            return Ok(());
        }
        if ctype == ConditionType::Drunk {
            // E8: beer/wine stack — ignore Lua ticks / drunkenness (`moveuse.cc:1776-1782`).
            // `SetTimer` first `DelTimer`s, so a running drunk timer sends the icons
            // without it before the re-armed ones (`crskill.c` `TSkillBase::SetTimer`).
            let was_drunk = self.creatures.get(cid).is_some_and(|k| {
                k.base()
                    .active_conditions
                    .iter()
                    .any(|c| c.ctype == ConditionType::Drunk)
            });
            let changed = if let Some(kind) = self.creatures.get_mut(cid) {
                let base = kind.base_mut();
                crate::condition::apply_drink_drunk_stack(
                    &mut base.active_conditions,
                    &mut base.drunkenness,
                )
            } else {
                false
            };
            if changed {
                if was_drunk {
                    self.send_player_icons_timer_cleared(cid, ConditionType::Drunk);
                }
                self.on_condition_started(cid, ConditionType::Drunk);
            }
            return Ok(());
        }
        let mut cond = active_condition_from_apply_spec(&spec, &self.mechanics.profile);
        let go_act = self.creatures.get(cid).map_or(0, |k| k.base().base_speed);
        crate::creature::apply_spell_speed_mdact(&mut cond, go_act, spec.speed);
        apply_condition(&mut self.creatures, cid, cond);
        if spec.owner_guid > 0
            && let Some(&origin) = self
                .player_by_guid
                .get(&PlayerGuid::new(spec.owner_guid as u32))
        {
            set_dot_damage_origin(&mut self.creatures, cid, origin, ctype);
        }
        self.on_condition_started(cid, ctype);
        Ok(())
    }

    /// `player:setInFight(bool)` — PC-3a Phase 3 (`poison_storm.lua`).
    /// Applies / clears `CONDITION_INFIGHT` (bit `1<<10` = 1024).
    /// Duration when applying comes from `config.lua` `pzLocked` (TFS `addInFightTicks`).
    ///
    /// `block_pz` is **false** — matches TFS `addInFightTicks()` default and 772
    /// aggressive spell/rune `BlockLogout(60, false)`. PZ-entry lock is set only when
    /// combat hits a player (`Target->Type == PLAYER`) or fire/poison/energy fields.
    pub fn lua_script_player_set_in_fight(
        &mut self,
        creature_u64: u64,
        in_fight: bool,
    ) -> ScriptResult<()> {
        let cid = self
            .resolve_creature_u64(creature_u64)
            .ok_or(ScriptError::CreatureNotFound)?;
        if in_fight {
            self.player_block_logout_infight(cid, false);
        } else {
            let removed = if let Some(kind) = self.creatures.get_mut(cid) {
                let before = kind.base().active_conditions.len();
                kind.base_mut()
                    .active_conditions
                    .retain(|c| c.ctype != ConditionType::Infight);
                before != kind.base().active_conditions.len()
            } else {
                false
            };
            if let Some(p) = self.creatures.player_mut(cid) {
                p.earliest_logout_round = 0;
                p.earliest_protection_zone_round = 0;
            }
            if removed {
                self.on_condition_ended(cid, ConditionType::Infight);
            } else if self.creatures.player(cid).is_some() {
                self.send_player_icons(cid);
            }
        }
        Ok(())
    }

    /// `player:removeCondition(type, id, subId)` — LUA-4. Immediate-apply
    /// condition removal. C++ reference: `luascript.cpp:2118`
    /// `Creature::removeCondition`; `condition.cpp` `Condition::endCondition`.
    /// When `sub_id == 0`, removes all conditions of `ctype` (spell-script form
    /// `removeCondition(CONDITION_INVISIBLE)`).
    pub fn lua_script_player_remove_condition(
        &mut self,
        creature_u64: u64,
        ctype: i32,
        _cond_id: i32,
        sub_id: u32,
    ) -> ScriptResult<()> {
        let cid = self
            .resolve_creature_u64(creature_u64)
            .ok_or(ScriptError::CreatureNotFound)?;
        let rust_ctype = condition_type_from_lua(ctype);
        let removed = if let Some(kind) = self.creatures.get_mut(cid) {
            let base = kind.base_mut();
            let before = base.active_conditions.len();
            crate::condition::del_timers(&mut base.active_conditions, |c| {
                c.ctype == rust_ctype && (sub_id == 0 || c.sub_id == sub_id)
            });
            before != base.active_conditions.len()
        } else {
            false
        };
        if removed {
            self.on_condition_ended(cid, rust_ctype);
        }
        Ok(())
    }

    /// `sendChannelMessage(channelId, type, message)` — LUA-4 §1.7.
    /// Server-originated channel broadcast (anonymous speaker). Fans out to all
    /// channel members via the era-aware codec's `encode_channel_message`.
    /// C++ reference: `chat.cpp` `sendChannelMessage` / `protocolgame.cpp`
    /// `sendChannelMessage` (`0xAA` anonymous branch).
    pub fn lua_script_send_channel_message(
        &mut self,
        channel_id: u16,
        speak_type: u8,
        text: String,
    ) -> ScriptResult<()> {
        use tfs_rust_net::ChannelMessageWire;
        let Some(channel) = self.chat.get_channel(channel_id) else {
            return Err("channel not found".into());
        };
        let recipients: Vec<ConnId> = channel
            .users
            .iter()
            .filter_map(|m| self.sessions.creature_to_conn.get(m).copied())
            .collect();
        let wire = ChannelMessageWire {
            author: String::new(),
            speak_type,
            channel_id,
            text,
        };
        let msg_bytes = self.codec.encode_channel_message(&wire).into_bytes();
        for conn_id in recipients {
            self.enqueue_outgoing(conn_id, msg_bytes.clone());
        }
        Ok(())
    }

    /// PC-3a Phase 4b — TFS `Condition*::startCondition` + `Player::onAddCondition`.
    ///
    /// Re-apply client-visible side effects for conditions restored from DB.
    ///
    /// TFS applies `storedConditionList` via `addCondition` on login (`player.cpp:1142-1145`),
    /// which runs `startCondition` (speed / invis / light / outfit + icons). We already have
    /// the conditions on `active_conditions` from the blob; this only refreshes wire state.
    pub(crate) fn reapply_persisted_condition_effects(&mut self, cid: CreatureId) {
        let ctypes: Vec<ConditionType> = self
            .creatures
            .get(cid)
            .map_or_default(|k| k.base().active_conditions.iter().map(|c| c.ctype).collect());
        for ctype in ctypes {
            self.on_condition_started(cid, ctype);
        }
    }

    /// Call after the condition is present in `active_conditions`.
    /// C++: `condition.cpp` Speed/Light/Invisible/Outfit start; `player.cpp` `onAddCondition` → `sendIcons`.
    pub(crate) fn on_condition_started(&mut self, cid: CreatureId, ctype: ConditionType) {
        match ctype {
            ConditionType::Haste | ConditionType::Paralyze => {
                if let Some(kind) = self.creatures.get_mut(cid) {
                    Self::recompute_speed_from_conditions(kind.base_mut());
                }
                self.announce_creature_speed(cid);
            }
            ConditionType::Light => {
                self.sync_internal_light_from_conditions(cid);
                self.change_creature_light(cid);
            }
            ConditionType::Invisible => {
                let ghost = matches!(
                    self.creatures.get(cid),
                    Some(CreatureKind::Player(p)) if p.ghost_mode
                );
                if !ghost {
                    self.announce_player_change_visible(cid, false);
                }
            }
            ConditionType::Outfit => {
                self.set_mount_look(cid, 0);
                self.announce_condition_outfit(cid, /*started=*/ true);
            }
            ConditionType::Attributes
                if self.mechanics.profile.buff_spells
                    || self.mechanics.profile.skill_conditions =>
            {
                self.spell_buff_changed(cid);
            }
            _ => {}
        }
        if self.creatures.player(cid).is_some() {
            self.send_player_icons(cid);
        }
    }

    /// PC-3a Phase 4b — TFS `Condition*::endCondition` + `Player::onEndCondition`.
    ///
    /// Call after the condition of `ctype` has been removed (or after a dispel).
    /// C++: `condition.cpp` end; `player.cpp` `onEndCondition` → `sendIcons`.
    pub(crate) fn on_condition_ended(&mut self, cid: CreatureId, ctype: ConditionType) {
        match ctype {
            ConditionType::Haste | ConditionType::Paralyze => {
                if let Some(kind) = self.creatures.get_mut(cid) {
                    Self::recompute_speed_from_conditions(kind.base_mut());
                }
                self.announce_creature_speed(cid);
            }
            ConditionType::Light => {
                self.sync_internal_light_from_conditions(cid);
                self.change_creature_light(cid);
            }
            ConditionType::Invisible => {
                let (ghost, still_invisible) = match self.creatures.get(cid) {
                    Some(CreatureKind::Player(p)) => (p.ghost_mode, p.base.is_invisible()),
                    Some(kind) => (false, kind.base().is_invisible()),
                    None => (false, false),
                };
                if !ghost && !still_invisible {
                    self.announce_player_change_visible(cid, true);
                }
            }
            ConditionType::Outfit => {
                let still_outfit = self.creatures.get(cid).is_some_and(|k| {
                    k.base()
                        .active_conditions
                        .iter()
                        .any(|c| c.ctype == ConditionType::Outfit)
                });
                if !still_outfit {
                    self.announce_condition_outfit(cid, /*started=*/ false);
                }
            }
            ConditionType::Drunk => {
                if let Some(kind) = self.creatures.get_mut(cid) {
                    kind.base_mut().drunkenness = 0;
                }
            }
            ConditionType::Attributes
                if self.mechanics.profile.buff_spells
                    || self.mechanics.profile.skill_conditions =>
            {
                self.spell_buff_changed(cid);
            }
            _ => {}
        }
        if self.creatures.player(cid).is_some() {
            self.send_player_icons(cid);
        }
    }

    /// Copy strongest active `ConditionData::Light` into `Player::internal_light`, or clear.
    /// C++ `ConditionLight::startCondition` / `setNormalCreatureLight` — `condition.cpp` ~1876–1910.
    pub(crate) fn sync_internal_light_from_conditions(&mut self, cid: CreatureId) {
        let Some(p) = self.creatures.player_mut(cid) else {
            return;
        };
        let mut best = crate::creature::LightInfo::default();
        for cond in &p.base.active_conditions {
            if let ConditionData::Light { level, color } = cond.data
                && level > best.level
            {
                best = crate::creature::LightInfo { level, color };
            }
        }
        p.internal_light = best;
    }

    /// Broadcast outfit for condition start (illusion lookType) or end (restore default).
    /// C++ `ConditionOutfit::startCondition` / `endCondition` — `condition.cpp` ~1824–1852.
    fn announce_condition_outfit(&mut self, cid: CreatureId, started: bool) {
        let Some(kind) = self.creatures.get(cid) else {
            return;
        };
        let pos = kind.position();
        let wire_id = crate::login_out::creature_wire_id(cid, kind);
        let outfit = if started {
            let (look_type, look_type_ex) = kind
                .base()
                .active_conditions
                .iter()
                .find_map(|c| match c.data {
                    ConditionData::Outfit {
                        look_type,
                        look_type_ex,
                        ..
                    } => Some((look_type, look_type_ex)),
                    _ => None,
                })
                .unwrap_or((0, 0));
            let o = &kind.base().outfit;
            tfs_rust_net::creature_encode::OutfitWire {
                look_type: look_type.max(0) as u16,
                look_head: o.look_head.clamp(0, 255) as u8,
                look_body: o.look_body.clamp(0, 255) as u8,
                look_legs: o.look_legs.clamp(0, 255) as u8,
                look_feet: o.look_feet.clamp(0, 255) as u8,
                look_addons: o.look_addons.clamp(0, 255) as u8,
                look_mount: 0,
                look_type_ex: crate::login_out::wire_look_type_ex(self, look_type_ex),
            }
        } else {
            let o = &kind.base().outfit;
            tfs_rust_net::creature_encode::OutfitWire {
                look_type: o.look_type.max(0) as u16,
                look_head: o.look_head.clamp(0, 255) as u8,
                look_body: o.look_body.clamp(0, 255) as u8,
                look_legs: o.look_legs.clamp(0, 255) as u8,
                look_feet: o.look_feet.clamp(0, 255) as u8,
                look_addons: o.look_addons.clamp(0, 255) as u8,
                look_mount: crate::login_out::wire_look_mount(o),
                look_type_ex: 0,
            }
        };
        let msg = self
            .codec
            .encode_creature_outfit(wire_id, &self.codec.known_look(outfit));
        // `AnnounceChangedCreature(CREATURE_OUTFIT_CHANGED)` (`operate.cc:61-90`): knowers in
        // game state only.
        self.broadcast_to_knowers(cid, pos, wire_id, msg.into_bytes());
    }
}

/// Map a Lua `ConditionApplySpec` to a core [`ActiveCondition`].
/// PC-3a Phases 2–3 shared mapper — `combat:addCondition` and
/// `creature:addCondition` both go through this.
///
/// C++ reference: `Condition::addCondition` / condition subclasses — `condition.cpp`.
pub(crate) fn active_condition_from_apply_spec(
    spec: &tfs_rust_lua::ConditionApplySpec,
    profile: &crate::formulas::MechanicsProfile,
) -> ActiveCondition {
    let mut ctype = condition_type_from_lua(spec.ctype);
    let elemental = matches!(
        ctype,
        ConditionType::Freezing | ConditionType::Dazzled | ConditionType::Cursed
    );
    if elemental && !profile.elemental_conditions {
        ctype = ConditionType::None;
    }
    let id = if spec.cond_id < 0 {
        0
    } else {
        spec.cond_id as u32
    };
    let rounds_from_ticks = if spec.ticks > 0 {
        // `ProcessSkills` fires every ~1000 ms — convert ms duration to rounds.
        Some((spec.ticks.max(1) + 999) / 1000)
    } else {
        None
    };

    // 8.0 skill potions and other timed skill / magic-level changes (`skillConditions`).
    if ctype == ConditionType::Attributes
        && (profile.skill_conditions || profile.buff_spells)
        && (spec.skills.iter().any(|&v| v != 0) || spec.magic_points != 0)
    {
        let buff = crate::condition::SpellBuff {
            skills: spec.skills,
            magic: spec.magic_points,
            flags: if spec.buff {
                crate::condition::BUFF_STRENGTHENED
            } else {
                0
            },
            ends_ms: u64::MAX,
            ..Default::default()
        };
        let sub_id = if spec.sub_id != 0 {
            spec.sub_id
        } else {
            crate::spell::buff_840::SUB_SKILL_BOOST
        };
        return ActiveCondition::new(
            id,
            sub_id,
            ctype,
            ConditionData::SpellBuff(Box::new(buff)),
            Some(rounds_from_ticks.unwrap_or(1)),
        );
    }

    let (data, timer_rounds_left, skill_count, skill_max_count) = match ctype {
        ConditionType::Light => {
            // 772 `GetCreatureLight` (`info.cc:1238-1281`): skill-only light packs to
            // color 215 (`5*36+5*6+5`). Stock `light.lua` sets LEVEL but not COLOR
            // (TFS ConditionLight also defaults color to 0) — send 215 so the client
            // actually renders the glow instead of black light.
            //
            // Cycle is the radius (`magic.cc:2336` SetTimer).
            let timer = crate::skill_timer::arm_from_spec(ctype, spec).unwrap_or_else(|| {
                crate::skill_timer::SkillTimer {
                    cycle: spec.light_level.clamp(1, 255),
                    count: 0,
                    max_count: 0,
                }
            });
            let level = timer.cycle.clamp(0, 255) as u8;
            let color = if level > 0 && spec.light_color == 0 {
                215
            } else {
                spec.light_color.clamp(0, 255) as u8
            };
            (
                ConditionData::Light { level, color },
                Some(timer.cycle),
                timer.count,
                timer.max_count,
            )
        }
        ConditionType::Haste | ConditionType::Paralyze => {
            let timer = crate::skill_timer::arm_from_spec(ctype, spec).unwrap_or_else(|| {
                crate::skill_timer::SkillTimer {
                    cycle: rounds_from_ticks.unwrap_or(1),
                    count: 0,
                    max_count: 0,
                }
            });
            (
                ConditionData::Speed {
                    // Raw percent so the skill timer still sees 70 vs 30. Apply sites
                    // rewrite this to MDAct via `apply_spell_speed_mdact`.
                    flat_delta: spec.speed,
                },
                Some(timer.cycle),
                timer.count,
                timer.max_count,
            )
        }
        ConditionType::Outfit => (
            ConditionData::Outfit {
                look_type: spec.look_type,
                look_type_ex: u16::try_from(spec.look_type_ex).unwrap_or(0),
                colors: None,
            },
            rounds_from_ticks,
            0,
            0,
        ),
        ConditionType::Poison => {
            // 772 `SetTimer(SKILL_POISON, Damage, 3, 3, -1)` — `crmain.cc:589`.
            let rank = if spec.cycle != 0 { spec.cycle.abs() } else { 1 };
            let interval = if spec.max_count > 0 {
                spec.max_count
            } else if spec.count > 0 {
                spec.count
            } else {
                3
            };
            (
                ConditionData::Damage {
                    total_rank: rank,
                    factor_percent: 50,
                },
                Some(rank),
                interval,
                interval,
            )
        }
        ConditionType::Fire | ConditionType::Energy => {
            // 772 `SetTimer(SKILL_BURNING, Damage/10, 8, 8)` / energy `…, 10, 10`
            // (`crmain.cc:600,610`). `cycle` = Events remaining; `count`/`max_count` =
            // ProcessSkills interval between Events (not total duration).
            let default_interval = if ctype == ConditionType::Fire { 8 } else { 10 };
            let interval = if spec.max_count > 0 {
                spec.max_count
            } else if spec.count > 0 {
                spec.count
            } else {
                default_interval
            };
            let cycle = if spec.cycle > 0 {
                spec.cycle
            } else {
                rounds_from_ticks.unwrap_or(interval)
            };
            let rank = spec.cycle.abs();
            let data = if rank > 0 {
                ConditionData::Damage {
                    total_rank: rank,
                    factor_percent: 0,
                }
            } else {
                ConditionData::Generic { ticks: spec.ticks }
            };
            (data, Some(cycle.max(1)), interval, interval)
        }
        ConditionType::Freezing | ConditionType::Dazzled | ConditionType::Cursed => {
            // 8.1: `CONDITION_PARAM_CYCLE` hit points lost every `COUNT` / `MAX_COUNT`
            // rounds (default 4: TibiaWiki "Freezing" rev 217330, "8 hit points every 4
            // turns") until `TICKS` runs out (default one event).
            let interval = if spec.max_count > 0 {
                spec.max_count
            } else if spec.count > 0 {
                spec.count
            } else {
                4
            };
            let events = rounds_from_ticks.map_or(1, |r| (r / interval).max(1));
            (
                ConditionData::Damage {
                    total_rank: spec.cycle.abs(),
                    factor_percent: 0,
                },
                Some(events),
                interval,
                interval,
            )
        }
        ConditionType::Regeneration => (
            ConditionData::Regeneration {
                health_gain: spec.health_gain,
                health_ticks_ms: spec.health_ticks.max(0) as u32,
                mana_gain: spec.mana_gain,
                mana_ticks_ms: spec.mana_ticks.max(0) as u32,
                health_elapsed_ms: 0,
                mana_elapsed_ms: 0,
            },
            rounds_from_ticks,
            0,
            0,
        ),
        ConditionType::Invisible | ConditionType::ManaShield => {
            let timer = crate::skill_timer::arm_from_spec(ctype, spec).unwrap_or_else(|| {
                crate::skill_timer::SkillTimer {
                    cycle: rounds_from_ticks.unwrap_or(1),
                    count: 0,
                    max_count: 0,
                }
            });
            (
                ConditionData::Generic { ticks: spec.ticks },
                Some(timer.cycle),
                timer.count,
                timer.max_count,
            )
        }
        _ => (
            ConditionData::Generic { ticks: spec.ticks },
            rounds_from_ticks,
            0,
            0,
        ),
    };

    ActiveCondition {
        id,
        sub_id: spec.sub_id,
        ctype,
        data,
        timer_rounds_left,
        skill_count,
        skill_max_count,
        non_lethal: false,
        full_player_damage: false,
    }
}

/// Map a Lua-facing 772 bit-flag `ConditionType_t` value to the Rust
/// `ConditionType` enum (TFS 1.4.2 sequential numbering).
///
/// The 772 enum (`enums.h:249-269`) uses `1 << N` bit flags; the Rust enum
/// (`tfs_rust_common::enums::ConditionType`) uses sequential `0..=24`. Only the
/// variants used by the channel scripts are mapped here; unknown values log a
/// warning and return `ConditionType::None` (no-op).
///
/// C++ reference: `enums.h:249-269` `ConditionType_t` (772 bit flags).
pub(crate) fn condition_type_from_lua(ctype: i32) -> ConditionType {
    match ctype {
        0 => ConditionType::None,
        1 => ConditionType::Poison,                // 1 << 0
        2 => ConditionType::Fire,                  // 1 << 1
        4 => ConditionType::Energy,                // 1 << 2
        8 => ConditionType::Bleeding,              // 1 << 3
        16 => ConditionType::Haste,                // 1 << 4
        32 => ConditionType::Paralyze,             // 1 << 5
        64 => ConditionType::Outfit,               // 1 << 6
        128 => ConditionType::Invisible,           // 1 << 7
        256 => ConditionType::Light,               // 1 << 8
        512 => ConditionType::ManaShield,          // 1 << 9
        1024 => ConditionType::Infight,            // 1 << 10
        2048 => ConditionType::Drunk,              // 1 << 11
        16384 => ConditionType::Muted,             // 1 << 14
        32768 => ConditionType::ChannelMutedTicks, // 1 << 15
        65536 => ConditionType::YellTicks,         // 1 << 16
        131072 => ConditionType::Attributes,       // 1 << 17
        1_048_576 => ConditionType::Freezing,      // 1 << 20 (8.1)
        2_097_152 => ConditionType::Dazzled,       // 1 << 21 (8.1)
        4_194_304 => ConditionType::Cursed,        // 1 << 22 (8.1)
        other => {
            tracing::warn!(
                ctype = other,
                "unknown 772 ConditionType bit-flag; mapping to None"
            );
            ConditionType::None
        }
    }
}
///
/// Uses `std::transform(..., toupper)` which is ASCII-only for the 772 Latin-1 client
/// charset. Rust `.to_uppercase()` is Unicode-aware and would produce different bytes
/// for non-ASCII characters (e.g. accented letters), so this helper mirrors the C++
/// byte-level `toupper` behavior exactly.
fn ascii_uppercase(s: &str) -> String {
    s.bytes().map(|b| b.to_ascii_uppercase() as char).collect()
}

/// The 8.6 spoken form of a cast: the spell's words without the syllable commas, then
/// `"param"` for a spell that takes one (TFS 8.60 `Spells::playerSaySpell`).
pub(crate) fn unified_spell_text(
    spell: &tfs_rust_content::spells::InstantSpellDef,
    param: &str,
) -> String {
    let mut words: String = spell.words.chars().filter(|&c| c != ',').collect();
    let param = param.trim().trim_matches('"');
    if (spell.has_param || spell.has_player_name_param) && !param.is_empty() {
        words.push_str(" \"");
        words.push_str(param);
        words.push('"');
    }
    words
}

/// 8.1 attack group: offensive spells and runes (2 s).
pub(crate) const SPELL_GROUP_ATTACK: u8 = 1;
/// 8.1 healing group: healing and support spells and runes (1 s).
pub(crate) const SPELL_GROUP_HEALING: u8 = 2;

/// The 8.1 exhaust group of a spell or rune: its own `:group`, else attack when it is
/// aggressive and healing otherwise (TibiaWiki "Exhaust" rev 200405, 2008-11-30).
pub(crate) fn spell_exhaust_group(group: u8, aggressive: bool) -> u8 {
    match group {
        0 if aggressive => SPELL_GROUP_ATTACK,
        0 => SPELL_GROUP_HEALING,
        g => g,
    }
}

/// How long a cast exhausts its 8.1 group: the spell's `:groupCooldown` when it names
/// a group, else 2000 ms for attack and 1000 ms for the rest.
pub(crate) fn spell_group_exhaust_ms(group: u8, group_cooldown: u32, aggressive: bool) -> u64 {
    if group != 0 && group_cooldown > 0 {
        return u64::from(group_cooldown);
    }
    if spell_exhaust_group(group, aggressive) == SPELL_GROUP_ATTACK {
        2000
    } else {
        1000
    }
}

#[cfg(test)]
#[path = "game_world_chat_apply_spec_tests.rs"]
mod apply_spec_tests;

#[cfg(test)]
#[path = "spell_groups_860_tests.rs"]
mod spell_groups_860_tests;
