//! Player chat dispatch — `Game::playerSay` and the per-talk-type handlers.
//!
//! Mirrors `game_world_spectators.rs`'s `impl GameWorld` extension-file pattern.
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

use crate::chat::{CHANNEL_GUILD, CHANNEL_TRADE};
use crate::chat_talk::{
    addressed_too_many_text, check_for_muting, muted_now_text, muted_still_text, record_message,
    record_talk, stamp_trade_channel, trade_channel_blocked,
};
use crate::combat::{apply_condition, set_dot_damage_origin};
use crate::condition::{ActiveCondition, ConditionData};
use crate::config::ConfigManager;
use crate::creature::CreatureKind;
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::player::flags::{
    PLAYER_FLAG_CAN_BROADCAST, PLAYER_FLAG_CAN_TALK_RED_PRIVATE, PLAYER_FLAG_CANNOT_BE_MUTED,
    PLAYER_FLAG_CANNOT_USE_SPELLS, PLAYER_FLAG_HAS_INFINITE_MANA, PLAYER_FLAG_HAS_INFINITE_SOUL,
    PLAYER_FLAG_HAS_NO_EXHAUSTION, PLAYER_FLAG_IGNORE_SPELL_CHECK,
};
use crate::return_value::ReturnValue;
use tfs_rust_content::spells::InstantSpellDef;
use tfs_rust_net::ChannelOpenWire;
use tfs_rust_net::CreatePrivateChannelWire;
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

impl GameWorld {
    /// `creature:say(text[, type])` — E5. Viewport broadcast only.
    /// Must not call [`Self::player_say`] (that path parses spells).
    /// TFS `luaCreatureSay` → `Game::internalCreatureSay`; 772 `Talk` (`TALK_SAY=1`).
    pub fn lua_script_player_say(
        &mut self,
        creature_u64: u64,
        text: String,
        speak_type: u8,
    ) -> Result<(), String> {
        let cid = self
            .resolve_creature_u64(creature_u64)
            .ok_or_else(|| "say: creature not found".to_string())?;
        self.broadcast_creature_say_viewport(cid, speak_type, &text);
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
        if !matches!(self.creatures.get(cid), Some(CreatureKind::Player(_))) {
            return;
        }
        // 772 `TALK_GAMEMASTER_REQUEST` (`enums.hh:657`, `receiving.cc:888`).
        // 8.0 speak class 6 is the rule-violation channel (`800src/const.h`).
        if self.codec.version().raw() < 800 && speak_class == 6 {
            self.open_gamemaster_request(cid, text);
            return;
        }
        let _ = self.creature_todo_add(
            cid,
            crate::creature_todo::CreatureAction::Talk {
                text: text.to_string(),
                speak_class,
                channel_id,
                addressee: receiver.to_string(),
                check_spamming: true,
            },
        );
        // `ToDoStart` clamps Delay < 1 to 1 (`cract.cc:1016-1018`); `TDTalk` has no
        // `CalculateDelay` arm (default 0).
        self.todo_start_from_action(cid, 1);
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
        // C++ `Player* player = getPlayerByID(playerId); if (!player) return;`
        let is_player = matches!(self.creatures.get(cid), Some(CreatureKind::Player(_)));
        if !is_player {
            return;
        }

        // C++ `player->resetIdleTime();` — `player.cpp`. Mirrors `walk/mod.rs` inline reset.
        if let Some(CreatureKind::Player(p)) = self.creatures.get_mut(cid) {
            p.last_activity = Instant::now();
        }

        // C++ `if (playerSaySpell(player, type, text)) return;` — `game.cpp:3219`.
        // CH-6 seam: word-based spell/talkaction dispatch is not wired yet (no Lua
        // talkactions runtime, no spell-words table). Stub returns `false` = "not
        // handled", matching current behavior (no spells triggered via say text today).
        if self.player_say_spell(cid, speak_class, text) {
            return;
        }

        // 772 `CheckForMuting` only on muteable modes (`operate.cc:2220-2235`).
        // Guild / private / party channels stay speakable while muted.
        if self.speak_is_muteable(speak_class, channel_id) {
            let mute_seconds = self.player_is_muted(cid);
            if mute_seconds > 0 {
                self.send_player_failure_text(cid, &muted_still_text(mute_seconds));
                return;
            }
        }

        // C++ `if (!text.empty() && text.front() == '/' && player->isAccessPlayer()) return;`
        // — `game.cpp:3229-3231`. GM `/`-prefix commands are handled by the talkaction
        // layer (CH-6); for access players the line is consumed and never broadcast.
        if !text.is_empty() && text.as_bytes()[0] == b'/' && self.player_is_access_player(cid) {
            return;
        }

        // C++ `switch (type)` — `game.cpp:3235-3280`.
        match speak_class {
            TALKTYPE_SAY => {
                if self.player_record_talk_and_maybe_mute(cid) {
                    return;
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
                self.player_yell(cid, text);
            }
            TALKTYPE_PRIVATE | TALKTYPE_PRIVATE_RED | TALKTYPE_RVR_ANSWER => {
                // C++ `playerSpeakTo(player, type, receiver, text)` — `game.cpp:3557`.
                // `TALKTYPE_RVR_ANSWER` is the RVR tell path — non-goal per §1, but the
                // C++ switch folds it into `playerSpeakTo`; leave it stubbed until
                // the RVR sign-off decision (§4.6).
                if speak_class == TALKTYPE_RVR_ANSWER {
                    tracing::warn!(conn_id = conn_id.0, cid = ?cid, "player_say RVR_ANSWER — non-goal (§1)");
                    return;
                }
                self.player_speak_to(cid, speak_class, receiver, text);
            }
            TALKTYPE_CHANNEL_O | TALKTYPE_CHANNEL_Y | TALKTYPE_CHANNEL_R1 | TALKTYPE_CHANNEL_R2 => {
                // `800src/game.cpp` `playerSay`: speech on the rule channel is a local say.
                if channel_id == crate::chat::CHANNEL_RULE_REP && self.rule_channel_era() {
                    self.player_say(conn_id, cid, TALKTYPE_SAY, 0, receiver, text);
                    return;
                }
                self.player_talk_to_channel(cid, speak_class, channel_id, text);
            }
            TALKTYPE_BROADCAST => {
                // C++ `playerBroadcastMessage(player, text)` — `game.cpp:3567`.
                self.player_broadcast_message(cid, text);
            }
            TALKTYPE_RVR_CHANNEL | TALKTYPE_RVR_CONTINUE => {
                // `800src/game.cpp` `playerReportRuleViolationReport` /
                // `playerContinueRuleViolationReport`. 772 keeps class 6 on the
                // gamemaster-request path above.
                if self.rule_channel_era() {
                    if speak_class == TALKTYPE_RVR_CHANNEL {
                        self.player_report_rule_channel(cid, text);
                    } else {
                        self.player_continue_rule_channel(cid, text);
                    }
                }
            }
            other => {
                tracing::warn!(conn_id = conn_id.0, cid = ?cid, speak_class = other, "player_say unknown speak class");
            }
        }
    }

    /// TFS `InstantSpell::canCast` learn/vocation arm (`spells.cpp:617-627`).
    /// 772 `SpellKnown` (`crplayer.cc:1130`) / GetSpellbook (`magic.cc:3830`).
    ///
    /// `config.lua` `learnSpells`: true → persist `player_spells` (NPC `TeachSpell`);
    /// house `al*` / level 0 skip. false → vocation map only (`needLearn` ignored).
    /// Does **not** honor `IGNORE_SPELL_CHECK` — GetSpellbook never dumps ALL_SPELLS.
    pub(crate) fn player_knows_instant(&self, cid: CreatureId, spell: &InstantSpellDef) -> bool {
        if self.config.get_bool("learnSpells").unwrap_or(false) {
            if !crate::spell_learn::spoken_spell_requires_learn(spell) {
                return true;
            }
            return self
                .creatures
                .get(cid)
                .and_then(|k| match k {
                    CreatureKind::Player(p) => p.persist.as_ref(),
                    _ => None,
                })
                .is_some_and(|b| crate::spell_learn::persist_knows_spell(&b.spells, spell));
        }
        if spell.vocations.is_empty() {
            return true;
        }
        let voc_id = match self.creatures.get(cid) {
            Some(CreatureKind::Player(p)) => p.vocation_id,
            _ => return false,
        };
        let voc_name = self
            .vocations
            .vocations
            .get(&(voc_id as u16))
            .map(|v| v.name.as_str())
            .unwrap_or("");
        spell
            .vocations
            .iter()
            .any(|v| v.eq_ignore_ascii_case(voc_name))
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
    fn player_say_spell(&mut self, cid: CreatureId, _speak_class: u8, text: &str) -> bool {
        // CH-6: Talkaction dispatch — `talkaction.cpp:84-134`
        // `TalkActions::playerSaySpell`. Checked BEFORE spell words, matching
        // C++ `Game::playerSaySpell` order (`game.cpp:3379` talkactions first,
        // then `g_spells->playerSaySpell` at `:3385`).
        //
        // `TALKACTION_BREAK` (onSay returned false) → consumed, return true.
        // `TALKACTION_CONTINUE` (onSay returned true) → fall through to spell
        // check, matching C++ behavior.
        let talkaction_result = crate::lua_scope::fire_talkaction(self, cid, text);
        tracing::debug!(?cid, text, ?talkaction_result, "CH-6 talkaction dispatch");
        if matches!(
            talkaction_result,
            crate::event_dispatcher::TalkActionResult::Break
        ) {
            return true;
        }

        // Look up the spell by matching player-typed text against registered
        // spell words. C++ `Spells::getInstantSpell` — `spells.cpp:223-251`.
        // This handles comma-separated registered words (e.g. `"ex,evo, vis, lux"`)
        // matched against space-separated player input (e.g. `"exevo vis lux"`),
        // plus parameter extraction for spells with `hasParam`/`hasPlayerNameParam`.
        let Some((spell, param)) = self.spells.get_instant_spell(text) else {
            // If a talkaction matched but returned `Continue`, the text is not a
            // spell — return `false` so the caller proceeds to the `/`-prefix
            // access-player drop (line 3229 in C++).
            return false; // Not a known spell — plain chat.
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
        // Berserk mana is `level * 4` (`magic.cc:3560`), not the pack `manaPercent`.
        let mana_cost = crate::combat::corpus_spells::spoken_mana_cost(
            &spell.words,
            player_level,
            player_max_mana,
            spell.mana,
            spell.mana_percent,
        );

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

            // Aggressive spell in PZ — 772 `CastSpell` `magic.cc:3403-3407`.
            if spell.is_aggressive {
                let player_pos = self
                    .creatures
                    .get(cid)
                    .map(|k| k.position())
                    .unwrap_or_default();
                let in_pz = self
                    .map
                    .get_tile(player_pos)
                    .is_some_and(|t| t.body().zone == tfs_rust_common::enums::ZoneType::Protection);
                if in_pz {
                    self.send_spell_fail(cid, ReturnValue::ActionNotPermittedInProtectionZone);
                    return true;
                }
            }
        }

        // Exhaustion — 772 `CastSpell` `magic.cc:3399-3401` (outside spellbook/vocation
        // gates; only `HasNoExhaustion` / `NO_EXHAUSTION` skips). Was wrongly nested under
        // `IgnoreSpellCheck`, and `spell.cooldown == 0` made `delay_spell_ms` a no-op.
        // TFS `:group` / `:groupCooldown` is an additive map gate (not a second 772 clock).
        let server_ms = self.server_ms;
        if !no_exhaustion {
            let spell_ready = self
                .creatures
                .get(cid)
                .map(|k| k.base().spell_ready_at(server_ms))
                .unwrap_or(true);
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

        // 772 `RuneSpell`: no blank rune in either hand → `MAGICITEM`, nothing spent.
        if crate::conjure::rune_spell_without_blank(self, cid, &spell.words) {
            self.send_spell_fail(cid, ReturnValue::YouNeedAMagicItemToCastSpell);
            return true;
        }

        // Mana / soul — 772 `CheckMana` (`magic.cc:731-774`) runs inside the spell's
        // handler, after the exhaustion and PZ checks and after the handler's
        // `ComputeDamage` roll (`magic.cc:3411-3600`): a refused cast still draws it.
        if !ignore_spell_check
            && ((!infinite_mana && player_mana < mana_cost as i32)
                || (!infinite_soul && player_soul < spell.soul as i32))
        {
            if let Some(variation) =
                crate::combat::corpus_spells::roll_before_mana_check(&spell.words)
            {
                let _ = self.parity_random(-variation, variation);
            }
            let fail = if !infinite_mana && player_mana < mana_cost as i32 {
                ReturnValue::NotEnoughMana
            } else {
                ReturnValue::NotEnoughSoul
            };
            self.send_spell_fail(cid, fail);
            return true;
        }

        // Deduct mana + soul — 772 `CheckMana` `magic.cc:753-763` (skipped under
        // `UNLIMITED_MANA` / TFS `HasInfiniteMana` / `HasInfiniteSoul`).
        // PC-5: mana spent advances magic level (`Player::addManaSpent`).
        let profile = self.mechanics.profile;
        let mana_for_tries = if infinite_mana { 0 } else { mana_cost };
        let magic_tries = ConfigManager::scale_tries(
            mana_for_tries as u64,
            self.config.rate_magic().unwrap_or(1.0),
        );
        let mut levels_gained = 0u32;
        let mut new_maglevel = 0i32;
        {
            let hooks = &self.mechanics.hooks;
            if let Some(CreatureKind::Player(p)) = self.creatures.get_mut(cid) {
                if !infinite_mana {
                    p.mana -= mana_cost as i32;
                }
                if !infinite_soul {
                    p.economy.soul -= spell.soul as i32;
                }
                if mana_for_tries > 0 {
                    levels_gained = p.magic_increase(magic_tries, &profile, hooks);
                    new_maglevel = p.skills.maglevel;
                }
            }
        }
        // 772 `TSkillMana::Set` / `TSkillSoulpoints::Set` → `SendPlayerData`
        // (`crskill.cc:704-713, 780-789`) on every CheckMana deduct. Always refresh
        // `0xA0` (magic-level advances also send advance text via this helper).
        self.notify_magic_tries_gained(cid, levels_gained, new_maglevel);

        // Exhaustion set — 772 `CheckMana` Delay + TFS groupCooldown knob.
        let cooldown_ms = self.spell_exhaust_delay_ms(spell.cooldown);
        self.player_apply_spell_exhaust_ms(cid, cooldown_ms);
        if spell.group != 0
            && spell.group_cooldown > 0
            && !no_exhaustion
            && let Some(CreatureKind::Player(p)) = self.creatures.get_mut(cid)
        {
            let end = server_ms.saturating_add(u64::from(spell.group_cooldown));
            p.spell_group_cooldown_end
                .entry(spell.group)
                .and_modify(|t| *t = (*t).max(end))
                .or_insert(end);
        }

        // Aggressive spoken spells — 772 `CastSpell` end `BlockLogout(60, false)`
        // (`magic.cc:3636-3638`). Logout / swords yes; PZ-entry lock only when damage
        // hits a *player* (`combat_execute_with_stimulus` → `Target->Type == PLAYER`).
        // Using `true` here wrongly PZ-locked after UE / energy strike on monsters.
        if spell.is_aggressive {
            self.player_block_logout_infight(cid, false);
        }

        // PC-3a: Dispatch the `onCastSpell` Lua callback.
        // C++ reference: 772 spell execution is hardcoded per `SpellNr` switch
        // (`magic.cc:3411+`); 1098 uses `InstantSpell::castSpell` → Lua callback.
        // We dispatch via `fire_on_cast_spell` which calls the Lua runtime's
        // `call_on_cast_spell` → the spell's `onCastSpell(creature, variant)`
        // function, which in turn calls `combat:execute(creature, variant)`.
        let has_param = spell.has_param || spell.has_player_name_param;
        let callback_success = crate::lua_scope::fire_on_cast_spell(
            self,
            &spell.words,
            cid,
            spell.need_direction,
            has_param,
            &param,
        );
        tracing::debug!(
            ?cid,
            spell_words = %spell.words,
            mana_cost,
            soul_cost = spell.soul,
            cooldown_ms,
            callback_success,
            "PC-3a spell cast"
        );

        // 772 `playerSaySpell` — `game.cpp:3388`: after a successful spell cast,
        // the player's original input text is broadcast as a `TALKTYPE_SAY`
        // message to nearby spectators (unless `EMOTE_SPELLS` config is on,
        // which uses `TALKTYPE_MONSTER_SAY` instead). We broadcast the original
        // `text` — not `spell.words` (which is comma-separated for matching) —
        // so the chat shows exactly what the player typed.
        self.broadcast_creature_say_viewport(cid, TALKTYPE_SAY, text);

        true // Text consumed — chat broadcast already done above.
    }

    /// 772 `CheckMana` Delay when Lua omits `:cooldown()` / cooldown is 0.
    /// Open PvP / NoPvp worlds: 2000 ms; optional-PvP enforced: 1000 ms
    /// (`magic.cc` MassCombat / AngleCombat callers). Explicit `:cooldown(n)` wins.
    pub(crate) fn spell_exhaust_delay_ms(&self, spell_cooldown: u32) -> u64 {
        if spell_cooldown > 0 {
            return u64::from(spell_cooldown);
        }
        match self.pvp_config.world_type {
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
        let Some(CreatureKind::Player(player)) = self.creatures.get(cid) else {
            return;
        };

        let player_guid = player.guid;
        let guild_id = self.guilds.player_guild.get(&cid).copied();
        let party_leader = self
            .parties
            .values()
            .find(|p| p.leader == cid || p.members.contains(&cid))
            .map(|p| p.leader);

        let channel_list =
            self.chat
                .get_channel_list(cid, Some(player_guid), guild_id, party_leader);
        let msg = outgoing_extra::send_channels_dialog_full(&channel_list);

        self.pending_outgoing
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

        let channel_name = channel.name.clone();
        let is_public = channel.public_channel;
        let player_guid = match self.creatures.get(cid) {
            Some(CreatureKind::Player(player)) => player.guid,
            _ => return,
        };

        // Private channel: owner or invite. Public channels fall through to canJoin.
        if !is_public {
            let is_owner = self
                .chat
                .get_private_channel(channel_id)
                .map(|pc| pc.owner == cid)
                .unwrap_or(false);
            let is_invited = self
                .chat
                .get_private_channel(channel_id)
                .map(|pc| pc.invited.contains(&player_guid))
                .unwrap_or(false);

            if !is_owner && !is_invited {
                return;
            }
        }

        if !crate::lua_scope::fire_channel_can_join(self, channel_id, cid) {
            return;
        }

        self.chat.add_user_to_channel(channel_id, cid);
        crate::lua_scope::fire_channel_on_join(self, channel_id, cid);

        // `800src/game.cpp` `playerOpenChannel`: the rule channel sends `0xAE`
        // instead of the normal `0xAC` open ack.
        if channel_id == crate::chat::CHANNEL_RULE_REP && self.rule_channel_era() {
            let bytes = self.encode_open_rule_channel(channel_id);
            self.pending_outgoing
                .entry(conn_id)
                .or_default()
                .push(bytes.into());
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
        self.pending_outgoing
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
        if self.chat.is_user_in_channel(channel_id, cid) {
            crate::lua_scope::fire_channel_on_leave(self, channel_id, cid);
        }
        self.chat.remove_user_from_channel(channel_id, cid);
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
        let Some(CreatureKind::Player(player)) = self.creatures.get(cid) else {
            return;
        };

        let speaker_guid = player.guid;
        let speaker_level = player.level;
        let speaker_name = player.base.name.clone();
        let speaker_guild_name = player.social.guild_name.clone();
        let speaker_guild_id = player.social.guild_id;

        if self.chat.get_channel(channel_id).is_none() {
            return;
        }
        if !self.chat.is_user_in_channel(channel_id, cid) {
            return;
        }

        let channel_users: Vec<CreatureId> = if channel_id == CHANNEL_GUILD {
            speaker_guild_id
                .and_then(|gid| self.chat.guild_channels.get(&gid))
                .or_else(|| self.chat.get_channel(channel_id))
                .map(|ch| ch.users.iter().copied().collect())
                .unwrap_or_default()
        } else {
            self.chat
                .get_channel(channel_id)
                .map(|ch| ch.users.iter().copied().collect())
                .unwrap_or_default()
        };

        let _ = speaker_guid;

        // Pack Trade id 6 — corpus `EarliestTradeChannelRound + 120` (`operate.cc:2263-2270`).
        if channel_id == CHANNEL_TRADE {
            let round_nr = self.round_nr;
            let blocked = match self.creatures.get(cid) {
                Some(CreatureKind::Player(p)) => trade_channel_blocked(&p.talk_guard, round_nr),
                _ => false,
            };
            if blocked {
                self.send_player_failure_text(cid, "You may only place one offer in two minutes.");
                return;
            }
            if let Some(CreatureKind::Player(p)) = self.creatures.get_mut(cid) {
                stamp_trade_channel(&mut p.talk_guard, round_nr);
            }
        }

        if self.speak_is_muteable(TALKTYPE_CHANNEL_Y, channel_id)
            && self.player_record_talk_and_maybe_mute(cid)
        {
            return;
        }

        match crate::lua_scope::fire_channel_on_speak(self, channel_id, cid, speak_class, text) {
            crate::chat_hooks::ChannelSpeakResult::Cancel => return,
            crate::chat_hooks::ChannelSpeakResult::Keep => {}
            crate::chat_hooks::ChannelSpeakResult::Retype(speak_type) => {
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
                if same_guild && let Some(conn) = self.creature_to_conn.get(&member).copied() {
                    recipients.push(conn);
                }
            }
        } else {
            recipients = channel_users
                .iter()
                .filter_map(|m| self.creature_to_conn.get(m).copied())
                .collect();
        }

        // Fan out to all channel members through the era-aware codec. `sendToChannel` differs by
        // era: 1098 writes `name + u16 level + type + …`, 772 omits the `level` field
        // (`gameserver/src/protocolgame.cpp:1442`). Writing the 1098 layout to a 772 client shifts
        // the speak-type byte, which the client reads as an invalid message mode.
        let statement_id =
            self.log_player_speech(cid, i32::from(speak_class), i32::from(channel_id), text);
        for conn_id in recipients {
            let wire_statement = match self.conn_to_creature.get(&conn_id).copied() {
                Some(listener) => self.log_listener(statement_id, listener),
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

    /// TFS `Game::playerCreatePrivateChannel` — `game.cpp:2023`.
    ///
    /// Creates a new private channel (premium-only gate). The channel name is
    /// server-generated as "Private Channel <id>".
    ///
    /// C++ reference: `src/game.cpp` `Game::playerCreatePrivateChannel`; `chat.cpp` `Chat::createChannel`.
    pub fn player_create_private_channel(&mut self, conn_id: ConnId, cid: CreatureId) {
        if !matches!(self.creatures.get(cid), Some(CreatureKind::Player(_))) {
            return;
        }

        // Premium-only gate — 772 `NOPREMIUMACCOUNT` (`operate.cc:3543-3545`).
        if !self.player_is_premium(cid) {
            self.send_cancel_message(conn_id, ReturnValue::YouNeedPremiumAccount);
            return;
        }

        // Generate channel name (server-generated)
        let channel_id = self.chat.next_private_channel_id;
        let channel_name = format!("Private Channel {}", channel_id);

        // Create private channel
        let channel_id = self.chat.create_private_channel(channel_name.clone(), cid);

        // Add owner to channel
        self.chat.add_user_to_channel(channel_id, cid);

        // Send creation ack (use codec version - 772 omits owner/invited)
        let wire = CreatePrivateChannelWire {
            channel_id,
            name: channel_name.clone(),
            owner_name: String::new(), // 772 ignores this
            invited: Vec::new(),       // 772 ignores this
        };
        let msg = self.codec.encode_create_private_channel(&wire);
        self.pending_outgoing
            .entry(conn_id)
            .or_default()
            .push(msg.into_bytes().into());
    }

    /// 772 `OpenChannel` invite (`operate.cc:3654-3669`).
    pub fn player_channel_invite(&mut self, cid: CreatureId, target_name: &str) {
        let Some(CreatureKind::Player(owner)) = self.creatures.get(cid) else {
            return;
        };
        let owner_name = owner.base.name.clone();
        let owner_sex = owner.sex;

        let Some(channel_id) = self
            .chat
            .private_channels
            .iter()
            .find(|(_, pc)| pc.owner == cid)
            .map(|(id, _)| *id)
        else {
            self.send_player_failure_text(cid, "You do not own a private channel.");
            return;
        };

        let Some(target_id) = self.find_online_player_by_name(target_name) else {
            self.send_player_failure_text(cid, "A player with this name is not online.");
            return;
        };

        let Some(CreatureKind::Player(target_player)) = self.creatures.get(target_id) else {
            return;
        };
        let target_guid = target_player.guid;
        let target_display = target_player.base.name.clone();

        let already = self
            .chat
            .private_channels
            .get(&channel_id)
            .is_some_and(|pc| pc.invited.contains(&target_guid));
        if already {
            self.send_player_status_message(
                cid,
                &format!("{target_display} has already been invited."),
            );
            return;
        }

        self.chat.invite_to_private_channel(channel_id, target_guid);
        self.send_player_status_message(cid, &format!("{target_display} has been invited."));
        let poss = if owner_sex == crate::creature::PlayerSex::Female {
            "her"
        } else {
            "his"
        };
        self.send_player_status_message(
            target_id,
            &format!("{owner_name} invites you to {poss} private chat channel."),
        );
    }

    /// 772 `OpenChannel` exclude (`operate.cc:3743-3747`).
    pub fn player_channel_exclude(&mut self, cid: CreatureId, target_name: &str) {
        if !matches!(self.creatures.get(cid), Some(CreatureKind::Player(_))) {
            return;
        }

        let Some(channel_id) = self
            .chat
            .private_channels
            .iter()
            .find(|(_, pc)| pc.owner == cid)
            .map(|(id, _)| *id)
        else {
            self.send_player_failure_text(cid, "You do not own a private channel.");
            return;
        };

        let Some(target_id) = self.find_online_player_by_name(target_name) else {
            self.send_player_failure_text(cid, "A player with this name is not online.");
            return;
        };

        let Some(CreatureKind::Player(target_player)) = self.creatures.get(target_id) else {
            return;
        };
        let target_guid = target_player.guid;
        let target_display = target_player.base.name.clone();

        let was_invited = self
            .chat
            .private_channels
            .get(&channel_id)
            .is_some_and(|pc| pc.invited.contains(&target_guid));
        if !was_invited {
            self.send_player_status_message(
                cid,
                &format!("{target_display} has not been invited."),
            );
            return;
        }

        if self
            .chat
            .exclude_from_private_channel(channel_id, target_guid)
        {
            self.chat.remove_user_from_channel(channel_id, target_id);
            if let Some(conn_id) = self.creature_to_conn.get(&target_id) {
                let msg = outgoing_extra::send_close_private(channel_id);
                self.pending_outgoing
                    .entry(*conn_id)
                    .or_default()
                    .push(msg.into_bytes().into());
            }
        }
        self.send_player_status_message(cid, &format!("{target_display} has been excluded."));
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
        let own_name = match self.creatures.get(cid) {
            Some(CreatureKind::Player(player)) => player.base.name.clone(),
            _ => return,
        };
        let receiver = receiver_name.trim();
        if receiver.is_empty() {
            return;
        }
        if receiver.eq_ignore_ascii_case(own_name.as_str()) {
            let msg = outgoing_extra::send_text_message_simple(
                self.codec.failure_message_type(),
                "You cannot set up a private message channel with yourself.",
            );
            self.enqueue_outgoing(conn_id, msg.into_bytes());
            return;
        }
        let display = self
            .find_online_player_by_name(receiver)
            .and_then(|tid| match self.creatures.get(tid) {
                Some(CreatureKind::Player(p)) => Some(p.base.name.clone()),
                _ => None,
            })
            .unwrap_or_else(|| receiver.to_string());
        let msg = outgoing_extra::send_open_private_channel(&display);
        self.enqueue_outgoing(conn_id, msg.into_bytes());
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

    /// TFS `Game::playerYell` — `gameserver/src/game.cpp:3424-3453`.
    ///
    /// Gates (matching the reference):
    /// 1. `CONDITION_YELLTICKS` active → `RETURNVALUE_YOUAREEXHAUSTED` cancel, return.
    /// 2. Level < `yellMinimumLevel`:
    ///    - If `yellAlwaysAllowPremium` && player is premium → allow (uppercase + broadcast).
    ///    - Else → `MESSAGE_STATUS_SMALL` "You may not yell..." text, return.
    /// 3. Non-GM players get `CONDITION_YELLTICKS` 30s applied after a successful yell.
    /// 4. Text is ASCII-uppercased (`asUpperCaseString`, `tools.cpp:257`) then broadcast
    ///    via the wide-range yell viewport (`broadcast_creature_yell`).
    fn player_yell(&mut self, cid: CreatureId, text: &str) {
        if text.is_empty() {
            return;
        }

        // C++ `if (player->hasCondition(CONDITION_YELLTICKS))` — `game.cpp:3426-3429`.
        let has_yell_ticks = match self.creatures.get(cid) {
            Some(CreatureKind::Player(p)) => p
                .base
                .active_conditions
                .iter()
                .any(|c| c.ctype == ConditionType::YellTicks),
            _ => return,
        };
        if has_yell_ticks {
            if let Some(conn) = self.conn_for_creature(cid) {
                self.send_cancel_message(conn, ReturnValue::YouAreExhausted);
            }
            return;
        }

        // C++ level gate — `game.cpp:3431-3444`.
        let is_premium = self.player_is_premium(cid);
        let is_access = self.player_is_access_player(cid);
        let level = match self.creatures.get(cid) {
            Some(CreatureKind::Player(p)) => p.level,
            _ => return,
        };

        let min_level = self.chat_config.yell_minimum_level as i32;
        if level < min_level {
            if self.chat_config.yell_allow_premium && is_premium {
                // C++ premium bypass — `game.cpp:3433-3436`.
                if self.player_record_talk_and_maybe_mute(cid) {
                    return;
                }
                let upper = ascii_uppercase(text);
                self.broadcast_creature_yell(cid, TALKTYPE_YELL, &upper);
                return;
            }
            if let Some(conn) = self.conn_for_creature(cid) {
                use tfs_rust_net::outgoing_extra::send_text_message_simple;
                let msg = if self.chat_config.yell_allow_premium {
                    format!(
                        "You may not yell unless you have reached level {min_level} or have a premium account."
                    )
                } else {
                    format!("You may not yell unless you have reached level {min_level}.")
                };
                self.enqueue_outgoing(
                    conn,
                    send_text_message_simple(self.codec.failure_message_type(), &msg).into_bytes(),
                );
            }
            return;
        }

        // C++ `if (player->getAccountType() < ACCOUNT_TYPE_GAMEMASTER)` — `game.cpp:3446-3449`.
        // GM/access players bypass the 30s exhaust. `player_is_access_player` mirrors
        // `Group::access` which maps to the same GM bypass semantics.
        if !is_access {
            apply_condition(
                &mut self.creatures,
                cid,
                ActiveCondition::new(
                    0,
                    0,
                    ConditionType::YellTicks,
                    ConditionData::Generic { ticks: 30_000 },
                    None,
                ),
            );
        }

        // C++ `internalCreatureSay(player, TALKTYPE_YELL, asUpperCaseString(text), false)`
        // — `game.cpp:3451`.
        if self.player_record_talk_and_maybe_mute(cid) {
            return;
        }
        let upper = ascii_uppercase(text);
        self.broadcast_creature_yell(cid, TALKTYPE_YELL, &upper);
    }

    /// TFS `Game::playerSpeakTo` — `src/game.cpp:3654-3678`.
    ///
    /// Private message (tell) to another player by name. Resolves target via
    /// `player_by_name`, downgrades `TALKTYPE_PRIVATE_RED_TO` to `TALKTYPE_PRIVATE_FROM`
    /// unless the sender has `PlayerFlag_CanTalkRedPrivate` or is a GM, checks ghost-mode
    /// visibility, and sends confirmation/failure via `MESSAGE_STATUS_SMALL`.
    fn player_speak_to(&mut self, cid: CreatureId, speak_class: u8, receiver: &str, text: &str) {
        let Some(speaker_conn) = self.conn_for_creature(cid) else {
            return;
        };

        let receiver = receiver.trim();
        if receiver.is_empty() {
            return;
        }

        // C++ `Player* toPlayer = getPlayerByName(receiver);` — case-insensitive.
        let Some(target_cid) = self.find_online_player_by_name(receiver) else {
            use tfs_rust_net::outgoing_extra::send_text_message_simple;
            self.enqueue_outgoing(
                speaker_conn,
                send_text_message_simple(
                    self.codec.failure_message_type(),
                    "A player with this name is not online.",
                )
                .into_bytes(),
            );
            return;
        };

        let (target_ghost_mode, speaker_name, speaker_level, target_guid) =
            match (self.creatures.get(target_cid), self.creatures.get(cid)) {
                (Some(CreatureKind::Player(target)), Some(CreatureKind::Player(speaker))) => (
                    target.ghost_mode,
                    speaker.base.name.clone(),
                    speaker.level,
                    target.guid,
                ),
                _ => return,
            };

        if self.player_record_talk_and_maybe_mute(cid) {
            return;
        }
        if !self.player_has_flag(cid, PLAYER_FLAG_CANNOT_BE_MUTED) {
            let round_nr = self.round_nr;
            let muting = match self.creatures.get_mut(cid) {
                Some(CreatureKind::Player(p)) => {
                    record_message(&mut p.talk_guard, target_guid, round_nr)
                }
                _ => 0,
            };
            if muting > 0 {
                self.send_player_failure_text(cid, &addressed_too_many_text(muting));
                return;
            }
        }

        // C++ `if (type == TALKTYPE_PRIVATE_RED_TO && (player->hasFlag(PlayerFlag_CanTalkRedPrivate) || player->getAccountType() >= ACCOUNT_TYPE_GAMEMASTER))`
        // — `game.cpp:3663-3667`. Downgrade to normal private unless sender has flag or is GM.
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
                speaker_name: Some(speaker_name.clone()),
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
                    &format!("Message sent to {}.", receiver),
                )
                .into_bytes(),
            );
        }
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
        let target_conns: Vec<(ConnId, CreatureId)> = self
            .conn_to_creature
            .iter()
            .map(|(&conn, &id)| (conn, id))
            .collect();

        for (target_conn, listener) in target_conns {
            let wire_statement = self.log_listener(statement_id, listener);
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
        let server_ms = self.server_ms;
        let round_nr = self.round_nr;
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

    fn send_player_failure_text(&mut self, cid: CreatureId, text: &str) {
        if let Some(conn) = self.conn_for_creature(cid) {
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

        let Some(CreatureKind::Player(p)) = self.creatures.get(cid) else {
            return 0;
        };

        let from_round = check_for_muting(&p.talk_guard, self.round_nr);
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
    // ---- LUA-3 / LUA-4: Lua mutation applier helpers ----

    /// Spell / talk cancel — `SendResult` (`sending.cc:285-357`) /
    /// `Player::sendCancelMessage` (`protocolgame.cpp`). Uses
    /// [`failure_message_type`](tfs_rust_net::codec::ProtocolCodec::failure_message_type)
    /// so 772 clients get `TALK_FAILURE_MESSAGE` (status bar), not
    /// `TALK_STATUS_MESSAGE` (console/chat).
    fn send_spell_fail(&mut self, cid: CreatureId, rv: ReturnValue) {
        if let Some(conn) = self.conn_for_creature(cid) {
            self.send_cancel_message(conn, rv);
        }
        // TFS `playerSpellCheck` also emits `CONST_ME_POFF` on most spell fails.
        if let Some(pos) = self.creatures.get(cid).map(|k| k.position()) {
            self.broadcast_magic_effect(pos, 3u8);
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
    pub fn lua_script_player_send_cancel_message(
        &mut self,
        creature_u64: u64,
        text: String,
    ) -> Result<(), String> {
        let cid = self
            .resolve_creature_u64(creature_u64)
            .ok_or_else(|| "creature not found".to_string())?;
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
    ) -> Result<(), String> {
        let cid = self
            .resolve_creature_u64(creature_u64)
            .ok_or_else(|| "creature not found".to_string())?;
        let ctype = condition_type_from_lua(spec.ctype);
        if ctype == ConditionType::Drunk {
            // E8: beer/wine stack — ignore Lua ticks / drunkenness (`moveuse.cc:1776-1782`).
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
                self.on_condition_started(cid, ConditionType::Drunk);
            }
            return Ok(());
        }
        let mut cond = active_condition_from_apply_spec(&spec, &self.mechanics.profile);
        let go_act = self
            .creatures
            .get(cid)
            .map(|k| k.base().base_speed)
            .unwrap_or(0);
        crate::creature::apply_spell_speed_mdact(&mut cond, go_act, spec.speed);
        apply_condition(&mut self.creatures, cid, cond);
        if spec.owner_guid > 0
            && let Some(&origin) = self.player_by_guid.get(&(spec.owner_guid as u32))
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
    ) -> Result<(), String> {
        let cid = self
            .resolve_creature_u64(creature_u64)
            .ok_or_else(|| "creature not found".to_string())?;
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
            if let Some(CreatureKind::Player(p)) = self.creatures.get_mut(cid) {
                p.earliest_logout_round = 0;
                p.earliest_protection_zone_round = 0;
            }
            if removed {
                self.on_condition_ended(cid, ConditionType::Infight);
            } else if matches!(self.creatures.get(cid), Some(CreatureKind::Player(_))) {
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
    ) -> Result<(), String> {
        let cid = self
            .resolve_creature_u64(creature_u64)
            .ok_or_else(|| "creature not found".to_string())?;
        let rust_ctype = condition_type_from_lua(ctype);
        let removed = if let Some(kind) = self.creatures.get_mut(cid) {
            let base = kind.base_mut();
            let before = base.active_conditions.len();
            if sub_id == 0 {
                base.active_conditions.retain(|c| c.ctype != rust_ctype);
            } else {
                base.active_conditions
                    .retain(|c| !(c.ctype == rust_ctype && c.sub_id == sub_id));
            }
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
    ) -> Result<(), String> {
        use tfs_rust_net::ChannelMessageWire;
        let Some(channel) = self.chat.get_channel(channel_id) else {
            return Err("channel not found".into());
        };
        let recipients: Vec<ConnId> = channel
            .users
            .iter()
            .filter_map(|m| self.creature_to_conn.get(m).copied())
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
            .map(|k| k.base().active_conditions.iter().map(|c| c.ctype).collect())
            .unwrap_or_default();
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
                self.announce_condition_outfit(cid, /*started=*/ true);
            }
            _ => {}
        }
        if matches!(self.creatures.get(cid), Some(CreatureKind::Player(_))) {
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
                let still_outfit = self
                    .creatures
                    .get(cid)
                    .map(|k| {
                        k.base()
                            .active_conditions
                            .iter()
                            .any(|c| c.ctype == ConditionType::Outfit)
                    })
                    .unwrap_or(false);
                if !still_outfit {
                    self.announce_condition_outfit(cid, /*started=*/ false);
                }
            }
            ConditionType::Drunk => {
                if let Some(kind) = self.creatures.get_mut(cid) {
                    kind.base_mut().drunkenness = 0;
                }
            }
            _ => {}
        }
        if matches!(self.creatures.get(cid), Some(CreatureKind::Player(_))) {
            self.send_player_icons(cid);
        }
    }

    /// Copy strongest active `ConditionData::Light` into `Player::internal_light`, or clear.
    /// C++ `ConditionLight::startCondition` / `setNormalCreatureLight` — `condition.cpp` ~1876–1910.
    pub(crate) fn sync_internal_light_from_conditions(&mut self, cid: CreatureId) {
        let Some(CreatureKind::Player(p)) = self.creatures.get_mut(cid) else {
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
                look_type_ex,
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
                look_mount: 0,
                look_type_ex: 0,
            }
        };
        let msg = self.codec.encode_creature_outfit(wire_id, &outfit);
        self.broadcast_to_spectators(pos, msg.into_bytes());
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
    let ctype = condition_type_from_lua(spec.ctype);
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

    let (data, timer_rounds_left, skill_count, skill_max_count) = match ctype {
        ConditionType::Light => {
            // 772 `GetCreatureLight` (`info.cc:1238-1281`): skill-only light packs to
            // color 215 (`5*36+5*6+5`). Stock `light.lua` sets LEVEL but not COLOR
            // (TFS ConditionLight also defaults color to 0) — send 215 so the client
            // actually renders the glow instead of black light.
            //
            // Duration ignores pack `CONDITION_PARAM_TICKS`; Cycle is the radius
            // (`magic.cc:2336` SetTimer, pack great_light 7 → corpus 8).
            let timer = crate::skill_timer::arm_from_spec(ctype, spec, &profile.skill_timers)
                .unwrap_or(crate::skill_timer::SkillTimer {
                    cycle: spec.light_level.clamp(1, 255),
                    count: 0,
                    max_count: 0,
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
            let timer = crate::skill_timer::arm_from_spec(ctype, spec, &profile.skill_timers)
                .unwrap_or(crate::skill_timer::SkillTimer {
                    cycle: rounds_from_ticks.unwrap_or(1),
                    count: 0,
                    max_count: 0,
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
                look_type_ex: 0,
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
            let timer = crate::skill_timer::arm_from_spec(ctype, spec, &profile.skill_timers)
                .unwrap_or(crate::skill_timer::SkillTimer {
                    cycle: rounds_from_ticks.unwrap_or(1),
                    count: 0,
                    max_count: 0,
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
        field_dot: false,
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

#[cfg(test)]
mod apply_spec_tests {
    use super::*;
    use crate::condition::ConditionData;
    use crate::formulas::MechanicsProfile;
    use tfs_rust_common::ProtocolVersion;
    use tfs_rust_lua::ConditionApplySpec;

    fn profile() -> MechanicsProfile {
        MechanicsProfile::for_version(ProtocolVersion::V772)
    }

    #[test]
    fn maps_light_condition() {
        let spec = ConditionApplySpec {
            ctype: 256, // CONDITION_LIGHT
            light_level: 6,
            ticks: 370_000,
            ..Default::default()
        };
        let cond = active_condition_from_apply_spec(&spec, &profile());
        assert_eq!(cond.ctype, ConditionType::Light);
        assert_eq!(
            cond.data,
            ConditionData::Light {
                level: 6,
                // 772 skill-only light color (`info.cc:1238-1281`).
                color: 215
            }
        );
        assert_eq!(cond.timer_rounds_left, Some(6));
        assert_eq!(cond.skill_count, 83);
        assert_eq!(cond.skill_max_count, 83);
    }

    #[test]
    fn maps_light_condition_preserves_explicit_color() {
        let spec = ConditionApplySpec {
            ctype: 256,
            light_level: 9,
            light_color: 180,
            ticks: 60_000,
            ..Default::default()
        };
        let cond = active_condition_from_apply_spec(&spec, &profile());
        assert_eq!(
            cond.data,
            ConditionData::Light {
                level: 9,
                color: 180
            }
        );
        assert_eq!(cond.timer_rounds_left, Some(9));
        assert_eq!(cond.skill_count, 2000 / 9);
    }

    #[test]
    fn maps_haste_speed() {
        let spec = ConditionApplySpec {
            ctype: 16, // CONDITION_HASTE
            speed: 30,
            ticks: 30_000,
            ..Default::default()
        };
        let cond = active_condition_from_apply_spec(&spec, &profile());
        assert_eq!(cond.ctype, ConditionType::Haste);
        assert_eq!(cond.data, ConditionData::Speed { flat_delta: 30 });
        assert_eq!(cond.timer_rounds_left, Some(3));
        assert_eq!(cond.skill_count, 10);
        assert_eq!(cond.skill_max_count, 10);
    }

    #[test]
    fn haste_paralyze_store_mdact_and_speed_40() {
        use crate::formulas::{PlayerSpeedModel, StepSpeedModel};
        use crate::test_support::{insert_player, test_player};
        use crate::walk::{WalkSpeedRole, wire_step_speed};
        use slotmap::Key;
        use tfs_rust_common::Position;

        let mut world = crate::test_support::minimal_world();
        world.mechanics = crate::formulas::Mechanics::for_version(ProtocolVersion::V772);
        world.mechanics.profile.step_speed = StepSpeedModel::LinearGo;
        world.mechanics.profile.player_speed_model = PlayerSpeedModel::Classic772;
        let pos = Position::new(100, 100, 7);
        let mut player = test_player("Haste", pos);
        player.base.base_speed = 70;
        let cid = insert_player(&mut world, player);

        let mut apply = |ctype: i32, speed: i32| {
            world
                .creatures
                .get_mut(cid)
                .unwrap()
                .base_mut()
                .active_conditions
                .clear();
            world
                .lua_script_player_add_condition(
                    cid.data().as_ffi(),
                    ConditionApplySpec {
                        ctype,
                        speed,
                        ticks: 30_000,
                        ..Default::default()
                    },
                )
                .unwrap();
            let cond = &world.creatures.get(cid).unwrap().base().active_conditions[0];
            match cond.data {
                ConditionData::Speed { flat_delta } => (flat_delta, cond.timer_rounds_left),
                _ => panic!("expected a speed condition"),
            }
        };

        assert_eq!(apply(16, 30), (21, Some(3)));
        assert_eq!(apply(16, 70), (49, Some(2)));
        assert_eq!(apply(16, 200), (200, Some(2)));
        assert_eq!(apply(32, -101), (-90, Some(1)));
        drop(apply);
        let speed = wire_step_speed(
            WalkSpeedRole::Player,
            world.creatures.get(cid).unwrap().base(),
            &world.mechanics,
        );
        assert_eq!(speed, 40);
    }

    #[test]
    fn maps_strong_haste_triple() {
        let spec = ConditionApplySpec {
            ctype: 16,
            speed: 60,
            ticks: 30_000,
            ..Default::default()
        };
        let cond = active_condition_from_apply_spec(&spec, &profile());
        assert_eq!(cond.timer_rounds_left, Some(2));
        assert_eq!(cond.skill_count, 10);
        assert_eq!(cond.data, ConditionData::Speed { flat_delta: 60 });
    }

    #[test]
    fn maps_poison_cycle_damage() {
        let spec = ConditionApplySpec {
            ctype: 1, // CONDITION_POISON
            cycle: 40,
            count: 3,
            max_count: 3,
            ..Default::default()
        };
        let cond = active_condition_from_apply_spec(&spec, &profile());
        assert_eq!(cond.ctype, ConditionType::Poison);
        assert_eq!(
            cond.data,
            ConditionData::Damage {
                total_rank: 40,
                factor_percent: 50
            }
        );
    }

    #[test]
    fn maps_dispel_flag_poison() {
        assert_eq!(condition_type_from_lua(1), ConditionType::Poison);
        assert_eq!(condition_type_from_lua(32), ConditionType::Paralyze);
    }

    /// E8: Lua `addCondition(CONDITION_DRUNK)` stacks Cycle 1–5, Count=120.
    #[test]
    fn e8_lua_add_condition_drunk_stacks_cycle() {
        use crate::condition::DRINK_DRUNK_INTERVAL;
        use crate::test_support::{
            beat_driven_test_world, ensure_walkable_tile, insert_player, test_player,
        };
        use slotmap::Key;
        use tfs_rust_common::Position;

        let mut world = beat_driven_test_world();
        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, 150);
        let cid = insert_player(&mut world, test_player("Wine", pos));
        let id = cid.data().as_ffi();
        let spec = ConditionApplySpec {
            ctype: 2048, // CONDITION_DRUNK
            ticks: 60_000,
            ..Default::default()
        };

        world
            .lua_script_player_add_condition(id, spec.clone())
            .expect("beer 1");
        let (level, count) = match world.creatures.get(cid) {
            Some(kind) => {
                let b = kind.base();
                let c = b
                    .active_conditions
                    .iter()
                    .find(|c| c.ctype == ConditionType::Drunk)
                    .expect("drunk cond");
                (b.drunkenness, c.skill_count)
            }
            None => panic!("player"),
        };
        assert_eq!(level, 1);
        assert_eq!(count, DRINK_DRUNK_INTERVAL);

        world
            .lua_script_player_add_condition(id, spec)
            .expect("beer 2");
        let level = world
            .creatures
            .get(cid)
            .map(|k| k.base().drunkenness)
            .unwrap_or(0);
        assert_eq!(level, 2);
    }

    #[test]
    fn spell_exhaust_delay_uses_cooldown_or_world_default() {
        use crate::test_support::beat_driven_test_world;
        use tfs_rust_common::enums::WorldType;

        let mut world = beat_driven_test_world();
        world.pvp_config.world_type = WorldType::Pvp;
        assert_eq!(world.spell_exhaust_delay_ms(1500), 1500);
        assert_eq!(
            world.spell_exhaust_delay_ms(0),
            2000,
            "open PvP CheckMana Delay default"
        );
        world.pvp_config.world_type = WorldType::PvpEnforced;
        assert_eq!(world.spell_exhaust_delay_ms(0), 1000);
    }

    #[test]
    fn player_say_spell_applies_earliest_spell_time() {
        use crate::test_support::{
            TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile,
            insert_spectator_player, test_player,
        };
        use tfs_rust_common::Position;
        use tfs_rust_content::spells::InstantSpellDef;

        let mut world = beat_driven_test_world();
        world.server_ms = 5_000;
        world.pvp_config.world_type = WorldType::Pvp;
        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
        let mut player = test_player("ExhaustHero", pos);
        player.level = 50;
        player.mana = 500;
        player.max_mana = 500;
        player.vocation_id = 4; // knight-ish — spell voc list empty so any voc ok
        let conn = ConnId(42);
        let cid = insert_spectator_player(&mut world, conn, player);

        let def = InstantSpellDef {
            name: "Test Exhaust".into(),
            words: "utevo, exhaust".into(),
            level: 1,
            mana: 10,
            cooldown: 0, // force world-type fallback (2000)
            is_aggressive: false,
            vocations: vec![],
            ..Default::default()
        };
        std::sync::Arc::make_mut(&mut world.spells)
            .instant_by_words
            .insert("utevo, exhaust".into(), def);

        let _ = world.flush_output_buffers();
        assert!(
            world.player_say_spell(cid, 1, "utevo exhaust"),
            "first cast must succeed"
        );
        let earliest = world
            .creatures
            .get(cid)
            .unwrap()
            .base()
            .earliest_spell_server_ms;
        assert_eq!(earliest, 7_000, "server_ms 5000 + open-PvP Delay 2000");

        // 772 `TSkillMana::Set` → `SendPlayerData` (`crskill.cc:704-713`) ≡ `0xA0`.
        let out = world.flush_output_buffers();
        let pkts = out.get(&conn).cloned().unwrap_or_default();
        assert!(
            pkts.iter().any(|p| p.first() == Some(&0xA0)),
            "cast must enqueue AddPlayerStats (0xA0); got {pkts:?}"
        );

        // Immediate second cast must fail exhausted.
        assert!(
            world.player_say_spell(cid, 1, "utevo exhaust"),
            "still consumes as spell text"
        );
        // Mana should not have been deducted twice if exhaust blocked — check mana.
        let mana = match world.creatures.get(cid).unwrap() {
            CreatureKind::Player(p) => p.mana,
            _ => panic!("player"),
        };
        assert_eq!(mana, 490, "second cast blocked before mana deduct");
    }

    #[test]
    fn player_say_spell_group_cooldown_blocks_same_group() {
        use crate::test_support::{
            TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile, insert_player,
            test_player,
        };
        use tfs_rust_common::Position;
        use tfs_rust_content::spells::InstantSpellDef;

        let mut world = beat_driven_test_world();
        world.server_ms = 1_000;
        world.pvp_config.world_type = WorldType::PvpEnforced; // CheckMana fallback 1000
        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
        let mut player = test_player("GroupCdHero", pos);
        player.level = 50;
        player.mana = 500;
        player.max_mana = 500;
        let cid = insert_player(&mut world, player);
        world.map.register_creature_at(pos, cid);

        // Very short global cooldown so group gate is what blocks the sibling spell.
        let a = InstantSpellDef {
            name: "Group A".into(),
            words: "ex,ori, groupa".into(),
            level: 1,
            mana: 1,
            cooldown: 1, // EarliestSpellTime +1 → ready almost immediately
            group: 2,
            group_cooldown: 5_000,
            vocations: vec![],
            ..Default::default()
        };
        let b = InstantSpellDef {
            name: "Group B".into(),
            words: "ex,ori, groupb".into(),
            level: 1,
            mana: 1,
            cooldown: 1,
            group: 2,
            group_cooldown: 5_000,
            vocations: vec![],
            ..Default::default()
        };
        {
            let reg = std::sync::Arc::make_mut(&mut world.spells);
            reg.instant_by_words.insert("ex,ori, groupa".into(), a);
            reg.instant_by_words.insert("ex,ori, groupb".into(), b);
        }

        assert!(world.player_say_spell(cid, 1, "exori groupa"));
        world.server_ms = 1_100; // past EarliestSpellTime (+1) but inside group window
        assert!(world.player_say_spell(cid, 1, "exori groupb"));
        let mana = match world.creatures.get(cid).unwrap() {
            CreatureKind::Player(p) => p.mana,
            _ => panic!("player"),
        };
        assert_eq!(mana, 499, "group cooldown blocked second spell before mana");
    }

    #[test]
    fn aggressive_spell_does_not_pz_lock_without_player_target() {
        use crate::test_support::{
            TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile, insert_player,
            test_player,
        };
        use tfs_rust_common::Position;
        use tfs_rust_content::spells::InstantSpellDef;

        // 772 `CastSpell` → `BlockLogout(60, false)` (`magic.cc:3636-3638`).
        let mut world = beat_driven_test_world();
        world.round_nr = 100;
        world.pvp_config.world_type = WorldType::Pvp;
        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
        let mut player = test_player("NoPzLock", pos);
        player.level = 50;
        player.mana = 500;
        player.max_mana = 500;
        let cid = insert_player(&mut world, player);
        world.map.register_creature_at(pos, cid);
        // `BlockLogout(..., false)` skips logout extend when Connection is NULL
        // (`crmain.cc:444-448`); map a conn like a live client.
        world.register_conn_mapping(ConnId(1), cid);

        let def = InstantSpellDef {
            name: "Energy Strike".into(),
            words: "ex,ori, vis".into(),
            level: 1,
            mana: 20,
            is_aggressive: true,
            vocations: vec![],
            ..Default::default()
        };
        std::sync::Arc::make_mut(&mut world.spells)
            .instant_by_words
            .insert("ex,ori, vis".into(), def);

        assert!(world.player_say_spell(cid, 1, "exori vis"));
        let CreatureKind::Player(p) = world.creatures.get(cid).unwrap() else {
            panic!("player");
        };
        assert!(
            p.earliest_logout_round > world.round_nr,
            "aggressive cast still blocks logout / swords"
        );
        assert_eq!(
            p.earliest_protection_zone_round, 0,
            "monster-only / no-player-hit cast must not PZ-lock"
        );
    }

    #[test]
    fn rune_exhaust_cst_false_only_multiuse() {
        use crate::test_support::{
            TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile, insert_player,
            test_player,
        };
        use tfs_rust_common::Position;
        use tfs_rust_content::spells::RuneSpellDef;

        let mut world = beat_driven_test_world();
        world.server_ms = 3_000;
        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
        let cid = insert_player(&mut world, test_player("RuneCst", pos));
        let rune = RuneSpellDef {
            cooldown_spell_time: false,
            cooldown: 2000,
            ..Default::default()
        };
        world.player_apply_rune_exhaust(cid, &rune);
        let base = world.creatures.get(cid).unwrap().base();
        assert_eq!(base.earliest_multiuse_server_ms, 4_000);
        assert_eq!(
            base.earliest_spell_server_ms, 0,
            "CST false → no EarliestSpellTime"
        );
    }

    #[test]
    fn rune_exhaust_cst_true_bumps_spell_clock() {
        use crate::test_support::{
            TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile, insert_player,
            test_player,
        };
        use tfs_rust_common::Position;
        use tfs_rust_content::spells::RuneSpellDef;

        let mut world = beat_driven_test_world();
        world.server_ms = 3_000;
        world.pvp_config.world_type = WorldType::Pvp;
        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
        let cid = insert_player(&mut world, test_player("RuneCstOn", pos));
        let rune = RuneSpellDef {
            cooldown_spell_time: true,
            cooldown: 0, // world fallback 2000
            ..Default::default()
        };
        world.player_apply_rune_exhaust(cid, &rune);
        let base = world.creatures.get(cid).unwrap().base();
        assert_eq!(base.earliest_multiuse_server_ms, 4_000);
        assert_eq!(base.earliest_spell_server_ms, 5_000);
    }

    #[test]
    fn player_say_spell_premium_blocks_non_premium() {
        use crate::test_support::{
            TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile,
            insert_spectator_player, test_player,
        };
        use tfs_rust_common::Position;
        use tfs_rust_content::spells::InstantSpellDef;

        let mut world = beat_driven_test_world();
        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
        let mut player = test_player("FreeHero", pos);
        player.level = 50;
        player.mana = 500;
        player.max_mana = 500;
        player.premium_ends_at = 0;
        let cid = insert_spectator_player(&mut world, ConnId(7), player);

        let def = InstantSpellDef {
            name: "Haste".into(),
            words: "ut,ani, hur".into(),
            level: 1,
            mana: 10,
            is_premium: true,
            is_aggressive: false,
            vocations: vec![],
            ..Default::default()
        };
        std::sync::Arc::make_mut(&mut world.spells)
            .instant_by_words
            .insert("ut,ani, hur".into(), def);

        assert!(world.player_say_spell(cid, 1, "utani hur"));
        let mana = match world.creatures.get(cid).unwrap() {
            CreatureKind::Player(p) => p.mana,
            _ => panic!("player"),
        };
        assert_eq!(mana, 500, "premium gate before mana deduct");
    }

    #[test]
    fn player_say_spell_premium_allows_premium_account() {
        use crate::test_support::{
            TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile,
            insert_spectator_player, test_player,
        };
        use tfs_rust_common::Position;
        use tfs_rust_content::spells::InstantSpellDef;

        let mut world = beat_driven_test_world();
        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
        let mut player = test_player("PremHero", pos);
        player.level = 50;
        player.mana = 500;
        player.max_mana = 500;
        player.premium_ends_at = u32::MAX;
        let cid = insert_spectator_player(&mut world, ConnId(8), player);

        let def = InstantSpellDef {
            name: "Haste".into(),
            words: "ut,ani, hur".into(),
            level: 1,
            mana: 10,
            is_premium: true,
            is_aggressive: false,
            vocations: vec![],
            ..Default::default()
        };
        std::sync::Arc::make_mut(&mut world.spells)
            .instant_by_words
            .insert("ut,ani, hur".into(), def);

        assert!(world.player_say_spell(cid, 1, "utani hur"));
        let mana = match world.creatures.get(cid).unwrap() {
            CreatureKind::Player(p) => p.mana,
            _ => panic!("player"),
        };
        assert_eq!(mana, 490, "premium player casts haste");
    }

    #[test]
    fn player_say_spell_learn_spells_blocks_unknown() {
        use crate::test_support::{
            TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile,
            insert_spectator_player, test_player,
        };
        use tfs_rust_common::Position;
        use tfs_rust_content::spells::InstantSpellDef;

        let mut world = beat_driven_test_world();
        world
            .config
            .lua()
            .globals()
            .set("learnSpells", true)
            .expect("set learnSpells");
        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
        let mut player = test_player("BookHero", pos);
        player.level = 50;
        player.mana = 500;
        player.max_mana = 500;
        let cid = insert_spectator_player(&mut world, ConnId(9), player);

        let def = InstantSpellDef {
            name: "Haste".into(),
            words: "ut,ani, hur".into(),
            level: 14,
            mana: 10,
            vocations: vec![],
            ..Default::default()
        };
        std::sync::Arc::make_mut(&mut world.spells)
            .instant_by_words
            .insert("ut,ani, hur".into(), def);

        assert!(world.player_say_spell(cid, 1, "utani hur"));
        let mana = match world.creatures.get(cid).unwrap() {
            CreatureKind::Player(p) => p.mana,
            _ => panic!("player"),
        };
        assert_eq!(mana, 500, "learnSpells blocks before mana deduct");
    }

    #[test]
    fn player_say_spell_learn_spells_allows_taught_name() {
        use crate::test_support::{
            TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile,
            insert_spectator_player, test_player,
        };
        use tfs_rust_common::Position;
        use tfs_rust_content::spells::InstantSpellDef;

        let mut world = beat_driven_test_world();
        world
            .config
            .lua()
            .globals()
            .set("learnSpells", true)
            .expect("set learnSpells");
        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
        let mut player = test_player("BookHero2", pos);
        player.level = 50;
        player.mana = 500;
        player.max_mana = 500;
        if let Some(b) = player.persist.as_mut() {
            b.spells.push("Haste".into());
        }
        let cid = insert_spectator_player(&mut world, ConnId(10), player);

        let def = InstantSpellDef {
            name: "Haste".into(),
            words: "ut,ani, hur".into(),
            level: 14,
            mana: 10,
            vocations: vec![],
            ..Default::default()
        };
        std::sync::Arc::make_mut(&mut world.spells)
            .instant_by_words
            .insert("ut,ani, hur".into(), def);

        assert!(world.player_say_spell(cid, 1, "utani hur"));
        let mana = match world.creatures.get(cid).unwrap() {
            CreatureKind::Player(p) => p.mana,
            _ => panic!("player"),
        };
        assert_eq!(mana, 490, "taught haste casts");
    }

    #[test]
    fn open_private_channel_sends_tell_window_without_owned_channel() {
        use crate::test_support::{
            TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile,
            insert_spectator_player, test_player,
        };
        use tfs_rust_common::Position;
        use tfs_rust_common::protocol_opcodes::server;

        let mut world = beat_driven_test_world();
        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
        let cid = insert_spectator_player(&mut world, ConnId(1), test_player("Sender", pos));
        world.player_open_private_channel(ConnId(1), cid, "Alice");
        let pkts = world.pending_outgoing.get(&ConnId(1)).expect("outgoing");
        assert!(
            pkts.iter()
                .any(|p| p.first() == Some(&server::OPEN_PRIVATE_CHANNEL)),
            "VIP Message must send 0xAD even when no PrivateChatChannel exists: {pkts:?}"
        );
        assert!(world.chat.private_channels.is_empty());
    }

    #[test]
    fn player_speak_to_delivers_private_message_case_insensitive() {
        use crate::test_support::{
            TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile,
            insert_spectator_player, test_player,
        };
        use tfs_rust_common::Position;

        let mut world = beat_driven_test_world();
        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
        let alice = insert_spectator_player(&mut world, ConnId(1), test_player("Alice", pos));
        let bob = insert_spectator_player(&mut world, ConnId(2), test_player("Bob", pos));
        world.player_by_name.insert("Alice".into(), alice);
        world.player_by_name.insert("Bob".into(), bob);

        world.player_say(ConnId(1), alice, TALKTYPE_PRIVATE, 0, "bob", "hello");
        let bob_pkts = world
            .pending_outgoing
            .get(&ConnId(2))
            .expect("bob outgoing");
        assert!(
            bob_pkts.iter().any(|p| p.first() == Some(&0xAA)),
            "receiver must get sendPrivateMessage 0xAA: {bob_pkts:?}"
        );
    }

    #[test]
    fn trade_channel_two_minute_gate() {
        use crate::chat::ChatChannel;
        use crate::test_support::{
            TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile,
            insert_spectator_player, test_player,
        };
        use tfs_rust_common::Position;

        let mut world = beat_driven_test_world();
        world.round_nr = 100;
        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
        let cid = insert_spectator_player(&mut world, ConnId(1), test_player("Trader", pos));
        let mut trade = ChatChannel::new(CHANNEL_TRADE, "Trade".into());
        trade.public_channel = true;
        world.chat.add_normal_channel(trade);
        world.chat.add_user_to_channel(CHANNEL_TRADE, cid);

        world.player_talk_to_channel(cid, TALKTYPE_CHANNEL_Y, CHANNEL_TRADE, "selling");
        world.pending_outgoing.clear();
        world.player_talk_to_channel(cid, TALKTYPE_CHANNEL_Y, CHANNEL_TRADE, "selling again");
        let pkts = world.pending_outgoing.get(&ConnId(1)).expect("outgoing");
        let hay = pkts
            .iter()
            .flat_map(|p| p.iter().copied())
            .collect::<Vec<_>>();
        let needle = b"You may only place one offer in two minutes.";
        assert!(
            hay.windows(needle.len()).any(|w| w == needle),
            "second trade offer in the same round must cancel: {pkts:?}"
        );
    }

    #[test]
    fn private_channel_create_without_premium_cancels() {
        use crate::test_support::{
            TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile,
            insert_spectator_player, test_player,
        };
        use tfs_rust_common::Position;

        let mut world = beat_driven_test_world();
        let pos = Position::new(100, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
        let cid = insert_spectator_player(&mut world, ConnId(1), test_player("Free", pos));
        world.player_create_private_channel(ConnId(1), cid);
        assert!(world.chat.private_channels.is_empty());
        let pkts = world.pending_outgoing.get(&ConnId(1)).expect("outgoing");
        let hay = pkts
            .iter()
            .flat_map(|p| p.iter().copied())
            .collect::<Vec<_>>();
        let needle = b"You need a premium account.";
        assert!(
            hay.windows(needle.len()).any(|w| w == needle),
            "NOPREMIUMACCOUNT cancel: {pkts:?}"
        );
    }

    #[test]
    fn say_range_excludes_viewer_outside_7x5() {
        use crate::test_support::{
            TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile,
            insert_spectator_player, test_player,
        };
        use tfs_rust_common::Position;

        let mut world = beat_driven_test_world();
        let speaker_pos = Position::new(100, 100, 7);
        let near_pos = Position::new(107, 105, 7);
        let far_pos = Position::new(108, 105, 7);
        ensure_walkable_tile(&mut world.map, speaker_pos, TEST_SYNTHETIC_GROUND_WP);
        ensure_walkable_tile(&mut world.map, near_pos, TEST_SYNTHETIC_GROUND_WP);
        ensure_walkable_tile(&mut world.map, far_pos, TEST_SYNTHETIC_GROUND_WP);
        let speaker =
            insert_spectator_player(&mut world, ConnId(1), test_player("Speaker", speaker_pos));
        let _near = insert_spectator_player(&mut world, ConnId(2), test_player("Near", near_pos));
        let _far = insert_spectator_player(&mut world, ConnId(3), test_player("Far", far_pos));

        world.player_say(ConnId(1), speaker, TALKTYPE_SAY, 0, "", "hello");
        assert!(
            world
                .pending_outgoing
                .get(&ConnId(2))
                .is_some_and(|p| !p.is_empty()),
            "viewer at dx=7 dy=5 must hear SAY"
        );
        assert!(
            world
                .pending_outgoing
                .get(&ConnId(3))
                .is_none_or(|p| p.is_empty()),
            "viewer at dx=8 must not hear SAY"
        );
    }

    #[test]
    fn ctalk_runs_player_say_on_move_creatures_not_enqueue() {
        use crate::test_support::{
            TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile,
            insert_spectator_player, test_player,
        };
        use tfs_rust_common::Position;

        let mut world = beat_driven_test_world();
        let speaker_pos = Position::new(100, 100, 7);
        let near_pos = Position::new(101, 100, 7);
        ensure_walkable_tile(&mut world.map, speaker_pos, TEST_SYNTHETIC_GROUND_WP);
        ensure_walkable_tile(&mut world.map, near_pos, TEST_SYNTHETIC_GROUND_WP);
        let speaker =
            insert_spectator_player(&mut world, ConnId(1), test_player("Speaker", speaker_pos));
        let _near = insert_spectator_player(&mut world, ConnId(2), test_player("Near", near_pos));

        world.player_request_say(speaker, TALKTYPE_SAY, 0, "", "hello");
        assert!(
            world
                .pending_outgoing
                .get(&ConnId(2))
                .is_none_or(|p| p.is_empty()),
            "CTalk must not SendTalk at enqueue"
        );

        world.move_creatures(50);
        assert!(
            world
                .pending_outgoing
                .get(&ConnId(2))
                .is_some_and(|p| !p.is_empty()),
            "Execute TDTalk must SendTalk on MoveCreatures drain"
        );
    }
}
