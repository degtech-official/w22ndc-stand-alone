//! Reusable geometry for the two low loaders and their steering knuckles.
use super::{
    Asset, Vec3,
    machined::{ALLOY, Builder, Finish, PAINT, RUBBER, SOCKET},
};
use std::f32::consts::TAU;
use w22_protocol::{catalog::Part, state::Trailer};

// The first two support pairs belong to the rolling crossmembers,
// the last two to the temporary jacks. X/Z use the load half-extents.
// Heights in metres match both sides of each authored LOD surface.
#[derive(Clone, Copy, serde::Deserialize)]
struct Pair(f32, f32, [[f32; 2]; 3]);
pub fn seats(kind: Part, lod: u8) -> [Vec3; 8] {
    use std::{collections::BTreeMap, sync::LazyLock};
    static TABLE: LazyLock<BTreeMap<String, [Pair; 4]>> = LazyLock::new(|| {
        serde_json::from_slice(include_bytes!("../../../assets/layouts/lift.json"))
            .expect("towing fixture table")
    });
    let frame = Frame::new(kind);
    // Unknown future parts can still be displayed on a flat pallet.
    let pair = TABLE.get(kind.key()).copied().unwrap_or([
        Pair(0.646, 0.6, [[0.; 2]; 3]),
        Pair(-0.646, 0.6, [[0.; 2]; 3]),
        Pair(0.172, 0.6, [[0.; 2]; 3]),
        Pair(-0.172, 0.6, [[0.; 2]; 3]),
    ]);
    std::array::from_fn(|i| {
        let Pair(x, z, height) = pair[i / 2];
        let sign = if i % 2 == 0 { -1. } else { 1. };
        Vec3::new(
            x * frame.half,
            height[lod.min(2) as usize][i % 2],
            z * sign * frame.half_width,
        )
    })
}

const BRASS: Finish = Finish(Vec3::new(0.69, 0.294, 0.076), [185, 99, 0, 0]);
const TYRE: Finish = Finish(Vec3::new(0.06, 0.061, 0.064), [38, 159, 0, 0]);

#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub half: f32,
    pub half_width: f32,
    pub axle: f32,
    pub track: f32,
    pub radius: f32,
}

impl Frame {
    pub fn new(kind: Part) -> Self {
        let (x, z) = Trailer::shape(kind);
        let half = x as f32 * 0.001;
        let half_width = z as f32 * 0.001;
        let radius = (half_width * 0.363).min(half * 0.343).clamp(0.104, 0.306);
        Self {
            half,
            half_width,
            axle: half * 0.646,
            track: half_width - radius * 0.443,
            radius,
        }
    }
    pub fn run_in(self) -> f32 {
        self.half + self.radius * 1.19 - self.axle
    }
    pub fn deck(self) -> f32 {
        self.radius * 2.85
    }
}

/// Wheel axis is local Z. Shoulder grooves are modelled on both cheeks,
/// including a valve and offset hub marks that show signed wheel rotation.
pub(super) fn caster(detail: bool) -> Asset {
    let mut b = Builder {
        asset: Asset::blank(),
        detail,
    };
    if detail {
        b.turn(
            0.,
            &[
                (0.53, -0.397),
                (0.754, -0.414),
                (0.899, -0.381),
                (0.958, -0.288),
                (0.958, 0.288),
                (0.899, 0.381),
                (0.754, 0.414),
                (0.53, 0.397),
            ],
            RUBBER,
        );
        for lane in [-1., 1.] {
            for i in 0..22 {
                let t = TAU * (i as f32 + 0.124 * lane) / 22.;
                let (s, c) = t.sin_cos();
                let center = Vec3::new(c * 0.955, s * 0.955, 0.);
                // Chevron tread blocks. The angled cuts face away from the crown.
                let a = center + Vec3::new(-s, c, 0.) * 0.067 + Vec3::Z * (lane * 0.044);
                let d = center - Vec3::new(-s, c, 0.) * 0.067 + Vec3::Z * (lane * 0.311);
                b.strut(a, d, 0.052, TYRE);
            }
        }
        b.turn(
            0.,
            &[(0.945, -0.028), (1., -0.017), (1., 0.017), (0.945, 0.028)],
            TYRE,
        );
    } else {
        b.strip(14, 1, RUBBER, |u, t| {
            let (s, c) = t.sin_cos();
            (Vec3::new(c, s, (u - 0.5) * 0.756), Vec3::new(c, s, 0.))
        });
        b.turn(
            0.,
            &[(0.562, -0.379), (1., -0.379), (1., 0.379), (0.562, 0.379)],
            RUBBER,
        );
    }
    for sign in [-1., 1.] {
        let mut rim = vec![
            (0., 0.418),
            (0.193, 0.418),
            (0.244, 0.371),
            (0.415, 0.344),
            (0.493, 0.419),
            (0.566, 0.419),
            (0.582, 0.372),
        ];
        let mut bearing = vec![(0., 0.441), (0.125, 0.441), (0.172, 0.412)];
        if sign > 0. {
            rim.reverse();
            bearing.reverse();
        }
        for p in rim.iter_mut().chain(&mut bearing) {
            p.1 *= sign;
        }
        b.turn(0., &rim, ALLOY);
        b.turn(0., &bearing, BRASS);
        if detail {
            for j in 0..6 {
                let (s, c) = (j as f32 * TAU / 6.).sin_cos();
                let p = Vec3::new(c * 0.323, s * 0.323, sign * 0.36);
                b.strut(
                    p - Vec3::Z * 0.034,
                    p + Vec3::Z * 0.034,
                    0.064,
                    if j == 1 { PAINT } else { SOCKET },
                );
            }
            b.panel(
                Vec3::new(0., 0.676, sign * 0.41),
                Vec3::new(0.108, 0.17, 0.024),
                BRASS,
            );
        }
    }
    b.asset.size = Vec3::new(2., 2., 0.882);
    b.asset.single("Swivel wheel")
}

pub(super) fn truck(kind: Part, detail: bool) -> Asset {
    let f = Frame::new(kind);
    let mut b = Builder {
        asset: Asset::blank(),
        detail,
    };
    let r = f.radius;
    let d = f.track;
    let w = f.half_width;
    let deck = f.deck();
    b.panel(
        Vec3::new(0., 2.326 * r, 0.),
        Vec3::new(1.63 * r, 0.395 * r, 2. * d),
        SOCKET,
    );
    for s in [-1., 1.] {
        let x = 0.642 * r * s;
        b.strut(
            Vec3::new(x, 2.4 * r, -d),
            Vec3::new(x, 2.4 * r, d),
            0.173 * r,
            ALLOY,
        );
        // Flat shock isolators support the real underside at four points.
        let z = 0.557 * w * s;
        b.panel(
            Vec3::new(0., 2.594 * r, z),
            Vec3::new(1.97 * r, 0.212 * r, w * 0.79),
            PAINT,
        );
        b.panel(
            Vec3::new(0., deck - 0.075 * r, z),
            Vec3::new(1.84 * r, 0.15 * r, w * 0.74),
            RUBBER,
        );
        let axis = Vec3::new(0., r * 2.15, s * d);
        b.strut(axis, axis + Vec3::Y * 0.36 * r, 0.444 * r, BRASS);
        if detail {
            for j in [-1., 1.] {
                b.strut(
                    Vec3::new(j * 0.62 * r, 2.542 * r, s * d * 0.66),
                    Vec3::new(j * 0.248 * r, r * 2.21, s * d),
                    0.112 * r,
                    ALLOY,
                );
                b.panel(
                    Vec3::new(j * 0.76 * r, 2.386 * r, z),
                    Vec3::new(0.19 * r, 318. / 1000. * r, 0.61 * r),
                    SOCKET,
                );
            }
        }
    }
    b.asset.size = Vec3::new(2. * r, deck, 2. * w);
    b.asset.single("Lifting crossmember")
}

/// Pivot and fork turn around the same vertical line. The hub turns on
/// the pin inside the fork independently of the direction of the fork.
pub(super) fn fork(detail: bool) -> Asset {
    let mut b = Builder {
        asset: Asset::blank(),
        detail,
    };
    for side in [-1., 1.] {
        let p = Vec3::new(0., 0., 0.493 * side);
        b.strut(p, p + Vec3::Y * 1.046, 0.125, ALLOY);
        b.strut(
            p + Vec3::Y * 0.875,
            p + Vec3::new(0., 1.142, -0.36 * side),
            0.15,
            PAINT,
        );
        let z = side * 0.49;
        b.turn(
            0.,
            &[
                (0., z - 0.102),
                (0.21, z - 0.102),
                (0.236, z + 0.038),
                (0.167, z + 0.114),
                (0., z + 0.114),
            ],
            SOCKET,
        );
        if detail {
            b.turn(
                0.,
                &[
                    (0., z - 0.119),
                    (0.124, z - 0.119),
                    (0.124, z + 0.119),
                    (0., z + 0.119),
                ],
                ALLOY,
            );
        }
    }
    b.strut(Vec3::Y * 1.094, Vec3::Y * 1.246, 0.319, ALLOY);
    b.asset.size = Vec3::new(0.7, 1.51, 1.23);
    b.asset.single("Steering fork")
}

pub(super) fn shaft(detail: bool) -> Asset {
    let mut b = Builder {
        asset: Asset::blank(),
        detail,
    };
    let n = if detail { 16 } else { 6 };
    for (begin, end, ra, rb, finish) in [
        (0., 0.137, 1.162, 1.09, SOCKET),
        (0.136, 0.621, 1., 0.904, ALLOY),
        (0.613, 0.693, 1.056, 1.071, BRASS),
        (0.685, 0.944, 0.653, 0.653, ALLOY),
        (0.94, 1., 0.877, 1.132, SOCKET),
    ] {
        b.strip(n, 1, finish, |u, t| {
            let (s, c) = t.sin_cos();
            let x = begin + (end - begin) * u;
            let r = ra + (rb - ra) * u;
            (Vec3::new(x, r * c, r * s), Vec3::new(0., c, s))
        });
    }
    b.asset.size = Vec3::new(1., 2.324, 2.324);
    b.asset.single("Hitch piston")
}

pub(super) fn pin(detail: bool) -> Asset {
    let mut b = Builder {
        asset: Asset::blank(),
        detail,
    };
    b.turn(
        0.,
        &[
            (0., -0.925),
            (0.77, -0.925),
            (0.901, -0.772),
            (0.901, -0.373),
            (0.676, -0.341),
            (0.676, 0.445),
            (0.993, 0.514),
            (0.876, 0.773),
            (0., 0.773),
        ],
        ALLOY,
    );
    b.turn(
        0.,
        &[(0.683, -0.289), (1., -0.228), (1., 0.226), (0.683, 0.284)],
        SOCKET,
    );
    b.turn(0., &[(0.653, 0.772), (0.53, 0.904), (0., 0.904)], BRASS);
    b.asset.size = Vec3::splat(2.);
    b.asset.single("Locking pin")
}

#[cfg(test)]
mod tests {
    use super::super::{Catalog, Key};
    use super::*;
    use w22_protocol::catalog::Part::*;

    fn hit(p: Vec3, a: Vec3, b: Vec3, c: Vec3) -> Option<f32> {
        let u = b - a;
        let v = c - a;
        let q = p - a;
        let det = u.x * v.z - u.z * v.x;
        if det.abs() < 1e-11 {
            return None;
        }
        let s = (q.x * v.z - q.z * v.x) / det;
        let t = (q.z * u.x - q.x * u.z) / det;
        (s >= 0. && t >= 0. && s + t <= 1.).then_some(a.y + s * u.y + t * v.y)
    }

    #[test]
    fn towing_saddles_and_jacks_touch_each_mesh_across_all_lods() {
        let c = Catalog::read();
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets");
        let mut worst = 0f32;
        for kind in [
            HullXs,
            HullS,
            HullM,
            HullL,
            GunHeavy,
            ConveyorComponents,
            BridgeCrane,
            Art,
            Press,
        ] {
            for lod in 0..=2 {
                let body = Key::model(kind.key(), lod).load(&root, &c).unwrap();
                let supports = seats(kind, lod);
                let mut lowest = [f32::INFINITY; 8];
                let mut stack = Vec::new();
                for n in &body.nodes {
                    let m = n.parent.map_or(body.origin, |i| stack[i]) * n.local;
                    stack.push(m);
                    let point = |i: u32| m.transform_point3(body.vertices[i as usize].position.into());
                    for tri in body.triangles[n.range.start as usize..n.range.end as usize].chunks_exact(3) {
                        let [a, b, c] = [point(tri[0]), point(tri[1]), point(tri[2])];
                        let low = a.min(b).min(c);
                        let high = a.max(b).max(c);
                        for (i, p) in supports.iter().enumerate() {
                            if p.x >= low.x
                                && p.x <= high.x
                                && p.z >= low.z
                                && p.z <= high.z
                                && let Some(y) = hit(*p, a, b, c)
                            {
                                lowest[i] = lowest[i].min(y);
                            }
                        }
                    }
                }
                for (i, p) in supports.iter().enumerate() {
                    let error = (lowest[i] - p.y).abs();
                    worst = worst.max(error);
                    assert!(
                        error < 0.0005,
                        "{kind:?}, LOD {lod}, index {i}, height {} vs {p:?}",
                        lowest[i]
                    );
                }
            }
        }
        eprintln!("216 supports, largest error {} mm", worst * 1000.);
    }
}

// A telescoping receiving crane. X is the exposed length of one
// section. Each sleeve is a separate rigid draw call shared by all bays.
pub(super) fn boom(detail: bool) -> Asset {
    let mut b = Builder {
        asset: Asset::blank(),
        detail,
    };
    let beam = |b: &mut Builder, y: f32, z: f32, r: f32, surf: Finish| {
        b.strip(if detail { 12 } else { 5 }, 1, surf, |u, t| {
            let (s, c) = t.sin_cos();
            (Vec3::new(u, y + c * r, z + s * r), Vec3::new(0., c, s))
        });
    };
    for side in [-1., 1.] {
        beam(&mut b, -0.139, side * 0.176, 0.071, SOCKET);
        beam(&mut b, 0.173, side * 0.132, 0.041, ALLOY);
        for k in 0..4 {
            let a = k as f32 * 0.25;
            for x in [a, a + 0.25] {
                b.strut(
                    Vec3::new(x, -0.14, side * 0.17),
                    Vec3::new(a + 0.125, 0.18, side * 0.132),
                    0.025,
                    if k % 2 == 0 { PAINT } else { SOCKET },
                );
            }
            if detail {
                b.strut(
                    Vec3::new(a + 0.125, 0.174, -0.129),
                    Vec3::new(a + 0.125, 0.174, 0.129),
                    0.026,
                    ALLOY,
                );
            }
        }
    }
    beam(&mut b, 0.01, 0., 0.093, ALLOY);
    for (x, w, surface) in [
        (0.01, 0.024, SOCKET),
        (0.928, 0.085, SOCKET),
        (0.976, 0.036, BRASS),
    ] {
        b.panel(Vec3::new(x, 0., 0.), Vec3::new(w, 0.458, 0.51), surface);
        if detail {
            for sign in [-1., 1.] {
                b.panel(
                    Vec3::new(x, 0., sign * 0.254),
                    Vec3::new(w * 0.63, 0.265, 0.023),
                    ALLOY,
                );
            }
        }
    }
    b.asset.size = Vec3::new(1.01, 0.461, 0.54);
    b.asset.single("Receiving jib")
}
