//! Visible top layer of an owner's cargo. Cargo volume, mass and towing
//! are defined by the game. Visual fits never change any of those rules.
use super::{
    Key,
    gpu::Gpu,
    layout::{Catalog, Hold, model_key},
    mesh::{cargo_bed, cradle::Style},
    motion, paint,
    salvage::{self, Grip},
};
use glam::{Mat4, Vec3, Vec4};
use std::f32::consts::FRAC_PI_2;
use w22_protocol::catalog::{Item, Part};

#[derive(Clone, Copy)]
pub(super) struct Pack {
    pub kind: Option<Part>,
    pub turn: bool,
    pub size: Vec3,
}

impl Pack {
    pub fn seat(self, hold: Hold, lane: usize) -> Vec3 {
        let d = hold.style.size();
        let mut at = hold.start(if lane % hold.style.lanes() == 0 { -1. } else { 1. });
        at.x = if hold.feed() {
            (hold.front.x - self.size.x * 0.5).min(at.x)
        } else {
            hold.front.x - (d.length - 0.53 * d.gauge) * 0.5
        };
        at
    }
    pub fn angle(self) -> f32 {
        if self.turn { FRAC_PI_2 } else { 0. }
    }
    pub fn draw(self, g: &mut Gpu, frame: Mat4, color: Vec3, detailed: bool, ppm: f32) {
        if let Some(kind) = self.kind {
            let lod = u8::from(detailed && ppm * self.size.max_element() > 39.);
            g.draw(&Key::model(model_key(kind, false), lod), frame, Vec3::ONE, 0., 1.);
        } else {
            g.draw(
                &Key::Case(detailed),
                frame * Mat4::from_scale(self.size),
                color,
                0.,
                1.,
            );
        }
    }
}
impl Hold {
    pub(super) fn package(self, book: &Catalog, kind: Part) -> Pack {
        self.pack(Some((kind, Vec3::from(book.envelopes[model_key(kind, false)]))))
    }
    pub(super) fn pack(self, item: Option<(Part, Vec3)>) -> Pack {
        let d = self.style.size();
        let width = d.width / self.style.lanes() as f32 - 3.1 * d.gauge;
        let length = d.length - if self.feed() { 1.6 } else { 4.5 } * d.gauge;
        if let Some((kind, dim)) = item {
            let rotate = dim.z <= length && dim.x <= width;
            let upright = dim.x <= length && dim.z <= width;
            if (rotate || upright) && dim.y <= d.wall * 1.52 {
                let turn = rotate && (!upright || dim.z < dim.x || (self.feed() && salvage::fits(dim, kind)));
                return Pack {
                    kind: Some(kind),
                    turn,
                    size: if turn { Vec3::new(dim.z, dim.y, dim.x) } else { dim },
                };
            }
        }
        // Stowed raw stock or a module too large to show unpacked.
        Pack {
            kind: None,
            turn: false,
            size: Vec3::new((width * 0.49).min(length * 0.85), d.wall * 0.854, width * 0.894),
        }
    }
}

pub(super) struct Freight<'a> {
    pub book: &'a Catalog,
    pub cargo: &'a [Item],
    pub raw: [i64; 2],
    pub anonymous: bool,
    pub color: usize,
    pub hold: Hold,
    pub world: Mat4,
    pub grips: [Option<Grip>; 2],
    pub ppm: f32,
    pub open: f32,
    pub detailed: bool,
}
impl Freight<'_> {
    pub fn draw(&self, g: &mut Gpu) {
        let Self {
            hold,
            world,
            open,
            ppm,
            detailed,
            ..
        } = *self;
        let d = hold.style.size();
        if open <= 0. || ppm * d.width < 8. {
            return;
        }
        let tint = paint(self.color);
        let at = if hold.style == Style::Rollers {
            Vec3::Y * cargo_bed::AXIS
        } else {
            hold.front
        };
        let ready = g.articulate(
            &Key::CargoBed(hold.style, detailed),
            world * Mat4::from_translation(at),
            tint,
            Vec4::Y,
            |n| hold.style.pose(&n.name, open),
        );
        if !ready {
            return;
        }
        if let Some(socket) = hold.support {
            for side in [-1., 1.] {
                let anchor = Vec3::new(socket.x, socket.y, side * socket.z);
                let foot = hold.front + Vec3::Z * anchor.z;
                motion::bar(
                    g,
                    world.transform_point3(anchor),
                    world.transform_point3(foot),
                    d.gauge * 1.12,
                    Vec3::splat(0.237),
                    1.,
                    false,
                );
            }
        }
        if open < 0.76 || ppm * d.width < 12. {
            return;
        }
        self.contents(g);
    }

    pub fn contents(&self, g: &mut Gpu) {
        for lane in 0..self.hold.style.lanes() {
            self.lane(g, lane);
        }
    }

    fn lane(&self, g: &mut Gpu, lane: usize) {
        let Self { hold, world, ppm, .. } = *self;
        let d = hold.style.size();
        let gap = 2.49 * d.gauge;
        let mut previous: Option<(f32, f32, f32)> = None;
        let layers = self
            .cargo
            .iter()
            .enumerate()
            .rev()
            .filter(|(index, c)| !c.tow && index % hold.style.lanes() == lane)
            .map(|(_, e)| Some((e.id, e.kind)));
        let hand = self
            .grips
            .iter()
            .flatten()
            .find(|g| g.elapsed > 0. && g.elapsed < 43.);
        let generic = self.anonymous && hand.is_none();
        let raw = (lane == 0 && (generic || self.raw[0] > 0 || self.raw[1] > 0)).then_some(None);
        for item in layers.chain(raw) {
            let pack = item.map_or_else(|| hold.pack(None), |(_, kind)| hold.package(self.book, kind));
            let line = pack.seat(hold, lane);
            let half = pack.size.x * 0.5;
            // Roll the preceding row back while the wrist swings in.
            // At the hand-off tick its position coincides with the entry
            // socket and the previously seated item has already cleared it.
            let entry = line.x;
            let center = if let Some((x, h, shift)) = previous {
                entry + (x - h - gap - half - entry) * shift
            } else {
                entry
            };
            if center - half < hold.front.x - d.length + 1.01 * d.gauge {
                break;
            }
            let held = item.and_then(|(id, _)| self.grips.iter().flatten().find(|hand| hand.item == id));
            let advance = held.map_or(1., |hand| {
                let p = ((hand.elapsed - 8.) / 25.).clamp(0., 1.);
                p * p * (3. - 2. * p)
            });
            previous = Some((center, half, advance));
            if held.is_some_and(|hand| hand.elapsed < 43.) {
                continue;
            }
            let m = world * Mat4::from_translation(Vec3::new(center, line.y, line.z));
            if !hold.feed() && self.open > 0. && self.detailed && ppm * d.width > 42. {
                // Both clamping jaws advance from the drawer rims. Leave
                // the working face of a loose board exposed.
                let k = ((self.open - 0.77) / 0.23).clamp(0., 1.);
                let close = k * k * (3. - 2. * k);
                let r = d.gauge;
                let travel = (d.width - pack.size.z) * 0.5;
                let height = (r * 3.).min(pack.size.y * 0.70);
                for sign in [-1., 1.] {
                    let outer = sign * d.width * 0.5;
                    let inside = outer - sign * (travel - r * 0.71) * close;
                    let piston = m
                        * Mat4::from_translation(Vec3::new(0., height * 0.5, (outer + inside) * 0.5))
                        * Mat4::from_scale(Vec3::new(
                            r * 1.67,
                            height * 0.68,
                            (outer - inside).abs().max(0.001),
                        ));
                    g.draw(&Key::Cube, piston, Vec3::new(0.38, 0.417, 0.426), 6., 1.);
                    let pad = m
                        * Mat4::from_translation(Vec3::new(0., height * 0.5, inside))
                        * Mat4::from_scale(Vec3::new(pack.size.x * 0.63, height, r * 1.42));
                    g.draw(&Key::Cube, pad, Vec3::new(0.76, 0.316, 0.044), 6., 1.);
                }
            }
            let color = if item.is_none() && self.raw[0] > 0 {
                Vec3::new(0.84, 0.294, 0.046)
            } else {
                paint(self.color)
            };
            pack.draw(
                g,
                m * Mat4::from_rotation_y(pack.angle()),
                color,
                self.detailed,
                ppm,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Part::*;
    #[test]
    fn cargo_platforms_avoid_weapons_and_fit_their_sockets() {
        let c = Catalog::read();
        for (frame, style) in [
            (HullXs, Style::Wings),
            (HullS, Style::Drawer),
            (HullM, Style::Rollers),
            (HullL, Style::Twin),
        ] {
            let model = c
                .assemble(&[frame, Cpu, Wave, Manipulator, Manipulator, Cell])
                .unwrap();
            assert_eq!(model.hold.style, style);
            let d = style.size();
            let hold = model.hold;
            for k in [
                Cpu, Locator, MotorHeavy, HullS, HullXs, Plate, Tool, Wave, AmmoLight, Jet, Cell,
            ] {
                let v = Vec3::from(c.envelopes[k.key()]);
                let pack = hold.pack(Some((k, v)));
                assert!(
                    pack.size.x < d.length && pack.size.z < d.width / style.lanes() as f32,
                    "{frame:?} {k:?}"
                );
                if k == Cpu || (hold.feed() && (salvage::fits(v, k) || matches!(k, HullS | HullXs))) {
                    assert_eq!(pack.kind, Some(k), "{frame:?} {k:?}");
                }
            }
            if matches!(frame, HullM | HullL) {
                let armed = c
                    .assemble(&[frame, Manipulator, GunMedium, AmmoMedium, Cell])
                    .unwrap();
                assert!(!armed.hold.feed());
            }
        }
    }

    #[test]
    fn all_cargo_motions_are_rigid_and_finite() {
        use Style::*;
        let c = Catalog::read();
        for style in [Wings, Drawer, Rollers, Twin, RearM, RearL] {
            for detail in [false, true] {
                let model = Key::CargoBed(style, detail)
                    .load(std::path::Path::new(""), &c)
                    .unwrap();
                let mut movable = 0;
                for node in &model.nodes {
                    let end = style.pose(&node.name, 1.);
                    assert_eq!(end, Mat4::IDENTITY);
                    if style.pose(&node.name, 0.) != end {
                        movable += 1;
                    }
                    for t in 0..=50 {
                        let m = style.pose(&node.name, t as f32 / 50.);
                        assert!(m.is_finite() && (m.determinant() - 1.).abs() < 1e-5);
                    }
                }
                assert!(movable >= 4, "{style:?}: {movable}");
            }
        }
    }
}
