//! The same screen-to-map transform is used for painting, targeting and dragging.
//! Hover zoom is local to this control and leaves the field camera untouched.
use super::*;
use egui::{ColorImage, CursorIcon, Sense, TextureOptions};
use w22_protocol::state::GRID;

#[derive(Clone, Copy)]
pub(super) struct Lens {
    zoom: f32,
    pan: Vec2,
}
impl Default for Lens {
    fn default() -> Self {
        Self {
            zoom: 1.,
            pan: Vec2::ZERO,
        }
    }
}
impl Lens {
    fn view(self, area: Rect) -> Rect {
        Rect::from_min_size(area.min - self.pan * area.size(), area.size() * self.zoom)
    }
    fn scale(&mut self, area: Rect, at: Pos2, factor: f32) {
        let next = (self.zoom * factor).clamp(1., 9.);
        let corner = (at - area.min) / area.size();
        self.pan =
            ((self.pan + corner) * (next / self.zoom) - corner).clamp(Vec2::ZERO, vec2(next - 1., next - 1.));
        self.zoom = next;
    }
}
#[derive(Clone, Copy)]
struct Mark {
    target: Focus,
    pos: Pos2,
    distance: f32,
}
impl Mark {
    fn name(self, v: &View) -> &str {
        match self.target {
            Focus::Center => "Командный центр",
            Focus::Workshop => "Цех и склад",
            Focus::Pile(id) => v.site(id).map_or("Детали", |p| p.label.as_str()),
            Focus::Unit(id) => v.unit(id).map_or("Машина", |u| u.name.as_str()),
            Focus::Contact(id) if v.contact(id).is_some_and(|c| c.body.is_center()) => "Центр противника",
            Focus::Contact(_) => "Противник",
            Focus::Shop(_) => "Цех противника",
        }
    }
}

impl Battle {
    fn mark(&self, v: &View, area: Rect, s: f32, mouse: Pos2) -> Option<Mark> {
        let mut nearest = None::<Mark>;
        let mut offer = |target, at, radius: f32| {
            let pos = mini(area, at);
            let d = pos.distance_sq(mouse);
            if d <= (s * radius).powi(2) && nearest.is_none_or(|m| d < m.distance) {
                nearest = Some(Mark {
                    target,
                    pos,
                    distance: d,
                })
            }
        };
        // Last reports and radar contacts are map annotations, never live targets.
        match self.mode {
            Some(Op::Collect | Op::Inspect) => {
                for p in v.piles.iter().filter(|p| !p.empty) {
                    offer(Focus::Pile(p.id), p.at, 4.6);
                }
            }
            Some(Op::Attack | Op::Touch | Op::SwapCpu | Op::BoardSwap | Op::Salvo) => {
                for c in v.contacts.iter().filter(|c| c.visible && c.body.hp > 0) {
                    offer(Focus::Contact(c.body.id), c.body.at, 4.9);
                }
            }
            Some(Op::Guard | Op::Repair | Op::PassRaw | Op::Refit | Op::Supply | Op::Handoff) => {
                if self.mode == Some(Op::Guard) {
                    offer(Focus::Center, v.center.at, 4.8);
                }
                for u in &v.units {
                    if u.linked && u.body.hp > 0 && !self.selection.contains(&u.body.id) {
                        offer(Focus::Unit(u.body.id), u.body.at, 4.7);
                    }
                }
            }
            Some(_) => {}
            None => {
                for u in v.units.iter().filter(|u| u.linked && u.body.hp > 0) {
                    offer(Focus::Unit(u.body.id), u.body.at, 3.);
                }
                offer(Focus::Workshop, v.shop.hall.at, 3.8);
                offer(Focus::Center, v.center.at, 3.8);
                for c in v.contacts.iter().filter(|c| c.visible && c.body.hp > 0) {
                    offer(Focus::Contact(c.body.id), c.body.at, 3.7);
                }
                for p in v.piles.iter().filter(|p| !p.empty) {
                    offer(Focus::Pile(p.id), p.at, 2.4);
                }
            }
        }
        nearest
    }

    fn caption(&self, p: &Pen<'_>, viewport: Rect, s: f32, mark: Option<Mark>, v: &View, replay: bool) {
        let op = self.context(v, mark.map(|m| m.target));
        let acts = !replay
            && !v.eliminated
            && self.custom.is_none()
            && (!self.selection.is_empty() || op == Op::Rally);
        let width = (if acts { 297. } else { 219. }) * s;
        let x = viewport
            .left()
            .min(self.cam.area.right() - width - 8. * s)
            .max(self.cam.area.left() + 6. * s);
        let line = box_at(x, viewport.top() - 33. * s, width, 24. * s);
        p.p.rect(line, 4. * s, p.c.field, (s, p.c.border), StrokeKind::Inside);
        let text = if self.custom.is_some() {
            "Укажите цель на поле"
        } else {
            mark.map_or("Колесо · масштаб", |m| m.name(v))
        };
        let inner = line.shrink2(vec2(7., 0.) * s);
        let mut title = inner;
        if acts {
            let key = if self.mode == Some(Op::Formation) {
                "ЛКМ"
            } else {
                "ПКМ"
            };
            let code = format!("{key} · {}", order_name(op));
            title.max.x = (inner.right() - 128. * s).max(title.left());
            let action = Rect::from_min_max(pos2(title.right() + 3. * s, inner.top()), inner.max);
            p.clip(action).right(action, code, bold(10.8 * s), p.c.accent);
        } else if self.lens.zoom > 1.02 {
            title.max.x -= 38. * s;
            p.right(
                inner,
                format!("×{:.1}", self.lens.zoom),
                mono(10.8 * s),
                p.c.accent,
            );
        }
        let clip = p.p.with_clip_rect(title);
        clip.text(
            title.left_center(),
            Align2::LEFT_CENTER,
            text,
            font(11.4 * s),
            p.c.text,
        );
    }

    pub(super) fn minimap(
        &mut self,
        ui: &Ui,
        p: &Pen<'_>,
        r: Rect,
        s: f32,
        v: &View,
        profile: &Profile,
        enabled: bool,
        replay: bool,
        out: &mut Vec<Action>,
    ) {
        let viewport = r.shrink(5. * s);
        let res = ui.interact(
            viewport,
            egui::Id::unique("mini"),
            if enabled {
                Sense::click_and_drag()
            } else {
                Sense::hover()
            },
        );
        let mouse = ui
            .input(|i| i.pointer.latest_pos())
            .filter(|p| enabled && viewport.contains(*p) && res.hovered());
        if let Some(at) = mouse {
            ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
            let (wheel, scale, held) =
                ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta(), i.pointer.any_down()));
            let flip = if profile.invert { -1. } else { 1. };
            if !held {
                if (scale - 1.).abs() > 0.0001 {
                    self.lens.scale(viewport, at, scale.clamp(0.25, 4.))
                } else if wheel.abs() > 0.001 {
                    let speed = profile.scroll_speed as f32 * 0.01;
                    self.lens.scale(
                        viewport,
                        at,
                        (wheel * 0.0075 * flip * speed).clamp(-0.57, 0.57).exp(),
                    )
                }
            }
        } else if !res.dragged() && !res.is_pointer_button_down_on() {
            self.lens = Lens::default();
        }
        let area = self.lens.view(viewport);
        let ink = p.p.with_clip_rect(viewport);
        if self.mini.is_none() || self.mini_tick != v.tick / 12 {
            let mut image = ColorImage::filled([GRID, GRID], DARK);
            for (i, pixel) in image.pixels_mut().iter_mut().enumerate() {
                let x = i % GRID;
                let y = i / GRID;
                let k = self.cam.map.heights[257 * (2 * y + 1) + 2 * x + 1].max(0) as u16;
                let add = (k / 430) as u8;
                *pixel = match v.grid.get(i) {
                    Some(2) => Color::from_rgb(57 + add, 77 + add, 82 + add),
                    Some(1) => Color::from_rgb(40 + add, 47 + add, 51 + add),
                    _ => Color::from_rgb(17 + add / 3, 20 + add / 3, 22 + add / 3),
                };
            }
            if let Some(tex) = &mut self.mini {
                tex.set(image, TextureOptions::LINEAR)
            } else {
                self.mini = Some(ui.ctx().load_texture("survey", image, TextureOptions::LINEAR))
            }
            self.mini_tick = v.tick / 12;
        }
        ink.image(
            self.mini.as_ref().unwrap().id(),
            area,
            Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
            Color::WHITE,
        );
        for i in 1..4 {
            let at = area.min + area.size() * (i as f32 * 0.25);
            let color = WHITE.gamma_multiply(0.075);
            ink.vline(at.x, area.y_range(), (s, color));
            ink.hline(area.x_range(), at.y, (s, color));
        }
        for b in w22_companion::formation::visible_rocks(v, &self.cam.map) {
            ink.rect_filled(
                Rect::from_center_size(
                    mini(area, b.at),
                    vec2(b.w as f32, b.d as f32) * (area.width() / EDGE as f32),
                ),
                1.,
                TITANIUM,
            );
        }
        for b in w22_companion::formation::visible_shafts(v, &self.cam.map) {
            let at = mini(area, b.at);
            let size = (vec2(b.w as f32, b.d as f32) * (area.width() / EDGE as f32)).max(vec2(5., 4.) * s);
            ink.rect_filled(Rect::from_center_size(at, size), 0., TITANIUM);
            ink.line_segment(
                [at - vec2(size.x * 0.31, 0.), at + vec2(size.x * 0.31, 0.)],
                (s, super::overlay::INK),
            );
        }
        for item in v.piles.iter().filter(|x| !x.empty) {
            ink.circle_filled(
                mini(area, item.at),
                (0.94 + 0.13 * self.lens.zoom) * s,
                AMBER.gamma_multiply(0.82),
            );
        }
        for u in &v.units {
            let xy = mini(area, u.body.at);
            ink.circle_filled(
                xy,
                2.1 * s,
                if u.linked {
                    TEAM[u.body.paint]
                } else {
                    TEAM[u.body.paint].gamma_multiply(0.44)
                },
            );
            if self.selection.contains(&u.body.id) {
                ink.circle_stroke(xy, 3.55 * s, (s, WHITE));
            }
        }
        let read = mouse
            .filter(|_| self.mode.is_none() && !res.dragged())
            .and_then(|pos| {
                v.contacts
                    .iter()
                    .filter(|c| {
                        !c.visible
                            && !c.body.is_center()
                            && self.sightings.show(c)
                            && !v.radar.iter().any(|r| r.unit == c.body.id)
                    })
                    .map(|c| (c, mini(area, c.body.at).distance_sq(pos)))
                    .filter(|(_, d)| *d <= (3.5 * s).powi(2))
                    .min_by(|a, b| a.1.total_cmp(&b.1))
            });
        if let Some((c, _)) = read {
            self.sightings.map(c);
        }
        for c in &v.contacts {
            if !self.sightings.show(c) {
                continue;
            }
            let edge = if c.body.hull.is_none() { 6.8 * s } else { 4. * s };
            ink.rect_filled(
                Rect::from_center_size(mini(area, c.body.at), vec2(edge, edge)),
                0.,
                TEAM[c.body.paint].gamma_multiply(if c.visible { 1. } else { 0.42 }),
            );
        }
        for r in &v.radar {
            ink.circle_stroke(mini(area, r.at), 3.2 * s, (s, AMBER));
        }
        for m in &v.aim {
            ink.circle_stroke(
                mini(area, m.at),
                (m.radius as f32 * area.width() / (EDGE as f32 * 2.)).max(3. * s),
                (s, RED),
            );
        }
        ink.rect_filled(
            Rect::from_center_size(mini(area, v.center.at), vec2(5., 5.) * s),
            s,
            GREEN,
        );
        ink.rect_stroke(
            Rect::from_center_size(mini(area, v.shop.hall.at), vec2(4., 4.) * s),
            0.,
            (s, GREEN),
            StrokeKind::Inside,
        );
        if let Some(point) = v.rally {
            let at = mini(area, point);
            ink.circle(at, 3.8 * s, DARK, Stroke::new(s * 1.25, GREEN));
            ink.line_segment([at, at - vec2(0., 8. * s)], Stroke::new(s * 1.5, GREEN));
            ink.line_segment(
                [at - vec2(0., 8. * s), at + vec2(5., -7.) * s],
                Stroke::new(s * 2.7, GREEN),
            );
        }
        self.briefing.minimap(&ink, area, v, s);
        self.alarm_on_map(&ink, area, v, s);
        let view = self.cam.frame().map(|a| mini(area, a));
        for n in 0..4 {
            ink.line_segment([view[n], view[(n + 1) % 4]], (s, WHITE));
        }
        if let Some(at) = mouse {
            let near = self.mark(v, area, s, at);
            if let Some(mark) = near {
                ink.circle_stroke(mark.pos, 5.15 * s, (s, WHITE));
            }
            self.caption(p, viewport, s, near, v, replay);
        }
        if enabled && let Some(at) = res.interact_pointer_pos() {
            let point = unmini(area, at).bounded(0);
            let modifiers = ui.input(|i| i.modifiers);
            let secondary =
                res.secondary_clicked() || res.clicked() && profile.control_click && modifiers.ctrl;
            if secondary && (self.mode == Some(Op::Formation) || self.custom.is_some()) && !replay {
                self.mode = None;
                self.custom = None;
                self.dragging = None;
            } else if (secondary || res.clicked() && self.mode.is_some()) && !replay && !v.eliminated {
                self.execute(
                    v,
                    self.mark(v, area, s, at).map(|m| m.target),
                    point,
                    modifiers.shift,
                    out,
                )
            } else if res.dragged_by(egui::PointerButton::Primary) || res.clicked() {
                self.cam.jump(point);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn minimap_zoom_tracks_the_pointer_and_stays_inside_the_world() {
        let frame = Rect::from_min_size(pos2(1100., 716.), vec2(128., 128.));
        let mut lens = Lens::default();
        for corner in [
            frame.left_top(),
            frame.center(),
            pos2(1164.5, 798.25),
            frame.right_bottom(),
        ] {
            let point = unmini(frame, corner);
            for factor in [1.32, 2.5, 1.92, 4., 0.4, 0.1] {
                lens.scale(frame, corner, factor);
                let world = lens.view(frame);
                assert!(world.expand(0.001).contains_rect(frame));
                assert!(mini(world, point).distance(corner) < 0.008);
                assert!(unmini(world, corner).dist(point) < 2);
            }
            assert_eq!(lens.view(frame), frame);
        }
    }
}
