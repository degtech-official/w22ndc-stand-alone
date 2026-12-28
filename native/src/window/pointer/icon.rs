//! In relative mode draw the actual hit-test position above every game layer.
//! The tip stays at the hotspot, including at the right and bottom edges.
use egui::{Color32, Context, CursorIcon, Id, LayerId, Mesh, Order, Shape, vec2};

pub(super) fn paint(ctx: &Context) {
    let Some(tip) = ctx.input(|i| i.pointer.latest_pos()) else {
        return;
    };
    let icon = ctx.output(|o| o.cursor_icon);
    if icon == CursorIcon::None {
        return;
    }
    ctx.set_cursor_icon(CursorIcon::None);
    let bounds = ctx.content_rect();
    let p = ctx.layer_painter(LayerId::new(Order::Debug, Id::unique("battle-pointer")));
    let dark = Color32::from_rgb(10, 17, 20);
    let white = Color32::from_rgb(246, 250, 251);
    let cyan = Color32::from_rgb(91, 220, 248);
    match icon {
        CursorIcon::Crosshair => {
            for (width, color) in [(3.9, dark), (1.6, white)] {
                p.circle_stroke(tip, 6., (width, color));
                for d in [vec2(1., 0.), vec2(0., 1.), vec2(-1., 0.), vec2(0., -1.)] {
                    p.line_segment([tip + d * 4., tip + d * 11.], (width, color));
                }
            }
            p.circle_filled(tip, 1.8, cyan);
        }
        CursorIcon::Grab | CursorIcon::Grabbing => {
            p.circle_filled(tip, 5., dark);
            p.circle_stroke(tip, 5., (1.7, cyan));
            for d in [vec2(1., 0.), vec2(0., 1.), vec2(-1., 0.), vec2(0., -1.)] {
                p.line_segment([tip + d * 7., tip + d * 11.], (3.5, dark));
                p.line_segment([tip + d * 7., tip + d * 11.], (1.5, white));
            }
        }
        _ => {
            let active = icon == CursorIcon::PointingHand;
            let x = if bounds.right() - tip.x < 14. { -1. } else { 1. };
            let y = if bounds.bottom() - tip.y < 20. { -1. } else { 1. };
            let at = |u: f32, v: f32| tip + vec2(x * u, y * v);
            // One mesh keeps antialiasing off the shared interior edge.
            let (left, notch, right) = (at(1., 18.), at(5., 12.), at(13., 12.));
            let ink = if active { cyan } else { white };
            let mut mesh = Mesh::default();
            for point in [tip, left, notch, right] {
                mesh.colored_vertex(point, ink);
            }
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(0, 2, 3);
            p.add(Shape::mesh(mesh));
            p.add(Shape::closed_line(vec![tip, left, notch, right], (1.6, dark)));
            if active {
                p.circle_filled(at(10., 17.), 3., dark);
                p.circle_filled(at(10., 17.), 1.8, cyan);
            }
        }
    }
}
