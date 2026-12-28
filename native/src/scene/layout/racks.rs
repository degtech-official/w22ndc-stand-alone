//! A protected main bearing and exposed, narrow outriggers. All coordinates
//! are in local chassis space. Y is height and +X is the direction of travel.
use super::{Brace, Catalog, Hull, Mount, PI, Part, Vec3};

impl Mount {
    /// Index into the sampled rotation and firing origins of this assembly.
    pub fn gun_index(&self) -> Option<usize> {
        match self.slot.as_str() {
            "turret" => Some(0),
            "outrigger-1" => Some(1),
            "outrigger-2" => Some(2),
            "outrigger-3" => Some(3),
            "outrigger-4" => Some(4),
            _ => None,
        }
    }

    fn deck(k: Part, slot: String, pin: Vec3, pivot: f32, scale: f32) -> Self {
        Self {
            key: k.key().into(),
            slot,
            scale,
            at: (pin + Vec3::X * (pivot * scale)).into(),
            yaw: PI,
            tilt: 0.,
            roll: 0.,
            f: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use w22_protocol::catalog::{Part::*, defaults};

    #[test]
    fn every_barrel_has_a_bearing_and_its_own_magazine_below_it() {
        let book = Catalog::read();
        let types = [
            (GunLight, AmmoLight),
            (GunMedium, AmmoMedium),
            (GunHeavy, AmmoHeavy),
            (AntiAir, AmmoAa),
            (GunPrecision, AmmoAp),
            (Art, AmmoArt),
        ];
        for index in [0, 1, 2, 3, 4, 5] {
            for &(gun, mag) in &types {
                let mut parts = defaults()[index].parts.clone();
                let h = parts[0].hull().unwrap();
                parts.retain(|p| p.gun().is_none() && !p.ammo());
                for _ in 0..h.gun_limit() {
                    parts.extend([gun, mag]);
                }
                let layout = book.assemble(&parts).expect("custom deck");
                assert_eq!(layout.stations.len(), parts.len(), "{h:?} {gun:?}");
                for n in 0..h.gun_limit() {
                    let p = layout
                        .stations
                        .iter()
                        .find(|p| p.gun_index() == Some(n))
                        .expect("turret");
                    assert_eq!(p.key, gun.key());
                    if n == 0 {
                        continue;
                    }
                    let m = layout
                        .stations
                        .iter()
                        .find(|m| m.slot == format!("exposed-mag-{n}"))
                        .unwrap();
                    assert_eq!(m.key, mag.key());
                    let b = book.bounds(m);
                    let axis = p.matrix().transform_point3(Vec3::X * book.weapons[&p.key].pivot);
                    assert!((axis.x - b.center().x).abs() < 0.0001 && (axis.z - b.center().z).abs() < 0.0001);
                    assert!(axis.y > b.max.y && axis.y - b.max.y < 0.09);
                    for other in layout
                        .stations
                        .iter()
                        .filter(|o| o.slot != p.slot && o.slot != m.slot)
                    {
                        let volume = book.bounds(other);
                        assert!(
                            !volume.overlaps(&b) && !volume.overlaps(&book.bounds(p)),
                            "{h:?} {gun:?} station {n} overlaps {}",
                            other.slot
                        );
                    }
                }
            }
        }
    }
}

impl Catalog {
    /// Some custom primary combinations have no authored turret socket.
    /// Use a short central riser instead of the general cargo rail.
    pub(super) fn bearing(&self, h: Hull, kind: Part, stations: &mut Vec<Mount>, bars: &mut Vec<Brace>) {
        let Some(frame) = stations.iter().find(|p| p.slot == "frame") else {
            return;
        };
        let bounds = self.bounds(frame);
        let y = stations
            .iter()
            .map(|p| self.bounds(p).max.y)
            .fold(bounds.max.y, f32::max);
        let pin = Vec3::new(bounds.size().x * 0.065, y + bounds.size().z * 0.04, 0.);
        let width = bounds.size().z * 0.14;
        bars.push(Brace {
            from: Vec3::new(pin.x, bounds.max.y, 0.),
            to: pin,
            size: width,
        });
        let gun = &self.weapons[kind.key()];
        let scale = self.weapon_scale(h, kind);
        stations.push(Mount::deck(kind, "turret".into(), pin, gun.pivot, scale));
    }

    fn weapon_scale(&self, h: Hull, kind: Part) -> f32 {
        let [l, _, w] = self.envelopes[kind.key()];
        let (space, cap): (f32, f32) = match h {
            Hull::XS => (0.32, 0.52),
            Hull::S => (0.45, 0.62),
            Hull::M => (1.61, 0.94),
            Hull::L => (2.38, 1.0),
        };
        (space / l.max(w)).min(cap)
    }

    pub(super) fn outriggers(
        &self,
        h: Hull,
        parts: &[Part],
        extra: &[(usize, Option<usize>)],
        stations: &mut Vec<Mount>,
        bars: &mut Vec<Brace>,
    ) {
        let Some(body) = stations.iter().find(|p| p.slot == "frame") else {
            return;
        };
        let frame = self.bounds(body);
        let (width, extension, lift, shaft): (f32, f32, f32, f32) = match h {
            Hull::XS => return,
            Hull::S => (0.51, 0.27, 0.20, 0.017),
            Hull::M => (1.58, 0.71, 0.56, 0.049),
            Hull::L => (2.53, 0.98, 0.86, 0.069),
        };
        let mut edge = width;
        let mut level = frame.max.y;
        for mount in stations.iter() {
            let b = self.bounds(mount);
            edge = edge.max(b.min.z.abs()).max(b.max.z);
            if mount.gun_index().is_none() {
                level = level.max(b.max.y);
            }
        }
        let count = extra.len().min(h.gun_limit() - 1);
        for (i, &(gun, mag)) in extra.iter().take(count).enumerate() {
            let side = if i % 2 == 0 { 1. } else { -1. };
            let x = if count < 3 || (count == 3 && i == 1) {
                0.
            } else {
                frame.size().x * if i < 2 { 0.262 } else { -0.262 }
            };
            let kind = parts[gun];
            let scale = self.weapon_scale(h, kind);
            let pivot = self.weapons[kind.key()].pivot;
            let [l, _, w] = self.envelopes[kind.key()];
            // The magazine and cradle sit above the deck. The raised barrel
            // can pass over the tracks, but two turning turrets must not meet.
            let swept = (l * 0.5 + pivot.abs()).hypot(w * 0.5) * scale;
            let magazine = mag.map_or(0., |j| {
                self.envelopes[parts[j].key()][2] * (scale * 1.05).min(1.) * 0.5
            });
            let clearance = stations
                .iter()
                .find(|p| p.gun_index() == Some(0))
                .map_or(0., |p| {
                    let [length, _, width] = self.envelopes[&p.key];
                    let bearing = self.weapons[&p.key].pivot;
                    let center = p.matrix().transform_point3(Vec3::X * bearing);
                    let radius = (length * 0.5 + bearing.abs()).hypot(width * 0.5) * p.scale;
                    let reach = (radius + swept + shaft).powi(2) - (x - center.x).powi(2);
                    reach.max(0.).sqrt() + center.z * side - edge
                });
            let span = (swept * 0.76 + shaft)
                .max(extension)
                .max(magazine + shaft)
                .max(clearance);
            let z = (edge + span) * side;
            let socket = Vec3::new(x, frame.max.y - shaft, frame.size().z * 0.405 * side);
            let elbow = Vec3::new(x, level + 1.25 * shaft, socket.z);
            let heel = Vec3::new(x, elbow.y, z);
            let saddle = Vec3::new(x, heel.y + lift, z);
            for (from, to) in [(socket, elbow), (elbow, heel), (heel, saddle)] {
                bars.push(Brace {
                    from,
                    to,
                    size: shaft,
                });
            }
            // Only a narrow weld at the elbow and a small crossbar under the magazine.
            bars.push(Brace {
                from: heel - Vec3::X * shaft,
                to: heel + Vec3::X * shaft,
                size: shaft * 1.54,
            });
            bars.push(Brace {
                from: saddle - Vec3::X * shaft * 1.7,
                to: saddle + Vec3::X * shaft * 1.7,
                size: shaft * 1.35,
            });
            let mut pin = saddle + Vec3::Y * shaft * 0.68;
            if let Some(j) = mag {
                let mag = parts[j];
                let mag_scale = (scale * 1.05).min(1.0);
                stations.push(Mount::deck(
                    mag,
                    format!("exposed-mag-{}", i + 1),
                    pin,
                    0.,
                    mag_scale,
                ));
                pin.y += self.envelopes[mag.key()][1] * mag_scale;
            }
            let top = pin + Vec3::Y * shaft * 0.81;
            bars.push(Brace {
                from: pin,
                to: top,
                size: shaft * 1.72,
            });
            stations.push(Mount::deck(
                kind,
                format!("outrigger-{}", i + 1),
                top,
                pivot,
                scale,
            ));
        }
    }
}
