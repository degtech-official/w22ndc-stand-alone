use super::*;
use hud::{row, value};

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Tab {
    #[default]
    Jobs,
    Roles,
    Service,
}

impl Tab {
    // Jobs and roles partition the selection. One machine can need several
    // kinds of service. Never read more than the last observation of a unit.
    fn rows(self, u: &Unit) -> [bool; 4] {
        let slot = match self {
            Self::Jobs => {
                if !u.linked || !u.online() {
                    3
                } else if u.idle() {
                    0
                } else if u.held && u.queue.is_empty() {
                    2
                } else {
                    1
                }
            }
            Self::Roles => match role(u) {
                1 => 0,
                2 => 1,
                3 => 2,
                _ => 3,
            },
            Self::Service => {
                return [
                    u.body.hp < u.body.max_hp || u.parts.iter().any(|part| part.condition < 100),
                    u.max_energy > 0 && u.energy <= u.max_energy / 4,
                    u.body.weapon.is_some() && u.rounds() == 0,
                    !u.cargo.is_empty()
                        || u.systems.metal > 0
                        || u.systems.electronics > 0
                        || u.body.trailer.is_some(),
                ];
            }
        };
        std::array::from_fn(|i| slot == i)
    }
}

impl Battle {
    pub(super) fn squad(&mut self, ui: &Ui, p: &Pen<'_>, r: Rect, s: f32, v: &View, enabled: bool) {
        use Tab::*;
        let c = p.c;
        let head = row(r, s, 0);
        let width = head.width() / 3.;
        for (i, (tab, text)) in [(Jobs, "Задачи"), (Roles, "Роли"), (Service, "Сервис")]
            .into_iter()
            .enumerate()
        {
            let at = box_at(head.left() + width * i as f32, head.top(), width, head.height()).shrink(s);
            let hit = p.hit(ui, ("squad-tab", i), at, enabled);
            if enabled && hit.clicked() {
                self.squad_tab = tab;
            }
            let active = self.squad_tab == tab;
            if active || hit.hovered() {
                p.p.rect_filled(at, 4. * s, if active { c.focused } else { c.raised });
            }
            p.clip(at).text(
                at.center(),
                Align2::CENTER_CENTER,
                text,
                bold(11.25 * s),
                if active { c.accent } else { c.soft },
            );
        }
        let tab = self.squad_tab;
        let rows = match tab {
            Jobs => [
                ("pause", "Без дела", c.amber, "На связи и ждут приказа"),
                ("route", "В работе", c.good, "Выполняют приказы или охраняют"),
                (
                    "guard",
                    "На позиции",
                    c.accent,
                    "Удерживают позицию или остановлены",
                ),
                (
                    "signal",
                    "Вне сети",
                    c.red,
                    "Нет связи или машина не может принять приказ",
                ),
            ],
            Roles => [
                ("load", "Сборщики", c.good, "Сбор и погрузка деталей"),
                ("ship", "Разведчики", c.accent, "Воздушная разведка"),
                ("attack", "Бойцы", c.amber, "Машины с вооружением"),
                ("wave", "Другие", c.text, "Остальные машины отряда"),
            ],
            Service => [
                (
                    "guard",
                    "Есть износ",
                    c.amber,
                    "Повреждён корпус или изношена установленная деталь",
                ),
                (
                    "cell",
                    "Мало заряда",
                    c.amber,
                    "Осталось не больше четверти заряда",
                ),
                (
                    "ammo",
                    "Нет снарядов",
                    c.red,
                    "У орудия нет исправного магазина с боеприпасами",
                ),
                ("box", "С грузом", c.accent, "Везут детали, сырьё или прицеп"),
            ],
        };
        let mut totals = [0usize; 4];
        for u in self.units(v) {
            for (count, matches) in totals.iter_mut().zip(tab.rows(u)) {
                *count += usize::from(matches);
            }
        }
        for (i, (icon, label, tint, hint)) in rows.into_iter().enumerate() {
            let at = row(r, s, i + 1);
            let n = totals[i];
            let subset = enabled && n > 0 && n < self.selection.len();
            let hit = p.hit(ui, ("squad-row", tab as usize, i), at, subset);
            if hit.hovered() && subset {
                p.p.rect_filled(at, 4. * s, c.focused);
            }
            value(
                p,
                at.shrink2(vec2(3. * s, 0.)),
                s,
                icon,
                label,
                &n.to_string(),
                if n == 0 { c.muted } else { tint },
            );
            if subset && hit.clicked() {
                let exclude = ui.input(|events| events.modifiers.shift);
                let ids: Vec<_> = self
                    .units(v)
                    .filter(|u| tab.rows(u)[i] != exclude)
                    .map(|u| u.body.id)
                    .collect();
                if let Some(&first) = ids.first() {
                    self.choose(Some(Focus::Unit(first)), false);
                    self.selection = ids;
                    self.group_scroll = 0.;
                    self.task_scroll = 0.;
                }
                return;
            }
            if enabled {
                hit.on_hover_ui(|ui| {
                    ui.label(hint);
                    if tab == Service {
                        ui.label("По последним данным связи");
                    }
                    if subset {
                        ui.label("Щелчок — выбрать эти машины\nShift + щелчок — исключить из выделения");
                    }
                });
            }
        }
    }
}
