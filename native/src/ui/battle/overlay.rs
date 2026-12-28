use super::*;
use egui::{Shape, epaint::EllipseShape};
use std::f32::consts::TAU;

pub(super) const INK: Color = Color::from_rgba_premultiplied(15, 18, 19, 224);
use super::labels::{Labels, Priority};
mod symbols;
use symbols::Outline;

fn ring(p: &Pen<'_>, at: Pos2, radius: Vec2, s: f32, color: Color, time: f32) {
    let line = |r, w, c| {
        p.p.add(EllipseShape::stroke(at, r, Stroke::new(w, c)));
    };
    line(radius, 3.8 * s, INK);
    line(radius, 1.66 * s, color);
    let r = radius + Vec2::splat(4.5 * s);
    for i in 0..4 {
        let angle = time * 0.39 + TAU * i as f32 / 4.;
        let points = (0..=7)
            .map(|j| {
                let t = angle + j as f32 * 0.043;
                at + vec2(t.cos() * r.x, t.sin() * r.y)
            })
            .collect::<Vec<_>>();
        p.p.add(Shape::line(points, Stroke::new(2.16 * s, color)));
    }
}
fn flag(p: &Pen<'_>, at: Pos2, s: f32, color: Color) {
    p.p.circle_filled(at, 3. * s, color);
    p.icon("flag", at + vec2(8., -13.) * s, 22. * s, color);
}
// Draw only the outer arcs of the service discs. The boundary follows the
// actual line centres, so extending the shop does not move the old gate.
fn yard_boundary(p: &Pen<'_>, cam: &Camera, v: &View, radius: i64, s: f32, ink: Color) {
    let r = radius as f32;
    let lanes = &v.shop.lanes;
    let at = |i: usize| lanes[if v.shop.sx > 0 { i } else { lanes.len() - 1 - i }].at;
    for i in 0..lanes.len() {
        let center = at(i);
        if !cam.contains(center, radius) {
            continue;
        }
        let bound = |j| (((at(j).x - center.x) as f32) / (2. * r)).clamp(-1., 1.).acos();
        let start = if i + 1 == lanes.len() { 0. } else { bound(i + 1) };
        let stop = if i == 0 { TAU * 0.5 } else { bound(i - 1) };
        let steps = ((stop - start) * 18.).ceil().max(3.) as i32;
        for sign in [-1., 1.] {
            let path: Vec<_> = (0..=steps)
                .map(|k| {
                    let t = start + (stop - start) * (k as f32 / steps as f32);
                    cam.project(
                        center.offset((r * t.cos()).round() as i64, (r * t.sin() * sign).round() as i64),
                        0,
                    )
                })
                .collect();
            p.p.add(Shape::line(
                path.clone(),
                Stroke::new(2.9 * s, INK.gamma_multiply(0.62)),
            ));
            p.p.add(Shape::line(path, Stroke::new(1.33 * s, ink.gamma_multiply(0.83))));
        }
    }
}

// Limit the number of segments to what can actually reach the screen.
// Preserve the dash phase when the camera moves across a long route.
fn visible_segment(area: Rect, a: Pos2, delta: Vec2) -> Option<(f32, f32)> {
    let (mut lo, mut hi) = (0.0_f32, 1.0_f32);
    for dim in 0..2 {
        if delta[dim].abs() < f32::EPSILON {
            if a[dim] < area.min[dim] || a[dim] > area.max[dim] {
                return None;
            }
            continue;
        }
        let enter = (area.min[dim] - a[dim]) / delta[dim];
        let exit = (area.max[dim] - a[dim]) / delta[dim];
        lo = lo.max(enter.min(exit));
        hi = hi.min(enter.max(exit));
        if lo > hi {
            return None;
        }
    }
    Some((lo, hi))
}
pub(super) fn trail(p: &Pen<'_>, a: Pos2, b: Pos2, color: Color, s: f32, dashed: bool) {
    let delta = b - a;
    let visible = p.p.clip_rect().expand(13. * s);
    let Some((lo, hi)) = visible_segment(visible, a, delta) else {
        return;
    };
    let length = delta.length();
    if length < 2. {
        return;
    }
    let line = |start, end| {
        p.p.line_segment([start, end], Stroke::new(s * 3.4, INK));
        p.p.line_segment([start, end], Stroke::new(s * 1.73, color));
    };
    if dashed {
        let steps = (length / (13. * s)).floor().max(1.);
        let d = delta / steps;
        for i in (steps * lo).floor() as usize..(steps * hi).ceil() as usize {
            line(a + d * i as f32, a + d * (i as f32 + 0.65))
        }
    } else {
        line(a + lo * delta, a + hi * delta)
    }
    if length > 20. * s && visible.contains(b) {
        let dir = delta / length;
        let side = dir.rot90();
        let tip = b - dir * s * 4.;
        for sign in [-1., 1.] {
            line(tip, tip + (side * sign * 4. - dir * 8.) * s)
        }
    }
}
pub(super) fn icon(u: &Unit) -> &'static str {
    if u.body.air {
        "ship"
    } else if u.body.weapon.is_some() {
        "attack"
    } else if u.component(Part::Manipulator) {
        "load"
    } else {
        "wave"
    }
}
pub(super) fn health(p: &Pen<'_>, at: Pos2, s: f32, w: f32, hp: i64, total: i64, color: Color) {
    let ratio = (hp as f32 / total.max(1) as f32).clamp(0., 1.);
    let r = Rect::from_center_size(at, vec2(w, 5.75 * s));
    p.p.rect_filled(r, 2. * s, INK);
    let mut b = r.shrink(1.35 * s);
    b.max.x = b.left() + ratio * b.width();
    p.p.rect_filled(
        b,
        1. * s,
        if ratio < 0.25 {
            RED
        } else if ratio < 0.59 {
            AMBER
        } else {
            color
        },
    );
}

impl Battle {
    fn routes(&self, v: &View, p: &Pen<'_>, sample: &Sample, s: f32) {
        let cam = &self.cam;
        for u in self.units(v).take(16) {
            let b = sample.actor(u.body.id).map_or(u.body, |a| a.body);
            let mut last = cam.project(b.at, b.lift);
            let mut count = 0;
            for step in u.queue.iter().filter(|t| t.kind == TaskKind::Move) {
                for point in step.route.iter().copied().chain(step.to).take(3) {
                    let to = cam.project(point, 0);
                    if to.distance(last) < 4. * s {
                        continue;
                    }
                    trail(p, last, to, BLUE, s, false);
                    p.p.circle(to, 3.4 * s, DARK, Stroke::new(s * 1.6, BLUE));
                    last = to;
                    count += 1;
                    if count == 2 {
                        break;
                    }
                }
                if count == 2 {
                    break;
                }
            }
            if let Some(goal) = self.march.goal(u.body.id) {
                let to = cam.project(goal, 0);
                if cam.contains(goal, 2000) {
                    trail(p, last, to, GREEN, s, true);
                    p.p.circle(to, 5. * s, DARK, Stroke::new(s * 1.6, GREEN));
                }
            }
            if let Some(program) = u.program {
                if program.op == Op::Collect
                    && let Some(pile) = v.site(program.target)
                {
                    use w22_protocol::state::Stage;
                    let site = cam.project(pile.at, 0);
                    let store = cam.project(v.shop.receiving(), 0);
                    match program.stage {
                        Stage::Out if count == 0 => trail(p, last, site, BLUE, s, false),
                        Stage::Back if count == 0 => trail(p, last, store, BLUE, s, false),
                        Stage::Inspect | Stage::Load if program.repeat && !pile.empty => {
                            trail(p, site, store, GREEN, s, true);
                        }
                        // A returning collector has an actual route already.
                        // Keep the landing area clear of duplicate route marks.
                        _ => {}
                    }
                }
                if program.op == Op::Patrol {
                    trail(
                        p,
                        cam.project(program.a, 0),
                        cam.project(program.b, 0),
                        BLUE,
                        s,
                        true,
                    )
                }
            }
            for a in u.stations() {
                if a.target == 0 || u.stations().take(a.number - 1).any(|p| p.target == a.target) {
                    continue;
                }
                let Some(target) = v.contact(a.target).filter(|c| c.visible) else {
                    continue;
                };
                trail(
                    p,
                    cam.project(b.at, b.lift + b.height),
                    cam.project(target.body.at, target.body.lift + target.body.height / 2),
                    RED,
                    s,
                    true,
                )
            }
        }
        if let Some(rally) = v.rally {
            flag(p, cam.project(rally, 0), s, BLUE)
        }
        if let Some((point, when, op)) = self.target {
            let dt = when.elapsed().as_secs_f32();
            if dt < 0.82 {
                if self.arrival.len() > 1 {
                    for &(_, at) in &self.arrival {
                        if cam.contains(at, 2000) {
                            p.p.add(EllipseShape::stroke(
                                cam.project(at, 0),
                                vec2(4., 4. * cam.cos) * s,
                                Stroke::new(1.35 * s, BLUE.gamma_multiply(1. - dt)),
                            ));
                        }
                    }
                }
                let target = cam.project(point, 0);
                let r = (9. + dt * 24.) * s;
                let c = if matches!(op, Op::Attack | Op::Salvo) {
                    RED
                } else {
                    BLUE
                };
                p.p.add(EllipseShape::stroke(
                    target,
                    vec2(r, r * cam.cos),
                    Stroke::new(1.7 * s, c.gamma_multiply(1. - dt)),
                ));
            }
        }
    }
    pub(super) fn overlay(
        &self,
        ui: &Ui,
        v: &View,
        pen: &Pen<'_>,
        frame: &Sample,
        r: Frames,
        replay: bool,
        loading: &std::collections::BTreeSet<Id>,
    ) {
        let s = r.s;
        let p = &pen.clip(r.area);
        let cam = &self.cam;
        let time = frame.tick / HZ as f32;
        let selected = |f| self.focus == Some(f) || self.hover == Some(f);
        let labels = ui.input(|i| i.modifiers.alt);
        let mut captions = Labels::new(r.area, s, self.groups.iter().filter(|g| !g.is_empty()).count());
        symbols::legend(p, cam, TEAM[v.center.paint], s);
        self.show_ranges(ui, v, p, frame, r);
        if selected(Focus::Workshop) {
            use w22_protocol::state::{CARRIER_MM, RECEIVING_MM};
            yard_boundary(p, cam, v, RECEIVING_MM, s, GREEN);
            if labels || self.hover == Some(Focus::Workshop) {
                yard_boundary(p, cam, v, CARRIER_MM, s, AMBER);
            }
        }
        self.routes(v, p, frame, s);
        let cursor = ui
            .input(|i| i.pointer.hover_pos())
            .filter(|pos| r.area.contains(*pos));
        for b in w22_companion::formation::visible_shafts(v, &cam.map) {
            if !cam.contains(b.at, 12_000) {
                continue;
            }
            let at = cam.project(b.at, b.h / 2);
            let size = vec2(2. * b.w as f32, 2. * b.d as f32 * cam.cos + b.h as f32) * cam.scale;
            let hot = self.hover.is_none()
                && cursor
                    .is_some_and(|p| Rect::from_center_size(at, size.max(vec2(18., 18.) * s)).contains(p));
            if cam.icons {
                Outline::Round.draw(p, at, "shop", 9. * s, TITANIUM, hot);
            }
            if hot || labels {
                captions.add(
                    at - vec2(0., size.y * 0.5 + 13. * s),
                    "shop",
                    if hot {
                        "Подземная шахта · Довоенный арсенал запечатан"
                    } else {
                        "Подземная шахта"
                    },
                    TITANIUM,
                    if hot {
                        Priority::Selected
                    } else {
                        Priority::Structure
                    },
                );
            }
        }
        for mark in &v.aim {
            if !cam.contains(mark.at, mark.radius) {
                continue;
            }
            let center = cam.project(mark.at, 90);
            let d = mark.radius as f32 * cam.scale;
            let size = vec2(d, d * cam.cos);
            p.p.add(EllipseShape::filled(
                center,
                size,
                Color::from_rgba_unmultiplied(255, 87, 21, 30),
            ));
            ring(p, center, size, s, AMBER, time * 0.43);
            captions.add(
                center,
                "warn",
                &format!("Опасная зона  ·  {} м", mark.radius / 1000),
                AMBER,
                Priority::Warning,
            );
        }
        let mut plots = std::collections::BTreeSet::new();
        for r in &v.radar {
            if !plots.insert(r.unit) || v.contact(r.unit).is_some_and(|c| c.visible) {
                continue;
            }
            let at = cam.project(r.at, r.altitude - cam.map.ground(r.at));
            let active = selected(Focus::Contact(r.unit));
            Outline::Round.draw(p, at, "ship", 11. * s, AMBER, active);
            if active || labels || self.selection.contains(&r.defense) {
                captions.add(
                    at - vec2(0., 24. * s),
                    "scan",
                    &format!("Радар  ·  № {}", r.unit),
                    AMBER,
                    if active {
                        Priority::Selected
                    } else {
                        Priority::Nearby
                    },
                )
            }
        }
        if labels || self.special == Mode::Relay {
            for u in v.units.iter().filter(|u| {
                u.linked
                    && u.relay != 0
                    && (self.selection.contains(&u.body.id) || u.component(Part::Locator))
            }) {
                let (a, h) = if u.relay == v.center.id {
                    (v.center.at, 3000)
                } else if let Some(node) = v.unit(u.relay) {
                    (node.body.at, node.body.lift)
                } else {
                    continue;
                };
                trail(
                    p,
                    cam.project(a, h),
                    cam.project(u.body.at, u.body.lift),
                    GREEN.gamma_multiply(0.61),
                    s,
                    true,
                );
            }
        }
        let filter = self
            .units(v)
            .find(|u| usable(u, Op::Filter))
            .map_or(&[][..], |u| u.filter.as_slice());
        for site in &v.piles {
            if site.empty || !cam.contains(site.at, 5500) {
                continue;
            }
            let recent = v.tick - site.seen < 6;
            let at = cam.project(site.at, 800);
            let marked = self.watch.marked(site.id);
            let highlight = selected(Focus::Pile(site.id)) || marked;
            let matches = sourcing::known_match(site, filter);
            let ink = match (recent, matches) {
                (true, true) => GREEN,
                (false, true) => rgb(0x73ad9c),
                (true, false) => AMBER,
                (false, false) => rgb(0x899fba),
            };
            if cam.icons || !recent {
                if highlight {
                    Outline::Round.draw(p, at, "box", 10. * s, ink, true)
                } else {
                    p.p.rect(
                        centred(at.x, at.y, if cam.icons { 6. * s } else { 9. * s }),
                        2. * s,
                        ink,
                        (s, INK),
                        StrokeKind::Outside,
                    );
                }
            } else {
                let size = vec2(2440., 2110.) * cam.scale;
                let frame = Rect::from_center_size(at, size * 2.);
                for corner in [
                    frame.left_top(),
                    frame.left_bottom(),
                    frame.right_top(),
                    frame.right_bottom(),
                ] {
                    let u = (at - corner).normalized();
                    let n = if highlight { 12. * s } else { 6. * s };
                    for d in [vec2(u.x.signum(), 0.), vec2(0., u.y.signum())] {
                        p.p.line_segment([corner, corner + d * n], Stroke::new(1.48 * s, ink));
                    }
                }
            }
            if marked {
                ring(
                    p,
                    at,
                    vec2(1., cam.cos) * (18. * s).max(3250. * cam.scale),
                    s,
                    GREEN,
                    time,
                );
            }
            if highlight || (labels || matches) && !cam.icons {
                let known = if site.items.is_empty() {
                    site.label.clone()
                } else {
                    format!(
                        "{} · {}{}",
                        site.label,
                        site.items.len(),
                        if site.more { "+" } else { "" }
                    )
                };
                captions.add(
                    at - vec2(0., 16. * s + 2360. * cam.scale),
                    if marked {
                        "pin"
                    } else if matches {
                        "filter"
                    } else {
                        "box"
                    },
                    &known,
                    ink,
                    if highlight {
                        Priority::Selected
                    } else {
                        Priority::Nearby
                    },
                );
            }
        }
        let center = |captions: &mut Labels, body: Body, focus: Focus| {
            if body.hp <= 0 || !cam.contains(body.at, 9000) {
                return;
            }
            let at = cam.project(body.at, 3000);
            let ink = TEAM[body.paint];
            if cam.icons {
                Outline::for_side(body.side, v.side).draw(p, at, "base", 12. * s, ink, selected(focus));
            } else {
                let pos = at - vec2(0., 5700. * cam.scale + 18. * s);
                captions.center(pos, body, body.side == v.side, selected(focus));
            }
        };
        center(&mut captions, v.center, Focus::Center);
        for c in &v.contacts {
            let b = c.body;
            if c.visible {
                if b.hull.is_none() {
                    center(&mut captions, b, Focus::Contact(b.id))
                }
            } else if !plots.contains(&b.id) && self.sightings.show(c) && cam.contains(b.at, 2000) {
                let at = cam.project(b.at, b.lift);
                let ink = TEAM[b.paint].gamma_multiply(0.66);
                Outline::Contact.draw(
                    p,
                    at,
                    if b.hull.is_some() { "eye" } else { "base" },
                    10. * s,
                    ink,
                    false,
                );
                if selected(Focus::Contact(b.id)) || labels {
                    captions.add(
                        at - vec2(0., 24. * s),
                        "clock",
                        &format!("{} с назад", (v.tick - c.seen) / HZ),
                        ink,
                        if selected(Focus::Contact(b.id)) {
                            Priority::Selected
                        } else {
                            Priority::Nearby
                        },
                    )
                }
            }
        }
        let shops = std::iter::once((v.side, &v.shop, true)).chain(
            v.shops
                .iter()
                .filter(|o| o.side != v.side)
                .map(|o| (o.side, &o.shop, v.tick - o.seen < 6)),
        );
        for (side, shop, seen) in shops {
            let h = shop.hall;
            if !cam.contains(h.at, 19500) {
                continue;
            }
            let at = cam.project(h.at, 3500);
            let hot = selected(if side == v.side {
                Focus::Workshop
            } else {
                Focus::Shop(side)
            });
            if cam.icons || !seen {
                Outline::for_side(side, v.side).draw(
                    p,
                    at,
                    "shop",
                    12. * s,
                    TEAM[v.deployment.colors[side]].gamma_multiply(if seen { 1. } else { 0.65 }),
                    hot,
                )
            } else {
                let label = if side == v.side {
                    format!(
                        "Цех · {} / {}",
                        v.lines.iter().filter(|l| l.job.is_some()).count(),
                        v.lines.len()
                    )
                } else {
                    "Цех противника".into()
                };
                let rear = cam.project(h.at.offset(0, shop.sy * h.d), if shop.sy < 0 { h.h } else { 0 });
                captions.add(
                    rear + vec2(0., shop.sy as f32 * 15. * s),
                    "shop",
                    &label,
                    TEAM[v.deployment.colors[side]],
                    if hot {
                        Priority::Selected
                    } else {
                        Priority::Structure
                    },
                );
                if side == v.side {
                    for (n, lane) in shop.lanes.iter().enumerate() {
                        let c = cam.project(lane.gate, if shop.sy > 0 { h.h } else { 0 });
                        let job = v.lines[n].job.as_ref();
                        let blocked = job.is_some_and(|j| j.blocked);
                        let color = if blocked {
                            RED
                        } else if job.is_some() {
                            AMBER
                        } else {
                            BLUE
                        };
                        let y = -shop.sy as f32;
                        let point = c + vec2(0., y * 12. * s);
                        for dx in [1., -1.] {
                            p.p.line_segment([c + vec2(dx * 5.1, 5.5 * y) * s, point], (1.86 * s, color));
                        }
                        if let Some(j) = job {
                            let at = cam.project(lane.at, 7000);
                            health(
                                p,
                                at,
                                s,
                                (5100. * cam.scale).clamp(8. * s, 60. * s),
                                j.total - j.remaining,
                                j.total,
                                color,
                            );
                            if blocked {
                                captions.add(
                                    point + vec2(0., 18. * y * s),
                                    "warn",
                                    &format!("Ворота {} заняты", n + 1),
                                    RED,
                                    Priority::Warning,
                                )
                            }
                        }
                    }
                }
            }
        }
        let escort = if self.selection.len() == 1 {
            self.lead(v)
                .and_then(|u| links::escort(v, u))
                .filter(|b| !b.center)
        } else {
            None
        };
        for a in &frame.actors {
            let b = a.body;
            if !cam.contains(b.at, 23900) {
                continue;
            }
            let selected = self.selection.contains(&b.id)
                || selected(if b.side == v.side {
                    Focus::Unit(b.id)
                } else {
                    Focus::Contact(b.id)
                });
            let ink = TEAM[b.paint];
            let ally = a.unit();
            let guarded = escort.as_ref().is_some_and(|x| x.id == b.id);
            let mark = if guarded {
                "guard"
            } else {
                ally.map_or(if b.air { "ship" } else { "attack" }, icon)
            };
            let at = cam.project(b.at, b.lift + b.height / 2);
            let eye = cam.project(b.at, b.lift);
            let radius = (b.radius as f32 * cam.scale * 1.12).max(10. * s);
            if cam.icons || loading.contains(&b.id) {
                Outline::for_side(b.side, v.side).draw(p, at, mark, 10. * s, ink, selected);
                continue;
            }
            if b.lift > 1800 && (selected || labels) {
                let ground = cam.project(b.at, 0);
                p.p.line_segment([eye, ground], (1.3 * s, ink.gamma_multiply(0.72)));
                p.p.circle_stroke(ground, 4. * s, (1.4 * s, ink));
            }
            if selected {
                ring(p, eye, vec2(radius, radius * cam.cos), s, ink, time)
            }
            let top = at - vec2(0., radius * cam.cos + 5.25 * s);
            health(
                p,
                top,
                s,
                (radius * 1.22).clamp(28. * s, 82. * s),
                b.hp,
                b.max_hp,
                if ally.is_some() { GREEN } else { RED },
            );
            captions.unit(top, radius, eye);
            if selected || guarded || labels || ally.is_some() && frame.actors.len() <= 6 {
                let name = ally
                    .map(|u| u.name.clone())
                    .unwrap_or_else(|| format!("Контакт · {}", b.id));
                captions.add(
                    top - vec2(0., 14. * s),
                    mark,
                    &name,
                    if guarded { GREEN } else { ink },
                    if selected || guarded {
                        Priority::Selected
                    } else {
                        Priority::Nearby
                    },
                )
            }
            if let Some(u) = ally {
                let off = top + vec2(radius * 0.69 + 5. * s, 0.);
                if !u.linked {
                    p.icon("signal", off, 14. * s, RED)
                } else if u.energy * 5 < u.max_energy {
                    p.icon("bolt", off, 14. * s, AMBER)
                } else if ammunition::empty(u) {
                    p.icon("ammo", off, 14. * s, RED)
                }
                if u.scan_until > v.tick {
                    let t = (time * 0.77).fract();
                    let d = t * u.sight() as f32 * cam.scale;
                    p.p.add(EllipseShape::stroke(
                        eye,
                        vec2(d, d * cam.cos),
                        Stroke::new(s * 2.7, BLUE.gamma_multiply(0.73 * (1. - t))),
                    ));
                }
            }
        }
        if self.mode == Some(Op::Formation) && !replay {
            self.march_preview(ui, v, p, r, captions);
            return;
        }
        if self.custom.is_none()
            && let Some(mouse) = ui.input(|i| i.pointer.latest_pos())
        {
            if let Some(start) = self.dragging {
                p.p.rect(
                    Rect::from_two_pos(start, mouse),
                    2.,
                    BLUE.gamma_multiply(0.125),
                    Stroke::new(1.6 * s, BLUE),
                    StrokeKind::Inside,
                );
            } else if r.area.contains(mouse) && !replay {
                if self.special == Mode::Relay {
                    let goal = cam.pick(mouse).bounded(0);
                    let start = w22_orders::relay::origin(v, &self.selection, goal);
                    let chain = w22_orders::relay::positions(start, goal);
                    let free = w22_orders::relay::deploy(v, &self.selection, goal).len();
                    let mut last = cam.project(start, 0);
                    for (n, pos) in chain.into_iter().enumerate() {
                        let at = cam.project(pos, 0);
                        let ink = if n < free { GREEN } else { AMBER };
                        trail(p, last, at, ink, s, true);
                        Outline::Round.draw(p, at, "signal", 11. * s, ink, false);
                        last = at;
                    }
                    trail(p, last, mouse, BLUE, s, true);
                }
                if (!self.selection.is_empty() && self.hover.is_some()
                    || self.mode.is_some()
                    || self.selection.is_empty()
                        && matches!(self.focus, Some(Focus::Center | Focus::Workshop)))
                    && self.filters.is_none()
                    && self.sheet.is_none()
                {
                    let op = self.context(v, self.hover);
                    let count = self
                        .units(v)
                        .filter(|u| {
                            if op == Op::Attack
                                && let Some(Focus::Contact(id)) = self.hover
                            {
                                self.targetable(v, u, id)
                            } else {
                                usable(u, op)
                            }
                        })
                        .count();
                    let mut ink = if matches!(op, Op::Attack | Op::Salvo) {
                        RED
                    } else {
                        BLUE
                    };
                    let mut hint = if let Mode::Mount(_, n) = self.special {
                        format!("№{n} · {}", order_name(op))
                    } else if self.special != Mode::Normal {
                        match self.special {
                            Mode::Relay => "Цепь связи",
                            Mode::Component => "Выбрать узел",
                            Mode::Serial => "Выбрать деталь",
                            _ => "",
                        }
                        .into()
                    } else if op == Op::Supply
                        && let Some(Focus::Unit(id)) = self.hover
                        && let Some(item) = self.quick_stock(v, id)
                    {
                        ink = GREEN;
                        format!("Снарядить · №{}", item.id)
                    } else if count > 0 && count < self.selection.len() {
                        format!("{} · {}/{}", order_name(op), count, self.selection.len())
                    } else {
                        order_name(op).into()
                    };
                    if op == Op::Salvo {
                        let at = Self::destination(v, self.hover, cam.pick(mouse));
                        let d = 8000. * cam.scale;
                        let center = cam.project(at, 0);
                        let friendly = v.center.at.range2(at) < 8000 * 8000
                            || v.units
                                .iter()
                                .any(|u| !u.body.air && u.body.at.range2(at) < 8000 * 8000);
                        let airborne = matches!(self.hover,Some(Focus::Contact(id)) if v.contact(id).is_some_and(|c|c.visible&&c.body.air));
                        let spotter = v.units.iter().any(|u| {
                            u.linked
                                && u.online()
                                && u.component(Part::Locator)
                                && u.body.at.range2(at) <= u.sight().pow(2)
                        });
                        if friendly {
                            hint = "Свои в зоне залпа".into()
                        } else if airborne {
                            hint = "Только по земле".into()
                        } else if !spotter {
                            hint = "Нужен локатор".into()
                        } else {
                            ink = AMBER
                        }
                        ring(p, center, vec2(d, d * cam.cos), s, ink, time);
                        p.p.circle_stroke(center, 4. * s, Stroke::new(s * 1.6, ink));
                    }
                    let label = (mouse + vec2(52., 27.) * s)
                        .clamp(r.area.min + vec2(86., 18.) * s, r.area.max - vec2(86., 18.) * s);
                    captions.add(label, "mouse", &hint, ink, Priority::Pointer);
                }
            }
        }
        captions.draw(p);
    }
}
