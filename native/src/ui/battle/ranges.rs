//! Range is a geometric cue. A view of the battlefield cannot predict cover,
//! loss of contact, or whether the target will still be there at discharge.
use super::*;
use egui::epaint::EllipseShape;
use w22_protocol::catalog::Weapon;

const INNER: i64 = 36_000;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Band {
    Short(i64),
    Inside,
    Far(i64),
}

fn band(weapon: Weapon, reach: i64, d2: i64, target_radius: i64) -> Band {
    let limit = reach + if weapon == Weapon::Art { 0 } else { target_radius };
    if weapon == Weapon::Art && d2 < INNER * INNER {
        Band::Short(INNER - d2.isqrt())
    } else if d2 > limit * limit {
        Band::Far((d2 - 1).isqrt() + 1 - limit)
    } else {
        Band::Inside
    }
}

pub(super) fn metres(mm: i64) -> String {
    let tenths = (mm + 99) / 100;
    if tenths % 10 == 0 {
        format!("{} м", tenths / 10)
    } else {
        format!("{},{} м", tenths / 10, tenths % 10)
    }
}

pub(super) fn reach_label(weapon: Weapon, reach: i64) -> String {
    if weapon == Weapon::Art {
        format!("36–{}", metres(reach))
    } else {
        metres(reach)
    }
}

fn circle(p: &Pen, cam: &Camera, at: Pos, r: i64, ink: Color, s: f32) {
    if !cam.contains(at, r) {
        return;
    }
    let origin = cam.project(at, 0);
    let extent = vec2(1., cam.cos) * r as f32 * cam.scale;
    let clip = p.p.clip_rect();
    if !Rect::from_center_size(origin, extent * 2.).intersects(clip) {
        return;
    }
    p.p.add(EllipseShape::stroke(
        origin,
        extent,
        Stroke::new(s * 3., Color::from_black_alpha(143)),
    ));
    p.p.add(EllipseShape::stroke(origin, extent, Stroke::new(s * 1.35, ink)));
}

impl Battle {
    fn selected_mount(&self, u: &Unit, n: usize) -> bool {
        match self.special {
            Mode::Mount(id, number) => u.body.id == id && n == number,
            _ => true,
        }
    }
    pub(super) fn targetable(&self, v: &View, u: &Unit, id: Id) -> bool {
        u.stations().any(|a| {
            self.selected_mount(u, a.number) && a.barrel(u).is_some() && Self::can_engage(v, u, id, a.weapon)
        })
    }
    fn can_engage(v: &View, u: &Unit, id: Id, w: Weapon) -> bool {
        if w == Weapon::Aa {
            v.radar.iter().any(|r| r.defense == u.body.id && r.unit == id)
        } else {
            v.contact(id)
                .is_some_and(|c| c.visible && w.can_target(c.body.air && c.body.lift > 0))
        }
    }

    pub(super) fn show_ranges(&self, ui: &Ui, v: &View, p: &Pen, frame: &Sample, r: Frames) {
        if self.selection.is_empty()
            || self.dragging.is_some()
            || self.custom.is_some()
            || self.sheet.is_some()
            || self.filters.is_some()
            || !matches!(self.mode, None | Some(Op::Attack | Op::Salvo | Op::AttackMove))
        {
            return;
        }
        let armed = matches!(self.mode, Some(Op::Attack | Op::Salvo | Op::AttackMove));
        let target = match self.hover {
            Some(Focus::Contact(id)) if self.observed(v, id) => Some(id),
            _ => None,
        };
        let forced = self.ranges || ui.input(|i| i.modifiers.alt);
        if !armed && !forced && target.is_none() {
            return;
        }
        let mouse = ui
            .input(|i| i.pointer.latest_pos())
            .filter(|&m| r.area.contains(m));
        let visible = target.and_then(|id| v.contact(id)).filter(|c| c.visible);
        let radar = target.and_then(|id| v.radar.iter().find(|rk| rk.unit == id));
        let focus = visible
            .map(|c| c.body.at)
            .or_else(|| radar.map(|m| m.at))
            .or_else(|| mouse.map(|at| self.cam.pick(at)));
        let radius = visible.map_or(0, |c| c.body.radius);
        let mut total = 0usize;
        let mut covered = 0usize;
        let mut ready = 0usize;
        let mut guide = None;
        for (u, a) in self.units(v).flat_map(|u| u.stations().map(move |a| (u, a))) {
            if !self.selected_mount(u, a.number) || a.barrel(u).is_none() {
                continue;
            }
            let w = a.weapon;
            if self.mode == Some(Op::Salvo) && w != Weapon::Art
                || matches!(self.mode, Some(Op::Attack | Op::AttackMove)) && w == Weapon::Art
            {
                continue;
            }
            let b = frame.actor(u.body.id).map_or(u.body, |a| a.body);
            let section = focus.map(|dest| {
                // UI interpolation should not move the edge of a firing arc.
                let d2 = u.body.at.range2(dest);
                (d2.isqrt(), band(w, w.spec().reach, d2, radius))
            });
            let in_range = section.is_some_and(|(_, distance)| distance == Band::Inside);
            let eligible = target.is_none_or(|id| {
                if w == Weapon::Art {
                    visible.is_some_and(|c| !c.body.air)
                } else {
                    Self::can_engage(v, u, id, w)
                }
            });
            let ink = if !eligible || a.rounds(u) == 0 || !u.online() || !u.linked {
                AMBER
            } else if in_range {
                GREEN
            } else {
                BLUE
            };
            if total < 6 {
                circle(p, &self.cam, b.at, w.spec().reach, ink, r.s);
                if w == Weapon::Art {
                    circle(p, &self.cam, b.at, INNER, AMBER, r.s)
                }
            }
            if total == 0
                && let Some((distance, part)) = section
            {
                guide = Some((w, a, u, part, distance, eligible, ink))
            }
            total += 1;
            covered += usize::from(in_range && eligible);
            ready += usize::from(in_range && eligible && u.linked && u.online() && a.rounds(u) > 0);
        }
        let (Some((w, a, u, part, distance, eligible, mut ink)), Some(cursor)) = (guide, mouse) else {
            return;
        };
        let text = if total > 1 {
            ink = if ready > 0 { GREEN } else { AMBER };
            format!("Орудий в радиусе  {covered}/{total}    ·    На связи с боезапасом  {ready}")
        } else {
            let note = if !eligible {
                if w == Weapon::Aa {
                    "Нет захвата ПВО"
                } else {
                    "Орудие только для наземных целей"
                }
                .to_string()
            } else if !u.linked {
                "Нет связи".to_string()
            } else if !u.online() {
                "Машина недоступна".to_string()
            } else if a.rounds(u) == 0 {
                if a.busy(u, TaskKind::Reload) {
                    "Смена магазина"
                } else {
                    "Магазин пуст"
                }
                .to_string()
            } else {
                match part {
                    Band::Short(delta) => format!("Отойти на {}", metres(delta)),
                    Band::Far(delta) => format!("Сблизиться на {}", metres(delta)),
                    Band::Inside => "В радиусе".to_string(),
                }
            };
            format!(
                "{}  ·  Дальность {}  ·  {note}",
                metres(distance),
                reach_label(w, w.spec().reach)
            )
        };
        let s = r.s;
        let caption = p.p.layout_no_wrap(text, bold(13. * s), WHITE);
        let y = if cursor.y > r.area.bottom() - 67. * s {
            r.area.top() + 63. * s
        } else {
            r.area.bottom() - 25. * s
        };
        let bar = Rect::from_center_size(pos2(r.area.center().x, y), caption.size() + vec2(53., 16.) * s);
        p.p.rect(bar, 8. * s, DARK, (s * 1.25, ink), StrokeKind::Inside);
        p.icon("attack", bar.left_center() + vec2(19. * s, 0.), 18. * s, ink);
        p.p.galley(
            bar.center() - caption.size() * 0.5 + vec2(11. * s, 0.),
            caption,
            WHITE,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ranges_refer_to_ground_points_for_artillery_and_contact_edges_for_guns() {
        let w = Weapon::Art;
        let reach = w.spec().reach;
        assert!(band(w, reach, INNER * INNER - 1, 6400) == Band::Short(1));
        assert!(band(w, reach, INNER * INNER, 6400) == Band::Inside);
        assert!(band(w, reach, reach * reach, 6400) == Band::Inside);
        assert!(band(w, reach, reach * reach + 1, 6400) == Band::Far(1));
        assert!(band(Weapon::Medium, 56_000, 62_400i64.pow(2), 6400) == Band::Inside);
        assert!(band(Weapon::Medium, 56_000, 62_400i64.pow(2) + 1, 6400) == Band::Far(1));
        assert_eq!(metres(1542), "1,6 м");
    }
}
