//! The plateau is immutable. A row of visible 16×16-cell tiles is a single
//! indexed span; the CPU never rebuilds or copies the mesh while panning.
use super::camera::Camera;
use crate::adaptive::Path;
use std::ops::Range;
use w22_protocol::terrain::{SIDE, STEP};

const TILE: usize = 16;
const ROW: usize = (SIDE - 1) / TILE;
const STRIDE: u32 = 6 * (TILE * TILE) as u32;
const _: () = assert!((SIDE - 1).is_multiple_of(TILE));

pub(super) fn indices(out: &mut Vec<u32>) {
    out.reserve(6 * (SIDE - 1) * (SIDE - 1));
    for y in 0..ROW {
        for x in 0..ROW {
            for j in y * TILE..(y + 1) * TILE {
                for i in x * TILE..(x + 1) * TILE {
                    let a = (j * SIDE + i) as u32;
                    let b = a + SIDE as u32;
                    out.extend([a, b, a + 1, a + 1, b, b + 1])
                }
            }
        }
    }
}

pub(super) fn spans(cam: &Camera, path: Path, out: &mut Vec<Range<u32>>) {
    out.clear();
    let side = (STEP * TILE as i64) as f32;
    let tile = |v: f32| ((v / side + ROW as f32 * 0.5).floor() as i32).clamp(0, ROW as i32 - 1) as usize;
    let x = cam.at.x as f32;
    let y = cam.at.y as f32;
    let w = cam.width() * 0.5 + STEP as f32;
    // The full height range is conservative even at extreme seed elevations.
    let z = cam.map.ground(cam.at) as f32;
    let h = cam.span * 0.5;
    let min_y = (cam.sin * (i16::MIN as f32 - z) - h) / cam.cos - STEP as f32;
    let max_y = (cam.sin * (i16::MAX as f32 - z) + h) / cam.cos + STEP as f32;
    let (a, b) = (tile(x - w), tile(x + w) + 1);
    let (start, end) = (tile(y + min_y), tile(y + max_y) + 1);
    let index = |i: usize, j: usize| (j * ROW + i) as u32 * STRIDE;
    // When the CPU is saturated use one wider draw instead of many small
    // calls. A fast GPU can clip the excess vertices without rasterizing them.
    if a == 0 && b == ROW || path == Path::Graphics {
        out.push(index(a, start)..index(b, end - 1))
    } else {
        for j in start..end {
            out.push(index(a, j)..index(b, j))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use w22_protocol::{math::pt, terrain::Map};
    #[test]
    fn no_visible_cell_is_omitted_at_any_zoom() {
        let map = Arc::new(Map::new(482731));
        let mut cam = Camera::new(map, pt(0, 0));
        let mut ranges = vec![];
        let mut triangles = vec![];
        indices(&mut triangles);
        assert_eq!(triangles.len(), (SIDE - 1) * (SIDE - 1) * 6);
        for (x, y, span) in [
            (0, 0, 35000.),
            (-379000, 358000, 115000.),
            (2500, 0, 217000.),
            (0, 0, 814000.),
        ] {
            cam.resize(
                egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1800., 917.)),
                2,
            );
            cam.set(pt(x, y), span);
            for mode in [Path::Graphics, Path::Processor] {
                spans(&cam, mode, &mut ranges);
                if span < 40000. && mode == Path::Processor {
                    assert!(ranges.iter().map(|r| r.len()).sum::<usize>() < triangles.len() / 10)
                }
                for j in 0..SIDE - 1 {
                    for i in 0..SIDE - 1 {
                        let p = pt((i as i64 - 128) * STEP, (j as i64 - 128) * STEP);
                        if !cam.area.contains(cam.project(p, 0)) {
                            continue;
                        }
                        let k = ((j / TILE * ROW + i / TILE) as u32) * STRIDE
                            + ((j % TILE) * TILE + i % TILE) as u32 * 6;
                        assert!(ranges.iter().any(|r| r.contains(&k)));
                        assert_eq!(triangles[k as usize], (j * SIDE + i) as u32)
                    }
                }
            }
        }
    }
}
