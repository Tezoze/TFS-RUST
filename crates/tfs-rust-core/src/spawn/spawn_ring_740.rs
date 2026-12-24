//! 7.4 spawn placement: the monsters of a spawn stand next to each other, filled
//! counterclockwise around the spawn point (docs/740.md). Since 7.5 `SearchSpawnField` spreads
//! them over up to 10 squares.

use tfs_rust_common::Position;

use super::placement::{SpawnTileProbe, spiral_free_field_positions};

/// The first free square of the spiral around `center`: the centre, then east and on
/// counterclockwise, ring by ring. A square with something in the way (a trapdoor, a field, a
/// box) is used only when no clean one is left. As in 7.72 a square counts only if it can be
/// reached from the centre, so nothing spawns behind a wall.
pub(crate) fn search_spawn_ring(
    distance: i32,
    center: Position,
    mut probe_at: impl FnMut(Position) -> SpawnTileProbe,
) -> Option<Position> {
    let distance = distance.max(0);
    let side = 2 * distance + 1;
    let index = |p: Position| {
        let dx = i32::from(p.x) - i32::from(center.x) + distance;
        let dy = i32::from(p.y) - i32::from(center.y) + distance;
        ((0..side).contains(&dx) && (0..side).contains(&dy)).then_some((dy * side + dx) as usize)
    };

    // The squares that can be reached from the centre.
    let mut reached: Vec<Option<SpawnTileProbe>> = vec![None; (side * side) as usize];
    let mut open = vec![center];
    if let Some(i) = index(center) {
        reached[i] = Some(probe_at(center));
    }
    while let Some(p) = open.pop() {
        for (dx, dy) in NEIGHBOURS {
            let (Some(x), Some(y)) = (p.x.checked_add_signed(dx), p.y.checked_add_signed(dy))
            else {
                continue;
            };
            let next = Position::new(x, y, p.z);
            let Some(slot) = index(next).map(|i| &mut reached[i]) else {
                continue;
            };
            if slot.is_none() {
                let probe = probe_at(next);
                *slot = Some(probe);
                if probe.expansion_ok {
                    open.push(next);
                }
            }
        }
    }

    let mut second_choice = None;
    for p in spiral_free_field_positions(center, distance) {
        match index(p).and_then(|i| reached[i]) {
            Some(probe) if probe.login_clean => return Some(p),
            Some(probe) if probe.login_possible => second_choice = second_choice.or(Some(p)),
            _ => {}
        }
    }
    second_choice
}

const NEIGHBOURS: [(i16, i16); 8] = [
    (1, 0),
    (1, -1),
    (0, -1),
    (-1, -1),
    (-1, 0),
    (-1, 1),
    (0, 1),
    (1, 1),
];

#[cfg(test)]
#[path = "spawn_ring_740_tests.rs"]
mod tests;
