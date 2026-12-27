use super::overlay::icon;
use super::*;
use crate::ui::messages::{clock, event};
use egui::Sense;
use w22_protocol::orders::Op::*;
use w22_protocol::{
    catalog::Weapon,
    math::div,
    state::{CARRIER_MM, CENTER_HP, Freight, PER_LINE, RECEIVING_MM},
};

/// This estimate uses only the selected machine and a hypothetical intact centre.
fn siege_estimate(weapon: Weapon, ammo: Part, condition: i64) -> Option<(i64, i64)> {
    if condition <= 0 || !weapon.spec().ammo.contains(&ammo) {
        return None;
    }
    let nominal = weapon.against_center(ammo == Part::AmmoAp);
    if nominal == 0 {
        return None;
    }
    let hit = div(nominal * condition.min(100), 100).max(1);
    Some((hit, (CENTER_HP + hit - 1) / hit))
}

fn battery_hint(ui: &mut Ui, u: &Unit) {
    let mut total = 0;
    for a in u.stations() {
        let barrel = u.parts.iter().find(|p| p.id == a.gun);
        let role = if a.number == 1 {
            "Основное"
        } else {
            "Вне брони"
        };
        let name = barrel.map_or("Нет орудия", |k| k.kind.name());
        let target = if a.target == 0 {
            String::new()
        } else {
            format!("  ·  Цель №{}", a.target)
        };
        ui.separator();
        ui.strong(format!("№{}  {name}  ·  {role}{target}", a.number));
        let Some(gun) = a.barrel(u) else {
            ui.label("Орудие вышло из строя");
            continue;
        };
        let status = if a.busy(u, TaskKind::Reload) {
            "Смена магазина"
        } else if a.rounds(u) == 0 {
            "Нужен магазин"
        } else if a.loaded {
            "Заряжено"
        } else if a.feed > 0 {
            "Идёт зарядка"
        } else {
            "Ожидание"
        };
        ui.label(format!(
            "Орудие {}%  ·  {}  ·  {status}",
            gun.condition,
            ranges::reach_label(a.weapon, a.weapon.spec().reach)
        ));
        if let Some(mag) = a.magazine(u) {
            ui.label(format!(
                "{} №{}  ·  {}%  ·  {}/{}",
                mag.kind.name(),
                mag.id,
                mag.condition,
                mag.rounds,
                mag.kind.capacity()
            ));
            if let Some((hit, _)) = siege_estimate(a.weapon, mag.kind, gun.condition) {
                total += hit * mag.rounds;
            }
        } else {
            ui.label("Установленный магазин неисправен");
        }
    }
    if total > 0 {
        ui.separator();
        ui.label(format!(
            "По целому центру из установленных магазинов — до {total} урона"
        ));
    }
}

fn ammunition_hint(ui: &mut Ui, u: &Unit, weapon: Weapon) {
    let rest = ammunition::available(u);
    if rest > 0 {
        ui.strong(format!("В кузове ещё {rest} выстр."));
        ui.label("Когда магазин опустеет, дрон возьмёт запас из кузова.");
    } else if u.cargo.iter().any(|k| ammunition::compatible(u, k.kind)) {
        ui.label("Магазины в кузове сейчас нельзя использовать.");
    }
    if !u.secondary.is_empty() {
        battery_hint(ui, u);
        return;
    }
    let Some(mag) = u.magazine() else {
        ui.label("Установленный магазин неисправен.");
        return;
    };
    ui.strong(mag.kind.spec().name);
    ui.label(format!(
        "В магазине осталось {} из {}",
        mag.rounds,
        mag.kind.capacity()
    ));
    let Some(barrel) = u.parts.iter().find(|p| p.id == u.gun && p.condition > 0) else {
        ui.label("Орудие вышло из строя");
        return;
    };
    ui.label(format!("{} · {}%", barrel.kind.spec().name, barrel.condition));
    ui.label(format!(
        "Дальность огня · {}",
        ranges::reach_label(weapon, u.reach)
    ));
    if let Some((hit, count)) = siege_estimate(weapon, mag.kind, barrel.condition) {
        ui.label(format!("Прямой урон по центру за выстрел · {hit}"));
        ui.label(format!("Попаданий по целому центру · {count}"));
        let total = hit * mag.rounds
            + ammunition::spares(u)
                .filter_map(|k| {
                    siege_estimate(weapon, k.kind, barrel.condition).map(|(per_hit, _)| per_hit * k.rounds)
                })
                .sum::<i64>();
        if total > 0 {
            ui.label(format!("Весь боезапас при прямых попаданиях · {total} урона"));
            if total < CENTER_HP {
                ui.label(format!(
                    "У целого центра останется {} из {CENTER_HP}",
                    CENTER_HP - total
                ));
            } else {
                ui.label("Боезапаса достаточно для целого центра.");
            }
        }
        if weapon == Weapon::Art {
            ui.label("При удалении от точки удара урон падает.");
        }
    } else if weapon == Weapon::Aa {
        ui.label("Только по воздушным целям");
    }
    if u.has(TaskKind::Reload) {
        ui.label("Идёт смена магазина");
    } else if mag.rounds == 0 && rest == 0 {
        ui.label("Нужен новый магазин");
    }
}

fn loaded_label(u: &Unit) -> String {
    if !u.secondary.is_empty() {
        let capacity = u
            .stations()
            .filter_map(|a| a.magazine(u))
            .map(|k| k.kind.capacity())
            .sum::<i64>();
        return format!("{}/{}", u.total_rounds(), capacity);
    }
    let Some(mag) = u.magazine() else {
        return "—".into();
    };
    format!("{}/{}", mag.rounds, mag.kind.capacity())
}

// Small windows can fit the HUD geometry before they can fit its text.
// Keep the original cells and protect the pixel height of readings inside them.
pub(super) fn type_scale(p: &Pen<'_>, s: f32) -> f32 {
    s.max((0.82 / p.p.pixels_per_point()).min(s * 1.32))
}
pub(super) fn badge(p: &Pen<'_>, r: Rect, s: f32, key: &str, label: &str, c: Color) {
    let h = r.height();
    p.p.rect_filled(r, 1.5 * s, c.gamma_multiply(0.11));
    let offset = if key.is_empty() { 0. } else { h * 0.85 };
    if !key.is_empty() {
        p.icon(key, r.left_center() + vec2(h * 0.52, 0.), h * 0.73, c)
    }
    p.text(
        r.center() + vec2(offset * 0.5, 0.),
        Align2::CENTER_CENTER,
        label,
        bold(10.9 * type_scale(p, s)),
        c,
    );
}
fn slot(p: &Pen<'_>, r: Rect, s: f32) -> Rect {
    let c = p.c;
    p.p.rect_filled(r, 1.5 * s, c.panel);
    p.line(
        r.left_top() + vec2(0., 5. * s),
        r.left_bottom() - vec2(0., 5. * s),
        c.rule,
    );
    r.shrink2(vec2(9.8 * s, 5.4 * s))
}
fn cut(r: Rect, x: f32, w: f32) -> Rect {
    box_at(r.left() + x, r.top(), w, r.height())
}
pub(super) fn row(r: Rect, s: f32, n: usize) -> Rect {
    box_at(r.left(), r.top() + (n as f32) * 23.3 * s, r.width(), 22.6 * s)
}
pub(super) fn value(p: &Pen<'_>, r: Rect, s: f32, key: &str, name: &str, v: &str, c: Color) {
    if !key.is_empty() {
        p.icon(key, r.left_center() + vec2(7. * s, 0.), 14.4 * s, c)
    }
    let start = if key.is_empty() { 0. } else { 20. * s };
    let size = 11.9 * type_scale(p, s);
    let at = p.right(r, v, mono(size), c);
    let area = cut(r, start, (at.left() - r.left() - start - 4. * s).max(0.));
    p.fitted_left(area, name.to_owned(), font(size), p.c.soft);
}
pub(super) fn mass(g: i64) -> String {
    let x = (g as f64 / 1000.).abs();
    if x >= 100. {
        format!("{x:.0}")
    } else {
        format!("{x:.1}").replace('.', ",")
    }
}

fn receiving_hint(ui: &mut Ui, v: &View) {
    let yard = &v.reception;
    let total = v.shop.lanes.len() * PER_LINE;
    ui.strong("Приёмка на склад");
    ui.label(format!(
        "Свободно мест  {}/{}     Дронов в рейсе  {}/{}",
        yard.free(&v.shop),
        total,
        yard.flights.len(),
        total
    ));
    ui.label(format!(
        "Машин у цеха  {}     Тележек на земле  {}",
        yard.visitors.len(),
        yard.parked.len()
    ));
    ui.small(format!(
        "Приём с {} м · забор тележек до {} м",
        RECEIVING_MM / 1000,
        CARRIER_MM / 1000
    ));
    if yard.flights.is_empty() {
        return;
    }
    ui.separator();
    for flight in &yard.flights {
        let load = match flight.kind {
            Freight::Tray => "Поддон",
            Freight::Raw => "Сырьё",
            Freight::Cart => flight
                .items
                .first()
                .map(|k| k.kind)
                .or_else(|| {
                    yard.parked
                        .iter()
                        .find(|w| w.item.id == flight.cart_id)
                        .map(|w| w.item.kind)
                })
                .map_or("Тележка", |k| k.name()),
        };
        let (stage, due) = if flight.carrying() {
            ("до склада", flight.arrival)
        } else {
            ("до подъёма", flight.pickup)
        };
        let tenths = ((due - v.tick).max(0) * 10 + HZ - 1) / HZ;
        ui.label(format!(
            "{}   {} · {} {},{} с",
            flight.carrier + 1,
            load,
            stage,
            tenths / 10,
            tenths % 10
        ));
    }
}

fn load_hint(ui: &mut Ui, u: &Unit) {
    use w22_protocol::carrying;
    let n = u.cargo.iter().filter(|k| !k.tow).count();
    let wagons = u.train().count();
    let capacity = carrying::capacity(u);
    let used = carrying::used(u, 0).1;
    if capacity > 0 {
        ui.label(format!("Деталей в кузове  {n}"));
        ui.label(format!(
            "Кузов занят на {} %",
            (100 * used + capacity - 1) / capacity
        ));
    }
    if u.systems.metal + u.systems.electronics > 0 {
        ui.label(format!(
            "Сырьё  {} кг",
            mass(10 * (u.systems.metal + u.systems.electronics))
        ));
    }
    if !u.body.air && capacity > 0 {
        let margin = carrying::haul_margin(u);
        if margin >= 0 {
            ui.label(format!("Запас по тяге  {} кг", mass(margin)));
            ui.small("На ровной площадке. На подъёме запас меньше.");
        } else {
            ui.label(format!("Перегрузка на {} кг", mass(-margin)));
            ui.small("Оставьте часть груза или отсоедините последний прицеп.");
        }
    }
    if wagons > 0 {
        ui.separator();
        ui.label(format!("Прицепов  {wagons}"));
        for (i, t) in u.train().take(12).enumerate() {
            ui.label(format!("{}    {}", i + 1, t.kind.name()));
        }
        if wagons > 12 {
            ui.label(format!(
                "Ещё {} · Последний — {}",
                wagons - 12,
                u.train().last().unwrap().kind.name()
            ));
        }
        ui.small("У цеха сцепка отойдёт сама. В поле её можно оставить приказом «Отцепить сцепку».");
        ui.small(format!(
            "За пределами {} м от линии тележки останутся в поле.",
            CARRIER_MM / 1000
        ));
    }
}

// Keep hints in the vacant order rows. A read-only view has no command targets.
fn next_action(u: &Unit) -> (&'static str, &'static str) {
    if !u.online() {
        if u.energy == 0 {
            ("Разряжен", "Нужна зарядка")
        } else {
            ("Нет управления", "Проверьте детали")
        }
    } else if u.has(TaskKind::Reload) {
        ("Смена магазина", "Движение доступно")
    } else if ammunition::empty(u) {
        (
            "Нет боеприпасов",
            if usable(u, Stock) {
                "Пополните запас"
            } else {
                "К цеху или снабженцу"
            },
        )
    } else if usable(u, Attack) {
        ("ПКМ по врагу — огонь", "По своему — охрана")
    } else if usable(u, Salvo) {
        ("ПКМ по цели — залп", "Дальность 36–106 м")
    } else if u.body.weapon.is_none()
        && usable(u, Supply)
        && !u.cargo.is_empty()
        && u.cargo.iter().all(|k| k.kind.ammo() && k.acceptable())
    {
        ("ПКМ по бойцу без патронов", "Передать магазин")
    } else if !u.cargo.is_empty() || u.systems.metal + u.systems.electronics > 0 && usable(u, UnloadRaw) {
        ("ПКМ по цеху", "Сдать груз на склад")
    } else if usable(u, Collect) {
        ("ПКМ по куче деталей", "Ехать к этой куче")
    } else if u.body.air {
        (
            "ПКМ по карте — лететь",
            if usable(u, Scan) {
                "Локатор на борту"
            } else {
                "Следите за связью"
            },
        )
    } else {
        ("ПКМ по карте — ехать", "Shift добавит точку")
    }
}

impl Battle {
    // A GATE event identifies a one-based production line, not an object.
    // Only select a blocker we can still see on our own live radio link.
    fn blocker(v: &View, lane: usize) -> Option<Id> {
        let job = v.lines.get(lane)?.job.as_ref().filter(|j| j.blocked)?;
        let hull = job.hull?;
        v.shop.lanes.get(lane)?;
        let at = v.shop.gate_for(lane, hull);
        let flying = job.items.iter().any(|k| k.kind == Part::Jet);
        let clearance = hull.spec().radius + 100;
        v.units
            .iter()
            .filter(|u| u.linked && u.body.hp > 0)
            .filter(|u| {
                let b = u.body;
                (b.air == flying || b.lift < 3000)
                    && b.at.range2(at) < w22_protocol::math::sq(b.radius + clearance)
                    || u.train().any(|t| t.touches(at, clearance))
            })
            .map(|u| &u.body)
            .min_by_key(|b| (b.at.range2(at), b.id))
            .map(|b| b.id)
    }
    pub(in crate::ui) fn locate_gate(&mut self, v: &View, lane: usize) {
        let Some(door) = v.shop.lanes.get(lane) else {
            return;
        };
        let at = v
            .lines
            .get(lane)
            .and_then(|l| l.job.as_ref()?.hull)
            .map_or(door.exit, |h| v.shop.gate_for(lane, h));
        self.cam.jump(at);
        self.choose(
            Some(Self::blocker(v, lane).map_or(Focus::Workshop, Focus::Unit)),
            false,
        );
    }
    fn banner(
        &mut self,
        ui: &Ui,
        p: &Pen<'_>,
        f: Frames,
        v: &View,
        room: Option<&Room>,
        assist: &str,
        enabled: bool,
        read_only: bool,
        stalled: bool,
        out: &mut Vec<Action>,
    ) {
        let s = f.s;
        let c = p.c;
        let r = f.top;
        let w = r.width() / s;
        let cell = |x, width| cut(r, x * s, width * s);
        let ts = type_scale(p, s);
        let tight = ts > s;
        let item = |x, width, key: &str, label: &str, number: String, color| {
            let rect = cell(x, width);
            let offset = if tight { 12.5 } else { 15. };
            let with_icon = !tight || key != "flag";
            if with_icon {
                p.icon(key, rect.left_center() + vec2(offset * s, 0.), 15.8 * ts, color);
            }
            let edge = if number.is_empty() {
                rect.right() - 6. * s
            } else {
                p.right(
                    cut(rect, 0., rect.width() - 8. * s),
                    number,
                    mono(12.4 * ts),
                    c.text,
                )
                .left()
                    - 4. * s
            };
            if !label.is_empty() {
                let pad = (if !with_icon {
                    6.
                } else if tight {
                    24.
                } else {
                    28.
                }) * s;
                let area = cut(rect, pad, (edge - rect.left() - pad).max(0.));
                let face = font((12. * s).max(11. * ts));
                p.fitted_left(area, label.to_owned(), face, c.soft);
            }
            p.line(
                rect.right_top() + vec2(0., 6. * s),
                rect.right_bottom() - vec2(0., 6. * s),
                c.border,
            );
            rect
        };
        let name = room
            .and_then(|m| m.members.get(m.seat))
            .map_or("Игрок", |m| m.name.as_str());
        let mark = cell(6., 95.);
        p.icon(
            "user",
            mark.left_center() + vec2(9. * s, 0.),
            18. * s,
            TEAM[v.center.paint],
        );
        let text = cut(mark, 23. * s, 71. * s);
        if p.fitted_left(text, name.to_owned(), bold(12.5 * ts), c.text) && enabled {
            p.hit(ui, "local-player", mark, false).on_hover_text(name);
        }
        let watching = room.is_some_and(|r| r.mode == w22_protocol::wire::Mode::Replay);
        let mut team = "Полное уничтожение".to_owned();
        let mut ballot = false;
        if watching {
            team = "Повтор".into()
        } else if let Some(crew) = &v.crew {
            if crew.observer {
                team = format!("Зритель  ·  {}", messages::side(v.center.paint))
            } else if crew.votes() > 0 {
                ballot = true;
                team = format!(
                    "Сдача  {}/{}  ·  {} с",
                    crew.votes(),
                    crew.commanders.len(),
                    crew.vote_seconds
                );
            } else if crew.commanders.len() > 1 {
                team = format!("Командующих  {}", crew.commanders.len());
            }
        }
        let block = item(
            100.,
            180.,
            "flag",
            &team,
            String::new(),
            if ballot { c.amber } else { c.accent },
        );
        if let Some(crew) = v.crew.as_ref().filter(|_| !watching) {
            let hit = p.hit(ui, "team-hud", block, enabled);
            if hit.clicked() && enabled {
                out.push(Action::Open(if ballot {
                    Page::Pause
                } else {
                    Page::MatchNetwork
                }));
            }
            let mut list = crew
                .commanders
                .iter()
                .map(|q| format!("{}{}", q.name, if q.agrees { "  ·  за сдачу" } else { "" }))
                .collect::<Vec<_>>();
            if ballot {
                list.push("Открыть голосование".into())
            }
            hit.on_hover_text(list.join("\n"));
        }
        let center = item(
            280.,
            183.,
            "base",
            "Центр",
            if tight {
                format!("{}/{}", v.center.hp, v.center.max_hp)
            } else {
                format!("{} / {}", v.center.hp, v.center.max_hp)
            },
            c.accent,
        );
        if enabled && p.hit(ui, "home-site", center, true).clicked() {
            self.jump(v, Focus::Center, true)
        }
        item(
            463.,
            128.,
            "metal",
            "Металл",
            format!("{}", v.metal / 100),
            c.accent,
        );
        item(
            591.,
            171.,
            "cpu",
            "Электроника",
            format!("{}", v.electronics / 100),
            c.accent,
        );
        let store = item(
            762.,
            116.,
            "box",
            "Детали",
            v.warehouse.len().to_string(),
            c.accent,
        );
        let works = item(
            878.,
            114.,
            "factory",
            "Линии",
            format!(
                "{}/{}",
                v.lines.iter().filter(|l| l.job.is_some()).count(),
                v.lines.len()
            ),
            c.accent,
        );
        let factory = p.hit(ui, "open-factory", store.union(works), enabled && !read_only);
        if enabled && !read_only && factory.clicked() {
            out.push(Action::Open(Page::Workshop))
        }
        factory.on_hover_ui(|ui| receiving_hint(ui, v));
        let active = item(992., 111., "wave", "В строю", v.units.len().to_string(), c.good);
        if enabled && p.hit(ui, "select-fleet", active, true).clicked() {
            if let Some(first) = v.units.first() {
                self.choose(Some(Focus::Unit(first.body.id)), false);
                self.selection = v.units.iter().map(|u| u.body.id).collect();
                self.group_scroll = 0.;
            }
        }
        let idle = v.units.iter().filter(|u| ready_for_orders(u)).count();
        let free = item(1103., 122., "pause", "Без дела", idle.to_string(), c.amber);
        let hit = p.hit(ui, "idle", free, enabled && idle != 0);
        if enabled && hit.clicked() {
            self.idle_units(v, ui.input(|i| i.modifiers.shift), out)
        }
        hit.on_hover_text("Следующая свободная машина · с Shift выбрать все");
        item(1225., 106., "clock", "", clock(v.tick), c.accent);
        let network = room.is_some_and(|room| {
            matches!(
                room.mode,
                w22_protocol::wire::Mode::Join | w22_protocol::wire::Mode::Host
            )
        });
        let status = cell(1331., w - 1498.);
        let latency = if watching {
            "Запись".into()
        } else if !network {
            "Локально".into()
        } else if stalled {
            "Пауза".into()
        } else {
            room.and_then(|m| {
                m.members
                    .iter()
                    .filter(|row| !row.left && !row.observer)
                    .filter_map(|row| row.ms)
                    .max()
            })
            .map_or_else(|| "Сеть".into(), |x| format!("{x} мс"))
        };
        let ink = if network && stalled { c.amber } else { c.good };
        if network {
            let press = p.hit(ui, "network-status", status, enabled);
            if enabled && press.clicked() {
                out.push(Action::Open(Page::MatchNetwork))
            }
            if enabled && press.hovered() {
                p.p.rect_filled(status, 3. * s, c.focused);
            }
            press.on_hover_text("Связь, задержка и сверка матча");
        }
        if status.width() > 66. * s {
            p.icon("signal", status.left_center() + vec2(15. * s, 0.), 15. * s, ink);
            p.left(
                cut(status, 27. * s, status.width() - 28. * s),
                latency,
                font(11.6 * ts),
                ink,
            );
        } else {
            p.icon("signal", status.center(), 16. * s, ink)
        }
        let ai = cell(w - 161., 119.).shrink2(vec2(1., 5.) * s);
        badge(p, ai, s, "ai", assist, c.accent);
        if enabled
            && p.hit(ui, "ai-hud", ai, true)
                .on_hover_text("Нейросеть и управление через MCP")
                .clicked()
        {
            out.push(Action::Open(Page::Assistant))
        }
        let menu = cell(w - 36., 31.).shrink(4. * s);
        p.paint_button(menu, Kind::Normal, enabled && ui.rect_contains_pointer(menu));
        p.icon("menu", menu.center(), 16. * s, c.text);
        if enabled
            && p.hit(ui, "game-menu", menu, true)
                .on_hover_text("Меню матча · Esc")
                .clicked()
        {
            out.push(Action::Open(Page::Pause))
        }
    }

    fn selection_panel(&mut self, ui: &Ui, p: &Pen<'_>, r: Rect, s: f32, v: &View, enabled: bool) {
        let c = p.c;
        let h = row(r, s, 0);
        let text = |n, label: &str, color| {
            let rect = row(r, s, n);
            p.clip(rect).left(rect, label, font(11.9 * s), color);
        };
        match self.focus {
            Some(Focus::Unit(id)) if self.selection.len() == 1 => {
                let Some(u) = v.unit(id) else { return };
                let title = cut(h, 0., h.width() - 53. * s);
                p.clip(title).left(title, &u.name, bold(14. * s), c.text);
                p.right(h, format!("№ {id}"), mono(10.9 * s), c.muted);
                let meter = |n, key: &str, name: &str, a: i64, b: i64, ink| {
                    let ratio = (a as f32 / b.max(1) as f32).clamp(0., 1.);
                    let rect = row(r, s, n);
                    let color = if ratio < 0.24 { c.red } else { ink };
                    let track = Rect::from_center_size(
                        rect.center() + vec2(18. * s, 0.),
                        vec2(rect.width() - 123. * s, 5.75 * s),
                    );
                    p.bar(track, ratio, color);
                    value(p, rect, s, key, name, &format!("{:.0}%", 100. * ratio), color);
                };
                meter(1, "guard", "Корпус", u.body.hp, u.body.max_hp, c.good);
                meter(2, "cell", "Заряд", u.energy, u.max_energy, c.accent);
                if let Some(weapon) = u.body.weapon {
                    let extra = ammunition::available(u);
                    let mut rounds = loaded_label(u);
                    if extra > 0 {
                        rounds.push_str(&format!(" +{extra}"));
                    }
                    value(
                        p,
                        row(r, s, 3),
                        s,
                        "ammo",
                        "Снаряды",
                        &rounds,
                        if u.stations().any(|a| a.rounds(u) == 0 || a.barrel(u).is_none()) {
                            c.amber
                        } else {
                            c.text
                        },
                    );
                    if enabled {
                        ui.interact(
                            row(r, s, 3),
                            egui::Id::unique(("magazine-info", id)),
                            Sense::hover(),
                        )
                        .on_hover_ui(|ui| ammunition_hint(ui, u, weapon));
                    }
                } else {
                    let g = u.cargo.iter().map(|i| i.grams).sum::<i64>()
                        + 10 * (u.systems.metal + u.systems.electronics);
                    let cargo = if g == 0 {
                        "Пусто".into()
                    } else {
                        format!("{} кг", mass(g))
                    };
                    value(p, row(r, s, 3), s, "box", "Груз", &cargo, c.text);
                    if enabled && (g > 0 || u.component(Part::Manipulator) || u.component(Part::Tool)) {
                        ui.interact(row(r, s, 3), egui::Id::unique(("cargo-info", id)), Sense::hover())
                            .on_hover_ui(|ui| load_hint(ui, u));
                    }
                }
                let state = if !u.linked {
                    "Нет связи"
                } else if u.held && !u.auto_fire && u.queue.is_empty() {
                    "Остановлен"
                } else if u.held {
                    "Удержание"
                } else if u.idle() {
                    "Свободен"
                } else {
                    "В работе"
                };
                let speed = if u.body.air {
                    format!("↑ {:.1} м", u.altitude as f32 / 1000.)
                } else {
                    format!("{:.1} м/с", u.systems.velocity as f32 / 1000.)
                };
                value(
                    p,
                    row(r, s, 4),
                    s,
                    "signal",
                    state,
                    &speed.replace('.', ","),
                    if u.linked { c.good } else { c.red },
                );
                if enabled && p.hit(ui, "open-equipment", h, true).clicked() {
                    self.sheet = Some(Sheet::new(v, id, None, 0))
                }
            }
            Some(Focus::Unit(_)) => {
                p.left(
                    h,
                    format!("Выбрано  {}", self.selection.len()),
                    bold(14. * s),
                    c.text,
                );
                let list = Rect::from_min_max(row(r, s, 1).min, r.max);
                let dy = 22.5 * s;
                p.scroll(ui, list, self.selection.len() as f32 * dy, &mut self.group_scroll);
                let pp = &p.clip(list.shrink2(vec2(4. * s, 0.)));
                let mut go = None;
                for (n, u) in self.units(v).enumerate() {
                    let rect = box_at(
                        list.left() + 4. * s,
                        list.top() + n as f32 * dy - self.group_scroll,
                        list.width() - 10. * s,
                        dy,
                    );
                    if !list.intersects(rect) {
                        continue;
                    }
                    let hit = pp.hit(ui, ("unit-row", u.body.id), rect, enabled);
                    if enabled && hit.clicked() {
                        go = Some(Focus::Unit(u.body.id))
                    }
                    if enabled {
                        if hit.hovered() {
                            pp.p.rect_filled(rect, 1.5 * s, c.focused);
                        }
                        hit.on_hover_ui(|ui| {
                            ui.label(&u.name);
                            links::describe(ui, v, u);
                            ui.label("Щелчок — выбрать и показать\nShift + щелчок — убрать из выделения");
                        });
                    }
                    pp.icon(icon(u), rect.left_center() + vec2(7. * s, 0.), 14. * s, c.accent);
                    pp.left(
                        cut(rect, 20. * s, 69. * s),
                        format!("№ {}", u.body.id),
                        mono(11. * s),
                        c.text,
                    );
                    let hp = u.pct();
                    pp.left(
                        cut(rect, 73. * s, 43. * s),
                        format!("{}%", hp),
                        mono(11. * s),
                        if hp < 35 { c.red } else { c.good },
                    );
                    pp.right(
                        rect,
                        if u.body.weapon.is_some() {
                            loaded_label(u)
                        } else {
                            format!("{} шт.", u.cargo.len())
                        },
                        mono(11. * s),
                        c.soft,
                    );
                }
                if let Some(f) = go {
                    if ui.input(|events| events.modifiers.shift) {
                        self.choose(Some(f), true)
                    } else {
                        self.jump(v, f, true)
                    }
                }
            }
            Some(Focus::Center) => {
                p.left(h, "Командный центр", bold(13.9 * s), c.text);
                value(
                    p,
                    row(r, s, 1),
                    s,
                    "guard",
                    "Прочность",
                    &format!("{} / {}", v.center.hp, v.center.max_hp),
                    c.accent,
                );
                value(
                    p,
                    row(r, s, 2),
                    s,
                    "signal",
                    "Связаны",
                    &v.units.iter().filter(|u| u.linked).count().to_string(),
                    c.good,
                );
                value(
                    p,
                    row(r, s, 3),
                    s,
                    "box",
                    "Доставлено",
                    &v.stats.gathered.to_string(),
                    c.text,
                );
                value(
                    p,
                    row(r, s, 4),
                    s,
                    "attack",
                    "Уничтожено",
                    &v.stats.kills.to_string(),
                    c.text,
                );
            }
            Some(Focus::Pile(id)) => {
                let Some(pile) = v.site(id) else { return };
                p.clip(h).left(h, &pile.label, bold(13.8 * s), c.text);
                if pile.empty {
                    text(1, "Куча исчерпана", c.muted)
                } else if pile.items.is_empty() {
                    text(1, "Нужен осмотр", c.amber);
                    text(2, "Подведите сборщик", c.soft)
                }
                for (i, k) in pile.items.iter().take(4).enumerate() {
                    let d = row(r, s, i + 1);
                    p.clip(d).left(d, k.kind.spec().name, font(11.9 * s), c.text);
                }
            }
            Some(Focus::Contact(id)) => {
                if let Some(radar) = v.radar.iter().find(|r| r.unit == id)
                    && !v.contact(id).is_some_and(|c| c.visible)
                {
                    p.left(h, format!("Радар ПВО · № {id}"), bold(14. * s), c.amber);
                    text(
                        1,
                        &format!("Высота  {:.1} м", radar.altitude as f32 / 1000.).replace('.', ","),
                        c.text,
                    );
                    text(
                        2,
                        if v.tick < radar.lock_ready {
                            "Сопровождение"
                        } else {
                            "Цель захвачена"
                        },
                        c.soft,
                    );
                    text(3, &format!("Установка  № {}", radar.defense), c.muted);
                    return;
                }
                let Some(b) = v.contact(id) else { return };
                p.left(h, format!("Контакт · {}", id), bold(14. * s), c.red);
                text(
                    1,
                    if b.visible {
                        "Наблюдается"
                    } else {
                        "Последние сведения"
                    },
                    c.amber,
                );
                text(
                    2,
                    &format!("Прочность  {} / {}", b.body.hp, b.body.max_hp),
                    c.text,
                );
                text(3, &format!("Замечен  {}", clock(b.seen)), c.muted);
            }
            Some(Focus::Shop(n)) => {
                p.left(h, "Чужой цех", bold(14. * s), c.red);
                if let Some(b) = v.shops.iter().find(|f| f.side == n) {
                    text(1, &format!("Линии  {}", b.shop.lanes.len()), c.text);
                    text(2, &format!("Замечен  {}", clock(b.seen)), c.muted);
                }
            }
            _ => {
                p.left(h, "База", bold(14. * s), c.text);
                value(
                    p,
                    row(r, s, 1),
                    s,
                    "factory",
                    "Цех",
                    ["S", "M", "L"][v.tier.clamp(0, 2) as usize],
                    c.accent,
                );
                value(
                    p,
                    row(r, s, 2),
                    s,
                    "box",
                    "Детали",
                    &v.warehouse.len().to_string(),
                    c.text,
                );
                value(
                    p,
                    row(r, s, 3),
                    s,
                    "metal",
                    "Металл",
                    &format!("{} кг", v.metal / 100),
                    c.text,
                );
                value(
                    p,
                    row(r, s, 4),
                    s,
                    "cpu",
                    "Электроника",
                    &format!("{} кг", v.electronics / 100),
                    c.text,
                );
            }
        }
    }

    fn task_panel(
        &mut self,
        ui: &Ui,
        p: &Pen<'_>,
        r: Rect,
        s: f32,
        v: &View,
        enabled: bool,
        read_only: bool,
        out: &mut Vec<Action>,
    ) {
        if self.selection.len() > 1 {
            self.squad(ui, p, r, s, v, enabled);
            return;
        }
        let c = p.c;
        let h = row(r, s, 0);
        let Some(u) = self.lead(v) else {
            p.left(
                h,
                if read_only {
                    "Осмотр"
                } else {
                    "Управление"
                },
                bold(13.9 * s),
                c.text,
            );
            p.paragraph(
                Rect::from_min_max(row(r, s, 1).min, r.max),
                if read_only {
                    "Выберите машину, чтобы посмотреть её состояние и приказы."
                } else {
                    "Выберите машину или обведите отряд рамкой. Правая кнопка мыши задаёт приказ."
                },
                font(12.1 * s),
                c.soft,
            );
            return;
        };
        if !u.linked {
            p.icon("signal", h.left_center() + vec2(7. * s, 0.), 14. * s, c.red);
            p.left(
                cut(h, 19. * s, h.width() - 20. * s),
                "Ждём связи",
                bold(14. * s),
                c.amber,
            );
            let held = self
                .pending
                .entries
                .iter()
                .enumerate()
                .filter(|(_, o)| o.units.contains(&u.body.id))
                .collect::<Vec<_>>();
            if held.is_empty() {
                p.paragraph(
                    Rect::from_min_max(row(r, s, 1).min, r.max),
                    if read_only {
                        "Показана последняя известная позиция. Ждём восстановления связи с машиной."
                    } else {
                        "Последняя известная позиция. Новые приказы будут отправлены при восстановлении связи."
                    },
                    font(12.1 * s),
                    c.soft,
                );
                return;
            }
            let list = Rect::from_min_max(row(r, s, 1).min, r.max);
            let dy = 22.3 * s;
            p.scroll(ui, list, held.len() as f32 * dy, &mut self.task_scroll);
            let p = &p.clip(list);
            for (i, (index, o)) in held.iter().enumerate() {
                let d = box_at(
                    list.left(),
                    list.top() + dy * i as f32 - self.task_scroll,
                    list.width() - 6. * s,
                    dy,
                );
                if !d.intersects(list) {
                    continue;
                }
                p.left(d, order_name(o.op), font(11.9 * s), c.soft);
                let cancel = centred(d.right() - 8. * s, d.center().y, 16.9 * s);
                let hit = p.hit(ui, ("held", u.body.id, index), cancel, enabled);
                p.icon(
                    "x",
                    cancel.center(),
                    12. * s,
                    if hit.hovered() { c.red } else { c.muted },
                );
                if enabled && hit.clicked() {
                    out.push(Action::CancelLocal(*index, u.body.id))
                }
            }
            return;
        }
        if !read_only
            && self.selection.len() == 1
            && (u.idle() || u.held && u.queue.is_empty())
            && let Some(lane) = (0..v.lines.len()).find(|&n| Self::blocker(v, n) == Some(u.body.id))
        {
            p.left(h, format!("Ворота {} заняты", lane + 1), bold(13.9 * s), c.red);
            p.left(row(r, s, 1), "Машина на выезде", font(12.1 * s), c.text);
            p.left(row(r, s, 2), "Линия ждёт проезда", font(12.1 * s), c.soft);
            let d =
                Rect::from_center_size(row(r, s, 4).center() - vec2(0., 6. * s), vec2(r.width(), 27. * s));
            if p.button(
                ui,
                ("move-clear", lane),
                d,
                "move",
                "Отвести машину",
                if enabled && u.online() {
                    Kind::Primary
                } else {
                    Kind::Disabled
                },
            ) {
                let aim = v.shop.lanes[lane]
                    .exit
                    .offset(-v.shop.sx * 7600, -v.shop.sy * 20100);
                let mut cmd = Order::new(Move).one(u.body.id).at(aim);
                let to =
                    arrival::destinations(v, w22_companion::formation::obstacles(v, &self.cam.map), &cmd)
                        .and_then(|mut pairs| pairs.pop())
                        .map(|(_, to)| to)
                        .filter(|&to| !v.shop.apron().contains(to, u.body.radius));
                if let Some(to) = to {
                    self.target = Some((to, Instant::now(), Move));
                    cmd = cmd.at(to);
                    out.push(Action::Send(cmd));
                } else {
                    out.push(Action::Tip("Нет свободного места. Укажите точку вручную."));
                }
            }
            return;
        }
        let title = if self.march.in_group(u.body.id) {
            "В строю"
        } else if u.held && !u.auto_fire && u.queue.is_empty() {
            "Стоп"
        } else if u.held {
            "Удержание"
        } else {
            match u.program {
                Some(program) if program.assisted => "Автосбор",
                Some(program) if program.op == Collect && program.repeat => "По маршруту",
                Some(program) => order_name(program.op),
                None => "Сейчас",
            }
        };
        p.icon("route", h.left_center() + vec2(7. * s, 0.), 14. * s, c.accent);
        let escort = links::escort(v, u);
        if u.guard > 0 {
            let tag = cut(h, 79. * s, h.width() - 79. * s);
            p.clip(h)
                .left(cut(h, 19. * s, 58. * s), "Охрана", bold(13.6 * s), c.text);
            if let Some(b) = &escort {
                let info = p.hit(ui, ("guard-focus", u.body.id, b.id), tag, enabled);
                let bg = if info.hovered() { c.focused } else { c.field };
                p.p.rect_filled(tag, 1.5 * s, bg);
                p.clip(tag).text(
                    tag.center(),
                    egui::Align2::CENTER_CENTER,
                    b.short(u.body.at),
                    bold(11.45 * s),
                    c.accent,
                );
                if enabled && info.clicked() {
                    self.cam.jump(b.at);
                }
                info.on_hover_text(format!("{}\nПоказать на карте, сохранив выбор бойца", b.name));
            } else {
                p.right(tag, "Нет связи", font(11.45 * s), c.amber);
            }
        } else {
            p.left(cut(h, 19. * s, h.width() - 20. * s), title, bold(14. * s), c.text);
            p.right(
                h,
                if u.trips > 0 {
                    format!("Рейсы  {}", u.trips)
                } else {
                    format!(
                        "{} / {}",
                        u.queue.iter().filter(|t| t.running).count(),
                        u.queue.len()
                    )
                },
                mono(11. * s),
                c.good,
            );
        }
        if u.queue.is_empty() {
            let hint = (u.idle() && !read_only && u.guard == 0).then(|| next_action(u));
            let status = if u.guard > 0 {
                if escort.is_none() {
                    "Ждёт связи с объектом"
                } else if u.auto_fire {
                    "Следит за целями"
                } else {
                    "Прикрывает маршрут"
                }
            } else if let Some((line, _)) = hint {
                line
            } else if u.idle() {
                "Ждёт приказа"
            } else if let Some(pr) = u.program {
                if u.blocked != Wait::None {
                    wait_name(u.blocked)
                } else {
                    use w22_protocol::state::Stage::*;
                    match pr.stage {
                        Out => "К цели",
                        Back => "Возвращается",
                        Inspect => "Осмотр",
                        Load => "Погрузка",
                        Unload => "Разгрузка",
                        Stock => "У склада",
                        Repair => "Ремонт",
                        Supply => "Снабжение",
                        Patrol => "Патруль",
                    }
                }
            } else if u.held && !u.auto_fire {
                "Приказы сняты"
            } else {
                "Следит за целями"
            };
            p.left(
                row(r, s, 1),
                status,
                font(12.4 * s),
                if hint.is_some() { c.text } else { c.soft },
            );
            if let Some(b) = &escort {
                let x = row(r, s, 2);
                p.clip(x).left(x, b.name, font(11.9 * s), c.soft);
            } else if let Some((_, line)) = hint {
                p.left(row(r, s, 2), line, font(11.9 * s), c.soft);
            } else if let Some(program) = u.program
                && let Some(pile) = v.site(program.target)
            {
                p.clip(row(r, s, 2))
                    .left(row(r, s, 2), &pile.label, font(11.7 * s), c.text);
            }
            if u.body.weapon == Some(Weapon::Art) && u.stations().all(|a| a.weapon == Weapon::Art) {
                value(p, row(r, s, 3), s, "focus", "Огонь", "По приказу", c.accent);
            } else if u.body.weapon.is_some() {
                value(
                    p,
                    row(r, s, 3),
                    s,
                    "attack",
                    "Автоогонь",
                    if u.auto_fire { "Вкл." } else { "Выкл." },
                    c.accent,
                );
            }
            if u.body.weapon.is_some() && u.component(Part::Manipulator) {
                let count = ammunition::spares(u).count();
                value(
                    p,
                    row(r, s, 4),
                    s,
                    "box",
                    "Магазинов в кузове",
                    &count.to_string(),
                    c.text,
                );
            } else if u.component(Part::Manipulator) {
                value(
                    p,
                    row(r, s, 4),
                    s,
                    "filter",
                    "Фильтр",
                    if u.filter.is_empty() { "Всё" } else { "Свой" },
                    c.accent,
                );
            }
            return;
        }
        let list = Rect::from_min_max(row(r, s, 1).min, r.max);
        let dy = 22.3 * s;
        p.scroll(ui, list, u.queue.len() as f32 * dy, &mut self.task_scroll);
        let p = &p.clip(list);
        for (i, t) in u.queue.iter().enumerate() {
            let d = box_at(
                list.left(),
                list.top() + dy * i as f32 - self.task_scroll,
                list.width() - 6. * s,
                dy,
            );
            if !d.intersects(list) {
                continue;
            }
            let ink = if t.wait != Wait::None {
                c.amber
            } else if t.running {
                c.good
            } else {
                c.muted
            };
            p.p.circle_filled(d.left_center() + vec2(3.2 * s, 0.), 2.81 * s, ink);
            let aim = links::aim(v, u, t);
            let name = cut(d, 12. * s, if aim.is_some() { 106. } else { 99. } * s);
            let label = if let Some(at) = aim {
                format!("{} · {}", step_name(t), ranges::metres(u.body.at.dist(at)))
            } else if t.kind == w22_protocol::state::TaskKind::Unload {
                if u.cargo.iter().any(|k| !k.tow) {
                    "Кузов".to_owned()
                } else {
                    format!("Прицеп № {}", u.train().count())
                }
            } else {
                step_name(t).to_owned()
            };
            p.clip(name).left(name, label, font(11.8 * s), c.text);
            let detail = if t.wait != Wait::None {
                wait_name(t.wait).to_owned()
            } else if t.left > 0
                && t.left <= HZ
                && matches!(
                    t.kind,
                    w22_protocol::state::TaskKind::Unload | w22_protocol::state::TaskKind::UnloadRaw
                )
            {
                let tenths = (t.left * 10 + HZ - 1) / HZ;
                format!("{},{} с", tenths / 10, tenths % 10)
            } else if t.left > 0 {
                format!("{} с", (t.left + HZ - 1) / HZ)
            } else if t.kind == TaskKind::Fire && aim.is_none() {
                "Нет контакта".into()
            } else if t.target != 0 {
                format!("№ {}", t.target)
            } else if t.running {
                "Идёт".into()
            } else {
                "Далее".into()
            };
            if let Some(at) = aim {
                let hit = p.hit(
                    ui,
                    ("view-aim", u.body.id, t.id, t.target),
                    cut(d, 0., d.width() - 23. * s),
                    enabled,
                );
                if enabled && hit.clicked() {
                    self.cam.jump(at);
                }
                hit.on_hover_text(if t.kind == TaskKind::Salvo {
                    "Показать точку залпа"
                } else {
                    "Показать цель, сохранив выбор бойца"
                });
            }
            let start = if aim.is_some() { 118. * s } else { 0. };
            p.right(
                cut(d, start, d.width() - start - 21. * s),
                detail,
                font(11.45 * s),
                ink,
            );
            if !read_only {
                let cancel = centred(d.right() - 8. * s, d.center().y, 16.9 * s);
                let result = p.hit(ui, ("cancel", u.body.id, t.id), cancel, enabled);
                p.icon(
                    "x",
                    cancel.center(),
                    12. * s,
                    if result.hovered() { c.red } else { c.muted },
                );
                if enabled && result.clicked() {
                    out.push(Action::Send(Order {
                        command: t.id,
                        ..Order::new(Cancel).one(u.body.id)
                    }))
                }
            }
        }
    }

    fn industry(
        &mut self,
        ui: &Ui,
        p: &Pen<'_>,
        r: Rect,
        s: f32,
        v: &View,
        enabled: bool,
        read_only: bool,
        out: &mut Vec<Action>,
    ) {
        let c = p.c;
        let h = row(r, s, 0);
        let hit = p.hit(ui, "production-hud", h, enabled && !read_only);
        p.icon("shop", h.left_center() + vec2(8. * s, 0.), 16. * s, c.accent);
        p.left(
            cut(h, 21. * s, 72. * s),
            if v.reception.flights.is_empty() {
                "Цех".into()
            } else {
                format!("Цех · ↑{}", v.reception.flights.len())
            },
            bold(14.2 * s),
            if hit.hovered() { c.accent } else { c.text },
        );
        p.right(
            h,
            format!(
                "{} / {}{}",
                v.lines.iter().filter(|l| l.job.is_some()).count(),
                v.lines.len(),
                if read_only { "" } else { "  ›" }
            ),
            mono(12.1 * s),
            c.accent,
        );
        if enabled && !read_only && hit.clicked() {
            out.push(Action::Open(Page::Workshop))
        }
        hit.on_hover_ui(|ui| receiving_hint(ui, v));
        let count = v.jobs().count();
        let list = Rect::from_min_max(row(r, s, 1).min, r.max);
        if count == 0 {
            let d = row(r, s, 1);
            p.left(d, "Линии свободны", font(12.5 * s), c.soft);
            value(
                p,
                row(r, s, 2),
                s,
                "box",
                "Склад",
                &v.warehouse.len().to_string(),
                c.text,
            );
            let free = v.reception.free(&v.shop);
            value(
                p,
                row(r, s, 3),
                s,
                "unload",
                "Приёмка",
                &format!("{}/{}", free, v.shop.lanes.len() * PER_LINE),
                if free == 0 { c.amber } else { c.good },
            );
            if read_only {
                value(
                    p,
                    row(r, s, 4),
                    s,
                    "box",
                    "Тележек у цеха",
                    &v.reception.parked.len().to_string(),
                    c.text,
                );
                return;
            }
            let d =
                Rect::from_center_size(row(r, s, 4).center() - vec2(0., 3. * s), vec2(r.width(), 24. * s));
            badge(p, d, s, "factory", "Открыть цех", c.accent);
            if enabled && p.hit(ui, "build-now", d, true).clicked() {
                out.push(Action::Open(Page::Workshop))
            }
            return;
        }
        let dy = 41. * s;
        p.scroll(ui, list, count as f32 * dy, &mut self.industry_scroll);
        let p = &p.clip(list);
        for (i, j) in v.jobs().enumerate() {
            let d = box_at(
                list.left(),
                list.top() + dy * i as f32 - self.industry_scroll,
                list.width() - 6. * s,
                dy - 3. * s,
            );
            if !d.intersects(list) {
                continue;
            }
            let h = box_at(d.left(), d.top(), d.width(), 21. * s);
            let ink = if j.blocked {
                c.red
            } else if j.remaining == j.total {
                c.muted
            } else {
                c.accent
            };
            let name = if j.name.is_empty() {
                order_name(j.op)
            } else {
                &j.name
            };
            let gate = j
                .blocked
                .then(|| {
                    v.lines
                        .iter()
                        .position(|l| l.job.as_ref().is_some_and(|job| job.id == j.id))
                })
                .flatten();
            let time = if let Some(lane) = gate {
                format!("Ворота {}  ›", lane + 1)
            } else {
                format!("{} с", (j.remaining + HZ - 1) / HZ)
            };
            let width = p.right(h, time, font(11.6 * s), ink).width();
            let text = cut(h, 0., (h.width() - width - 8. * s).max(0.));
            p.clip(text).left(text, name, bold(11.9 * s), c.text);
            p.bar(
                box_at(d.left(), d.top() + 24. * s, d.width(), 4.4 * s),
                1. - j.remaining as f32 / j.total.max(1) as f32,
                ink,
            );
            if enabled && (!read_only || gate.is_some()) && p.hit(ui, ("line", j.id), d, true).clicked() {
                if let Some(lane) = gate {
                    self.locate_gate(v, lane)
                } else {
                    out.push(Action::Open(Page::Workshop))
                }
            }
        }
    }

    pub(super) fn history(&mut self, ui: &Ui, p: &Pen<'_>, r: Rect, s: f32, v: &View, enabled: bool) {
        let c = p.c;
        let h = row(r, s, 0);
        p.icon("lists", h.left_center() + vec2(8. * s, 0.), 15.8 * s, c.accent);
        p.left(cut(h, 20. * s, 94. * s), "События", bold(14. * s), c.text);
        p.right(
            h,
            if self.expand {
                "Свернуть"
            } else {
                "Все  ›"
            },
            bold(11.6 * s),
            c.accent,
        );
        if enabled && p.hit(ui, "expand-log", h, true).clicked() {
            self.expand = !self.expand;
        }
        if v.log.is_empty() {
            p.left(row(r, s, 1), "Начало партии", font(11.9 * s), c.soft);
            p.left(row(r, s, 2), format!("Сид  {}", v.seed), mono(10.9 * s), c.muted);
            return;
        }
        let bottom = Rect::from_min_max(row(r, s, 1).min, r.max);
        let area = if self.expand {
            let pop = Rect::from_min_max(
                pos2(
                    r.left() - 8. * s,
                    (r.top() - 411. * s).max(p.bounds.top() + 45. * s),
                ),
                r.right_top() + vec2(8., 0.) * s,
            );
            let content = slot(p, pop, s);
            let mut active = bottom;
            active.min.y = content.top();
            active.max.y = content.bottom();
            active
        } else {
            bottom
        };
        let dy = 22.65 * s;
        p.scroll(ui, area, v.log.len() as f32 * dy, &mut self.event_scroll);
        let label = &p.clip(area);
        for (i, e) in v.log.iter().rev().enumerate() {
            let row = box_at(
                area.left(),
                area.top() + i as f32 * dy - self.event_scroll,
                area.width() - 6. * s,
                dy,
            );
            if !row.intersects(area) {
                continue;
            }
            let gate = (e.code == "GATE")
                .then(|| usize::try_from(e.object).ok()?.checked_sub(1))
                .flatten()
                .filter(|&n| n < v.shop.lanes.len());
            let focus = if gate.is_some() {
                Some(Focus::Workshop)
            } else if matches!(
                e.code.as_str(),
                "GATE" | "ELIMINATED" | "QUEUED" | "CANCELLED" | "COMPLETE" | "UPGRADED"
            ) {
                None
            } else if v.unit(e.object).is_some() {
                Some(Focus::Unit(e.object))
            } else if v.site(e.object).is_some() {
                Some(Focus::Pile(e.object))
            } else if v.contact(e.object).is_some() {
                Some(Focus::Contact(e.object))
            } else if e.object == v.center.id {
                Some(Focus::Center)
            } else {
                None
            };
            let react = label.hit(ui, ("event", e.id), row, enabled && focus.is_some());
            if react.hovered() {
                label.p.rect_filled(row, 2. * s, c.focused);
            }
            let ink = if matches!(
                e.code.as_str(),
                "LOST" | "UNDER_ATTACK" | "REJECTED" | "GATE" | "OUTSIDE_YARD"
            ) {
                c.red
            } else if matches!(e.code.as_str(), "DELIVERED" | "BUILT" | "KILL") {
                c.good
            } else {
                c.text
            };
            label.left(row, clock(e.tick), mono(10.8 * s), c.muted);
            label.left(
                cut(row, 46. * s, row.width() - 46. * s),
                event(e, &v.deployment.colors),
                font(11.8 * s),
                ink,
            );
            if enabled
                && react.clicked()
                && let Some(where_) = focus
            {
                if let Some(lane) = gate {
                    self.locate_gate(v, lane)
                } else {
                    self.jump(v, where_, true)
                }
                self.expand = false;
            }
        }
    }
    pub(super) fn hud(
        &mut self,
        ui: &Ui,
        p: &Pen<'_>,
        f: Frames,
        v: &View,
        room: Option<&Room>,
        profile: &Profile,
        layout: &Layout,
        assist: &str,
        enabled: bool,
        read_only: bool,
        paused: bool,
        rate: u8,
        out: &mut Vec<Action>,
    ) {
        self.banner(ui, p, f, v, room, assist, enabled, read_only, paused, out);
        self.groups_panel(ui, p, f, v, enabled, read_only, profile);
        self.alarm_button(ui, p, f, v, profile.key("alarm"), enabled, out);
        let s = f.s;
        let c = p.c;
        let area = f.bottom.shrink2(vec2(7., 6.) * s);
        let (map, area) = personal::arrangement(area, layout, s);
        p.p.rect(map, 1.5 * s, c.field, (s, c.border), StrokeKind::Inside);
        self.minimap(ui, p, map, s, v, profile, enabled, read_only, out);
        let pad = 6. * s;
        let right = area.right() - 451. * s;
        let hidden = layout.monitor == w22_companion::controls::Monitor::None;
        let width = (right - area.left() - 4. * pad) / if hidden { 3. } else { 4. };
        let panel = |n: f32, offset: f32, expand: f32| {
            slot(
                p,
                box_at(
                    area.left() + n * (width + pad) + offset * s,
                    area.top(),
                    width + expand * s,
                    area.height(),
                ),
                s,
            )
        };
        let subject = match self.focus {
            Some(Focus::Unit(id)) if self.selection.len() == 1 => Some(id),
            Some(Focus::Workshop) => Some(0),
            _ => None,
        };
        if let Some(crew) = v.crew.as_ref()
            && let Some(d) = subject.and_then(|id| crew.last(id))
            && (crew.observer || crew.commanders.len() > 1 || d.seat != crew.seat)
        {
            let box_ = box_at(area.left(), f.bottom.top() - 29. * s, 315. * s, 25. * s);
            p.p.rect_filled(box_, 1.5 * s, c.panel);
            p.icon("user", box_.left_center() + vec2(13. * s, 0.), 13. * s, c.accent);
            let name = if d.seat == crew.seat {
                "Вы"
            } else {
                d.name.as_str()
            };
            let line = cut(box_, 25. * s, box_.width() - 30. * s);
            p.clip(line).left(
                line,
                format!("{name}  ·  {}  ·  {}", order_name(d.op), clock(d.tick)),
                bold(12. * s),
                c.text,
            );
        }
        self.selection_panel(ui, p, panel(0., 0., -13.), s, v, enabled);
        self.task_panel(ui, p, panel(1., -13., -2.), s, v, enabled, read_only, out);
        self.industry(
            ui,
            p,
            panel(2., -15., if hidden { 15. } else { -32. }),
            s,
            v,
            enabled,
            read_only,
            out,
        );
        if !hidden {
            self.monitor(ui, p, panel(3., -47., 47.), s, v, enabled, layout)
        }
        let commands = Rect::from_min_max(pos2(right, area.top()), area.max);
        self.orders(
            ui,
            p,
            commands,
            s,
            v,
            profile,
            layout,
            enabled,
            room.is_some_and(|r| r.mode == w22_protocol::wire::Mode::Replay),
            paused,
            rate,
            out,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn estimate_uses_chambered_ammunition_and_no_enemy_data() {
        use Part::*;
        assert_eq!(siege_estimate(Weapon::Light, AmmoLight, 100), Some((2, 960)));
        assert_eq!(siege_estimate(Weapon::Medium, AmmoMedium, 100), Some((10, 192)));
        assert_eq!(siege_estimate(Weapon::Precision, AmmoMedium, 100), Some((8, 240)));
        assert_eq!(siege_estimate(Weapon::Precision, AmmoAp, 100), Some((20, 96)));
        assert_eq!(siege_estimate(Weapon::Heavy, AmmoHeavy, 75), Some((30, 64)));
        assert_eq!(siege_estimate(Weapon::Art, AmmoArt, 100), Some((160, 12)));
        assert_eq!(siege_estimate(Weapon::Art, AmmoArt, 93), Some((149, 13)));
        assert_eq!(siege_estimate(Weapon::Heavy, AmmoHeavy, 0), None);
        assert_eq!(siege_estimate(Weapon::Light, AmmoAp, 100), None);
        assert_eq!(siege_estimate(Weapon::Aa, AmmoAa, 100), None);
    }
}
