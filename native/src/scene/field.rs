use super::{
    Key, Renderer, Scene,
    camera::Camera,
    frame::{Actor, Sample},
    gpu::Gpu,
    lights,
    motion::{self, Pose},
    paint,
    workshop::Bay,
};
use crate::profile::Quality;
use egui::TextureId;
use glam::{Mat4, Vec3, Vec4};
use std::collections::BTreeMap;
use std::f32::consts::PI;
use w22_protocol::{
    catalog::Part,
    math::{BATCH, HZ},
    orders::Op,
    state::{Body, View},
    terrain::{BAY_LIMIT, TRANSFER_TICKS, Workshop},
};

fn orientation(shop: &Workshop) -> Mat4 {
    Mat4::from_rotation_y(shop.sy as f32 * (PI * 0.5))
}

fn slab(g: &mut Gpu, world: Mat4) {
    let mut pad = |x: f32, z: f32, w: f32, d: f32, top: f32, color: Vec3| {
        let transform = world
            * Mat4::from_translation(Vec3::new(x, top - 0.09, z))
            * Mat4::from_scale(Vec3::new(w, 0.18, d));
        // The reserved foundation belongs to this player. Only the concrete
        // ignores the visibility texture, never the surrounding terrain.
        let kind = if w > 15. && d < 7. { 7.25 } else { 7. };
        g.draw(&Key::Cube, transform, color, kind, 1.);
    };
    let dark = Vec3::new(0.030, 0.048, 0.079);
    let mid = Vec3::new(0.082, 0.123, 0.186);
    let steel = Vec3::new(0.168, 0.226, 0.288);
    let amber = Vec3::new(0.88, 0.389, 0.058);
    pad(0., 0., 16., 33.2, 0.040, dark);
    for i in -2..=2 {
        let z = i as f32 * 6.4;
        pad(0., z, 15.78, 6.21, 0.07, mid * if i % 2 == 0 { 1. } else { 0.87 });
        for s in [-1., 1.] {
            pad(7.76 * s, z, 0.125, 5.92, 0.078, steel);
            pad(-0.2, z + 2.31 * s, 13.8, 0.146, 0.079, dark);
            pad(-0.2, z + 2.11 * s, 13.8, 0.065, 0.081, steel);
            for cross in [-3.4, 1.3, 5.7] {
                pad(cross, z + 2.59 * s, 0.19, 0.48, 0.084, steel);
            }
            for edge in [-1., 1.] {
                pad(7.47 * s, z + 2.7 * edge, 0.65, 0.135, 0.085, amber);
            }
        }
    }
}

fn base(g: &mut Gpu, cam: &Camera, b: Body, q: Quality, t: f32) {
    if b.hp <= 0 || !cam.contains(b.at, 10400) {
        return;
    }
    let origin = Mat4::from_translation(cam.world(b.at, 0.));
    let matrix = origin * Mat4::from_scale(Vec3::new(1.57, 1.08, 1.57));
    let key = Key::model("center", g.model_tier(q, 12540. * cam.scale));
    let side = paint(b.paint);
    motion::contact(
        g,
        origin * Mat4::from_translation(Vec3::Y * 0.044),
        9.2,
        9.2,
        0.78,
    );
    if q.shadows == 0 {
        motion::footprint(
            g,
            Mat4::from_translation(cam.world(b.at, 69.)),
            5.95,
            5.86,
            4.7,
            0.519,
        );
    }
    g.articulate(&key, matrix, side, Vec4::Y, |node| {
        if matches!(node.name.as_str(), "Signal tower" | "Array") {
            node.local * Mat4::from_rotation_y(t * 0.78)
        } else {
            node.local
        }
    });
    let pos = origin * Mat4::from_translation(Vec3::Y * 6.49);
    motion::spot(g, pos, [0.49, 0.49], side, (0.5 + 0.5 * (t * 2.9).sin()).powi(5));
}

fn unit_matrix(a: &Actor, cam: &Camera) -> Mat4 {
    chassis(a.body, a.heading, cam, a.pose.time, a.speed)
}
pub(super) fn chassis(b: Body, yaw: f32, cam: &Camera, time: f32, speed: f32) -> Mat4 {
    if b.riding != 0 {
        return Mat4::from_translation(cam.world(b.at, b.lift as f32)) * Mat4::from_rotation_y(-yaw);
    }
    let mut center = cam.world(b.at, b.lift as f32);
    let orientation = Mat4::from_rotation_y(-yaw);
    if b.air && b.lift > 0 {
        center.y += 0.056 * (time * 2.7).sin();
        Mat4::from_translation(center) * orientation * Mat4::from_rotation_z(-0.057 * speed)
    } else {
        let d = (b.radius as f32 * 0.78).max(500.);
        let (x, z) = ((d * yaw.cos()) as i64, (d * yaw.sin()) as i64);
        let alt = |u, v| cam.map.ground(b.at.offset(u, v)) as f32;
        let (front, rear, right, left) = (alt(x, z), alt(-x, -z), alt(-z, x), alt(z, -x));
        center.y = center.y.max((front + rear + right + left) * 0.00025);
        Mat4::from_translation(center)
            * orientation
            * Mat4::from_rotation_x((left - right).atan2(d * 2.))
            * Mat4::from_rotation_z((front - rear).atan2(d * 2.))
    }
}

pub struct Display<'a> {
    pub camera: &'a Camera,
    pub state: &'a View,
    pub frame: &'a Sample<'a>,
    pub quality: Quality,
    pub dt: f32,
    pub reduced: bool,
    pub opened: bool,
    pub pixels: f32,
}
impl Renderer {
    pub fn field(&mut self, display: Display<'_>) -> TextureId {
        let Display {
            camera: cam,
            state: v,
            frame,
            quality: q,
            dt,
            opened,
            reduced,
            pixels,
        } = display;
        let g = &mut self.gpu;
        let q = g.quality(q);
        let time = frame.tick / HZ as f32;
        g.begin(q, Some(&cam.map), &v.grid);
        g.clip_terrain(cam);
        g.draw(&Key::Terrain, Mat4::IDENTITY, Vec3::ONE, 1., 1.);
        let mut sources = BTreeMap::new();
        self.waiting_units.clear();
        self.payloads.sync(v);
        self.salvage.sync(v);
        if q.effects > 0 {
            self.prints.sync(v, &mut self.rigs);
        }
        if !cam.icons {
            super::quarry::scree(g, cam, q.materials, &v.shop.yard);
            if q.effects > 0 {
                self.prints.draw(g, cam, frame.tick);
            }
            for b in w22_companion::formation::visible_shafts(v, &cam.map) {
                if cam.contains(b.at, 19_000) {
                    super::shaft::draw(g, cam, b, q);
                }
            }
            for b in w22_companion::formation::visible_rocks(v, &cam.map) {
                if !cam.contains(b.at, 19000) {
                    continue;
                }
                let at = cam.world(b.at, 0.);
                super::quarry::foot(g, cam, b, q.materials);
                if q.shadows == 0 {
                    motion::footprint(
                        g,
                        Mat4::from_translation(at + Vec3::Y * 0.06),
                        b.w as f32 * 0.00106,
                        b.d as f32 * 0.00104,
                        b.h as f32 * 0.00072,
                        0.45,
                    );
                }
                let scale = Vec3::new(
                    b.w as f32 / 3500.,
                    (b.h as f32 + 350.) / 6000.,
                    b.d as f32 / 2500.,
                );
                let root = Mat4::from_translation(at - Vec3::Y * 0.35)
                    * Mat4::from_rotation_y((b.id % 2) as f32 * PI);
                let lod = g.model_tier(q, b.w as f32 * cam.scale * 1.1).min(1);
                g.draw(
                    &Key::model("outcrop", lod),
                    root * Mat4::from_scale(scale),
                    Vec3::ONE,
                    0.,
                    1.,
                );
                motion::contact(
                    g,
                    Mat4::from_translation(at + Vec3::Y * 0.045),
                    b.w as f32 * 0.00155,
                    b.d as f32 * 0.00158,
                    0.78,
                );
            }
            for p in &v.piles {
                if v.tick - p.seen >= BATCH || !cam.contains(p.at, 3800) {
                    continue;
                }
                if let Some(cart) = p.cart {
                    let tier = g.model_tier(
                        q,
                        2. * w22_protocol::state::Trailer::shape(cart.kind).0 as f32 * cam.scale,
                    );
                    super::trolley::loose(g, cam, v, cart, tier);
                    continue;
                }
                let height = self.salvage.height(p.id, frame.tick, reduced);
                if height < 0.006 {
                    continue;
                }
                let radius = height.sqrt();
                let name = ["pile-1", "pile-2", "pile-3"][p.id.rem_euclid(3) as usize];
                let key = Key::model(name, g.model_tier(q, 4750. * cam.scale));
                let at = cam.world(p.at, 0.);
                super::quarry::scrap(g, cam, p.at, q.materials, height);
                if q.shadows == 0 {
                    motion::footprint(
                        g,
                        Mat4::from_translation(at + Vec3::Y * 0.029),
                        2.13 * radius,
                        2.13 * radius,
                        height * 1.65,
                        0.464 * radius,
                    );
                }
                let world = Mat4::from_translation(at)
                    * Mat4::from_rotation_y(p.id as f32 * 1.196)
                    * Mat4::from_scale(Vec3::new(radius, height, radius));
                g.draw(&key, world, Vec3::ONE, 0., 1.);
                motion::contact(
                    g,
                    Mat4::from_translation(at + Vec3::Y * 0.016),
                    3.7 * radius,
                    3.54 * radius,
                    0.72 * radius,
                );
            }
            base(g, cam, v.center, q, time);
            for enemy in v.contacts.iter().filter(|c| c.visible && c.body.hull.is_none()) {
                base(g, cam, enemy.body, q, time);
            }
            if cam.contains(v.shop.yard.at, 19400) {
                slab(
                    g,
                    Mat4::from_translation(cam.world(v.shop.yard.at, 0.)) * orientation(&v.shop),
                )
            }
            let buildings = std::iter::once((v.side, &v.shop)).chain(
                v.shops
                    .iter()
                    .filter(|b| v.tick - b.seen < BATCH && b.side != v.side)
                    .map(|b| (b.side, &b.shop)),
            );
            for (side, shop) in buildings {
                if !cam.contains(shop.hall.at, 19500) {
                    continue;
                }
                let own = side == v.side;
                let mut slots = [Bay::default(); BAY_LIMIT];
                let Some(active) = slots.get_mut(..shop.lanes.len()) else {
                    continue;
                };
                if own {
                    for (here, line) in active.iter_mut().zip(&v.lines) {
                        *here = Bay::own(line, v.tick, frame.tick);
                    }
                } else {
                    for (here, lane) in active.iter_mut().zip(&shop.lanes) {
                        let passing = frame
                            .actors
                            .iter()
                            .any(|a| a.body.side == side && !a.body.air && a.body.at.dist(lane.exit) < 4300);
                        *here = Bay::observed(passing);
                    }
                }
                if shop.sx * shop.sy < 0 {
                    active.reverse()
                }
                let face = orientation(shop);
                let root = Mat4::from_translation(cam.world(shop.hall.at, 100.)) * face;
                motion::contact(
                    g,
                    root * Mat4::from_translation(Vec3::Y * 0.008),
                    12.65,
                    2.4 + shop.hall.w as f32 * 0.00142,
                    0.85,
                );
                if q.shadows == 0 {
                    motion::footprint(g, root, 8.35, 0.396 + shop.hall.w as f32 * 0.0011, 6.35, 0.574);
                }
                let tier = g.model_tier(q, 16000. * cam.scale);
                let hall = &mut self.halls[side];
                hall.draw(
                    g,
                    root,
                    paint(v.deployment.colors[side]),
                    tier,
                    active,
                    time,
                    dt,
                    own && opened,
                );
                if own {
                    for (i, (place, line)) in shop.lanes.iter().zip(&v.lines).enumerate() {
                        let Some(job) = line.job.as_ref().filter(|j| j.op == Op::Build) else {
                            continue;
                        };
                        let parts: Vec<Part> = job.items.iter().map(|i| i.kind).collect();
                        if let Some(rig) = self.rigs.fit(&parts) {
                            let Some(hull) = job.hull else { continue };
                            let left = job.remaining as f32
                                + if job.blocked {
                                    0.
                                } else {
                                    (v.tick as f32 - frame.tick).max(0.)
                                };
                            let progress = ((job.total as f32 - left)
                                / (job.total - TRANSFER_TICKS).max(1) as f32)
                                .clamp(0., 1.);
                            let k = (1. - left / TRANSFER_TICKS as f32).clamp(0., 1.);
                            let out = k * k * (3. - 2. * k);
                            let from = cam.world(place.at, 380.);
                            let exit = cam.world(shop.gate_for(i, hull), 0.);
                            let mut at = from.lerp(exit, out);
                            at.y = from.y + (exit.y - from.y) * ((out - 0.60) * 2.5).clamp(0., 1.);
                            let pose = Pose {
                                disabled: out == 0.,
                                time,
                                travel: -(exit - at).length(),
                                fold: 1.,
                                building: Some(progress),
                                ..Default::default()
                            };
                            motion::unit(
                                g,
                                &self.rigs.book,
                                &rig,
                                Mat4::from_translation(at) * face,
                                paint(v.deployment.colors[side]),
                                tier.min(1),
                                cam.scale * 1000.,
                                pose,
                            );
                            if q.effects > 0 && !reduced && progress < 1. {
                                super::effects::spark(
                                    g,
                                    at + Vec3::Y * rig.bounds.max.y,
                                    time,
                                    job.id,
                                    1.,
                                    5,
                                );
                            }
                        }
                    }
                }
            }
            self.payloads.draw(g, cam, frame.tick, q.models);
            let fleet_lod = g.model_tier(q, 3940. * cam.scale);
            self.salvage
                .depot
                .draw(g, cam, v, frame.tick, fleet_lod, &mut self.rigs, reduced);
            let mut parts = Vec::new();
            // The projected width, including render scale, determines whether
            // the field can resolve individual links and fasteners. Workshop
            // previews and close cameras still use their full model levels.
            let raster = pixels * q.scale as f32 * 0.01;
            for actor in &frame.actors {
                let b = actor.body;
                if !cam.contains(b.at, if b.air { 23800 } else { 7600 })
                    && !(b.trailer.is_some() && self.salvage.trolleys.in_view(b.id, cam))
                {
                    continue;
                }
                let Some(rig) = self.rigs.fit(actor.parts(&mut parts)) else {
                    self.waiting_units.insert(b.id);
                    continue;
                };
                let size = rig.bounds.size();
                let ppm = cam.scale * 1000.;
                let width = size.x * ppm * raster;
                let tier = if width < 96. { 0 } else { g.model_tier(q, width) };
                let world = unit_matrix(actor, cam);
                let foot =
                    Mat4::from_translation(cam.world(b.at, 46.)) * Mat4::from_rotation_y(-actor.heading);
                let shade = if b.lift > 480 { 0.25 } else { 0.81 };
                motion::contact(g, foot, size.x * 0.71, size.z * 0.74, shade);
                if q.shadows == 0 && b.lift < 480 {
                    motion::footprint(g, foot, size.x * 0.49, size.z * 0.549, size.y, 0.44);
                }
                let mut pose = actor.pose;
                if reduced {
                    pose.time = 0.;
                    pose.handling = false;
                } else if !pose.disabled {
                    pose.grips = self.salvage.grips(b.id, frame.tick);
                    if pose.grips.iter().any(Option::is_some)
                        || actor.unit().is_some_and(|u| {
                            u.queue.iter().any(|task| {
                                task.running
                                    && matches!(
                                        task.kind,
                                        w22_protocol::state::TaskKind::Load
                                            | w22_protocol::state::TaskKind::Inspect
                                    )
                            })
                        })
                    {
                        pose.handling = false;
                        pose.fold = 0.61;
                    }
                }
                let drawn = motion::unit(g, &self.rigs.book, &rig, world, paint(b.paint), tier, ppm, pose);
                if !drawn.frame {
                    self.waiting_units.insert(b.id);
                }
                for (index, gun) in drawn.origins.into_iter().enumerate() {
                    if let Some(origin) = gun {
                        sources.insert((b.id, index + 1), origin);
                    }
                }
                let own = actor.unit();
                let open = self.salvage.deployment(b.id, frame.tick, reduced);
                if open > 0. && own.is_none_or(|u| u.linked) {
                    super::freight::Freight {
                        book: &self.rigs.book,
                        cargo: own.map_or(&[][..], |u| u.cargo.as_slice()),
                        raw: own.map_or([0; 2], |u| [u.systems.metal, u.systems.electronics]),
                        anonymous: own.is_none(),
                        color: b.paint,
                        hold: rig.hold,
                        world,
                        grips: pose.grips,
                        ppm,
                        open,
                        detailed: tier > 0 && ppm >= 30.,
                    }
                    .draw(g);
                }
                if let Some(u) = own {
                    super::effects::systems(g, world, u, frame.tick, q.effects, reduced)
                }
                if b.trailer.is_some() {
                    self.salvage.trolleys.draw(
                        g,
                        cam,
                        super::trolley::Tow {
                            body: b,
                            world,
                            anchor: rig.rear_socket,
                            tier,
                            tick: frame.tick,
                            reduced,
                        },
                    );
                }
                if actor.speed > 0. && !b.air && q.effects > 0 && !reduced {
                    let n = if q.effects == 2 { 10 } else { 4 };
                    for i in 0..n {
                        let f = (time * 1.52 + i as f32 * 0.382).fract();
                        let sign = if i % 2 == 0 { 1. } else { -1. };
                        let r = (0.15 + f * 0.81) * size.z.min(2.);
                        let plume = world
                            * Mat4::from_translation(Vec3::new(
                                -size.x * 0.4 - f * 2.7,
                                f * 0.35 + 0.12,
                                sign * size.z * 0.42,
                            ));
                        motion::spot(
                            g,
                            plume,
                            [1.52 * r, r],
                            Vec3::new(0.62, 0.555, 0.48),
                            0.23 * (1. - f) * actor.speed,
                        );
                    }
                }
            }
        }
        let eye = Vec3::new(0., cam.cos, cam.sin);
        let up = Vec3::new(0., cam.sin, -cam.cos);
        let aspect = cam.area.width() / cam.area.height().max(1.);
        let at = cam.world(cam.at, 0.);
        let view = super::camera(at, eye, up, cam.span * 0.001, aspect, 1250.);
        let (near, far) = lights(at, cam.span * 0.001 * aspect.max(1.) * 1.13, q);
        let flash = self
            .barrage
            .draw(g, cam, v, frame.tick, &sources, q.effects, reduced);
        // Keep full-size output on high-DPI screens. Spend the spare pixel
        // budget on close-up edges only in the manual high quality range.
        let mut scale = q.scale as f32 * 0.01 * pixels;
        if !cam.icons && q.scale == 100 && q.models >= 2 && q.materials >= 2 && q.lights >= 2 {
            let area = cam.area.width() * cam.area.height() * scale * scale;
            scale *= (6_300_000.0 / area.max(1.)).sqrt().clamp(1., 1.4);
        }
        let width = (cam.area.width() * scale).round().max(1.) as u32;
        let height = (cam.area.height() * scale).round().max(1.) as u32;
        let metres = 1. / (cam.scale * 1000. * scale);
        let level = (512. * 2f32.powi(q.materials as i32) * 0.047 * metres).log2();
        let ground_lod = (1024. / 25. * metres).log2();
        let shadows = if cam.icons { 0. } else { q.shadows as f32 };
        let scene = Scene {
            view,
            light_near: near,
            light_far: far,
            eye: eye.extend(time),
            quality: Vec4::new(
                q.materials as f32,
                q.lights as f32,
                shadows,
                if cam.icons { 2. } else { 0. },
            ),
            flash,
            volume: Vec4::new(metres, ground_lod, 0., level),
        };
        g.render([width, height], scene)
    }
}
