//! "Browse Field" of 10.98: the objects of a field in a container window.
//!
//! Domain: TFS 1.4.2 `Game::playerBrowseField`, `Container(Tile*)` and
//! `Game::playerMoveUpContainer`. TFS makes a container the parent of the objects while it is
//! open; here they stay on their field and the window only shows them, so every rule for
//! objects on a field holds for them too. A place in the window names the object itself, also
//! one that lies under others.

use tfs_rust_common::{ConnId, Position};
use tfs_rust_net::codec::{ContainerOpenWire, ItemTemplateArgs};

use crate::creature::todo::CreatureAction;
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::return_value::ReturnValue;
use crate::walk::are_in_range_1_1_0;

/// Objects on one page (`Container(ITEM_BROWSEFIELD, 30, false, true)`).
const PAGE: usize = 30;
/// The bag the window's title shows.
const TITLE_ITEM: u16 = 2853;

/// An object as the window last showed it: itself, its type and its count.
type Shown = (ItemId, u16, u16);

#[derive(Debug, Clone)]
pub(crate) struct BrowseWindow {
    viewer: CreatureId,
    window: u8,
    pos: Position,
    first: usize,
    shown: Vec<Shown>,
}

impl GameWorld {
    /// `Game::playerBrowseField` (0xCB). Asking again closes the window.
    pub(crate) fn player_browse_field(&mut self, conn: ConnId, cid: CreatureId, pos: Position) {
        if !self.codec.caps().browse_field || !self.packet_positions_visible(cid, &[pos]) {
            return;
        }
        let Some(from) = self.creatures.get(cid).map(|k| k.position()) else {
            return;
        };
        if from.z != pos.z {
            let reason = if from.z > pos.z {
                ReturnValue::FirstGoUpStairs
            } else {
                ReturnValue::FirstGoDownStairs
            };
            self.send_cancel_message(conn, reason);
            return;
        }
        if are_in_range_1_1_0(from, pos) {
            self.browse_field_reached(cid, pos);
            return;
        }
        let snapback = self.player_todo_clear_with_snapback(conn, cid);
        let now = std::time::Instant::now();
        if let Err(reason) = self.setup_player_walk_to_target(cid, pos, now) {
            self.snapback_on_no_way(cid, reason, snapback);
            self.send_cancel_message(conn, reason);
            self.creature_todo_yield(cid);
            return;
        }
        if let Some(k) = self.creatures.get_mut(cid) {
            let queue = &mut k.base_mut().todo.queue;
            queue.push_back(CreatureAction::Go);
            queue.push_back(CreatureAction::BrowseField { pos });
        }
        self.todo_start(cid);
    }

    /// The player stands beside the field, or the walk there ended short of it.
    pub(crate) fn browse_field_reached(&mut self, cid: CreatureId, pos: Position) {
        let near = self
            .creatures
            .get(cid)
            .is_some_and(|k| are_in_range_1_1_0(k.position(), pos));
        if !near || self.map.get_tile(pos).is_none() {
            return;
        }
        // The window of each field around the player (`dummyContainerId`).
        let window = 0xF - ((pos.x % 3) * 3 + pos.y % 3) as u8;
        let open = |w: &BrowseWindow| (w.viewer, w.window, w.pos) == (cid, window, pos);
        if self.browse_windows.iter().any(open) {
            if let Some(conn) = self.conn_for_creature(cid) {
                self.player_close_container(conn, cid, window);
            }
            return;
        }
        self.open_browse_window(cid, window, pos);
    }

    /// Show the field in `window`, in place of what was open there.
    pub(crate) fn open_browse_window(&mut self, cid: CreatureId, window: u8, pos: Position) {
        self.container_registry
            .close_container_for_player(cid, window);
        self.forget_browse_window(cid, window);
        self.browse_windows.push(BrowseWindow {
            viewer: cid,
            window,
            pos,
            first: 0,
            shown: self.browse_shown(pos),
        });
        self.send_browse_window(self.browse_windows.len() - 1);
    }

    /// `window` of the player is closed, or shows a container now.
    pub(crate) fn forget_browse_window(&mut self, cid: CreatureId, window: u8) {
        self.browse_windows
            .retain(|w| (w.viewer, w.window) != (cid, window));
    }

    fn browse_window(&self, cid: CreatureId, window: u8) -> Option<&BrowseWindow> {
        self.browse_windows
            .iter()
            .find(|w| (w.viewer, w.window) == (cid, window))
            .filter(|w| self.browse_window_in_reach(w))
    }

    fn browse_window_in_reach(&self, w: &BrowseWindow) -> bool {
        self.creatures
            .get(w.viewer)
            .is_some_and(|k| are_in_range_1_1_0(k.position(), w.pos))
    }

    /// The field that `window` of the player shows.
    pub(crate) fn browsed_field(&self, cid: CreatureId, window: u8) -> Option<Position> {
        self.browse_window(cid, window).map(|w| w.pos)
    }

    /// The object at a place of a browse window, as the player saw it: `None` when the object
    /// has left the field since.
    pub(crate) fn browsed_item(&self, cid: CreatureId, window: u8, slot: u8) -> Option<ItemId> {
        let w = self.browse_window(cid, window)?;
        let (item, ..) = *w.shown.get(w.first + usize::from(slot))?;
        self.browse_items(w.pos).contains(&item).then_some(item)
    }

    /// Whether the player has a window open that shows the object on this field.
    pub(crate) fn browses_item(&self, cid: CreatureId, pos: Position, item: ItemId) -> bool {
        self.browse_windows.iter().any(|w| {
            (w.viewer, w.pos) == (cid, pos)
                && self.browse_window_in_reach(w)
                && w.shown.iter().any(|&(shown, ..)| shown == item)
        })
    }

    /// What the window lists: containers and what can be moved, the lowest first
    /// (`Container::Container(Tile*)`).
    fn browse_items(&self, pos: Position) -> Vec<ItemId> {
        let Some(tile) = self.map.get_tile(pos) else {
            return Vec::new();
        };
        let body = tile.body();
        body.top_items()
            .iter()
            .rev()
            .chain(body.down_items().iter().rev())
            .copied()
            .filter(|&id| {
                self.items.get(id).is_some_and(|item| {
                    let kind = self.items_db.items.get(&item.item_type);
                    item.unique_id() == 0
                        && kind.is_some_and(|t| t.is_container() || t.moveable())
                        && self.container_child_args(id, false).is_some()
                })
            })
            .collect()
    }

    fn browse_shown(&self, pos: Position) -> Vec<Shown> {
        self.browse_items(pos)
            .into_iter()
            .filter_map(|id| {
                let item = self.items.get(id)?;
                Some((id, item.item_type.get(), item.count))
            })
            .collect()
    }

    fn send_browse_window(&mut self, at: usize) {
        let Some(w) = self.browse_windows.get(at) else {
            return;
        };
        let Some(conn) = self.conn_for_creature(w.viewer) else {
            return;
        };
        let with_description = self.item_with_description_flag(w.viewer);
        let items: Vec<ItemTemplateArgs> = w
            .shown
            .iter()
            .skip(w.first)
            .take(PAGE)
            .filter_map(|&(id, ..)| self.container_child_args(id, with_description))
            .collect();
        let wire = ContainerOpenWire {
            cid: w.window,
            header_item: ItemTemplateArgs {
                client_id: TITLE_ITEM,
                count: 1,
                stackable: false,
                is_splash_or_fluid: false,
                is_animation: false,
                with_description,
            },
            name: "Browse Field".into(),
            capacity: PAGE as u8,
            has_parent: false,
            unlocked: false,
            pagination: true,
            total_size: u16::try_from(w.shown.len()).unwrap_or(u16::MAX),
            first_index: u16::try_from(w.first).unwrap_or(u16::MAX),
            items,
        };
        let packet = self.codec.encode_container_open(&wire).into_bytes();
        self.enqueue_outgoing(conn, packet);
    }

    /// Another page of a browse window, or the same again. `false`: it is not one.
    pub(crate) fn seek_browse_window(
        &mut self,
        cid: CreatureId,
        window: u8,
        first: Option<u16>,
    ) -> bool {
        let found = |w: &BrowseWindow| (w.viewer, w.window) == (cid, window);
        let Some(at) = self.browse_windows.iter().position(found) else {
            return false;
        };
        let w = &mut self.browse_windows[at];
        let first = first.map_or(w.first, usize::from);
        if first.is_multiple_of(PAGE) && first < w.shown.len().max(1) {
            w.first = first;
            self.send_browse_window(at);
        }
        true
    }

    /// Before the packets of a turn go out: windows whose field changed are sent again, and
    /// those out of reach close.
    pub(crate) fn refresh_browse_windows(&mut self) {
        if self.browse_windows.is_empty() {
            return;
        }
        let far: Vec<(CreatureId, u8)> = self
            .browse_windows
            .iter()
            .filter(|w| !self.browse_window_in_reach(w))
            .map(|w| (w.viewer, w.window))
            .collect();
        for (viewer, window) in far {
            self.forget_browse_window(viewer, window);
            if let Some(conn) = self.conn_for_creature(viewer) {
                self.send_close_container_packet(conn, window);
            }
        }
        for at in 0..self.browse_windows.len() {
            let shown = self.browse_shown(self.browse_windows[at].pos);
            let w = &mut self.browse_windows[at];
            if w.shown == shown {
                continue;
            }
            w.first = w.first.min(shown.len().saturating_sub(1) / PAGE * PAGE);
            w.shown = shown;
            self.send_browse_window(at);
        }
    }
}

#[cfg(test)]
#[path = "browse_field_tests.rs"]
mod tests;
