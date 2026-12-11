//! Collects one colour per map field and writes each floor as an indexed PNG, one pixel
//! per field, plus `map.txt` telling the dashboard where the pictures sit on the map.

use std::collections::BTreeSet;
use std::fs::File;
use std::io::{BufWriter, Write as _};
use std::path::Path;

use anyhow::{Context as _, Result, bail};

use crate::shade::Shade;

/// Widest or tallest map the renderer will draw, in fields.
const MAX_SIDE: usize = 16_384;

/// The index file's name inside the output directory.
pub const INDEX_FILE: &str = "map.txt";

/// The picture's name for one floor.
pub fn floor_file(z: u8) -> String {
    format!("floor-{z}.png")
}

#[derive(Debug, Clone, Copy)]
struct Dot {
    x: u16,
    y: u16,
    z: u8,
    shade: Shade,
}

/// Every coloured field seen so far.
#[derive(Debug, Default)]
pub struct Canvas {
    dots: Vec<Dot>,
}

/// Where the pictures sit: the north-west corner field and the size in fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bounds {
    pub x: u16,
    pub y: u16,
    pub width: usize,
    pub height: usize,
}

impl Canvas {
    pub fn put(&mut self, x: u16, y: u16, z: u8, shade: Shade) {
        if shade != Shade::Nothing {
            self.dots.push(Dot { x, y, z, shade });
        }
    }

    pub fn len(&self) -> usize {
        self.dots.len()
    }

    /// The smallest box holding every coloured field on every floor.
    pub fn bounds(&self) -> Option<Bounds> {
        let first = self.dots.first()?;
        let (mut x0, mut x1, mut y0, mut y1) = (first.x, first.x, first.y, first.y);
        for d in &self.dots {
            x0 = x0.min(d.x);
            x1 = x1.max(d.x);
            y0 = y0.min(d.y);
            y1 = y1.max(d.y);
        }
        Some(Bounds {
            x: x0,
            y: y0,
            width: usize::from(x1 - x0) + 1,
            height: usize::from(y1 - y0) + 1,
        })
    }

    pub fn floors(&self) -> BTreeSet<u8> {
        self.dots.iter().map(|d| d.z).collect()
    }

    /// One palette index per field of floor `z`, row by row from the north.
    pub fn floor_pixels(&self, z: u8, bounds: Bounds) -> Vec<u8> {
        let mut pixels = vec![Shade::Nothing as u8; bounds.width * bounds.height];
        for d in self.dots.iter().filter(|d| d.z == z) {
            let (col, row) = (usize::from(d.x - bounds.x), usize::from(d.y - bounds.y));
            pixels[row * bounds.width + col] = d.shade as u8;
        }
        pixels
    }

    /// Write every floor and the index into `dir`. Returns the floors written.
    pub fn write(&self, dir: &Path) -> Result<Vec<u8>> {
        let Some(bounds) = self.bounds() else {
            bail!("the map has no field with a ground on it");
        };
        if bounds.width > MAX_SIDE || bounds.height > MAX_SIDE {
            bail!(
                "the map is {} x {} fields; the renderer stops at {MAX_SIDE} a side",
                bounds.width,
                bounds.height
            );
        }
        std::fs::create_dir_all(dir).with_context(|| format!("create {}", dir.display()))?;
        let floors: Vec<u8> = self.floors().into_iter().collect();
        for &z in &floors {
            let path = dir.join(floor_file(z));
            write_png(&path, bounds, &self.floor_pixels(z, bounds))
                .with_context(|| format!("write {}", path.display()))?;
        }
        let index = dir.join(INDEX_FILE);
        let mut out = File::create(&index).with_context(|| format!("write {}", index.display()))?;
        writeln!(out, "{}", index_text(bounds, &floors))?;
        Ok(floors)
    }
}

/// `x y width height` on the first line, the floors on the second.
pub fn index_text(bounds: Bounds, floors: &[u8]) -> String {
    let floors: Vec<String> = floors.iter().map(u8::to_string).collect();
    format!(
        "{} {} {} {}\n{}",
        bounds.x,
        bounds.y,
        bounds.width,
        bounds.height,
        floors.join(" ")
    )
}

fn write_png(path: &Path, bounds: Bounds, pixels: &[u8]) -> Result<()> {
    let (width, height) = (u32::try_from(bounds.width)?, u32::try_from(bounds.height)?);
    let mut encoder = png::Encoder::new(BufWriter::new(File::create(path)?), width, height);
    encoder.set_color(png::ColorType::Indexed);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_palette(Shade::ALL.iter().flat_map(|s| s.rgb()).collect::<Vec<u8>>());
    // Only the first entry (no ground) is see-through.
    encoder.set_trns(vec![0u8]);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(pixels)?;
    writer.finish()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_box_hugs_the_coloured_fields_and_each_floor_gets_its_own_pixels() {
        let mut canvas = Canvas::default();
        canvas.put(100, 200, 7, Shade::Grass);
        canvas.put(102, 201, 7, Shade::Water);
        canvas.put(101, 200, 8, Shade::Wall);
        canvas.put(500, 500, 7, Shade::Nothing);
        let bounds = canvas.bounds().expect("bounds");
        assert_eq!(
            bounds,
            Bounds {
                x: 100,
                y: 200,
                width: 3,
                height: 2
            }
        );
        let (g, w, wall) = (Shade::Grass as u8, Shade::Water as u8, Shade::Wall as u8);
        assert_eq!(canvas.floor_pixels(7, bounds), vec![g, 0, 0, 0, 0, w]);
        assert_eq!(canvas.floor_pixels(8, bounds), vec![0, wall, 0, 0, 0, 0]);
        assert_eq!(index_text(bounds, &[7, 8]), "100 200 3 2\n7 8");
    }

    #[test]
    fn an_empty_map_is_refused() {
        let dir = std::env::temp_dir().join("tfs-map-render-empty-test");
        assert!(Canvas::default().write(&dir).is_err());
    }
}
