use tfs_rust_common::Position;

use super::super::placement::SpawnTileProbe;
use super::search_spawn_ring;

/// Places `amount` monsters around `S` (the spawn point) on a map of `.` free, `#` wall and `t`
/// trapdoor squares. Returns their squares relative to the spawn point, in order.
fn fill(map: &[&str], distance: i32, amount: usize) -> Vec<(i32, i32)> {
    let find = |c| {
        map.iter()
            .enumerate()
            .find_map(|(y, row)| row.find(c).map(|x| (x as i32, y as i32)))
            .expect("spawn point")
    };
    let (sx, sy) = find('S');
    let center = Position::new(1000, 1000, 7);
    let mut taken = Vec::new();
    for _ in 0..amount {
        let found = search_spawn_ring(distance, center, |p| {
            let rel = (i32::from(p.x) - 1000, i32::from(p.y) - 1000);
            let square = usize::try_from(rel.1 + sy)
                .ok()
                .and_then(|y| map.get(y))
                .zip(usize::try_from(rel.0 + sx).ok())
                .and_then(|(row, x)| row.as_bytes().get(x).copied())
                .unwrap_or(b'#');
            let free = square != b'#' && !taken.contains(&rel);
            SpawnTileProbe {
                login_possible: free,
                login_clean: free && square != b't',
                expansion_ok: !matches!(square, b'#' | b't'),
            }
        });
        let Some(p) = found else { break };
        taken.push((i32::from(p.x) - 1000, i32::from(p.y) - 1000));
    }
    taken
}

#[test]
fn a_spawn_fills_counterclockwise_from_the_east() {
    let open = [".....", ".....", "..S..", ".....", "....."];
    assert_eq!(
        fill(&open, 10, 11),
        [
            (0, 0),
            (1, 0),
            (1, -1),
            (0, -1),
            (-1, -1),
            (-1, 0),
            (-1, 1),
            (0, 1),
            (1, 1),
            (2, 1),
            (2, 0)
        ]
    );
}

/// The picture of real 7.4 in docs/740.md [26]: the orc spearmen of the spawn at 32828,31772,5, with
/// a trapdoor north-east and a coal basin south-east, and the two orc warriors at 32829,31774,5.
#[test]
fn the_orc_room_of_the_7_4_picture() {
    let room = ["#####", "#..t.", "#.S..", "#..#.", "#....", "#.#.."];
    assert_eq!(fill(&room, 10, 3), [(0, 0), (1, 0), (0, -1)]);
    let warriors = ["#..t.", "#....", "#..#.", "#..S.", "#.#.."];
    assert_eq!(fill(&warriors, 10, 2), [(0, 0), (1, 0)]);
}

#[test]
fn a_trapdoor_is_used_last_and_nothing_spawns_behind_a_wall() {
    let cell = ["......", ".####.", ".#St#.", ".####.", "......"];
    assert_eq!(fill(&cell, 10, 9), [(0, 0), (1, 0)]);
}

#[test]
fn the_search_stays_within_its_distance() {
    let open = [".....", ".....", "..S..", ".....", "....."];
    assert_eq!(fill(&open, 1, 30).len(), 9);
    assert_eq!(fill(&open, 0, 30).len(), 1);
}
