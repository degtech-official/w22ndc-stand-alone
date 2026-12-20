//! Kits fitted to XS, S and L, and to chassis with an occupied centre.
//! The origin is at the front edge of the usable floor. The front socket
//! remains on the frame. Only the wings, slides and retainers move.
use super::{
    Asset, Vec3,
    machined::{ALLOY, Builder, Finish, PAINT, RUBBER, SOCKET},
};
use glam::Mat4;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Style {
    Wings,
    Drawer,
    Rollers,
    Twin,
    RearM,
    RearL,
}

const BRASS: Finish = Finish(Vec3::new(0.66, 0.31, 0.075), [185, 99, 0, 0]);

#[derive(Clone, Copy)]
pub struct Size {
    pub length: f32,
    pub width: f32,
    pub wall: f32,
    pub gauge: f32,
}
impl Style {
    pub fn size(self) -> Size {
        let (length, width, wall, gauge) = match self {
            Self::Wings => (0.223, 0.396, 0.099, 0.008),
            Self::Drawer => (0.334, 0.489, 0.123, 0.0105),
            Self::Rollers => (1.684, 0.986, 0.354, 0.027),
            Self::Twin => (2.78, 1.936, 0.408, 0.034),
            Self::RearM => (0.548, 1.208, 0.276, 0.019),
            Self::RearL => (0.756, 1.776, 0.328, 0.025),
        };
        Size {
            length,
            width,
            wall,
            gauge,
        }
    }
    pub fn lanes(self) -> usize {
        if self == Self::Twin { 2 } else { 1 }
    }
    pub fn pose(self, name: &str, open: f32) -> Mat4 {
        if self == Self::Rollers {
            return super::cargo_bed::pose(name, open);
        }
        let Size {
            length,
            width,
            wall,
            gauge: r,
        } = self.size();
        let travel = super::cargo_bed::phase(open, 0., 0.616);
        let rise = super::cargo_bed::phase(open, 0.55, 0.958);
        let mut pose = Mat4::IDENTITY;
        if let [s @ (b'L' | b'R'), k @ b'0'..=b'2', piece] = name.as_bytes() {
            let side = if *s == b'L' { -1. } else { 1. };
            let rank = (b'2' - *k) as f32;
            match self {
                Self::Wings => {
                    // Fold both leaves upright around the long keel.
                    let hinge = Vec3::new(0., -r * 1.1, side * r * 2.);
                    pose = Mat4::from_translation(hinge)
                        * Mat4::from_rotation_x(-side * (1. - travel) * 1.46)
                        * Mat4::from_translation(-hinge);
                }
                Self::Twin => {
                    let shift = rank * (width * 0.5 - r) / 3. * (1. - travel);
                    let depth = rank * r * 2.35 * (1. - super::cargo_bed::phase(open, 0.61, 0.76));
                    pose = Mat4::from_translation(Vec3::new(0., -depth, side * shift));
                }
                _ => {
                    let shift = (2. - rank) * length / 3. * (1. - travel);
                    let depth = (2. - rank) * r * 2.32 * (1. - super::cargo_bed::phase(open, 0.61, 0.76));
                    pose = Mat4::from_translation(Vec3::new(shift, -depth, 0.));
                }
            }
            if *piece == b'T' {
                let height = 0.46 * wall;
                let rise = super::cargo_bed::phase(open, 0.72, 1.);
                pose *= Mat4::from_translation(Vec3::Y * (-height * (1. - rise)));
            }
            if *piece == b'G' {
                // In the folding cassette the lips also nest flat on
                // the floor before it pivots into its upright position.
                if self == Self::Wings {
                    let pivot = Vec3::new(0., 0., side * width * 0.5);
                    pose = pose
                        * Mat4::from_translation(pivot)
                        * Mat4::from_rotation_x(-side * (1. - rise) * 1.48)
                        * Mat4::from_translation(-pivot);
                } else {
                    pose *= Mat4::from_translation(Vec3::Y * (-wall * (1. - rise)));
                }
            }
        }
        pose
    }
}
fn rail(b: &mut Builder, a: f32, end: f32, z: f32, size: Size) {
    let Size { wall, gauge: r, .. } = size;
    let x = (a + end) * 0.5;
    let d = end - a;
    b.panel(
        Vec3::new(x, wall - r * 0.35, z),
        Vec3::new(d, r * 2.25, r * 1.63),
        PAINT,
    );
    for f in [0.089, 0.91] {
        let foot = a + f * d;
        b.strut(
            Vec3::new(foot, -0.5 * r, z),
            Vec3::new(foot, wall, z),
            r * 1.025,
            ALLOY,
        );
        if b.detail {
            b.panel(
                Vec3::new(foot, wall, z),
                Vec3::new(r * 1.94, r * 1.78, r * 1.85),
                BRASS,
            );
        }
    }
    if b.detail {
        b.strut(
            Vec3::new(a + 0.07 * d, r * 0.4, z),
            Vec3::new(x, wall - r, z),
            r * 0.764,
            SOCKET,
        );
        b.strut(
            Vec3::new(x, wall - r, z),
            Vec3::new(end - 0.07 * d, r * 0.4, z),
            r * 0.764,
            SOCKET,
        );
    }
}
fn stop(b: &mut Builder, x: f32, z: f32, len: f32, d: Size) {
    let h = d.wall * 0.46;
    let r = d.gauge;
    b.panel(
        Vec3::new(x, h * 0.411, z),
        Vec3::new(r * 1.35, h * 0.946, len),
        SOCKET,
    );
    b.panel(
        Vec3::new(x, h * 0.884, z),
        Vec3::new(r * 1.53, h * 0.226, len),
        PAINT,
    );
    if b.detail {
        for s in [-1., 1.] {
            b.panel(
                Vec3::new(x, h * 0.421, z + len * 0.374 * s),
                Vec3::new(r * 1.63, h * 0.816, r * 1.64),
                BRASS,
            );
        }
    }
}
fn plank(b: &mut Builder, center: Vec3, dx: f32, dz: f32, r: f32) {
    b.panel(center - Vec3::Y * (0.95 * r), Vec3::new(dx, 1.86 * r, dz), SOCKET);
    for s in [-1., 1.] {
        b.panel(
            center + Vec3::new(0., -0.93 * r, s * (dz - r) * 0.5),
            Vec3::new(dx, r * 1.89, r),
            ALLOY,
        );
    }
    if b.detail {
        for s in [-1., 1.] {
            b.panel(
                center + Vec3::new(0., -r * 0.115, s * dz * 0.235),
                Vec3::new(dx * 0.91, r * 0.24, r * 1.31),
                RUBBER,
            );
        }
    }
}
pub(super) fn model(style: Style, detail: bool) -> Asset {
    if style == Style::Rollers {
        return super::cargo_bed::model(detail);
    }
    let mut b = Builder {
        asset: Asset::blank(),
        detail,
    };
    let size = style.size();
    let Size {
        length: l,
        width: w,
        wall: h,
        gauge: r,
    } = size;
    for (side, prefix) in [(-1., "L"), (1., "R")] {
        let edge = side * w * 0.5;
        match style {
            Style::Wings => {
                let dz = w * 0.5 - 2. * r;
                plank(
                    &mut b,
                    Vec3::new(-l * 0.5, 0., edge - side * dz * 0.5),
                    l,
                    dz - r * 0.2,
                    r,
                );
                b.panel(
                    Vec3::new(-l + r, -0.4 * r, edge * 0.56),
                    Vec3::new(r * 2., r * 3., dz - r * 1.62),
                    ALLOY,
                );
                b.section(format!("{prefix}0F"));
                rail(&mut b, -l, 0., edge, size);
                b.section(format!("{prefix}0G"));
                stop(
                    &mut b,
                    -l - r * 0.112,
                    edge - side * dz * 0.5,
                    dz - r * 0.25,
                    size,
                );
                b.section(format!("{prefix}0T"));
            }
            Style::Twin => {
                let span = (w * 0.5 - r) / 3.;
                for i in 0..3 {
                    let z = side * (r + span * (i as f32 + 0.5));
                    plank(&mut b, Vec3::new(-l * 0.5, 0., z), l, span - r * 0.11, r);
                    if detail {
                        for k in 0..=8 {
                            let x = -l * (0.04 + 0.115 * k as f32);
                            b.panel(
                                Vec3::new(x, -r * 0.18, z),
                                Vec3::new(r * 0.6, r * 0.42, span * 0.77),
                                if k % 3 == 0 { BRASS } else { ALLOY },
                            );
                        }
                    }
                    b.section(format!("{prefix}{i}F"));
                    stop(&mut b, -l - r * 0.112, z, span - r * 0.12, size);
                    b.section(format!("{prefix}{i}T"));
                }
                for k in 0..3 {
                    rail(
                        &mut b,
                        -l + (k as f32 + 0.01) * l / 3.,
                        -l + (k as f32 + 0.99) * l / 3.,
                        edge,
                        size,
                    );
                }
                b.section(format!("{prefix}2G"));
            }
            _ => {
                for i in 0..3 {
                    let d = l / 3.;
                    let x = -(i as f32 + 0.5) * d;
                    let z = edge + side * (i as f32) * r * 2.15;
                    plank(
                        &mut b,
                        Vec3::new(x, 0., z * 0.50),
                        d - r * 0.1,
                        z.abs() - r * 0.25,
                        r,
                    );
                    b.panel(
                        Vec3::new(x, -r, z),
                        Vec3::new(d - r * 0.15, r * 2., r * 1.95),
                        ALLOY,
                    );
                    b.section(format!("{prefix}{i}F"));
                    rail(&mut b, x - 0.48 * d, x + 0.48 * d, z, size);
                    b.section(format!("{prefix}{i}G"));
                    if i == 2 {
                        stop(&mut b, -l - r * 0.112, z * 0.5, z.abs() - r * 0.2, size);
                        b.section(format!("{prefix}{i}T"));
                    }
                }
            }
        }
    }
    // Chassis sockets with a contrasting band on the locking pin.
    if style == Style::Twin || style == Style::Wings {
        b.panel(
            Vec3::new(-l * 0.5, -r, 0.),
            Vec3::new(l, 2. * r, if style == Style::Twin { r * 2. } else { r * 3.86 }),
            ALLOY,
        );
    }
    if style == Style::Twin {
        for sign in [-1., 1.] {
            b.panel(
                Vec3::new(-l * 0.5, -r * 1.7, sign * (w * 0.5 + 1.1 * r)),
                Vec3::new(l, 5. * r, 2.2 * r),
                SOCKET,
            );
            for k in 0..5 {
                let x = -l * (0.061 + k as f32 * 0.217);
                b.strut(
                    Vec3::new(x, -r, sign * w * 0.5),
                    Vec3::new(x, -r * 4.2, sign * (w * 0.5 + r)),
                    r * 1.14,
                    ALLOY,
                );
            }
        }
    } else {
        b.turn(
            0.,
            &[
                (0., -w * 0.53),
                (1.54 * r, -w * 0.53),
                (1.54 * r, w * 0.53),
                (0., w * 0.53),
            ],
            ALLOY,
        );
        for sign in [-1., 1.] {
            let z = sign * (w * 0.28);
            b.turn(
                0.,
                &[
                    (1.55 * r, z - r * 1.6),
                    (2. * r, z - r),
                    (2. * r, z + r),
                    (1.55 * r, z + r * 1.6),
                ],
                BRASS,
            );
        }
    }
    b.section("Sill");
    b.asset.size = Vec3::new(l + 4. * r, h * 2. + 4. * r, w + 12. * r);
    b.asset
}

pub(super) fn case(detail: bool) -> Asset {
    let mut b = Builder {
        asset: Asset::blank(),
        detail,
    };
    b.panel(Vec3::new(0., 0.439, 0.), Vec3::new(0.956, 0.878, 0.968), SOCKET);
    b.panel(Vec3::new(0., 0.829, 0.), Vec3::new(0.973, 0.197, 0.982), ALLOY);
    b.panel(Vec3::new(0., 0.935, 0.), Vec3::new(0.68, 0.053, 0.72), SOCKET);
    b.panel(Vec3::new(0., 0.963, 0.), Vec3::new(0.085, 0.023, 0.48), PAINT);
    for side in [-1., 1.] {
        let z = side * 0.36;
        b.panel(
            Vec3::new(0., 0.952, z),
            Vec3::new(0.985, 0.074, 0.051),
            if detail { BRASS } else { PAINT },
        );
        for s in [-1., 1.] {
            b.panel(
                Vec3::new(s * 0.485, 0.479, z),
                Vec3::new(0.029, 0.943, 0.052),
                BRASS,
            );
            if detail {
                b.panel(
                    Vec3::new(s * 0.489, 0.618, z),
                    Vec3::new(0.021, 0.187, 0.089),
                    ALLOY,
                );
            }
        }
    }
    b.asset.size = Vec3::ONE;
    b.asset.single("Transit case")
}
