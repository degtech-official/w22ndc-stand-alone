//! A pair of telescoping roller shutters inside the M frame.
//! Model space is measured from the centre of the first row of bearings.
use super::{
    Asset, Vec3,
    machined::{ALLOY, Builder, Finish, PAINT, RUBBER, SOCKET},
};
use glam::Mat4;

pub const FRONT: f32 = -0.052;
pub const TOP: f32 = 0.83;
pub const REAR: f32 = -1.52;
pub const AXIS: f32 = TOP - 0.034;
const STEP: f32 = 0.154;
const BRASS: Finish = Finish(Vec3::new(0.66, 0.31, 0.075), [185, 99, 0, 0]);

pub(super) fn model(detail: bool) -> Asset {
    let mut b = Builder {
        asset: Asset::blank(),
        detail,
    };
    let n = if detail { 16 } else { 6 };
    for (side, prefix) in [(-1., "L"), (1., "R")] {
        for leaf in 0..3 {
            let z = side * STEP * (leaf as f32 + 0.5);
            b.panel(
                Vec3::new(-0.677, -0.047, z),
                Vec3::new(1.682, 0.018, STEP - 0.002),
                SOCKET,
            );
            if detail {
                for k in -1..=10 {
                    let x = FRONT - k as f32 * 0.14;
                    b.turn(x, &[(0.017, z - 0.077), (0.017, z + 0.077)], ALLOY);
                    b.turn(
                        x,
                        &[
                            (0.017, z - 0.069),
                            (0.034, z - 0.057),
                            (0.034, z + 0.057),
                            (0.017, z + 0.069),
                        ],
                        RUBBER,
                    );
                    if (k + leaf) % 3 == 0 {
                        b.turn(x, &[(0.0341, z - 0.009), (0.0341, z + 0.009)], BRASS);
                    }
                }
            } else {
                b.panel(
                    Vec3::new(-0.677, -0.003, z),
                    Vec3::new(1.666, 0.074, STEP - 0.01),
                    ALLOY,
                );
            }
            b.panel(
                Vec3::new(-0.677, -0.004, z - side * 0.072),
                Vec3::new(1.672, 0.067, 0.008),
                if leaf == 0 { BRASS } else { ALLOY },
            );
            b.section(format!("{prefix}{leaf}"));
        }
        let z = 0.509 * side;
        // A rigid moving guard sinks into the fixed side sill. The bottom
        // tie remains below the rail at full travel.
        for (height, ry, rz, finish) in [
            (0.351, 0.041, 0.027, PAINT),
            (0.316, 0.026, 0.021, ALLOY),
            (0.121, 0.018, 0.019, SOCKET),
        ] {
            b.strip(n, 2, finish, |u, a| {
                let (s, c) = a.sin_cos();
                (
                    Vec3::new(REAR + 1.67 * u, height + ry * c, z + rz * s),
                    Vec3::new(0., c / ry, s / rz),
                )
            });
        }
        for i in 0..=4 {
            let x = -1.485 + i as f32 * 0.40;
            b.strut(Vec3::new(x, -0.03, z), Vec3::new(x, 0.353, z), 0.033, ALLOY);
            if detail {
                b.panel(
                    Vec3::new(x, 0.35, z),
                    Vec3::new(0.067, 0.085, 0.061),
                    if i % 2 == 0 { BRASS } else { SOCKET },
                );
                if i < 4 {
                    let h = if i % 2 == 0 { 0.016 } else { 0.326 };
                    b.strut(
                        Vec3::new(x, h, z),
                        Vec3::new(x + 0.40, 0.342 - h, z),
                        0.019,
                        SOCKET,
                    );
                }
            }
        }
        b.section(format!("{prefix}S"));
    }
    for side in [-1., 1.] {
        let z = 0.51 * side;
        b.panel(
            Vec3::new(-0.687, -0.032, z),
            Vec3::new(1.716, 0.155, 0.089),
            SOCKET,
        );
        b.panel(Vec3::new(-0.687, 0.047, z), Vec3::new(1.71, 0.02, 0.076), ALLOY);
        for x in [-1.365, -0.734, -0.104] {
            b.strut(
                Vec3::new(x, -0.031, z),
                Vec3::new(x, 0.059, z + side * 0.174),
                0.057,
                ALLOY,
            );
            if detail {
                let pin = z + side * 0.083;
                b.turn(
                    x,
                    &[
                        (0., pin - 0.039),
                        (0.052, pin - 0.039),
                        (0.057, pin),
                        (0.052, pin + 0.039),
                        (0., pin + 0.039),
                    ],
                    SOCKET,
                );
                b.turn(
                    x,
                    &[
                        (0., pin - 0.042),
                        (0.026, pin - 0.042),
                        (0.026, pin + 0.042),
                        (0., pin + 0.042),
                    ],
                    ALLOY,
                );
            }
        }
    }
    b.section("Rails");
    for i in 0..6 {
        let z = (i as f32 - 2.5) * STEP;
        b.panel(
            Vec3::new(REAR, -0.019 + 0.086, z),
            Vec3::new(0.047, 0.155, STEP - 0.004),
            SOCKET,
        );
        b.panel(
            Vec3::new(REAR, 0.158, z),
            Vec3::new(0.049, 0.031, STEP - 0.009),
            if i == 0 || i == 5 { BRASS } else { PAINT },
        );
        if detail {
            b.panel(Vec3::new(REAR, 0.092, z), Vec3::new(0.052, 0.064, 0.03), ALLOY);
        }
    }
    b.panel(Vec3::new(0.179, 0.036, 0.), Vec3::new(0.025, 0.086, 0.94), SOCKET);
    b.section("Stops");
    b.asset.size = Vec3::new(1.716, 0.80, 1.37);
    b.asset
}
pub(super) fn phase(open: f32, begin: f32, end: f32) -> f32 {
    let u = ((open - begin) / (end - begin)).clamp(0., 1.);
    u * u * (3. - 2. * u)
}
pub fn pose(name: &str, open: f32) -> Mat4 {
    let reach = 0.212 * (1. - phase(open, 0., 0.19));
    match name.as_bytes() {
        b"Stops" => Mat4::from_translation(Vec3::Y * (-0.172 * (1. - phase(open, 0.66, 1.)))),
        [side, b'S'] => Mat4::from_translation(Vec3::new(
            0.,
            -0.336 * (1. - phase(open, 0.61, 1.)),
            if *side == b'L' { -reach } else { reach },
        )),
        [side, k @ b'0'..=b'2'] => {
            let sign = if *side == b'L' { -1. } else { 1. };
            let rank = (b'2' - *k) as f32;
            let extend = phase(open, 0.15, 0.53);
            let lift = phase(open, 0.53, 0.76);
            Mat4::from_translation(Vec3::new(
                0.,
                -rank * 0.098 * (1. - lift),
                sign * (rank * STEP * (1. - extend) + reach),
            ))
        }
        _ => Mat4::IDENTITY,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn leaves_do_not_cut_each_other_when_stacking() {
        for f in 0..=120 {
            let frame = f as f32 / 120.;
            let mut placed: Vec<Vec3> = Vec::new();
            for side in [-1., 1.] {
                for i in 0..3 {
                    let p = pose(&format!("{}{i}", if side < 0. { "L" } else { "R" }), frame)
                        .transform_point3(Vec3::new(0., 0., side * STEP * (i as f32 + 0.5)));
                    assert!(p.y + AXIS - 0.056 > 0.52 && p.z.abs() + STEP * 0.5 < 0.677);
                    assert!(
                        placed
                            .iter()
                            .all(|q| (q.y - p.y).abs() >= 0.095 || (q.z - p.z).abs() >= STEP - 0.0001)
                    );
                    placed.push(p);
                }
            }
        }
    }
}
