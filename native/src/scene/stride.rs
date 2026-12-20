//! Opposite four-leg groups alternate stance. Distance drives both straight
//! travel and a turn around the hull, so a stopped machine also stops stepping.
use super::super::mesh::walker::{SHIN, Segment, THIGH};
use super::{Gpu, Key, Mat4, PI, Pose, Vec3};

#[derive(Debug)]
struct Leg {
    hip: Vec3,
    knee: Vec3,
    ankle: Vec3,
    axis: Vec3,
}
fn joints(i: usize, right: bool, pose: &Pose) -> Leg {
    let side = if right { 1. } else { -1. };
    let x = [-0.255, -0.086, 0.086, 0.255][i];
    let hip = Vec3::new(x, 0.241, side * 0.273);
    let z = side * if i == 0 || i == 3 { 0.485 } else { 0.559 };
    let distance = pose.travel - pose.turning * z;
    let u = (distance / 0.254 + if (i % 2 == 1) ^ right { 0.5 } else { 0. }).rem_euclid(1.);
    let (shift, lift) = if u < 0.5 {
        (0.0635 - u * 0.254, 0.)
    } else {
        let w = (u - 0.5) * 2.;
        (-0.0635 * (w * PI).cos(), 0.062 * (w * PI).sin().powi(2))
    };
    let ankle = Vec3::new(1.59 * x + shift, 0.026 + lift, z);
    let step = ankle - hip;
    let span = step.length();
    let along = step / span;
    let axis = along.cross(Vec3::Y).normalize();
    let joint = (span * span + THIGH * THIGH - SHIN * SHIN) / (2. * span);
    let rise = (THIGH * THIGH - joint * joint).max(0.).sqrt();
    let knee = hip + along * joint + axis.cross(along) * rise;
    Leg {
        hip,
        knee,
        ankle,
        axis,
    }
}
fn transform(a: Vec3, b: Vec3, z: Vec3) -> Mat4 {
    let x = (b - a).normalize();
    Mat4::from_cols(x.extend(0.), z.cross(x).extend(0.), z.extend(0.), a.extend(1.))
}
pub(super) fn animate(g: &mut Gpu, world: Mat4, tint: Vec3, detail: bool, pose: &Pose) {
    for right in [false, true] {
        for i in 0..4 {
            let Leg {
                hip,
                knee,
                ankle,
                axis,
            } = joints(i, right, pose);
            for (piece, local) in [
                (Segment::Thigh, transform(hip, knee, axis)),
                (Segment::Shin, transform(knee, ankle, axis)),
                (
                    Segment::Foot,
                    Mat4::from_translation(ankle) * Mat4::from_rotation_x(-PI * 0.5),
                ),
            ] {
                g.draw(&Key::Leg(piece, detail), world * local, tint, 0., 1.)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn feet_plant_and_pins_never_stretch() {
        for n in -270..270 {
            let travel = n as f32 * 0.003;
            for turning in [0., travel, -travel] {
                let pose = Pose {
                    travel,
                    turning,
                    ..Pose::default()
                };
                let mut planted = 0;
                for right in [false, true] {
                    for i in 0..4 {
                        let leg = joints(i, right, &pose);
                        assert!((leg.knee.distance(leg.hip) - THIGH).abs() < 0.00001);
                        assert!((leg.ankle.distance(leg.knee) - SHIN).abs() < 0.00001);
                        assert!(leg.ankle.y >= 0.026);
                        assert!(leg.knee.z.abs() > 0.323);
                        if leg.ankle.y <= 0.02601 {
                            planted += 1
                        }
                        assert!(transform(leg.hip, leg.knee, leg.axis).determinant() > 0.999);
                    }
                }
                assert!(planted >= 4);
            }
        }
        let p = Pose::default();
        let q = Pose { travel: 0.01, ..p };
        assert!((joints(0, false, &p).ankle.x - joints(0, false, &q).ankle.x - 0.01).abs() < 0.00001);
    }
}
