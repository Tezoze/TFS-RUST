//! Mounts (9.0; here only 10.98 has them): riding, the mounts a character owns, and what the
//! outfit window says about them.
//!
//! Domain: TFS 1.4.2 `Player::toggleMount` / `tameMount` / `untameMount` / `hasMount`
//! (`player.cpp`), `Game::playerChangeOutfit` (`game.cpp`). What a character owns is in the
//! storage values TFS keeps it in, so a database can move between the two servers.

use tfs_rust_common::enums::ConditionType;
use tfs_rust_content::mounts::Mount;

use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::return_value::ReturnValue;

/// `PSTRG_MOUNTS_RANGE_START` (`const.h`): bits of the mounts owned, 31 to a value.
const OWNED_KEY: u32 = 10_002_001;
/// `PSTRG_MOUNTS_CURRENTMOUNT`: the number of the mount chosen.
const CURRENT_KEY: u32 = OWNED_KEY + 10;
/// The wait between getting on and off.
const TOGGLE_WAIT_MS: u64 = 3000;

/// What the server remembers about a player's riding until they log out.
#[derive(Debug, Clone, Copy, Default)]
pub struct Riding {
    /// The protection zone took the mount away: it comes back outside.
    pub waits_outside: bool,
    /// Server time of the last getting on or off.
    pub toggled_ms: Option<u64>,
}

/// The storage value and the bit in it of mount `id` (from 1).
fn owned_bit(id: u8) -> (u32, i32) {
    let n = u32::from(id.saturating_sub(1));
    (OWNED_KEY + n / 31, 1 << (n % 31))
}

impl GameWorld {
    pub(crate) fn player_is_mounted(&self, cid: CreatureId) -> bool {
        self.creatures
            .player(cid)
            .is_some_and(|p| p.base.outfit.look_mount != 0)
    }

    /// The mount the character has chosen, ridden or not.
    pub(crate) fn player_current_mount(&self, cid: CreatureId) -> Option<&Mount> {
        let id = u8::try_from(self.player_get_storage(cid, CURRENT_KEY)).ok()?;
        self.mounts_db.by_id(id)
    }

    fn player_choose_mount(&mut self, cid: CreatureId, id: u8) {
        self.mount_storage(cid, CURRENT_KEY, i32::from(id));
    }

    fn mount_storage(&mut self, cid: CreatureId, key: u32, value: i32) {
        if let Err(error) = self.player_set_storage(cid, key, value) {
            tracing::warn!(?cid, key, ?error, "mount not stored");
        }
    }

    /// `Player::hasMount`.
    pub(crate) fn player_has_mount(&self, cid: CreatureId, mount: &Mount) -> bool {
        if self.player_is_access_player(cid) {
            return true;
        }
        if mount.premium && !self.player_is_premium(cid) {
            return false;
        }
        self.player_owns_mount(cid, mount.id)
    }

    pub(crate) fn player_owns_mount(&self, cid: CreatureId, id: u8) -> bool {
        let (key, bit) = owned_bit(id);
        let owned = self.player_get_storage(cid, key);
        owned != -1 && owned & bit != 0
    }

    /// Look and name of every mount the outfit window offers.
    pub(crate) fn mounts_for_window(&self, cid: CreatureId) -> Vec<(u16, String)> {
        self.mounts_db
            .mounts
            .iter()
            .filter(|m| self.player_has_mount(cid, m))
            .map(|m| (m.client_id, m.name.clone()))
            .collect()
    }

    /// `Player::tameMount` / `untameMount`: `false` when there is no such player or mount.
    pub(crate) fn player_set_mount_owned(&mut self, cid: CreatureId, id: u8, owned: bool) -> bool {
        if self.creatures.player(cid).is_none() || self.mounts_db.by_id(id).is_none() {
            return false;
        }
        let (key, bit) = owned_bit(id);
        let old = self.player_get_storage(cid, key).max(0);
        let new = if owned { old | bit } else { old & !bit };
        if new != old {
            self.mount_storage(cid, key, new);
        }
        if !owned && self.player_current_mount(cid).is_some_and(|m| m.id == id) {
            self.player_dismount(cid);
            self.player_choose_mount(cid, 0);
        }
        true
    }

    /// `Game::playerToggleMount` (0xD4).
    pub(crate) fn player_toggle_mount(&mut self, cid: CreatureId, ride: bool) {
        if !self.codec.caps().outfit_mount {
            return;
        }
        let now = self.clock.server_ms;
        let last = self
            .creatures
            .player(cid)
            .and_then(|p| p.riding.toggled_ms)
            .filter(|&t| now < t.saturating_add(TOGGLE_WAIT_MS));
        let done = if last.is_some() {
            Err(ReturnValue::YouAreExhausted)
        } else if ride {
            self.player_mount(cid)
        } else {
            Ok(self.player_dismount(cid))
        };
        match done {
            Ok(true) => {
                if let Some(p) = self.creatures.player_mut(cid) {
                    p.riding.toggled_ms = Some(now);
                }
            }
            Ok(false) => {}
            Err(reason) => {
                if let Some(conn) = self.conn_for_creature(cid) {
                    self.send_cancel_message(conn, reason);
                }
            }
        }
    }

    /// Get on the chosen mount. Without one the outfit window opens. `Ok(false)`: nothing
    /// changed.
    fn player_mount(&mut self, cid: CreatureId) -> Result<bool, ReturnValue> {
        let Some(p) = self.creatures.player(cid) else {
            return Ok(false);
        };
        if p.base.outfit.look_mount != 0 {
            return Ok(false);
        }
        let (pos, sex, look) = (p.base.position, p.sex, p.base.outfit.look_type);
        let changed_look = p
            .base
            .active_conditions
            .iter()
            .any(|c| c.ctype == ConditionType::Outfit);
        let access = self.player_is_access_player(cid);
        if !access && self.tile_in_protection_zone(pos) {
            return Err(ReturnValue::ActionNotPermittedInProtectionZone);
        }
        let known = u16::try_from(look).is_ok_and(|look| {
            self.outfits_db
                .get_by_sex_looktype(sex as u8, look)
                .is_some()
        });
        if !known && !access {
            return Ok(false);
        }
        let mount = self.player_current_mount(cid).cloned();
        let Some(mount) = mount.filter(|m| access || self.player_owns_mount(cid, m.id)) else {
            self.player_choose_mount(cid, 0);
            if let Some(conn) = self.conn_for_creature(cid) {
                self.player_request_outfit(conn, cid);
            }
            return Ok(false);
        };
        if mount.premium && !access && !self.player_is_premium(cid) {
            return Err(ReturnValue::YouNeedPremiumAccount);
        }
        if changed_look {
            return Err(ReturnValue::NotPossible);
        }
        self.player_ride(cid, i32::from(mount.client_id));
        Ok(true)
    }

    /// Get off, and show it. `false` when the player was not riding.
    pub(crate) fn player_dismount(&mut self, cid: CreatureId) -> bool {
        if !self.player_is_mounted(cid) {
            return false;
        }
        self.player_ride(cid, 0);
        true
    }

    /// Show the player on `look_mount` (0: on foot).
    fn player_ride(&mut self, cid: CreatureId, look_mount: i32) {
        self.set_mount_look(cid, look_mount);
        if let Some(outfit) = self.creatures.player(cid).map(|p| p.base.outfit.clone()) {
            self.internal_creature_change_outfit(cid, &outfit);
        }
    }

    /// Change what the player rides, with its speed, without showing the new look.
    pub(crate) fn set_mount_look(&mut self, cid: CreatureId, look_mount: i32) {
        let Some(old) = self.creatures.player(cid).map(|p| p.base.outfit.look_mount) else {
            return;
        };
        if old == look_mount {
            return;
        }
        let speed = |look: i32| {
            u16::try_from(look)
                .ok()
                .and_then(|look| self.mounts_db.by_client_id(look))
                .map_or(0, |m| m.speed)
        };
        let delta = speed(look_mount) - speed(old);
        if let Some(p) = self.creatures.player_mut(cid) {
            p.base.outfit.look_mount = look_mount;
        }
        if delta != 0 {
            self.change_creature_speed(cid, delta);
        }
    }

    /// The mount part of `Game::playerChangeOutfit`: the look of the mount the player is on
    /// after choosing `look_mount` in the outfit window, or `None` when they may not have it.
    /// On foot, choosing one only says which it will be.
    pub(crate) fn player_choose_mount_look(
        &mut self,
        cid: CreatureId,
        look_mount: u16,
    ) -> Option<i32> {
        if !self.codec.caps().outfit_mount || look_mount == 0 {
            return Some(0);
        }
        let mount = self.mounts_db.by_client_id(look_mount)?;
        if !self.player_has_mount(cid, mount) {
            return None;
        }
        let id = mount.id;
        self.player_choose_mount(cid, id);
        Some(if self.player_is_mounted(cid) {
            i32::from(look_mount)
        } else {
            0
        })
    }

    /// `Player::onChangeZone`: nobody rides in a protection zone; outside they are on the
    /// mount again. Runs after every move of a player.
    pub(crate) fn mount_after_move(&mut self, cid: CreatureId) {
        if !self.codec.caps().outfit_mount {
            return;
        }
        let Some(p) = self.creatures.player(cid) else {
            return;
        };
        let (riding, waits) = (p.base.outfit.look_mount != 0, p.riding.waits_outside);
        if !riding && !waits {
            return;
        }
        let in_zone = self.tile_in_protection_zone(p.base.position);
        if in_zone && riding && !self.player_is_access_player(cid) {
            self.player_dismount(cid);
            if let Some(p) = self.creatures.player_mut(cid) {
                p.riding.waits_outside = true;
            }
        } else if !in_zone && waits {
            if let Some(p) = self.creatures.player_mut(cid) {
                p.riding.waits_outside = false;
            }
            let _ = self.player_mount(cid);
        }
    }

    /// Lua `player:addMount` / `removeMount`.
    pub(crate) fn player_set_mount_owned_u64(
        &mut self,
        creature_u64: u64,
        id: u8,
        owned: bool,
    ) -> bool {
        self.resolve_creature_u64(creature_u64)
            .is_some_and(|cid| self.player_set_mount_owned(cid, id, owned))
    }
}

#[cfg(test)]
#[path = "mounts_tests.rs"]
mod tests;
