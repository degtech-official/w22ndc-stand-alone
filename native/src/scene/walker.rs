//! Curved hollow links with a common pin axis. Baked once per detail level.
use super::{Asset, Vec3, Vertex};
use std::f32::consts::TAU;

pub const THIGH: f32 = 0.191;
pub const SHIN: f32 = 0.332;
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Segment {
    Thigh,
    Shin,
    Foot,
}

struct Finish(Vec3, [u8; 4]);
const ALLOY: Finish = Finish(Vec3::new(0.52, 0.565, 0.598), [183, 102, 0, 0]);
const SOCKET: Finish = Finish(Vec3::new(0.071, 0.084, 0.098), [154, 91, 0, 0]);
const RUBBER: Finish = Finish(Vec3::new(0.026, 0.029, 0.037), [18, 181, 0, 0]);
const PAINT: Finish = Finish(Vec3::splat(0.81), [96, 81, 0, 255]);

struct Builder {
    asset: Asset,
    detail: bool,
}
impl Builder {
    fn strip(&mut self, segments: u32, rows: u32, finish: Finish, st: impl Fn(f32, f32) -> (Vec3, Vec3)) {
        let start = self.asset.vertices.len() as u32;
        for i in 0..=rows {
            for j in 0..segments {
                let (p, n) = st(i as f32 / rows as f32, TAU * j as f32 / segments as f32);
                self.asset
                    .vertices
                    .push(Vertex::new(p, n.normalize_or(Vec3::Z), finish.0, finish.1));
                if i == 0 {
                    continue;
                }
                let prev = start + (i - 1) * segments;
                let a = prev + j;
                let b = prev + (j + 1) % segments;
                self.asset
                    .triangles
                    .extend([a, b, a + segments, b, b + segments, a + segments]);
            }
        }
    }
    fn rib(&mut self, len: f32, bow: f32, width: f32, lateral: f32, taper: f32, finish: Finish) {
        let n = if self.detail { 10 } else { 5 };
        self.strip(n, if self.detail { 13 } else { 3 }, finish, |u, angle| {
            let (s, c) = angle.sin_cos();
            let arc = 4. * u * (1. - u);
            let slope = 4. - 8. * u;
            let r = width * (1.16 - 0.39 * arc - taper * u);
            let dr = width * (-0.39 * slope - taper);
            let pos = Vec3::new(len * u, bow * arc + c * r, s * r * lateral);
            let normal = Vec3::new(-(bow * slope * c + dr) / len, c, s / lateral);
            (pos, normal)
        })
    }
    // Turn the bearing around the local Z axis. Each stop describes radius and depth.
    fn turn(&mut self, x: f32, profile: &[(f32, f32)], finish: Finish) {
        for w in profile.windows(2) {
            let (r, z) = w[0];
            let dr = w[1].0 - r;
            let dz = w[1].1 - z;
            self.strip(
                if self.detail { 20 } else { 6 },
                1,
                Finish(finish.0, finish.1),
                |u, angle| {
                    let (s, c) = angle.sin_cos();
                    let a = r + dr * u;
                    (
                        Vec3::new(x + a * c, a * s, z + dz * u),
                        Vec3::new(c * dz, s * dz, -dr),
                    )
                },
            )
        }
    }
    fn bearing(&mut self, x: f32, r: f32, h: f32) {
        if !self.detail {
            self.turn(x, &[(0., -h), (r, -h), (r, h), (0., h)], SOCKET);
            return;
        }
        self.turn(
            x,
            &[
                (r * 0.55, -h),
                (r * 0.88, -h),
                (r, -h * 0.83),
                (r, h * 0.83),
                (r * 0.88, h),
                (r * 0.55, h),
            ],
            ALLOY,
        );
        self.turn(
            x,
            &[
                (0., -h * 1.03),
                (r * 0.63, -h * 1.03),
                (r * 0.66, -h * 0.94),
                (r * 0.66, h * 0.94),
                (r * 0.63, h * 1.03),
                (0., h * 1.03),
            ],
            SOCKET,
        );
        self.turn(
            x,
            &[
                (0., -h * 1.1),
                (r * 0.4, -h * 1.1),
                (r * 0.45, -h),
                (r * 0.45, h),
                (r * 0.4, h * 1.1),
                (0., h * 1.1),
            ],
            PAINT,
        );
    }
}
pub fn mesh(segment: Segment, detail: bool) -> Asset {
    let mut b = Builder {
        asset: Asset::blank(),
        detail,
    };
    match segment {
        Segment::Thigh => {
            b.rib(THIGH, 0.025, 0.015, 1.18, 0.1, ALLOY);
            b.rib(THIGH, -0.020, 0.011, 1.27, 0.16, SOCKET);
            b.bearing(0., 0.042, 0.033);
            b.bearing(THIGH, 0.034, 0.029);
        }
        Segment::Shin => {
            b.rib(SHIN, 0.028, 0.015, 1.18, 0.31, ALLOY);
            b.rib(
                SHIN,
                -0.013,
                0.010,
                1.15,
                0.25,
                if detail { PAINT } else { SOCKET },
            );
            b.bearing(SHIN, 0.018, 0.017);
        }
        Segment::Foot => {
            // The tread ends 26 mm below the pivot after its Y-up rotation.
            b.turn(
                0.,
                &[
                    (0., -0.026),
                    (0.023, -0.026),
                    (0.031, -0.022),
                    (0.029, -0.015),
                    (0., -0.014),
                ],
                RUBBER,
            );
            b.turn(
                0.,
                &[(0.026, -0.015), (0.025, -0.011), (0.011, 0.), (0., 0.)],
                ALLOY,
            );
        }
    }
    b.asset.single("Link")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn detail_preserves_anchors_and_finite_normals() {
        for piece in [Segment::Thigh, Segment::Shin, Segment::Foot] {
            let lo = mesh(piece, false);
            let hi = mesh(piece, true);
            assert!(lo.vertices.len() < hi.vertices.len());
            for v in lo.vertices.iter().chain(hi.vertices.iter()) {
                assert!(Vec3::from(v.position).is_finite());
                assert!(Vec3::from(v.normal).is_normalized());
            }
        }
    }
}
