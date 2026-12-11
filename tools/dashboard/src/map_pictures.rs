//! Minimap-style pictures of the game map, drawn under the heat map.
//!
//! `tfs-map-render` (tools/map-render) writes one PNG per floor plus `map.txt` into a
//! directory; `TFS_DASH_MAP_DIR` points the dashboard at it. Without it the heat map is
//! drawn on a plain background, as before.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context as _, bail};
use axum::extract::{Path as UrlPath, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};

use crate::AppState;

/// One floor's picture and where it sits on the map, in tiles.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Backdrop {
    pub href: String,
    pub x: i64,
    pub y: i64,
    pub width: i64,
    pub height: i64,
}

/// The pictures found at startup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapPictures {
    dir: PathBuf,
    x: i64,
    y: i64,
    width: i64,
    height: i64,
    floors: Vec<i64>,
}

/// Reads `map.txt`: `x y width height` on the first line, the floors on the second.
pub fn parse_index(text: &str) -> anyhow::Result<(i64, i64, i64, i64, Vec<i64>)> {
    let mut lines = text.lines();
    let numbers = |line: Option<&str>| -> anyhow::Result<Vec<i64>> {
        line.unwrap_or_default()
            .split_whitespace()
            .map(|n| {
                n.parse::<i64>()
                    .context("map.txt holds something that is not a number")
            })
            .collect()
    };
    let head = numbers(lines.next())?;
    let &[x, y, width, height] = head.as_slice() else {
        bail!("map.txt must start with: x y width height");
    };
    if width <= 0 || height <= 0 {
        bail!("map.txt has an empty picture size");
    }
    let floors = numbers(lines.next())?;
    if floors.iter().any(|z| !(0..=15).contains(z)) {
        bail!("map.txt lists a floor outside 0 to 15");
    }
    Ok((x, y, width, height, floors))
}

impl MapPictures {
    pub fn load(dir: &Path) -> anyhow::Result<Self> {
        let index = dir.join("map.txt");
        let text = std::fs::read_to_string(&index)
            .with_context(|| format!("read {} (run tfs-map-render first)", index.display()))?;
        let (x, y, width, height, floors) = parse_index(&text)?;
        Ok(Self {
            dir: dir.to_path_buf(),
            x,
            y,
            width,
            height,
            floors,
        })
    }

    pub fn floor_count(&self) -> usize {
        self.floors.len()
    }

    /// The picture for `floor`, if one was rendered.
    pub fn backdrop(&self, floor: i64) -> Option<Backdrop> {
        self.floors.contains(&floor).then(|| Backdrop {
            href: format!("/map/{floor}"),
            x: self.x,
            y: self.y,
            width: self.width,
            height: self.height,
        })
    }

    fn file(&self, floor: i64) -> Option<PathBuf> {
        self.floors
            .contains(&floor)
            .then(|| self.dir.join(format!("floor-{floor}.png")))
    }
}

/// `GET /map/{floor}`: the floor's PNG. Only floors listed in `map.txt` are served, so
/// the path never comes from the request.
pub async fn floor_png(State(state): State<AppState>, UrlPath(floor): UrlPath<i64>) -> Response {
    let pictures: Option<Arc<MapPictures>> = state.map_pictures;
    let Some(path) = pictures.and_then(|p| p.file(floor)) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    match tokio::fs::read(&path).await {
        Ok(bytes) => (
            [
                (header::CONTENT_TYPE, "image/png"),
                (header::CACHE_CONTROL, "private, max-age=3600"),
            ],
            bytes,
        )
            .into_response(),
        Err(e) => {
            tracing::warn!(path = %path.display(), error = %e, "map picture could not be read");
            StatusCode::NOT_FOUND.into_response()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_index_gives_the_corner_the_size_and_the_floors() {
        let (x, y, w, h, floors) = parse_index("31872 31488 1536 1536\n0 7 8\n").expect("index");
        assert_eq!((x, y, w, h), (31_872, 31_488, 1_536, 1_536));
        assert_eq!(floors, vec![0, 7, 8]);
        assert!(parse_index("1 2 3").is_err());
        assert!(parse_index("1 2 0 4\n7").is_err());
        assert!(parse_index("1 2 3 4\n16").is_err());
        assert!(parse_index("1 2 3 four\n7").is_err());
    }

    #[test]
    fn only_rendered_floors_have_a_picture() {
        let pictures = MapPictures {
            dir: PathBuf::from("/srv/maps"),
            x: 100,
            y: 200,
            width: 30,
            height: 40,
            floors: vec![7],
        };
        let b = pictures.backdrop(7).expect("floor 7");
        assert_eq!(
            (b.href.as_str(), b.x, b.y, b.width, b.height),
            ("/map/7", 100, 200, 30, 40)
        );
        assert!(pictures.backdrop(8).is_none());
        assert_eq!(
            pictures.file(7),
            Some(PathBuf::from("/srv/maps/floor-7.png"))
        );
        assert!(pictures.file(8).is_none());
    }
}
