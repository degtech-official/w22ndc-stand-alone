use super::*;

/// The marker records the point where our own unit was hit. It does not
/// track a moving victim and never tries to locate the attacker.
#[derive(Clone, Copy)]
pub(super) struct Alarm {
    tick: i64,
    at: Pos,
    center: bool,
    unit: Id,
    seen: bool,
}

fn recent(v: &View, previous: Option<&View>) -> Option<Alarm> {
    if previous.is_some_and(|p| p.center.hp > v.center.hp) {
        return Some(Alarm {
            tick: v.tick,
            at: v.center.at,
            center: true,
            unit: v.center.id,
            seen: false,
        });
    }
    let from = previous.map_or(v.tick - 1, |p| p.tick);
    let victim = v
        .log
        .iter()
        .filter(|e| e.tick > from && matches!(e.code.as_str(), "UNDER_ATTACK" | "LOST"))
        .max_by_key(|e| (e.object == v.center.id, e.tick, e.id))?;
    let center = victim.object == v.center.id;
    let at = if center {
        v.center.at
    } else {
        v.unit(victim.object)
            .or_else(|| previous?.unit(victim.object))?
            .body
            .at
    };
    Some(Alarm {
        tick: victim.tick,
        at,
        center,
        unit: victim.object,
        seen: false,
    })
}
impl Battle {
    pub(super) fn listen_for_attacks(&mut self, v: &View, previous: Option<&View>) {
        if let Some(mut next) = recent(v, previous) {
            if let Some(old) = self.alarm {
                if old.center && !next.center && next.tick - old.tick < 5 * HZ {
                    return;
                }
                if old.seen
                    && old.unit == next.unit
                    && next.tick - old.tick < 5 * HZ
                    && self.cam.contains(next.at, 0)
                {
                    next.seen = true;
                }
            }
            self.alarm = Some(next)
        }
    }

    pub(super) fn go_to_alarm(&mut self, out: &mut Vec<Action>) {
        if let Some(mark) = &mut self.alarm {
            self.cam.jump(mark.at);
            mark.seen = true;
        } else {
            out.push(Action::Tip("Сообщений об атаке пока нет"));
        }
    }

    pub(super) fn alarm_on_map(&self, p: &egui::Painter, r: Rect, v: &View, s: f32) {
        if let Some(mark) = self.alarm.filter(|a| v.tick - a.tick <= 12 * HZ) {
            let t = (v.tick - mark.tick).max(0) as f32 / HZ as f32;
            let at = mini(r, mark.at);
            let radius = if mark.seen { 5. } else { 6. + t.fract() * 7. };
            p.circle_stroke(at, radius * s, Stroke::new(s * 3., DARK));
            p.circle_stroke(at, radius * s, Stroke::new(s * 1.6, RED));
        }
    }

    pub(super) fn alarm_button(
        &mut self,
        ui: &Ui,
        p: &Pen,
        frame: Frames,
        v: &View,
        key: &str,
        enabled: bool,
        out: &mut Vec<Action>,
    ) {
        let Some(mark) = self.alarm.filter(|a| !a.seen && v.tick - a.tick <= 12 * HZ) else {
            return;
        };
        let s = frame.s;
        let size = vec2(273., 31.) * s;
        let r = Rect::from_min_size(frame.area.right_top() + vec2(-326., 8.) * s, size);
        let hit = p.hit(ui, "attack-warning", r, enabled);
        let label = if mark.center {
            "Атака на центр".to_string()
        } else if v.unit(mark.unit).is_none() {
            "Потерян дрон".to_string()
        } else {
            format!("Атака на дрон № {}", mark.unit)
        };
        let line = if hit.hovered() { WHITE } else { RED };
        p.p.rect(r, 6. * s, rgb(0x441d30), (1.2 * s, line), StrokeKind::Inside);
        p.icon("warn", r.left_center() + vec2(17. * s, 0.), 17. * s, RED);
        p.left(r.shrink2(vec2(34. * s, 0.)), label, bold(13. * s), WHITE);
        p.right(r.shrink2(vec2(10. * s, 0.)), key, mono(12.5 * s), line);
        if enabled && hit.clicked() {
            self.go_to_alarm(out)
        }
    }

    pub(super) fn idle_units(&mut self, v: &View, all: bool, out: &mut Vec<Action>) {
        let mut idle = v.units.iter().filter(|u| ready_for_orders(u)).map(|u| u.body.id);
        let Some(first) = idle.next() else {
            out.push(Action::Tip("Нет свободных машин на связи"));
            return;
        };
        let current = self.selection.first().copied();
        let id = if all {
            first
        } else {
            let mut list = std::iter::once(first).chain(idle.clone());
            list.find(|&id| Some(id) == current)
                .and_then(|_| list.next())
                .unwrap_or(first)
        };
        self.jump(v, Focus::Unit(id), true);
        if all {
            self.selection.extend(idle)
        }
    }
}
