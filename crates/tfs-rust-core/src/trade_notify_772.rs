//! `NotifyTrades` (`operate.c`) for changes that reach an offered object through a
//! container: 7.72 calls it from `Move`, `Merge`, `Change`, `Delete`, `Create` and `Copy`
//! right after the change is announced, and rejects every trade whose object is the
//! changed object, holds it, or lies inside it.
//!
//! Every change to a container's contents is announced through
//! `notify_container_content_changed`, so that is where the contents of an offered bag are
//! watched: whoever takes a rune out of it, uses one up or drops something in cancels the
//! trade, as in 7.72.

use crate::container::ui::ContainerContentChange;
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};

impl GameWorld {
    /// `container`'s contents changed as `change` says (already announced to its viewers).
    pub(crate) fn notify_trades_container_changed(
        &mut self,
        container: ItemId,
        change: ContainerContentChange,
    ) {
        if self.trades.sides.is_empty() {
            return;
        }
        let changed_slot = match change {
            ContainerContentChange::Add { slot } | ContainerContentChange::Update { slot } => self
                .container_registry
                .get(container)
                .and_then(|c| c.items.get(usize::from(slot)).copied()),
            ContainerContentChange::Remove { .. } | ContainerContentChange::FullRefresh => None,
        };
        let removal = matches!(change, ContainerContentChange::Remove { .. });
        let hit: Vec<CreatureId> = self
            .trades
            .sides
            .iter()
            .filter(|(_, side)| {
                let offered = side.item;
                self.trade_contains(container, offered)
                    || changed_slot == Some(offered)
                    // The offered object itself was just taken out of this container.
                    || (removal && self.items.get(offered).is_none_or(|i| i.parent.is_none()))
            })
            .map(|(&cid, _)| cid)
            .collect();
        for cid in hit {
            self.cancel_trade_for_player(cid);
        }
    }
}
