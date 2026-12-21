//! Decoration is a function of public ground coordinates. No obstacle or
//! hidden unit is sampled to distribute the fine debris.
use super::{camera::Camera, gpu::Gpu, mesh::Key, motion};
use glam::{Mat4, Quat, Vec3};
use w22_protocol::math::{Block, EDGE, pt};

fn variation(x: i64, z: i64, seed: u64) -> u32 {
    let a = (x as u32).wrapping_mul(0x6643cc5d) ^ (z as u32).wrapping_mul(0xae1c512d);
    let b = a ^ seed as u32 ^ (seed >> 32) as u32;
    let c = (b ^ (b >> 16)).wrapping_mul(0x7feb352d);
    let d = (c ^ (c >> 15)).wrapping_mul(0x846ca68b);
    d ^ (d >> 16)
}

pub(super) fn scree(g: &mut Gpu, cam: &Camera, quality: u8, yard: &Block) {
    let ppm = cam.scale * 1000.;
    let density = ((ppm - 9.) * 0.115).clamp(0., 1.);
    if density < 0.01 {
        return;
    }
    let world = cam.frame();
    let bounds = |axis: fn(&w22_protocol::math::Pos) -> i64| {
        let low = world.iter().map(axis).min().unwrap() - 4400;
        let high = world.iter().map(axis).max().unwrap() + 4400;
        low.max(-EDGE).div_euclid(2470)..=high.min(EDGE).div_euclid(2470)
    };
    let xs = bounds(|p| p.x);
    let zs = bounds(|p| p.y);
    for j in zs {
        for i in xs.clone() {
            let code = variation(i, j, cam.map.seed);
            let budget = match quality {
                0 => 1,
                1 => 3,
                _ => 5,
            };
            if code & 7 >= budget {
                continue;
            }
            let x = i * 2470 + 110 + ((code >> 3) % 2250) as i64;
            let z = j * 2470 + 110 + ((code >> 17) % 2250) as i64;
            if x.abs() >= EDGE - 1250 || z.abs() >= EDGE - 1250 {
                continue;
            }
            let p = pt(x, z);
            let angles = variation(i + 21, j - 3, cam.map.seed);
            let sparse = (angles & 31) as f32 / 31.;
            let s = (0.086 + 0.31 * sparse * sparse) * density;
            let limit = if quality == 0 { 4.0 } else { 1.46 };
            if s * ppm < limit {
                continue;
            }
            // The outermost fragment can extend a little over 40 cm
            // from the cluster centre. Only the player's slab is drawn.
            if yard.contains(p, 450) {
                continue;
            }
            let h = cam.world(p, -7.);
            let mut color = match (angles >> 5) & 15 {
                0 => Vec3::new(0.183, 0.113, 0.069),
                1..=4 => Vec3::new(0.117, 0.112, 0.119),
                _ => Vec3::new(0.043, 0.056, 0.079),
            };
            color *= 0.68 + ((angles >> 10) & 31) as f32 * 0.018;
            let yaw = ((angles >> 19) & 1023) as f32 * 0.00614;
            let scale = Vec3::new(s, s * (0.47 + 0.39 * sparse), s * 0.95);
            let m = Mat4::from_scale_rotation_translation(scale, Quat::from_rotation_y(yaw), h);
            g.draw(&Key::Shale, m, color, 8., 1.);
            if s * ppm > 5. || quality == 0 {
                motion::contact(
                    g,
                    Mat4::from_translation(h + Vec3::Y * 0.019),
                    s * 0.85,
                    s * 0.72,
                    0.52,
                );
            }
        }
    }
}

// Clusters at the base of an observed rock face. The largest pieces
// stay on its inside edge. Loose fragments beyond it are ground detail.
pub(super) fn foot(g: &mut Gpu, cam: &Camera, b: &Block, quality: u8) {
    let ppm = cam.scale * 1000.;
    let density = ((ppm - 8.) * 0.095).clamp(0., 1.);
    if density < 0.028 {
        return;
    }
    let groups = match quality {
        0 => 6,
        1 => 14,
        _ => 21,
    };
    let width = b.w as f32 * 0.001;
    let depth = b.d as f32 * 0.001;
    for i in 0..groups {
        let code = variation(b.at.x + i, b.at.y - i * 31, cam.map.seed);
        let unit = |k: u32| ((code >> k) & 255) as f32 / 255.;
        let yaw = i as f32 * 2.399963 + unit(0) * 0.41;
        let (sn, cs) = yaw.sin_cos();
        let k = 0.754 + unit(8) * 0.534;
        let center =
            b.at.offset((cs * width * k * 1000.) as i64, (sn * depth * k * 1000.) as i64);
        let weight = (1.34 - k).max(0.);
        let size = (0.12 + 0.22 * unit(16) + weight * (0.6 + unit(24) * 1.43)) * density;
        if size * ppm < 2.1 {
            continue;
        }
        let h = cam.world(center, -13.);
        let color = match (code >> 17) & 7 {
            0 | 1 => Vec3::new(0.145, 0.106, 0.079),
            2 | 3 => Vec3::new(0.093, 0.112, 0.163),
            _ => Vec3::new(0.044, 0.063, 0.102),
        } * (0.63 + unit(20) * 0.65);
        let scale = Vec3::new(size, size * (0.38 + 1.26 * weight), size * 0.864);
        g.draw(
            &Key::Shale,
            Mat4::from_scale_rotation_translation(scale, Quat::from_rotation_y(yaw * 1.73), h),
            color,
            8.,
            1.,
        );
        if size * ppm > 6. {
            motion::contact(
                g,
                Mat4::from_translation(h + Vec3::Y * 0.066),
                size * 0.91,
                size * 0.82,
                0.71,
            );
        }
    }
}

// Scuffed, flush pieces of scrap around a pile. They give a sense of
// scale without predicting item types or inventing selectable objects.
pub(super) fn scrap(g: &mut Gpu, cam: &Camera, at: w22_protocol::math::Pos, quality: u8, amount: f32) {
    let ppm = cam.scale * 1000.;
    let density = ((ppm - 13.) * 0.073).clamp(0., 1.);
    if density < 0.05 {
        return;
    }
    let groups = match quality {
        0 => 3,
        1 => 8,
        _ => 13,
    };
    let rotation = (variation(at.x, at.y, cam.map.seed) & 31) as f32 * 0.202;
    for n in 0..groups {
        let code = variation(at.x - 13 * n, at.y + n, cam.map.seed);
        let theta = rotation + n as f32 * 2.4 + (code & 255) as f32 * 0.002;
        let k = ((code >> 8) & 255) as f32 / 255.;
        let p = at.offset(
            (theta.sin() * (1540. + k * 1020.)) as i64,
            (theta.cos() * (1610. + k * 1080.)) as i64,
        );
        let size = (0.097 + 0.227 * (1. - k) + ((code >> 16) & 63) as f32 * 0.0022)
            * density
            * (amount * 0.67 + 0.33);
        if size * ppm < 1.78 {
            continue;
        }
        let color = match (code >> 23) & 7 {
            0 => Vec3::new(0.39, 0.146, 0.039),
            1 | 2 => Vec3::new(0.199, 0.186, 0.167),
            _ => Vec3::new(0.058, 0.078, 0.109),
        };
        let h = cam.world(p, 16.);
        let a = Quat::from_rotation_y((code >> 26) as f32 * 0.136);
        let scale = Vec3::new(size, 0.017 + size * 0.104, size * (0.228 + k * 0.542));
        let m = Mat4::from_scale_rotation_translation(scale, a, h);
        g.draw(&Key::Cube, m, color, 6., 1.);
        if size * ppm > 6. {
            motion::contact(g, Mat4::from_translation(h), size * 0.79, size * 0.63, 0.58);
        }
    }
}
