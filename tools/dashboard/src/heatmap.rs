//! Where characters spend their time: a grid of map cells, darker where more
//! character-minutes were recorded. One hue, light to dark; counts are on a log scale so
//! a busy depot does not wash out the hunting grounds.

use std::fmt::Write as _;

use crate::html::format_count;

/// Map tiles per cell side.
pub const CELL_TILES: i64 = 16;
/// Widest the drawing gets, in CSS pixels.
const MAX_WIDTH: f64 = 720.0;
/// Most cells drawn; the busiest are kept.
const MAX_CELLS: usize = 20_000;

/// One cell: its column and row (tile coordinate divided by [`CELL_TILES`]) and its count.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cell {
    pub cx: i64,
    pub cy: i64,
    pub count: i64,
}

/// Opacity for a count against the busiest cell, on a log scale from 0.15 to 1.
pub fn opacity(count: i64, max: i64) -> f64 {
    if max <= 1 || count >= max {
        return 1.0;
    }
    #[expect(clippy::cast_precision_loss, reason = "counts are far below 2^52")]
    let share = ((count.max(1) as f64).ln_1p()) / ((max as f64).ln_1p());
    0.15 + 0.85 * share
}

/// The SVG for `cells`, or a note when there is nothing to draw.
pub fn render(cells: &[Cell]) -> String {
    let mut cells: Vec<Cell> = cells.iter().copied().filter(|c| c.count > 0).collect();
    if cells.is_empty() {
        return r#"<p class="sub">No positions recorded for this floor in this range.</p>"#.into();
    }
    cells.sort_by_key(|c| std::cmp::Reverse(c.count));
    cells.truncate(MAX_CELLS);
    let max = cells[0].count;
    let (mut x0, mut x1, mut y0, mut y1) = (i64::MAX, i64::MIN, i64::MAX, i64::MIN);
    for c in &cells {
        x0 = x0.min(c.cx);
        x1 = x1.max(c.cx);
        y0 = y0.min(c.cy);
        y1 = y1.max(c.cy);
    }
    let (cols, rows) = (x1 - x0 + 1, y1 - y0 + 1);
    #[expect(
        clippy::cast_precision_loss,
        reason = "a map is a few thousand cells wide"
    )]
    let (cols_f, rows_f) = (cols as f64, rows as f64);
    let px = (MAX_WIDTH / cols_f).clamp(2.0, 24.0);
    let (width, height) = (cols_f * px, rows_f * px);

    let mut out = format!(
        r#"<div class="heat"><svg viewBox="0 0 {width:.0} {height:.0}" width="{width:.0}" role="img" aria-label="Map of where characters spent time"><rect width="100%" height="100%" fill="var(--surface-0)"/>"#
    );
    for c in &cells {
        #[expect(
            clippy::cast_precision_loss,
            reason = "a map is a few thousand cells wide"
        )]
        let (x, y) = ((c.cx - x0) as f64 * px, (c.cy - y0) as f64 * px);
        let _ = write!(
            out,
            r#"<rect x="{x:.1}" y="{y:.1}" width="{px:.1}" height="{px:.1}" fill="var(--series-1)" fill-opacity="{:.2}"><title>x {}-{}, y {}-{}: {} character-minutes</title></rect>"#,
            opacity(c.count, max),
            c.cx * CELL_TILES,
            c.cx * CELL_TILES + CELL_TILES - 1,
            c.cy * CELL_TILES,
            c.cy * CELL_TILES + CELL_TILES - 1,
            format_count(c.count),
        );
    }
    out.push_str("</svg>");
    let _ = write!(
        out,
        r#"<p class="sub heat-legend">1 <span class="ramp"><i style="opacity:.15"></i><i style="opacity:.4"></i><i style="opacity:.65"></i><i style="opacity:.85"></i><i style="opacity:1"></i></span> {} character-minutes per {CELL_TILES}x{CELL_TILES} tiles. North is up; x {} to {}, y {} to {}. Hover or tap a cell for its numbers.</p></div>"#,
        format_count(max),
        x0 * CELL_TILES,
        (x1 + 1) * CELL_TILES - 1,
        y0 * CELL_TILES,
        (y1 + 1) * CELL_TILES - 1,
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opacity_rises_with_the_count_and_tops_out_at_the_busiest_cell() {
        let (low, mid, top) = (opacity(1, 1_000), opacity(50, 1_000), opacity(1_000, 1_000));
        assert!(low >= 0.15 && low < mid && mid < top);
        assert!((top - 1.0).abs() < f64::EPSILON);
        assert!((opacity(1, 1) - 1.0).abs() < f64::EPSILON);
    }

    #[test]
    fn an_empty_floor_says_so_and_cells_become_rects_with_their_tile_range() {
        assert!(render(&[]).contains("No positions recorded"));
        let svg = render(&[
            Cell {
                cx: 2_000,
                cy: 2_010,
                count: 40,
            },
            Cell {
                cx: 2_002,
                cy: 2_011,
                count: 4,
            },
        ]);
        assert_eq!(svg.matches("<rect x=").count(), 2);
        assert!(svg.contains("x 32000-32015, y 32160-32175: 40 character-minutes"));
        assert!(svg.contains("x 32000 to 32047"));
    }
}
