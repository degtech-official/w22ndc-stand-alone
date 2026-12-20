use super::*;
use w22_companion::{
    controls::{MapSide, Monitor},
    session::Session,
};
use w22_protocol::state::View;
impl Battle {
    pub(super) fn personal(&mut self, v: &View, layout: &Layout, n: usize, out: &mut Vec<Action>) {
        let Some(b) = layout.buttons.get(n) else {
            self.custom = None;
            return;
        };
        self.mode = None;
        self.dragging = None;
        if self.selection.is_empty() {
            out.push(Action::Tip("Выберите хотя бы одну машину"));
            return;
        }
        if b.aim() == Ok(Aim::None) {
            self.custom = Some(n);
            self.commit_custom(v, layout, Gesture::default(), out)
        } else {
            self.custom = if self.custom == Some(n) { None } else { Some(n) }
        }
    }
    pub(super) fn gesture(&self, v: &View, mouse: Pos2) -> Gesture {
        let at = self.cam.pick(self.dragging.unwrap_or(mouse));
        let end = self.cam.pick(mouse);
        let direction = self
            .dragging
            .filter(|p| p.distance(mouse) > 5.)
            .map(|_| pt(end.x - at.x, end.y - at.y));
        let target = match self.hover {
            Some(Focus::Unit(id) | Focus::Pile(id) | Focus::Contact(id)) => id,
            Some(Focus::Center) => v.center.id,
            _ => 0,
        };
        Gesture {
            at,
            direction,
            target,
        }
    }
    pub(super) fn commit_custom(&mut self, v: &View, layout: &Layout, g: Gesture, out: &mut Vec<Action>) {
        self.dragging = None;
        let Some(b) = self.custom.and_then(|i| layout.buttons.get(i)) else {
            self.custom = None;
            return;
        };
        match b.plan(v, &self.cam.map, &self.selection, g) {
            Ok(plan) => {
                self.custom = None;
                if !plan.slots.is_empty() {
                    self.target = Some((g.at, Instant::now(), Op::Move))
                }
                out.push(Action::Local(plan))
            }
            Err(code) => out.push(Action::Tip(match code {
                "SIZE" => "Слишком много приказов. Выберите меньшую группу.",
                "RADIO" => "Нет связи с выбранными машинами",
                "PATH" => "Позиция занята. Укажите свободное место.",
                "TARGET" => "Укажите доступную цель",
                "POINT" => "Строй не помещается на карте",
                _ => "Для этой команды нет подходящих машин",
            })),
        }
    }
    pub(super) fn personal_overlay(&self, ui: &Ui, v: &View, pen: &Pen<'_>, frames: Frames, state: &Session) {
        let p = &pen.clip(frames.area);
        let s = frames.s;
        let ink = p.c.accent;
        let dark = rgb(0x0b2548);
        let cam = &self.cam;
        if let Some(plan) = &state.offer {
            for pts in plan.points.windows(2) {
                overlay::trail(p, cam.project(pts[0], 0), cam.project(pts[1], 0), AMBER, s, true)
            }
            for (i, &point) in plan.points.iter().enumerate() {
                let at = cam.project(point, 0);
                p.p.circle(at, 11. * s, dark, (1.6 * s, AMBER));
                p.text(at, Align2::CENTER_CENTER, i + 1, bold(10.3 * s), AMBER);
            }
        }
        let Some(b) = self.custom.and_then(|i| state.layout.buttons.get(i)) else {
            return;
        };
        let Some(cursor) = ui
            .input(|i| i.pointer.latest_pos())
            .filter(|pos| frames.area.contains(*pos))
        else {
            return;
        };
        let g = self.gesture(v, cursor);
        let plan = b.plan(v, &self.cam.map, &self.selection, g);
        let mark = if plan.is_ok() { GREEN } else { AMBER };
        if let Ok(ref action) = plan {
            for (i, &slot) in action.slots.iter().enumerate() {
                let at = cam.project(slot, 0);
                if let Some(unit) = self.selection.get(i).and_then(|&id| v.unit(id)) {
                    let start = cam.project(unit.body.at, unit.body.lift);
                    if !self.dragging.is_some_and(|p| p.distance(cursor) < 8.) {
                        overlay::trail(p, start, at, ink, s, true)
                    }
                }
                let rect = Rect::from_center_size(at, vec2(34., 25.) * s);
                p.p.rect(rect, 7. * s, dark, (1.7 * s, mark), StrokeKind::Inside);
                p.text(at, Align2::CENTER_CENTER, i + 1, bold(13. * s), mark);
            }
        }
        if g.direction.is_some() {
            overlay::trail(p, cam.project(g.at, 0), cursor, mark, s, false)
        }
        let w = 580. * s;
        let center = frames.area.center_bottom() - vec2(0., 27. * s);
        let bar = Rect::from_center_size(center, vec2(w, 34. * s));
        p.p.rect(bar, 9. * s, dark, (1.3 * s, mark), StrokeKind::Inside);
        assistant::symbol(p, b, bar.left_center() + vec2(20. * s, 0.), 22. * s, mark);
        let help = match b.aim() {
            Ok(Aim::Point) => "ЛКМ — точка, протяните для направления",
            Ok(Aim::Site) => "Выберите кучу",
            Ok(Aim::Enemy) => "Выберите видимого врага",
            Ok(Aim::Friend) => "Выберите союзника",
            _ => "Выберите цель",
        };
        p.text(
            center,
            Align2::CENTER_CENTER,
            format!("{}   ·   {}   ·   Esc", b.label, help),
            bold(12.5 * s),
            WHITE,
        );
    }
    pub(super) fn monitor(
        &mut self,
        ui: &Ui,
        p: &Pen<'_>,
        r: Rect,
        s: f32,
        v: &View,
        enabled: bool,
        layout: &Layout,
    ) {
        let mode = layout.monitor;
        if mode == Monitor::Events {
            self.history(ui, p, r, s, v, enabled);
            return;
        }
        let (icon, label) = match mode {
            Monitor::Energy => ("cell", "Энергия"),
            Monitor::Cargo => ("box", "Загруженность"),
            Monitor::Integrity => ("wrench", "Прочность"),
            Monitor::Production => ("shop", "Производство"),
            _ => return,
        };
        let row = |i: usize| box_at(r.left(), r.top() + 21. * s * i as f32, r.width(), 20. * s);
        p.icon(icon, row(0).left_center() + vec2(9. * s, 0.), 17. * s, p.c.accent);
        p.left(row(0).shrink2(vec2(24. * s, 0.)), label, bold(13.6 * s), p.c.text);
        if mode == Monitor::Production {
            for (i, (caption, n)) in [
                ("Готово дронов", v.stats.built),
                ("Доставлено деталей", v.stats.gathered),
                ("Рейсов", v.stats.cycles),
                ("В очереди", v.queue.len() as i64),
            ]
            .into_iter()
            .enumerate()
            {
                p.left(row(i + 1), caption, font(12. * s), p.c.soft);
                p.right(row(i + 1), n, bold(12.7 * s), p.c.accent);
            }
            return;
        }
        let mut rows: Vec<_> = v
            .units
            .iter()
            .map(|u| {
                let value = match mode {
                    Monitor::Energy => u.energy * 100 / u.max_energy.max(1),
                    Monitor::Cargo => u.cargo.len() as i64,
                    _ => u.pct(),
                };
                (value, u.body.id, &u.name)
            })
            .collect();
        rows.sort_by_key(|&(val, id, _)| (if mode == Monitor::Cargo { -val } else { val }, id));
        for (i, (value, id, name)) in rows.into_iter().take(4).enumerate() {
            let area = row(i + 1);
            let name_area = Rect::from_min_max(area.min, area.max - vec2(51. * s, 0.));
            p.clip(name_area)
                .left(name_area, format!("{name}  ·  {id}"), font(11.9 * s), p.c.soft);
            let (label, color) = if mode == Monitor::Cargo {
                (format!("{value} шт."), p.c.accent)
            } else {
                (format!("{value}%"), if value <= 25 { p.c.red } else { p.c.good })
            };
            p.right(area, label, bold(12. * s), color);
            if enabled && p.hit(ui, ("monitor-unit", id), area, true).clicked() {
                self.jump(v, Focus::Unit(id), true)
            }
        }
    }
}
pub(super) fn arrangement(area: Rect, layout: &Layout, s: f32) -> (Rect, Rect) {
    let size = Vec2::splat(area.height());
    let mut panels = area;
    if layout.map_side == MapSide::Right {
        panels.max.x -= size.x + 6. * s;
        (
            Rect::from_min_size(area.right_top() - vec2(size.x, 0.), size),
            panels,
        )
    } else {
        panels.min.x += size.x + 6. * s;
        (Rect::from_min_size(area.min, size), panels)
    }
}
