//! Native cursors in a free window and the locked AppKit cursor share the
//! same pixels and hotspot. Keep the operating system's cursor for text.
use crate::ui::skin::{AMBER, BLUE, DARK, RED, WHITE};
use egui::{
    Color32, ColorImage, Context, CursorIcon, CustomCursorImage, Id, LayerId, Order, Rect, TextureHandle,
    TextureOptions, pos2, vec2,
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
    let step = SIDE / (n * 4) as f32;
    for y in 0..n {
        for x in 0..n {
            let mut rgb = [0u32; 3];
            let mut hits = 0u32;
            for dy in 0..4 {
                for dx in 0..4 {
                    let u = (x * 4 + dx) as f32 + 0.5;
                    let v = (y * 4 + dy) as f32 + 0.5;
                    if let Some(ink) = color(mark, u * step, v * step) {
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

fn color(mark: Mark, x: f32, y: f32) -> Option<Color32> {
    if matches!(mark, Arrow | Select) {
        // A slotted steel head with a separate grip. The groove marks actions.
        let inside = |outline: &[(f32, f32)]| {
            let mut result = false;
            let mut last = *outline.last().unwrap();
            for &next in outline {
                if (next.1 > y) != (last.1 > y)
                    && x < (last.0 - next.0) * (y - next.1) / (last.1 - next.1) + next.0
                {
                    result = !result;
                }
                last = next;
            }
            result
        };
        if !inside(&[
            (0.5, 0.5),
            (2.6, 0.5),
            (22., 16.6),
            (22., 18.),
            (14., 18.),
            (17.7, 24.9),
            (11.3, 28.2),
            (7.2, 20.2),
            (1.6, 25.1),
            (0.5, 25.1),
        ]) {
            return None;
        }
        let active = mark == Select;
        let ink = if inside(&[
            (2.15, 2.4),
            (19., 16.35),
            (10.65, 16.35),
            (7.3, 18.05),
            (2.15, 22.4),
        ]) {
            if inside(&[(4.3, 8.5), (11.4, 14.45), (8.95, 14.45), (4.3, 16.9)]) {
                if active || !inside(&[(5.5, 11.6), (8.4, 14.), (5.5, 15.)]) {
                    DARK
                } else {
                    BLUE
                }
            } else if active {
                BLUE
            } else {
                WHITE
            }
        } else if inside(&[(8.55, 19.1), (11.73, 17.57), (15.52, 24.24), (12.04, 26.01)]) {
            if active && y + x * 0.55 > 28.35 && y + x * 0.55 < 29.55 {
                DARK
            } else if active {
                WHITE
            } else {
                BLUE
            }
        } else {
            DARK
        };
        return Some(ink);
    }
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
