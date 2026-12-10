//! Waking from a house bed at login (7.72 `TPlayer::Regenerate`). Using a bed is the
//! moveuse.dat rule set in `bed_use_772.rs`.

use tfs_rust_common::Position;
use tfs_rust_common::enums::{Direction, PlayerSex};

use crate::creature::CreatureKind;
use crate::cylinder::Cylinder;
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::tile::Tile;

impl GameWorld {
    /// 772 `TPlayer::Regenerate` — `crplayer.cc:1373`.
    ///
    /// Runs after the player is on the map. Only a bed on that tile whose text is
    /// the player name (case-insensitive) applies food HP/mana/soul and is cleared.
    /// Waking a bed only clears the sleeper and restores the appearance.
    pub(crate) fn apply_named_bed_login_regen(&mut self, cid: CreatureId) {
        let (name, pos, food, lastlogout, health, max_health, mana, max_mana, soul, soul_max) =
            match self.creatures.get(cid) {
                Some(CreatureKind::Player(p)) => {
                    let lastlogout = p
                        .persist
                        .as_ref()
                        .map(|b| b.player_row.lastlogout)
                        .unwrap_or(0);
                    (
                        p.base.name.clone(),
                        p.base.position,
                        p.food_remaining,
                        lastlogout,
                        p.base.health,
                        p.effective_max_health(),
                        p.mana,
                        p.effective_max_mana(),
                        p.economy.soul,
                        p.vocation_profile.soul_max,
                    )
                }
                _ => return,
            };
        let Some(bed_id) = self.bed_with_owner_name(pos, &name) else {
            return;
        };
        let now = unix_secs() as u64;
        let offline = if lastlogout == 0 {
            0
        } else {
            now.saturating_sub(lastlogout)
        };
        let (food, health, mana, soul) = crate::login::named_bed_offline_regen(
            food, offline, health, max_health, mana, max_mana, soul, soul_max,
        );
        if let Some(p) = self.creatures.player_mut(cid) {
            p.food_remaining = food;
            p.base.health = health;
            p.mana = mana;
            p.economy.soul = soul;
        }
        if let Some(item) = self.items.get_mut(bed_id) {
            item.reset_text();
        }
        self.bed_wake_up(bed_id);
    }

    /// Bed on `pos` whose text equals `name` — `crplayer.cc:1394` `stricmp`.
    fn bed_with_owner_name(&self, pos: Position, name: &str) -> Option<ItemId> {
        let bed_id = self.bed_item_on_tile(pos)?;
        let text = self.items.get(bed_id)?.text();
        if text.eq_ignore_ascii_case(name) {
            Some(bed_id)
        } else {
            None
        }
    }

    /// Clear the sleeper and restore the free bed. Regen is `TPlayer::Regenerate` only.
    pub(crate) fn bed_wake_up(&mut self, item_id: ItemId) {
        if self.bed_house_id(item_id).is_none() {
            return;
        }
        let sleeper_guid = self
            .items
            .get(item_id)
            .map(|i| i.sleeper_guid())
            .unwrap_or(0);
        if sleeper_guid != 0 {
            self.houses.bed_sleepers.remove(&sleeper_guid);
        }
        let partner = self.bed_partner_item(item_id);
        self.bed_internal_remove_sleeper(item_id);
        if let Some(pid) = partner {
            self.bed_internal_remove_sleeper(pid);
        }
        self.bed_update_appearance(item_id, None);
        if let Some(pid) = partner {
            self.bed_update_appearance(pid, None);
        }
    }

    /// C++ `BedItem::updateAppearance` — `bed.cpp:229-245`.
    fn bed_update_appearance(&mut self, item_id: ItemId, sleeper: Option<CreatureId>) {
        let Some(item) = self.items.get(item_id) else {
            return;
        };
        let Some(it) = self.items_db.items.get(&item.item_type) else {
            return;
        };
        if !it.is_bed() {
            return;
        }
        let new_type = if let Some(cid) = sleeper {
            let sex = match self.creatures.get(cid) {
                Some(CreatureKind::Player(p)) => p.sex,
                _ => PlayerSex::Male,
            };
            let dest = it.transform_to_on_use[sex as usize];
            if dest != 0 { dest } else { 0 }
        } else {
            it.transform_to_free
        };
        if new_type == 0 {
            return;
        }
        if !self
            .items_db
            .items
            .get(&new_type)
            .is_some_and(|t| t.is_bed())
        {
            return;
        }
        self.change_item_type(item_id, new_type);
    }

    fn bed_internal_remove_sleeper(&mut self, item_id: ItemId) {
        if let Some(item) = self.items.get_mut(item_id) {
            item.set_sleeper_guid(0);
            item.set_sleep_start(0);
            item.set_description("Nobody is sleeping there.");
            item.reset_text();
        }
    }

    /// C++ `BedItem::getNextBedItem` — `bed.cpp:68-78`.
    fn bed_partner_item(&self, item_id: ItemId) -> Option<ItemId> {
        let item = self.items.get(item_id)?;
        let it = self.items_db.items.get(&item.item_type)?;
        let dir = Direction::try_from(it.bed_partner_dir).unwrap_or(Direction::North);
        let pos = self.item_tile_pos(item_id)?;
        let target = pos.offset(dir);
        self.bed_item_on_tile(target)
    }

    fn bed_item_on_tile(&self, pos: Position) -> Option<ItemId> {
        let body = self.map.get_tile(pos)?.body();
        body.ground_item
            .into_iter()
            .chain(body.down_items().iter().copied())
            .chain(body.top_items().iter().copied())
            .find(|&id| {
                self.items
                    .get(id)
                    .and_then(|i| self.items_db.items.get(&i.item_type))
                    .is_some_and(|t| t.is_bed())
            })
    }

    fn bed_house_id(&self, item_id: ItemId) -> Option<u32> {
        let pos = self.item_tile_pos(item_id)?;
        match self.map.get_tile(pos)? {
            Tile::House(h) => Some(h.house_id),
            Tile::Normal(_) => None,
        }
    }

    fn item_tile_pos(&self, item_id: ItemId) -> Option<Position> {
        match self.items.get(item_id)?.parent {
            Some(Cylinder::Tile { pos }) => Some(pos),
            _ => None,
        }
    }
}

fn unix_secs() -> u32 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs().min(u32::MAX as u64) as u32)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item::Item;
    use crate::test_support::{
        beat_driven_test_world, ensure_walkable_tile, insert_player, test_player,
    };
    use crate::tile::{HouseTile, Tile, TileBody};
    use std::sync::Arc;
    use tfs_rust_common::ConnId;
    use tfs_rust_content::otb::ItemType;

    fn register_bed_pair(world: &mut GameWorld) {
        let mut db = (*world.items_db).clone();
        db.items.insert(
            1754,
            ItemType {
                id: 1754,
                server_id: 1754,
                type_tag: tfs_rust_content::items::ITEM_TYPE_BED,
                bed_partner_dir: Direction::South as u8,
                transform_to_on_use: [1762, 1762],
                ..ItemType::default()
            },
        );
        db.items.insert(
            1762,
            ItemType {
                id: 1762,
                server_id: 1762,
                type_tag: tfs_rust_content::items::ITEM_TYPE_BED,
                bed_partner_dir: Direction::South as u8,
                transform_to_free: 1754,
                ..ItemType::default()
            },
        );
        world.items_db = Arc::new(db);
    }

    #[test]
    fn named_bed_login_applies_food_regen_and_clears_text() {
        let mut world = beat_driven_test_world();
        register_bed_pair(&mut world);
        let pos = Position::new(50, 50, 7);
        ensure_walkable_tile(&mut world.map, pos, 100);
        let mut player = test_player("Alice", pos);
        player.base.health = 40;
        player.mana = 10;
        player.food_remaining = 300;
        player.economy.soul = 0;
        let ago = unix_secs().saturating_sub(1500) as u64;
        if let Some(persist) = player.persist.as_mut() {
            persist.player_row.lastlogout = ago;
        }
        let cid = insert_player(&mut world, player);
        world.map.register_creature_at(pos, cid);
        let bed = world.items.insert(Item::new_single(1754));
        world.items.get_mut(bed).unwrap().set_text("alice");
        world
            .internal_add_item_to_tile(pos, bed, crate::cylinder::CylinderFlags::NO_LIMIT)
            .expect("place bed");

        world.apply_named_bed_login_regen(cid);

        let p = match world.creatures.get(cid) {
            Some(CreatureKind::Player(p)) => p,
            _ => panic!("player"),
        };
        // Regen = min(300/3, 1500/15) = 100. HP +25, mana capped, food 0, soul +1.
        assert_eq!(p.base.health, 65);
        assert_eq!(p.mana, 50);
        assert_eq!(p.food_remaining, 0);
        assert_eq!(p.economy.soul, 1);
        assert_eq!(world.items.get(bed).map(|i| i.text()), Some(""));
    }

    #[test]
    fn login_off_bed_leaves_food_untouched() {
        let mut world = beat_driven_test_world();
        let pos = Position::new(50, 50, 7);
        ensure_walkable_tile(&mut world.map, pos, 100);
        let mut player = test_player("Alice", pos);
        player.base.health = 40;
        player.food_remaining = 300;
        let ago = unix_secs().saturating_sub(1500) as u64;
        if let Some(persist) = player.persist.as_mut() {
            persist.player_row.lastlogout = ago;
        }
        let cid = insert_player(&mut world, player);
        world.map.register_creature_at(pos, cid);
        world.apply_named_bed_login_regen(cid);
        let p = match world.creatures.get(cid) {
            Some(CreatureKind::Player(p)) => p,
            _ => panic!("player"),
        };
        assert_eq!(p.food_remaining, 300);
        assert_eq!(p.base.health, 40);
    }
}
