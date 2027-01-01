//! What the Store hands out: whether a character can have it, and giving it.

use slotmap::Key;
use tfs_rust_common::enums::PlayerSex;
use tfs_rust_common::{ItemTypeId, Position};
use tfs_rust_content::npcs::Blessing;
use tfs_rust_content::store::StoreGoods;

use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::item::Item;

const DAY: u32 = 86_400;
/// The looks of a citizen, which every character has.
const CITIZEN_MALE: i32 = 128;
const CITIZEN_FEMALE: i32 = 136;

impl GameWorld {
    /// Why this character cannot have it now, `None` when it can.
    pub(super) fn refuse_store_goods(&self, cid: CreatureId, goods: &StoreGoods) -> Option<String> {
        let p = self.creatures.player(cid)?;
        let reason = match *goods {
            StoreGoods::Outfit {
                male,
                female,
                addons,
            } => {
                let has = |look| {
                    let mut all = p.outfits.iter();
                    all.any(|o| o.look_type == look && o.addons & addons == addons)
                };
                (has(male) && has(female)).then_some("You already have this outfit.")
            }
            StoreGoods::Mount(id) => self
                .player_owns_mount(cid, id)
                .then_some("You already have this mount."),
            StoreGoods::Temple => self
                .player_in_fight(cid)
                .then_some("You cannot use this during or shortly after a fight."),
            StoreGoods::Blessings => {
                let id = cid.data().as_ffi();
                let mut all = Blessing::COUNTED.iter();
                all.all(|b| self.script_player_has_blessing(id, b.index()))
                    .then_some("You already have all these blessings.")
            }
            StoreGoods::Item { id, .. } => (!self.items_db.items.contains_key(&ItemTypeId(id)))
                .then_some("The Store does not offer this."),
            StoreGoods::Premium(_) | StoreGoods::NameChange | StoreGoods::SexChange => None,
        };
        reason.map(str::to_string)
    }

    pub(super) fn give_store_goods(
        &mut self,
        cid: CreatureId,
        goods: &StoreGoods,
    ) -> Result<(), String> {
        if let Some(reason) = self.refuse_store_goods(cid, goods) {
            return Err(reason);
        }
        let failed = || "This could not be delivered.".to_string();
        let done = match *goods {
            StoreGoods::Premium(days) => {
                let now = u32::try_from(self.clock.unix_seconds()).unwrap_or(u32::MAX);
                let ends = self
                    .creatures
                    .player(cid)
                    .map_or(now, |p| p.premium_ends_at.max(now));
                self.player_set_premium_ends_at(cid, ends.saturating_add(days.saturating_mul(DAY)))
            }
            StoreGoods::Outfit {
                male,
                female,
                addons,
            } => {
                self.player_add_outfit(cid, male, addons)
                    && self.player_add_outfit(cid, female, addons)
            }
            StoreGoods::Mount(id) => self.player_set_mount_owned(cid, id, true),
            StoreGoods::Item { id, count } => self.deliver_to_store_inbox(cid, id, count),
            StoreGoods::SexChange => self.change_sex(cid),
            StoreGoods::Temple => {
                self.player_temple_position(cid)
                    .is_some_and(|Position { x, y, z }| {
                        self.teleport_creature(cid, x, y, z, false).unwrap_or(false)
                    })
            }
            StoreGoods::Blessings => {
                let id = cid.data().as_ffi();
                Blessing::COUNTED
                    .iter()
                    .all(|b| self.script_player_set_blessing(id, b.index(), true).is_ok())
            }
            // Written with the payment.
            StoreGoods::NameChange => false,
        };
        done.then_some(()).ok_or_else(failed)
    }

    fn deliver_to_store_inbox(&mut self, cid: CreatureId, id: u16, count: u16) -> bool {
        let Some(it) = self.items_db.items.get(&ItemTypeId(id)).cloned() else {
            return false;
        };
        let Some(inbox) = self.player_get_store_inbox(cid) else {
            return false;
        };
        let stack = if it.stackable() { 100 } else { 1 };
        let mut left = count;
        while left > 0 {
            let count = left.min(stack);
            let item = self.items.insert(Item::from_item_type(&it, count));
            crate::house::add_to_container_front(self, inbox, item);
            self.notify_container_content_changed(
                inbox,
                crate::container::ui::ContainerContentChange::Add { slot: 0 },
            );
            left -= count;
        }
        true
    }

    /// The other sex, in a citizen's clothes of the same colours.
    fn change_sex(&mut self, cid: CreatureId) -> bool {
        let Some(p) = self.creatures.player_mut(cid) else {
            return false;
        };
        let (sex, look) = match p.sex {
            PlayerSex::Female => (PlayerSex::Male, CITIZEN_MALE),
            PlayerSex::Male => (PlayerSex::Female, CITIZEN_FEMALE),
        };
        p.sex = sex;
        let mut outfit = p.base.outfit.clone();
        outfit.look_type = look;
        outfit.look_addons = 0;
        self.internal_creature_change_outfit(cid, &outfit);
        true
    }

    /// A name a character may have: 3 to 29 letters and single spaces, words of two letters
    /// or more, the first with a capital, and no monster or NPC called like it.
    pub(super) fn checked_new_name(&self, name: &str) -> Result<String, String> {
        let name = name.trim();
        let words: Vec<&str> = name.split(' ').collect();
        let well_formed = (3..=29).contains(&name.len())
            && name.starts_with(|c: char| c.is_ascii_uppercase())
            && words.iter().all(|w| {
                w.len() >= 2
                    && w.bytes().all(|b| b.is_ascii_alphabetic())
                    && w.bytes().skip(1).all(|b| b.is_ascii_lowercase())
            });
        if !well_formed {
            return Err(
                "A name has 3 to 29 letters, begins with a capital and has words of two letters or more."
                    .to_string(),
            );
        }
        let taken = self.monsters_db.get_by_name(name).is_some()
            || self.creatures.iter().any(|(_, kind)| {
                matches!(kind, crate::creature::CreatureKind::Npc(_))
                    && kind.base().name.eq_ignore_ascii_case(name)
            });
        if taken {
            return Err("This name is already in use.".to_string());
        }
        Ok(name.to_string())
    }
}
