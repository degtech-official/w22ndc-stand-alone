//! A sealed, unpowered pre-war lift. The two leaves meet above the shaft.
//! The collision volume and all major dimensions come from the map.
use super::{Key, camera::Camera, gpu::Gpu, motion};
use crate::profile::Quality;
use glam::{Mat4, Vec3, vec3};
use w22_protocol::math::Block;

pub(super) fn draw(g: &mut Gpu, cam: &Camera, b: &Block, q: Quality) {
    let at = cam.world(b.at, 0.);
    let root = Mat4::from_translation(at)
        * Mat4::from_rotation_y(if b.d > b.w {
            std::f32::consts::FRAC_PI_2
        } else {
            0.
        })
        * Mat4::from_scale(vec3(
            b.w.max(b.d) as f32 / 9000.,
            b.h as f32 / 5200.,
            b.d.min(b.w) as f32 / 6000.,
        ));
    let floor = root * Mat4::from_translation(Vec3::Y * 0.045);
    motion::contact(g, floor, 12.5, 9.1, 0.87);
    if q.shadows == 0 {
        motion::footprint(
            g,
            Mat4::from_translation(at + Vec3::Y * 0.056),
            b.w as f32 * 0.00103,
            b.d as f32 * 0.00103,
            4.9,
            0.5,
        );
    }
    let concrete = vec3(0.173, 0.185, 0.162);
    let rim = vec3(0.246, 0.261, 0.238);
    let shutter = vec3(0.095, 0.148, 0.152);
    let rail = vec3(0.163, 0.201, 0.2);
    let shadow = vec3(0.021, 0.031, 0.034);
    let warning = vec3(0.90, 0.395, 0.041);
    let detail = cam.scale * 18000. > 95. && q.materials > 0;
    let mut block = |p: Vec3, size: Vec3, color: Vec3, angle: f32| {
        let model = root * Mat4::from_translation(p) * Mat4::from_rotation_y(angle) * Mat4::from_scale(size);
        let material = if color == concrete || color == rim {
            9.
        } else {
            10.
        };
        g.draw(&Key::Cube, model, color, material, 1.);
    };
    block(vec3(0., -0.83, 0.), vec3(18., 5.2, 12.), concrete, 0.);
    block(vec3(0., 2.45, 0.), vec3(16.65, 1.53, 10.77), shadow, 0.);
    for sign in [-1., 1.] {
        block(vec3(0., 2.81, sign * 5.16), vec3(16.51, 2.14, 1.15), concrete, 0.);
        block(vec3(0., 3.98, sign * 5.16), vec3(16.75, 0.24, 1.25), rim, 0.);
        for x in [-7.3, -3.76, 0., 3.76, 7.3] {
            block(vec3(x, 1.45, sign * 5.67), vec3(0.71, 4.54, 0.64), rim, 0.);
        }
        // Opposed leaves, crash barriers, winch rooms, and a lock on the centre seam.
        let x = sign * 3.18;
        block(vec3(x, 3.49, 0.), vec3(6.08, 0.72, 8.67), shutter, 0.);
        for z in [-3.61, -1.82, 1.82, 3.61] {
            block(vec3(x, 3.91, z), vec3(5.89, 0.15, 0.18), rail, 0.);
        }
        block(vec3(0.44 * sign, 3.94, 0.), vec3(0.56, 0.24, 8.34), shadow, 0.);
        block(vec3(7.46 * sign, 3.21, 0.), vec3(2.56, 3.32, 9.08), concrete, 0.);
        block(vec3(7.46 * sign, 4.94, 0.), vec3(2.74, 0.19, 9.31), rim, 0.);
        block(vec3(7.46 * sign, 5.06, 0.), vec3(1.69, 0.11, 6.72), shadow, 0.);
        if detail {
            for i in -8..=8 {
                block(
                    vec3(7.46 * sign, 5.15, i as f32 * 0.37),
                    vec3(1.5, 0.1, 0.17),
                    rail,
                    0.,
                );
            }
            for i in -5..=5 {
                block(
                    vec3(0.44 * sign, 4.076, i as f32 * 0.70),
                    vec3(0.56, 0.027, 0.30),
                    warning,
                    sign * 0.54,
                );
            }
        }
        if detail {
            // Access covers, recessed rails and a narrow cable gutter.
            block(vec3(0., 4.11, sign * 5.16), vec3(11.45, 0.053, 0.37), shadow, 0.);
            for z in [-1., 1.] {
                block(
                    vec3(sign * 7.46, 5.08, z * 3.94),
                    vec3(1.48, 0.15, 0.73),
                    rail,
                    0.,
                );
                block(
                    vec3(sign * 7.46, 5.17, z * 3.94),
                    vec3(0.67, 0.054, 0.09),
                    shadow,
                    0.,
                );
                block(
                    vec3(sign * 5.99, 4.0, z * 2.35),
                    vec3(0.21, 0.30, 3.98),
                    shadow,
                    0.,
                );
                block(
                    vec3(sign * 5.99, 4.2, z * 2.35),
                    vec3(0.098, 0.128, 3.95),
                    rail,
                    0.,
                );
                block(
                    vec3(sign * 4.55, 3.88, z * 2.63),
                    vec3(1.7, 0.076, 0.87),
                    shadow,
                    0.,
                );
                block(
                    vec3(sign * 4.55, 3.95, z * 2.63),
                    vec3(1.49, 0.115, 0.731),
                    rail,
                    0.,
                );
                for x in [2.4, 4.3] {
                    block(vec3(sign * x, 4.19, z * 5.16), vec3(0.165, 0.102, 0.63), rail, 0.);
                }
            }
            // Inlaid paint points at the locked centre, not an open gate.
            for x in [3.53, 4.24] {
                for z in [-1., 1.] {
                    block(
                        vec3(sign * x, 3.865, z * 0.49),
                        vec3(0.238, 0.024, 1.19),
                        rim,
                        sign * z * 0.57,
                    );
                }
            }
        }
        for z in [-2.74, 0., 2.74] {
            if sign > 0. {
                block(vec3(0., 4.16, z), vec3(2.74, 0.26, 0.47), rail, 0.);
            }
            block(vec3(1.41 * sign, 4.02, z), vec3(0.59, 0.49, 0.84), shadow, 0.);
            block(vec3(1.41 * sign, 4.30, z), vec3(0.42, 0.085, 0.21), warning, 0.);
        }
    }
}
