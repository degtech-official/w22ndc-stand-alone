//! Native cursors in a free window and the locked AppKit cursor share the
//! same pixels and hotspot. Keep the operating system's cursor for text.
use crate::ui::skin::{AMBER, BLUE, DARK, RED, WHITE};
use egui::{
    Color32, ColorImage, Context, CursorIcon, CustomCursorImage, Id, LayerId, Order, Pos2, Rect,
    TextureHandle, TextureOptions, pos2, vec2,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mark {
    Arrow,
    Select,
    Aim,
    Attack,
    Pan,
}
use Mark::*;

#[derive(Default)]
pub(super) struct Icons([Option<Sprite>; 5]);

struct Sprite {
    image: CustomCursorImage,
    texture: Option<TextureHandle>,
}

const SIDE: f32 = 29.;
impl Icons {
    pub(super) fn paint(&mut self, ctx: &Context, relative: bool, hostile: bool) {
        let Some(tip) = ctx.input(|i| i.pointer.latest_pos()) else {
            return;
        };
        let mark = match ctx.output(|o| o.cursor_icon) {
            CursorIcon::None => return,
            CursorIcon::PointingHand => Select,
            CursorIcon::Crosshair if hostile => Attack,
            CursorIcon::Crosshair => Aim,
            CursorIcon::Grab | CursorIcon::Grabbing => Pan,
            CursorIcon::Default => Arrow,
            _ if relative => Arrow,
            _ => return,
        };
        // NSCursor takes a size in points. Windows and the screen texture
        // take physical pixels. Rasterize only when the scale changes.
        let ppp = ctx.pixels_per_point();
        let scale = if cfg!(target_os = "macos") && !relative {
            1.
        } else {
            ppp
        };
        let side = (SIDE * scale.clamp(1., 4.)).round() as u16;
        let slot = &mut self.0[mark as usize];
        if slot.as_ref().is_none_or(|s| s.image.size[0] != side) {
            *slot = Some(Sprite {
                image: raster(mark, side),
                texture: None,
            });
        }
        let sprite = slot.as_mut().unwrap();
        let bitmap = &sprite.image;
        if !relative {
            ctx.set_cursor_image(Some(bitmap.clone()));
            return;
        }
        ctx.set_cursor_image(None);
        ctx.set_cursor_icon(CursorIcon::None);
        let texture = sprite.texture.get_or_insert_with(|| {
            ctx.load_texture(
                "W22NDC pointer",
                ColorImage::from_rgba_unmultiplied([side as usize; 2], &bitmap.rgba),
                TextureOptions::NEAREST,
            )
        });
        let size = side as f32 / ppp;
        let [x, y] = bitmap.hotspot;
        let mut origin = tip - vec2(x as f32, y as f32) / ppp;
        let mut uv = Rect::from_min_max(pos2(0., 0.), pos2(1., 1.));
        if matches!(mark, Arrow | Select) {
            let bounds = ctx.content_rect();
            for axis in 0..2 {
                if bounds.max[axis] - tip[axis] < size * 0.52 {
                    origin[axis] = tip[axis] - (f32::from(side - bitmap.hotspot[axis] - 1) / ppp);
                    std::mem::swap(&mut uv.min[axis], &mut uv.max[axis]);
                }
            }
        }
        let at = pos2((origin.x * ppp).round() / ppp, (origin.y * ppp).round() / ppp);
        let layer = LayerId::new(Order::Debug, Id::unique("battle-pointer"));
        ctx.layer_painter(layer).image(
            texture.id(),
            Rect::from_min_size(at, vec2(size, size)),
            uv,
            Color32::WHITE,
        );
    }
}

// Coverage samples are averaged in straight RGBA for native cursor APIs.
fn raster(mark: Mark, side: u16) -> CustomCursorImage {
    let n = usize::from(side);
    let mut rgba = Vec::with_capacity(n * n * 4);
    let px = SIDE / n as f32;
    let step = px / 4.;
    for y in 0..n {
        for x in 0..n {
            if matches!(mark, Arrow | Select) {
                let p = pos2((x as f32 + 0.5) * px, (y as f32 + 0.5) * px);
                rgba.extend(arrow(p, px, mark == Select));
                continue;
            }
            let mut rgb = [0u32; 3];
            let mut hits = 0u32;
            for dy in 0..4 {
                for dx in 0..4 {
                    let u = (x * 4 + dx) as f32 + 0.5;
                    let v = (y * 4 + dy) as f32 + 0.5;
                    if let Some(ink) = reticle(mark, u * step, v * step) {
                        for (sum, c) in rgb.iter_mut().zip(ink.to_array()) {
                            *sum += u32::from(c);
                        }
                        hits += 1;
                    }
                }
            }
            rgba.extend(rgb.map(|c| (c / hits.max(1)) as u8));
            rgba.push(((hits * 255 + 8) / 16) as u8);
        }
    }
    let h = if matches!(mark, Arrow | Select) {
        (1.75 * side as f32 / SIDE).floor() as u16
    } else {
        side / 2
    };
    CustomCursorImage {
        size: [side; 2],
        hotspot: [h; 2],
        rgba: rgba.into(),
    }
}

// The continuous outline and the solid stem use the same path in both states.
fn arrow(p: Pos2, pixel: f32, select: bool) -> [u8; 4] {
    // Outside both the silhouette and its shadow.
    if p.x > 18. || p.y > 25. {
        return [0; 4];
    }
    const INK: Color32 = Color32::from_rgb(18, 20, 23);
    const PAPER: Color32 = Color32::from_rgb(252, 253, 255);
    let distance = arrow_distance(p);
    let coverage = |edge: f32| (0.5 + (edge - distance) / pixel).clamp(0., 1.);
    const HALF_STROKE: f32 = 0.55;
    let body = coverage(-HALF_STROKE);
    let shape = coverage(HALF_STROKE);
    let mut alpha = shape;
    if shape < 1. && distance < 3.3 {
        let shadow = (1. - arrow_distance(p - vec2(0.25, 0.95)) / 2.3).clamp(0., 1.);
        alpha += (1. - shape) * shadow * shadow * 0.32;
    }
    if alpha == 0. {
        return [0; 4];
    }
    // Straight alpha for the native cursor. The black shadow only adds opacity.
    let (fill, edge) = if select { (PAPER, INK) } else { (INK, PAPER) };
    let channel = |a: u8, b: u8| ((a as f32 * body + b as f32 * (shape - body)) / alpha).round() as u8;
    [
        channel(fill.r(), edge.r()),
        channel(fill.g(), edge.g()),
        channel(fill.b(), edge.b()),
        (alpha * 255.).round() as u8,
    ]
}

// Distance to the nearest edge in logical points, negative inside.
fn arrow_distance(p: Pos2) -> f32 {
    const PATH: [Pos2; 7] = [
        pos2(1.55, 1.60),
        pos2(1.55, 18.55),
        pos2(5.75, 14.43),
        pos2(8.52, 21.10),
        pos2(11.75, 19.76),
        pos2(9.18, 13.55),
        pos2(14.15, 13.55),
    ];
    let mut d = f32::INFINITY;
    let mut inside = false;
    let mut a = PATH[PATH.len() - 1];
    for b in PATH {
        let edge = b - a;
        let at = p - a;
        let t = (at.dot(edge) / edge.length_sq()).clamp(0., 1.);
        d = d.min((at - edge * t).length_sq());
        if (a.y > p.y) != (b.y > p.y) && at.x < edge.x * at.y / edge.y {
            inside = !inside;
        }
        a = b;
    }
    if inside { -d.sqrt() } else { d.sqrt() }
}

fn reticle(mark: Mark, x: f32, y: f32) -> Option<Color32> {
    let (a, b) = ((x - 14.5).abs(), (y - 14.5).abs());
    let (u, v) = (a.max(b), a.min(b));
    let ink = match mark {
        Pan if u <= 2. && v <= 2. => BLUE,
        Pan if u <= 3.3 => DARK,
        Pan if (6.0..=12.7).contains(&u) && (u + v - 11.5).abs() <= 1.3 => WHITE,
        Pan if (4.8..=14.).contains(&u) && (u + v - 11.5).abs() <= 3. => DARK,
        Aim | Attack if u <= 2.2 && v < 0.7 => WHITE,
        Aim | Attack if u <= 3.3 && v < 1.6 => DARK,
        Attack if (4.0..=9.).contains(&u) && v <= 1.55 && u - v >= 4. => AMBER,
        Attack if (3.0..=10.).contains(&u) && v <= 2.7 && u - v >= 2. => DARK,
        Aim | Attack if (8.5..=10.4).contains(&u) && v >= 4.5 => {
            if mark == Aim {
                BLUE
            } else {
                RED
            }
        }
        Aim | Attack if (7.2..=11.7).contains(&u) && v >= 3.2 => DARK,
        _ => return None,
    };
    Some(ink)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_and_software_images_use_the_same_hotspot_and_visible_ink() {
        for side in [29u16, 36, 44, 58, 87] {
            let mut marks = Vec::new();
            for mode in [Arrow, Select, Aim, Attack, Pan] {
                let b = raster(mode, side);
                assert_eq!(b.rgba.len(), usize::from(side).pow(2) * 4);
                let [x, y] = b.hotspot;
                assert_eq!(x, y);
                let index = usize::from(y * side + x) * 4;
                assert!(b.rgba[index + 3] > 160, "hotspot {x} on {side} px");
                assert_eq!(b.rgba[b.rgba.len() - 1], 0);
                assert!(!marks.contains(&b.rgba));
                marks.push(b.rgba);
            }
        }
    }

    #[test]
    fn hovering_reverses_the_solid_arrow_without_moving_an_edge_or_the_click_point() {
        for side in [29u16, 36, 44, 51, 58, 87, 116] {
            let arrow = raster(Arrow, side);
            let hover = raster(Select, side);
            assert_eq!(arrow.hotspot, hover.hotspot);
            assert!(
                arrow
                    .rgba
                    .iter()
                    .skip(3)
                    .step_by(4)
                    .eq(hover.rgba.iter().skip(3).step_by(4))
            );
            let sample = |x: f32, y: f32| {
                let px = |p: f32| (p * f32::from(side) / SIDE) as usize;
                let i = (px(y) * usize::from(side) + px(x)) * 4;
                assert!(arrow.rgba[i + 3] >= 180, "gap at {x},{y} on {side}px");
                (arrow.rgba[i], hover.rgba[i])
            };
            // The head and the stem are solid. Only the rim uses the opposite ink.
            for (x, y) in [(5., 10.), (8., 15.), (9.1, 17.5)] {
                let (dark, bright) = sample(x, y);
                assert!(dark < 60 && bright > 205, "{x},{y} on {side}px");
            }
            let (bright, dark) = sample(1.55, 11.);
            assert!(bright > dark, "edge on {side}px");
        }
    }

    #[test]
    fn the_native_pointer_is_reused_and_respects_text_fields() {
        let ctx = Context::default();
        let mut icons = Icons::default();
        let mut sample = |cursor| {
            let at = pos2(80., 60.);
            let mut out = ctx.run_ui(
                egui::RawInput {
                    events: vec![egui::Event::PointerMoved(at)],
                    ..Default::default()
                },
                |ui| {
                    ui.ctx().set_cursor_icon(cursor);
                    icons.paint(ui.ctx(), false, false);
                },
            );
            out.textures_delta.clear();
            out.platform_output.cursor_image
        };
        let a = sample(CursorIcon::Default).unwrap();
        let b = sample(CursorIcon::Default).unwrap();
        assert!(std::sync::Arc::ptr_eq(&a.rgba, &b.rgba));
        assert!(sample(CursorIcon::Text).is_none());
        assert_ne!(sample(CursorIcon::PointingHand).unwrap().rgba, a.rgba);
    }
}
