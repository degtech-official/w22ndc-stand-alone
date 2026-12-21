//! Roof equipment for the command centre. Dimensions are in model space.
//! Both sources have the same stepped roof, bearing and mast. Append to
//! the existing buffers on load so all panels share one static draw.
use super::{
    Asset, Vec3,
    machined::{ALLOY, Builder, Finish, PAINT, RUBBER, SOCKET},
};
use glam::Mat3;
use std::f32::consts::TAU;

const CASE: Finish = Finish(Vec3::new(0.231, 0.25, 0.285), [148, 112, 0, 0]);
const LIP: Finish = Finish(Vec3::new(0.393, 0.409, 0.429), [180, 95, 0, 0]);
const COIL: Finish = Finish(Vec3::new(0.60, 0.278, 0.08), [169, 102, 0, 0]);
const FACE: Finish = Finish(Vec3::new(0.039, 0.078, 0.14), [185, 56, 0, 0]);
const HONEY: Finish = Finish(Vec3::new(0.94, 0.386, 0.021), [95, 82, 116, 0]);
const STRIP: Finish = Finish(Vec3::ONE, [51, 53, 162, 255]);

fn rotate(m: &mut Builder, angle: f32, build: impl FnOnce(&mut Builder)) {
    let first = m.asset.vertices.len();
    build(m);
    let matrix = Mat3::from_rotation_y(angle);
    for v in &mut m.asset.vertices[first..] {
        v.position = (matrix * Vec3::from(v.position)).into();
        v.normal = (matrix * Vec3::from(v.normal)).into();
    }
}

fn rim(m: &mut Builder, radius: f32, bottom: f32, width: f32, h: f32, finish: Finish) {
    let inner = radius - width;
    let bevel = (width * 0.31).min(h * 0.49);
    for pair in [
        (radius, bottom),
        (radius, bottom + h - bevel),
        (radius - bevel, bottom + h),
        (inner, bottom + h),
        (inner, bottom),
    ]
    .windows(2)
    {
        let ((r, y), (r1, y1)) = (pair[0], pair[1]);
        m.strip(if m.detail { 96 } else { 48 }, 1, finish, |u, angle| {
            let (s, c) = angle.sin_cos();
            let at = Vec3::new(s, 0., c);
            (
                at * (r + u * (r1 - r)) + Vec3::Y * (y + u * (y1 - y)),
                at * (y1 - y) + Vec3::Y * (r - r1),
            )
        });
    }
}

fn outer(m: &mut Builder, i: i32) {
    let v = Vec3::new;
    m.panel(v(0., 2.433, 2.369), v(1.054, 0.091, 0.486), SOCKET);
    match i % 3 {
        0 => {
            m.panel(v(0., 2.496, 2.369), v(0.968, 0.065, 0.43), RUBBER);
            for j in -3..=3 {
                m.panel(v(j as f32 * 0.126, 2.552, 2.369), v(0.059, 0.092, 0.389), CASE);
            }
            for side in [-1., 1.] {
                m.panel(v(side * 0.49, 2.56, 2.369), v(0.069, 0.165, 0.46), LIP);
                m.panel(v(side * 0.49, 2.652, 2.484), v(0.059, 0.03, 0.143), HONEY);
            }
        }
        1 => {
            m.panel(v(0., 2.505, 2.369), v(0.982, 0.112, 0.43), CASE);
            m.panel(v(-0.15, 2.573, 2.369), v(0.527, 0.036, 0.27), SOCKET);
            for j in -1..=1 {
                m.panel(
                    v(-0.15, 2.6, 2.369 + j as f32 * 0.081),
                    v(0.45, 0.043, 0.038),
                    COIL,
                );
            }
            m.panel(v(0.3, 2.585, 2.369), v(0.224, 0.089, 0.36), LIP);
            if m.detail {
                for j in [-1., 1.] {
                    m.panel(v(0.3, 2.641, 2.369 + j * 0.086), v(0.117, 0.032, 0.043), RUBBER);
                }
            }
        }
        _ => {
            m.panel(v(0., 2.519, 2.369), v(1., 0.152, 0.445), LIP);
            m.panel(v(0., 2.605, 2.399), v(0.937, 0.051, 0.282), PAINT);
            m.panel(v(0., 2.524, 2.596), v(0.683, 0.061, 0.028), STRIP);
            if m.detail {
                for x in [-0.411, 0.411] {
                    m.panel(v(x, 2.643, 2.4), v(0.049, 0.033, 0.2), SOCKET);
                }
            }
        }
    }
}

fn roof(m: &mut Builder) {
    let v = Vec3::new;
    rim(m, 2.701, 2.377, 0.043, 0.089, SOCKET);
    rim(m, 2.094, 2.407, 0.081, 0.135, COIL);
    rim(m, 1.399, 2.576, 0.067, 0.139, SOCKET);
    for i in 0..12 {
        rotate(m, (i as f32 + 0.5) * TAU / 12., |m| outer(m, i));
    }
    for i in 0..8 {
        rotate(m, i as f32 * TAU / 8., |m| {
            let outer = if i % 2 == 0 { PAINT } else { CASE };
            m.panel(v(0., 2.606, 1.667), v(0.991, 0.098, 0.441), SOCKET);
            m.panel(v(0., 2.674, 1.667), v(0.867, 0.079, 0.404), outer);
            m.panel(v(0., 2.724, 1.783), v(0.611, 0.044, 0.061), RUBBER);
            m.panel(v(0., 2.745, 1.782), v(0.505, 0.022, 0.041), STRIP);
            if m.detail {
                for x in [-0.384, 0.384] {
                    m.panel(v(x, 2.725, 1.644), v(0.044, 0.062, 0.292), ALLOY);
                }
                m.panel(v(0., 2.725, 1.593), v(0.371, 0.034, 0.096), CASE);
            }
        });
    }
    rim(m, 1.216, 2.731, 0.081, 0.083, CASE);
    rim(m, 0.982, 2.737, 0.062, 0.138, COIL);
    if m.detail {
        for i in 0..16 {
            rotate(m, i as f32 * TAU / 16., |m| {
                m.panel(v(0., 2.802, 1.085), v(0.132, 0.094, 0.186), SOCKET);
                m.panel(v(0., 2.855, 1.085), v(0.08, 0.031, 0.135), LIP);
            });
        }
    }
    m.section("Cooling galleries");
}

// The two antenna faces share the rotation of the existing mast. Each is
// braced to the collar and both existing end posts, leaving the tip clear.
fn receiver(m: &mut Builder) {
    let v = Vec3::new;
    for angle in [0., TAU * 0.5] {
        rotate(m, angle, |m| {
            m.panel(v(0., 4.755, 0.462), v(3.094, 0.81, 0.152), SOCKET);
            for x in [-1., 1.] {
                m.strut(v(0., 3.947, 0.055), v(x, 4.437, 0.45), 0.073, CASE);
                m.strut(v(x, 4.659, 0.025), v(x, 4.907, 0.409), 0.052, ALLOY);
                m.panel(v(x * 1.478, 4.76, 0.491), v(0.134, 0.832, 0.212), LIP);
                m.panel(v(x * 1.478, 4.833, 0.607), v(0.092, 0.357, 0.053), HONEY);
            }
            for j in -2..=2 {
                let x = j as f32 * 0.549;
                m.panel(v(x, 4.764, 0.578), v(0.524, 0.708, 0.103), FACE);
                m.panel(v(x, 4.77, 0.648), v(0.461, 0.036, 0.043), STRIP);
                if m.detail {
                    for dy in [-0.198, 0.198] {
                        for i in -1..=1 {
                            m.panel(
                                v(x + i as f32 * 0.142, 4.763 + dy, 0.637),
                                v(0.089, 0.189, 0.026),
                                CASE,
                            );
                        }
                    }
                    m.panel(v(x, 5.234, 0.469), v(0.452, 0.03, 0.181), PAINT);
                }
            }
            m.panel(v(0., 5.161, 0.493), v(2.824, 0.12, 0.341), CASE);
            m.panel(v(0., 5.137, 0.655), v(2.5, 0.05, 0.046), ALLOY);
        });
    }
    m.section("Array");
}

pub(super) fn equip(asset: Asset, detail: bool) -> Asset {
    let mut m = Builder { asset, detail };
    roof(&mut m);
    receiver(&mut m);
    m.asset
}
