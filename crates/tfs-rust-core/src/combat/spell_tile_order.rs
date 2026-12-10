//! Order in which a 7.72 area spell visits its tiles.
//!
//! Each visited tile gets its field, then its creatures' impacts, then its
//! graphical effect, so the tile order is the packet order the client sees.
//! - Directional spells (beams, waves): 7.72 `AngleShapeSpell` (`magic.c`)
//!   walks `i` 1..Range, then `j` from `-i*Angle/90` to `+i*Angle/90`. The
//!   across offset `j` is always added to x (north, south) or y (east, west);
//!   fusion32 subtracted it for south and west.
//! - Everything else: `ExecuteCircleSpell` (`magic.cc:459-501`) walks the
//!   `Circle` rings from the centre outwards.

use super::circles::DISC_RINGS;

/// Sort offsets (relative to the spell centre) into 7.72 visiting order.
///
/// `facing` is the caster→centre step of a directional spell, or `None` for a
/// circle spell. Offsets outside the 7.72 tables keep their order at the end.
pub fn order_spell_offsets(offsets: &mut [(i32, i32)], facing: Option<(i32, i32)>) {
    match facing {
        Some((fx, fy)) => offsets.sort_by_key(|&(ox, oy)| angle_key(ox, oy, fx, fy)),
        None => offsets.sort_by_key(|&off| ring_rank(off)),
    }
}

/// `(i, j)` for one tile, per the 7.72 `AngleShapeSpell` direction arms
/// (`case 0: x += j; y -= i`, `case 1: x += i; y += j`, `case 2: x += j; y += i`,
/// `case 3: x -= i; y += j`).
fn angle_key(ox: i32, oy: i32, fx: i32, fy: i32) -> (i32, i32) {
    if fy < 0 {
        (-oy, ox) // North: x += j, y -= i
    } else if fx > 0 {
        (ox, oy) // East: x += i, y += j
    } else if fx < 0 {
        (-ox, oy) // West: x -= i, y += j
    } else {
        (oy, ox) // South: x += j, y += i
    }
}

fn ring_rank(off: (i32, i32)) -> usize {
    DISC_RINGS
        .iter()
        .flat_map(|ring| ring.iter())
        .position(|&p| p == off)
        .unwrap_or(usize::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn south_beam_runs_away_from_the_caster() {
        let mut offs = vec![(0, 4), (0, 3), (0, 2), (0, 1), (0, 0)];
        order_spell_offsets(&mut offs, Some((0, 1)));
        assert_eq!(offs, vec![(0, 0), (0, 1), (0, 2), (0, 3), (0, 4)]);
    }

    #[test]
    fn south_wave_rows_run_west_to_east() {
        let mut offs = vec![(1, 1), (0, 1), (-1, 1), (0, 0)];
        order_spell_offsets(&mut offs, Some((0, 1)));
        assert_eq!(offs, vec![(0, 0), (-1, 1), (0, 1), (1, 1)]);
    }

    #[test]
    fn west_wave_columns_run_north_to_south() {
        let mut offs = vec![(-1, 1), (-1, 0), (-1, -1), (0, 0)];
        order_spell_offsets(&mut offs, Some((-1, 0)));
        assert_eq!(offs, vec![(0, 0), (-1, -1), (-1, 0), (-1, 1)]);
    }

    #[test]
    fn circle_follows_the_ring_table() {
        let mut offs = vec![(-1, -1), (0, -1), (1, -1), (-1, 0), (0, 0), (1, 0)];
        order_spell_offsets(&mut offs, None);
        assert_eq!(
            offs,
            vec![(0, 0), (0, -1), (-1, 0), (1, 0), (-1, -1), (1, -1)]
        );
    }
}
