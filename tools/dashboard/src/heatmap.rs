//! Where characters spend their time: a grid of map cells, darker where more
//! character-minutes were recorded. One hue, light to dark; counts are on a log scale so
//! a busy depot does not wash out the hunting grounds.
//!
//! With a map picture ([`Backdrop`]) the cells are drawn over it in one hot colour that
//! the map itself does not use, so they stay readable on grass, water and sand alike.

use std::fmt::Write as _;

use crate::html::format_count;
use crate::map_pictures::Backdrop;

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

/// The busiest cell's opacity over a map picture, so the map still shows through it.
const MAP_OPACITY: f64 = 0.75;
/// Tiles of map kept around the busy area when the view is fitted to it.
const MARGIN_TILES: i64 = 48;
/// Narrowest fitted view, in tiles, so a single busy cell still shows its surroundings.
const MIN_VIEW_TILES: i64 = 320;

/// The part of the map to show, in tiles: `(x, y, width, height)`.
///
/// `whole` shows the full picture. Otherwise the view hugs the cells with a margin, is at
/// least [`MIN_VIEW_TILES`] a side, and stays inside the picture when it fits there.
pub fn view_box(cells: &[Cell], backdrop: &Backdrop, whole: bool) -> (i64, i64, i64, i64) {
    let full = (backdrop.x, backdrop.y, backdrop.width, backdrop.height);
    if whole || cells.is_empty() {
        return full;
    }
    let (mut x0, mut x1, mut y0, mut y1) = (i64::MAX, i64::MIN, i64::MAX, i64::MIN);
    for c in cells {
        x0 = x0.min(c.cx * CELL_TILES);
        x1 = x1.max((c.cx + 1) * CELL_TILES);
        y0 = y0.min(c.cy * CELL_TILES);
        y1 = y1.max((c.cy + 1) * CELL_TILES);
    }
    let fit = |lo: i64, hi: i64, edge: i64, size: i64| -> (i64, i64) {
        let inside = lo >= edge && hi <= edge + size;
        let mut start = lo - MARGIN_TILES;
        let mut len = hi + MARGIN_TILES - start;
        if len < MIN_VIEW_TILES {
            start -= (MIN_VIEW_TILES - len) / 2;
            len = MIN_VIEW_TILES;
        }
        if inside {
            if len >= size {
                return (edge, size);
            }
            start = start.clamp(edge, edge + size - len);
        }
        (start, len)
    };
    let (x, width) = fit(x0, x1, backdrop.x, backdrop.width);
    let (y, height) = fit(y0, y1, backdrop.y, backdrop.height);
    (x, y, width, height)
}

/// The SVG for `cells` over the map picture.
fn render_on_map(cells: &[Cell], max: i64, backdrop: &Backdrop, whole: bool) -> String {
    let (vx, vy, vw, vh) = view_box(cells, backdrop, whole);
    #[expect(
        clippy::cast_precision_loss,
        reason = "a map is a few thousand tiles wide"
    )]
    let height = MAX_WIDTH * vh as f64 / vw as f64;
    let mut out = format!(
        r#"<div class="heat"><svg viewBox="{vx} {vy} {vw} {vh}" width="{MAX_WIDTH:.0}" height="{height:.0}" role="img" aria-label="Map of where characters spent time"><rect x="{vx}" y="{vy}" width="{vw}" height="{vh}" fill="rgb(13,13,13)"/><image href="{}" x="{}" y="{}" width="{}" height="{}" preserveAspectRatio="none" opacity=".8" style="image-rendering:pixelated"/>"#,
        backdrop.href, backdrop.x, backdrop.y, backdrop.width, backdrop.height,
    );
    for c in cells {
        let _ = write!(
            out,
            r#"<rect x="{}" y="{}" width="{CELL_TILES}" height="{CELL_TILES}" fill="var(--heat)" fill-opacity="{:.2}"><title>x {}-{}, y {}-{}: {} character-minutes</title></rect>"#,
            c.cx * CELL_TILES,
            c.cy * CELL_TILES,
            opacity(c.count, max) * MAP_OPACITY,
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
        r#"<p class="sub heat-legend">1 <span class="ramp hot"><i style="opacity:.15"></i><i style="opacity:.4"></i><i style="opacity:.65"></i><i style="opacity:.85"></i><i style="opacity:1"></i></span> {} character-minutes per {CELL_TILES}x{CELL_TILES} tiles, drawn over the map. North is up; x {} to {}, y {} to {}. Hover or tap a cell for its numbers.</p></div>"#,
        format_count(max),
        vx,
        vx + vw - 1,
        vy,
        vy + vh - 1,
    );
    out
}

/// The SVG for `cells`, or a note when there is nothing to draw. With a `backdrop` the
/// cells sit on the map picture; `whole` then shows the full floor instead of the busy area.
pub fn render(cells: &[Cell], backdrop: Option<&Backdrop>, whole: bool) -> String {
    let mut cells: Vec<Cell> = cells.iter().copied().filter(|c| c.count > 0).collect();
    if cells.is_empty() {
        return r#"<p class="sub">No positions recorded for this floor in this range.</p>"#.into();
    }
    cells.sort_by_key(|c| std::cmp::Reverse(c.count));
    cells.truncate(MAX_CELLS);
    let max = cells[0].count;
    if let Some(backdrop) = backdrop {
        return render_on_map(&cells, max, backdrop, whole);
    }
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
        assert!(render(&[], None, false).contains("No positions recorded"));
        let cells = [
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
        ];
        let svg = render(&cells, None, false);
        assert_eq!(svg.matches("<rect x=").count(), 2);
        assert!(svg.contains("x 32000-32015, y 32160-32175: 40 character-minutes"));
        assert!(svg.contains("x 32000 to 32047"));
    }

    fn backdrop() -> Backdrop {
        Backdrop {
            href: "/map/7".into(),
            x: 31_872,
            y: 31_488,
            width: 1_536,
            height: 1_536,
        }
    }

    #[test]
    fn the_view_hugs_the_busy_area_and_stays_on_the_picture() {
        let map = backdrop();
        let one = [Cell {
            cx: 2_020,
            cy: 2_010,
            count: 9,
        }];
        // One 16-tile cell: padded to the minimum view, centred on the cell.
        assert_eq!(view_box(&one, &map, false), (32_168, 32_008, 320, 320));
        assert_eq!(view_box(&one, &map, true), (31_872, 31_488, 1_536, 1_536));
        // A cell in the picture's corner: the view slides inside instead of showing void.
        let corner = [Cell {
            cx: 1_992,
            cy: 1_968,
            count: 9,
        }];
        assert_eq!(view_box(&corner, &map, false), (31_872, 31_488, 320, 320));
        // Cells across the whole map: the view is the picture.
        let wide = [
            Cell {
                cx: 1_993,
                cy: 1_969,
                count: 1,
            },
            Cell {
                cx: 2_086,
                cy: 2_062,
                count: 1,
            },
        ];
        assert_eq!(view_box(&wide, &map, false), (31_872, 31_488, 1_536, 1_536));
        // Cells off the picture (an old picture, a grown map) are still shown.
        let off = [Cell {
            cx: 100,
            cy: 100,
            count: 1,
        }];
        assert_eq!(view_box(&off, &map, false), (1_448, 1_448, 320, 320));
    }

    #[test]
    fn with_a_picture_the_cells_are_drawn_over_it_in_tile_coordinates() {
        let cells = [Cell {
            cx: 2_020,
            cy: 2_010,
            count: 40,
        }];
        let svg = render(&cells, Some(&backdrop()), false);
        assert!(
            svg.contains(r#"<image href="/map/7" x="31872" y="31488" width="1536" height="1536""#)
        );
        assert!(
            svg.contains(r#"<rect x="32320" y="32160" width="16" height="16" fill="var(--heat)""#)
        );
        assert!(svg.contains(r#"viewBox="32168 32008 320 320""#));
        assert!(svg.contains("x 32320-32335, y 32160-32175: 40 character-minutes"));
    }
}
