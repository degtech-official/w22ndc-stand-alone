use glam::{EulerRot, Mat4, Quat, Vec3};
use serde::Deserialize;
use std::{collections::BTreeMap, f32::consts::PI};
use w22_protocol::catalog::{Hull, Part};

#[derive(Clone, Deserialize, Debug)]
pub struct Mount {
    pub key: String,
    pub slot: String,
    pub at: [f32; 3],
    pub scale: f32,
    pub yaw: f32,
    pub tilt: f32,
    pub roll: f32,
    pub f: Option<usize>,
}
impl Mount {
    pub fn matrix(&self) -> Mat4 {
        Mat4::from_scale_rotation_translation(
            Vec3::splat(self.scale),
            Quat::from_euler(EulerRot::XYZ, self.roll, self.yaw, self.tilt),
            Vec3::from(self.at),
        )
    }
    pub fn turret(&self, turn: f32, pivot: f32) -> Mat4 {
        let bearing = Vec3::X * pivot;
        self.matrix()
            * Mat4::from_translation(bearing)
            * Mat4::from_rotation_y(-turn)
            * Mat4::from_translation(-bearing)
    }
}
#[derive(Clone, Deserialize)]
pub struct Gun {
    pub pivot: f32,
    pub muzzle: [f32; 3],
    pub radius: f32,
}

#[derive(Deserialize)]
pub struct Catalog {
    parts: Vec<Mount>,
    exact: BTreeMap<String, Vec<usize>>,
    racks: BTreeMap<String, Vec<usize>>,
    pub hardware: Vec<[[u64; 2]; 2]>,
    pub envelopes: BTreeMap<String, [f32; 3]>,
    pub weapons: BTreeMap<String, Gun>,
}
#[derive(Clone, Copy, Debug)]
pub struct Bounds {
    pub min: Vec3,
    pub max: Vec3,
}
impl Bounds {
    pub fn empty() -> Self {
        Self {
            min: Vec3::splat(f32::MAX),
            max: Vec3::splat(f32::MIN),
        }
    }
    pub fn add(&mut self, point: Vec3) {
        self.min = self.min.min(point);
        self.max = self.max.max(point)
    }
    pub fn center(self) -> Vec3 {
        (self.min + self.max) * 0.5
    }
    pub fn size(self) -> Vec3 {
        self.max - self.min
    }
    fn overlaps(&self, b: &Self) -> bool {
        (self.max.min(b.max) - self.min.max(b.min)).min_element() > -0.0028
    }
}
#[derive(Clone)]
pub struct Brace {
    pub from: Vec3,
    pub to: Vec3,
    pub size: f32,
}
pub struct Layout {
    pub walker: bool,
    pub stations: Vec<Mount>,
    pub bounds: Bounds,
    pub posts: Vec<Brace>,
    #[cfg(test)]
    pub frame: Hull,
}
impl Catalog {
    pub fn read() -> Self {
        serde_json::from_slice(include_bytes!("../../../assets/layouts/catalog.json"))
            .expect("packaged coupling table")
    }
    fn bounds(&self, p: &Mount) -> Bounds {
        let d = Vec3::from(self.envelopes[&p.key]);
        let m = p.matrix();
        let mut b = Bounds::empty();
        for x in [-0.5, 0.5] {
            for y in [0., 1.] {
                for z in [-0.5, 0.5] {
                    b.add(m.transform_point3(Vec3::new(x, y, z) * d))
                }
            }
        }
        b
    }
    pub fn assemble(&self, parts: &[Part]) -> Option<Layout> {
        let h = parts.iter().find_map(|p| p.hull())?;
        let mut keys = parts.iter().map(|p| p.spec().key).collect::<Vec<_>>();
        keys.sort_unstable();
        let mut posts = vec![];
        let stations = if let Some(row) = self.exact.get(&keys.join("/")) {
            row.iter().map(|&i| self.parts[i].clone()).collect()
        } else {
            self.fit(h, parts, &mut posts)
        };
        let mut bounds = Bounds::empty();
        for p in &stations {
            let b = self.bounds(p);
            bounds.add(b.min);
            bounds.add(b.max)
        }
        let walker = h == Hull::XS && !parts.contains(&Part::Jet) && parts.contains(&Part::Tool);
        if walker {
            for s in [-1., 1.] {
                bounds.add(Vec3::new(s * 0.51, 0., s * 0.59));
                bounds.add(Vec3::new(0., 0.475, 0.))
            }
        }
        Some(Layout {
            #[cfg(test)]
            frame: h,
            stations,
            bounds,
            posts,
            walker,
        })
    }

    fn fit(&self, h: Hull, parts: &[Part], posts: &mut Vec<Brace>) -> Vec<Mount> {
        use Part::*;
        let n = |kind| parts.iter().filter(|&&p| p == kind).count();
        let size = h.kind().spec().key.trim_start_matches("hull-");
        let small = matches!(h, Hull::XS | Hull::S);
        let jets = if small { n(Jet).min(2) } else { 0 };
        let prefix = format!("{size}/{jets}/");
        let mut bank = Vec::new();
        let mut add = |category: &str| {
            if let Some(row) = self.racks.get(&(prefix.clone() + category)) {
                bank.extend(row.iter().copied())
            }
        };
        add("body");
        add("arms");
        let main = parts
            .iter()
            .find(|p| p.gun().is_some())
            .map_or("-", |k| k.spec().key);
        let plates = n(Plate) + n(PlateLight);
        let light = if n(PlateLight) == 1 && !small {
            "/light"
        } else {
            ""
        };
        add(&format!("deck/{main}/{plates}{light}"));
        add(&format!("energy/{}/{}", n(TractionCell), n(Cell)));
        for &k in parts {
            if k.ammo() || matches!(k, Tool | Contact | Drop | Bearing | Press | Rotor | Regulator) {
                add(k.spec().key)
            }
        }
        let mut positions = Vec::new();
        let mut occupied = vec![];
        let mut left = [0usize; 42];
        for &part in parts {
            left[part as usize] += 1
        }
        let mut allocate = |p: &Mount| {
            if let Some(&kind) = parts.iter().find(|k| k.spec().key == p.key) {
                let bounds = self.bounds(p);
                if left[kind as usize] == 0 || occupied.iter().any(|a: &Bounds| a.overlaps(&bounds)) {
                    return;
                }
                positions.push(p.clone());
                if p.slot != "frame" {
                    occupied.push(bounds)
                }
                left[kind as usize] -= 1;
            }
        };
        for i in bank {
            allocate(&self.parts[i])
        }
        if h == Hull::XS && jets == 0 && n(Tool) == 1 && n(Cpu) == 2 {
            // The spare controller slides out on the opposite side to the cell.
            let module = Mount {
                key: "cpu".into(),
                slot: "spare-controller".into(),
                at: [-0.027, 0.341, -0.193],
                scale: 0.402,
                yaw: PI,
                tilt: 0.,
                roll: 0.,
                f: None,
            };
            allocate(&module);
            if positions.last().is_some_and(|p| p.slot == "spare-controller") {
                for x in [-0.054, 0.] {
                    posts.push(Brace {
                        from: Vec3::new(x, 0.33, -0.131),
                        to: Vec3::new(x, 0.337, -0.217),
                        size: 0.010,
                    });
                }
            }
        }
        let (pitch, half, top, tube, count) = match h {
            Hull::XS => (0.164, 0.30, 0.49, 0.023, 3),
            Hull::S => (0.205, 0.505, 0.56, 0.026, 5),
            Hull::M => (0.618, 1.61, 1.38, 0.091, 5),
            Hull::L => (1.04, 2.565, 1.74, 0.13, 5),
        };
        // Add auxiliary loads to alternating port/starboard rail sockets.
        // The metal arm itself spans the inner attachment point and the bay.
        for &part in parts {
            if left[part as usize] == 0 || part.hull().is_some() {
                continue;
            }
            let key = part.spec().key;
            let [l, _, w] = self.envelopes[key];
            let scale = (pitch * 0.865 / l.max(w)).min(if small { 0.64 } else { 1. });
            for i in 0..192 {
                let sign = if i % 2 == 0 { -1. } else { 1. };
                let index = i / 2 % count;
                let x = (if index % 2 != 0 { 1. } else { -1. }) * ((index + 1) / 2) as f32 * pitch;
                let z = sign * (half + pitch * ((i / (2 * count)) as f32 + 0.62));
                let at = [x, top, z];
                let p = Mount {
                    key: key.into(),
                    slot: format!("aux-{i}"),
                    at,
                    yaw: PI,
                    tilt: 0.,
                    roll: 0.,
                    scale,
                    f: None,
                };
                let b = self.bounds(&p);
                if occupied.iter().any(|a| a.overlaps(&b)) {
                    continue;
                }
                let foot = Vec3::new(x, top * 0.6, sign * half * 0.51);
                let joint = Vec3::new(x, top - tube * 0.5, foot.z);
                posts.push(Brace {
                    from: foot,
                    to: joint,
                    size: tube,
                });
                posts.push(Brace {
                    from: joint,
                    to: Vec3::new(x, joint.y, z),
                    size: tube,
                });
                positions.push(p);
                occupied.push(b);
                left[part as usize] -= 1;
                break;
            }
        }
        let clearance = positions
            .iter()
            .filter(|p| p.slot != "turret")
            .map(|p| self.bounds(p).max.y)
            .fold(0., f32::max);
        for p in positions.iter_mut().filter(|p| p.slot == "turret") {
            let g = &self.weapons[&p.key];
            let min = clearance + if small { 0.009 } else { 0.042 } - (g.muzzle[1] - g.radius) * p.scale;
            if p.at[1] < min {
                let from = Vec3::from(p.at) - Vec3::X * g.pivot * p.scale;
                let to = Vec3::new(from.x, min, from.z);
                posts.push(Brace {
                    from,
                    to,
                    size: tube * 1.6,
                });
                p.at[1] = min
            }
        }
        positions
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use w22_protocol::catalog::{STARTER, defaults};

    #[test]
    fn a_service_walker_has_a_spare_socket_clear_of_the_leg_bearings() {
        use Part::*;
        let catalog = Catalog::read();
        let kit = [HullXs, Wave, Tool, Cpu, Cpu, Cell];
        let layout = catalog.assemble(&kit).unwrap();
        assert!(layout.walker);
        assert_eq!(layout.stations.len(), kit.len());
        let spare = layout
            .stations
            .iter()
            .find(|p| p.slot == "spare-controller")
            .unwrap();
        assert!(spare.at[2] < 0.);
        for p in &layout.stations {
            if p.slot != "spare-controller" && p.slot != "frame" {
                assert!(!catalog.bounds(spare).overlaps(&catalog.bounds(p)));
            }
        }
        assert!(!catalog.assemble(&[HullXs, Wave, Jet, Cpu, Cell]).unwrap().walker);
    }

    #[test]
    fn the_track_shoes_touch_ground_and_axle_housings_keep_clearance() {
        let catalog = Catalog::read();
        let mut kits: Vec<_> = defaults().into_iter().map(|b| b.parts).collect();
        kits.push(STARTER.to_vec());
        for parts in kits {
            let layout = catalog.assemble(&parts).unwrap();
            assert_eq!(layout.stations.len(), parts.len());
            for p in &layout.stations {
                let b = catalog.bounds(p);
                if p.key.starts_with("motor-") {
                    let min = match layout.frame {
                        Hull::S => 0.085,
                        Hull::M => 0.205,
                        Hull::L => 0.256,
                        _ => 0.,
                    };
                    assert!(b.min.y >= min, "{} grounded at {}", p.key, b.min.y);
                    assert!(p.f.is_some());
                }
                if p.slot.starts_with("running-") {
                    assert!(b.min.y.abs() < 0.0001)
                }
            }
        }
    }
    #[test]
    fn every_jet_is_horizontal_with_the_outlet_facing_aft() {
        let catalog = Catalog::read();
        for index in [0, 2] {
            let mut parts = defaults().remove(index).parts;
            for n in 1..=2 {
                let layout = catalog.assemble(&parts).unwrap();
                let jets: Vec<_> = layout.stations.iter().filter(|p| p.key == "jet").collect();
                assert_eq!(jets.len(), n);
                for p in jets {
                    let axis = p.matrix().transform_vector3(Vec3::X).normalize();
                    assert!(axis.x < -0.99999 && axis.y.abs() < 0.0001 && axis.z.abs() < 0.0001);
                    assert!(catalog.bounds(p).min.y > 0.04 && p.f.is_some());
                }
                parts.push(Part::Jet);
            }
        }
    }
    #[test]
    fn the_slew_axis_does_not_slide_when_the_turret_rotates() {
        let cat = Catalog::read();
        let mut b = defaults().remove(4);
        b.parts.retain(|p| p.gun().is_none() && !p.ammo());
        b.parts
            .extend([Part::GunPrecision, Part::AmmoAp, Part::Plate, Part::Plate]);
        let layout = cat.assemble(&b.parts).unwrap();
        let t = layout.stations.iter().find(|p| p.slot == "turret").unwrap();
        let pivot = cat.weapons[&t.key].pivot;
        let x = Vec3::X * pivot;
        for i in 0..360 {
            let rotated = t.turret((i as f32).to_radians(), pivot).transform_point3(x);
            assert!(rotated.distance(t.matrix().transform_point3(x)) < 0.0001);
        }
    }
}
