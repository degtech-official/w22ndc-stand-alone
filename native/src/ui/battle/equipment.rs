use super::*;
use w22_protocol::{
    carrying,
    catalog::{Item, Part::*, salvage},
    maintenance,
    math::sq,
    orders::Op::*,
    state::Work,
};

pub(super) fn height(u: &Unit, z: i64) -> Order {
    let goal = u
        .queue
        .iter()
        .find(|t| t.kind == TaskKind::Move)
        .and_then(|t| t.to)
        .unwrap_or(u.body.at);
    Order {
        z: Some(z),
        ..Order::new(Move).one(u.body.id).at(goal)
    }
}
fn near(v: &View, u: &Unit) -> bool {
    v.shop.lanes.iter().any(|d| d.at.range2(u.body.at) <= sq(15000))
}
fn available(v: &View, u: &Unit, number: usize) -> Vec<(Item, &'static str)> {
    let mut list = Vec::new();
    if near(v, u) {
        let mounted = u.station(number).and_then(|a| a.magazine(u));
        list.extend(
            v.warehouse
                .iter()
                .filter(|k| k.kind.ammo() && carrying::magazine_for(u, **k, false, number).is_ok())
                .map(|&k| (k, "Склад")),
        );
        list.sort_by_key(|(k, _)| {
            (
                mounted.is_some_and(|p| p.kind != k.kind),
                -k.rounds,
                -k.condition,
                k.id,
            )
        });
    }
    let mut reserve = u
        .cargo
        .iter()
        .filter(|k| carrying::field_stock_for(u, u, k.id, Some(number)).is_ok())
        .copied()
        .collect::<Vec<_>>();
    reserve.sort_by_key(|p| (-p.rounds, -p.condition, p.id));
    list.extend(reserve.into_iter().map(|k| (k, "Груз")));
    list
}
fn best_magazine(
    v: &View,
    u: &Unit,
    a: w22_protocol::armament::Station,
    reserved: &std::collections::BTreeSet<Id>,
) -> Option<Id> {
    let current = a.magazine(u);
    let improves = |k: &Item| {
        k.kind.ammo()
            && !reserved.contains(&k.id)
            && current.is_none_or(|m| m.rounds == 0 || (m.kind == k.kind && k.rounds > m.rounds))
    };
    let stock = near(v, u).then_some(v.warehouse.as_slice()).unwrap_or_default();
    stock
        .iter()
        .filter(|k| improves(k) && carrying::magazine_for(u, **k, false, a.number).is_ok())
        .chain(
            u.cargo
                .iter()
                .filter(|k| improves(k) && carrying::field_stock_for(u, u, k.id, Some(a.number)).is_ok()),
        )
        .max_by_key(|k| (k.rounds, k.condition, -k.id))
        .map(|k| k.id)
}

// Each selected gun needs its own serial number. This plan only avoids
// duplicate requests in our client. Approval stays with the simulation.
pub(super) fn reload_orders(v: &View, ids: &[Id], pending: &[Order]) -> Vec<Order> {
    let mut used = std::collections::BTreeSet::new();
    for task in v
        .units
        .iter()
        .flat_map(|u| &u.queue)
        .filter(|t| t.kind == TaskKind::Reload)
    {
        used.insert(if task.started < 0 {
            task.work.item
        } else {
            task.from
        });
    }
    for order in pending
        .iter()
        .filter(|o| o.op == Reload && !o.units.iter().any(|id| ids.contains(id)))
    {
        used.insert(order.item);
    }
    let unit = crate::scene::frame::by_id(&v.units, |u| u.body.id);
    let mut guns: Vec<_> = ids
        .iter()
        .filter_map(|&id| unit(id))
        .flat_map(|u| u.stations().map(move |a| (u, a)))
        .filter(|(u, a)| a.barrel(u).is_some() && !a.busy(u, TaskKind::Reload))
        .collect();
    guns.sort_by_key(|(u, a)| (!u.linked, a.rounds(u), u.body.id, a.number));
    let mut result = Vec::new();
    for (u, a) in guns {
        if let Some(item) = best_magazine(v, u, a, &used) {
            used.insert(item);
            result.push(Order {
                item,
                station: (!u.secondary.is_empty()).then_some(a.number),
                ..Order::new(Reload).one(u.body.id)
            });
        }
    }
    result
}

#[derive(Default)]
struct List {
    offset: f32,
}
struct Row {
    id: Id,
    kind: Part,
    note: String,
    condition: i64,
}
fn row(item: &Item, origin: &str) -> Row {
    let info = if item.tow {
        "Прицеп".into()
    } else if item.kind.battery() {
        format!("{} Вт·ч", item.watt_hours())
    } else if item.kind.ammo() {
        format!("{} из {} выстр.", item.rounds, item.kind.capacity())
    } else {
        format!("{} кг", hud::mass(item.grams))
    };
    Row {
        id: item.id,
        kind: item.kind,
        condition: item.condition,
        note: if origin.is_empty() {
            info
        } else {
            format!("{origin}  ·  {info}")
        },
    }
}
impl List {
    fn draw(
        &mut self,
        ui: &Ui,
        p: &Pen,
        r: Rect,
        index: u8,
        name: &str,
        rows: &[Row],
        current: Option<Id>,
    ) -> Option<Id> {
        let (s, c) = (p.s, p.c);
        let head = Rect::from_min_size(r.min, vec2(r.width(), 27. * s));
        p.left(head, name, bold(14. * s), c.text);
        p.right(head, rows.len(), mono(12.5 * s), c.soft);
        let list = Rect::from_min_max(r.min + vec2(0., 34. * s), r.max);
        p.p.rect(list, 5. * s, c.field, (s, c.border), StrokeKind::Inside);
        let step = 49. * s;
        let area = list.shrink(5. * s);
        p.scroll(ui, area, step * rows.len() as f32, &mut self.offset);
        if rows.is_empty() {
            p.text(
                area.center(),
                Align2::CENTER_CENTER,
                if current.is_none() {
                    "Грузовой отсек пуст"
                } else {
                    "Нет подходящих деталей"
                },
                font(14. * s),
                c.muted,
            );
        }
        let pen = p.clip(area);
        let first = (self.offset / step) as usize;
        let last = rows.len().min(first + 2 + (area.height() / step) as usize);
        let mut clicked = None;
        for (i, k) in rows.iter().enumerate().take(last).skip(first) {
            let t = box_at(
                area.left(),
                area.top() + i as f32 * step - self.offset,
                area.width() - 6. * s,
                step - 2. * s,
            );
            if !area.intersects(t) {
                continue;
            }
            let selected = Some(k.id) == current;
            let response = pen.hit(ui, ("serial", index, k.id), t, current.is_some());
            if current.is_some() && response.clicked() {
                clicked = Some(if selected { 0 } else { k.id })
            }
            if selected || response.hovered() && current.is_some() {
                pen.p.rect(
                    t,
                    6. * s,
                    if selected { c.focused } else { c.raised },
                    (s, if selected { c.accent } else { c.rule }),
                    StrokeKind::Inside,
                );
            }
            pen.art.part(
                &pen.p,
                k.kind.key(),
                box_at(t.left() + 3. * s, t.top() + 4. * s, 53. * s, 38. * s),
            );
            let x = t.left() + 64. * s;
            let label = box_at(x, t.top(), t.width() - 123. * s, 25. * s);
            let tint = if k.condition <= 0 {
                c.red
            } else if k.condition < 75 {
                c.amber
            } else {
                c.good
            };
            pen.clip(label).left(
                label,
                k.kind.spec().name,
                bold(13.45 * s),
                if selected { c.accent } else { c.text },
            );
            pen.right(
                Rect::from_min_max(label.min, pos2(t.right() - 8. * s, label.bottom())),
                format!("{} %", k.condition),
                mono(12.3 * s),
                tint,
            );
            let info = box_at(x, t.top() + 22. * s, t.width() - 71. * s, 20. * s);
            let info = info.intersect(area);
            let detail = if k.id == 0 {
                k.note.clone()
            } else {
                format!("№ {}   ·   {}", k.id, k.note)
            };
            pen.clip(info).left(
                box_at(x, t.top() + 22. * s, t.width() - 71. * s, 20. * s),
                detail,
                font(12.2 * s),
                c.soft,
            );
        }
        clicked
    }
}

pub(super) struct Sheet {
    order: Order,
    details: bool,
    columns: [List; 2],
    search: String,
    metal: String,
    electronic: String,
    points: String,
    altitude: i64,
}

fn hundredths(value: &str) -> Option<i64> {
    let s = value.trim();
    if s.is_empty() {
        return Some(0);
    }
    let (a, b) = s.split_once([',', '.']).unwrap_or((s, ""));
    if !a.bytes().chain(b.bytes()).all(|n| n.is_ascii_digit()) || b.len() > 2 {
        return None;
    }
    let units = if a.is_empty() { 0 } else { a.parse::<i64>().ok()? };
    if units > 10000 {
        return None;
    }
    let hundredths = match b.len() {
        0 => 0,
        1 => b.parse::<i64>().ok()? * 10,
        _ => b.parse().ok()?,
    };
    (units * 100 + hundredths <= 1000000).then_some(units * 100 + hundredths)
}
fn kg(amount: i64) -> String {
    format!("{},{:02}", amount / 100, amount % 100)
}

impl Sheet {
    pub fn new(v: &View, id: Id, op: Option<Op>, target: Id) -> Self {
        let u = v.unit(id).expect("selection");
        let mut order = Order::new(op.unwrap_or(Stop)).one(id).target(target);
        if op == Some(Reload) {
            let plan = reload_orders(v, &[id], &[]);
            order.item = plan.first().map_or(0, |o| o.item);
            if !u.secondary.is_empty() {
                order.station = plan.first().and_then(|o| o.station).or(Some(1));
            }
        }
        Self {
            order,
            details: op.is_none(),
            columns: Default::default(),
            search: String::new(),
            metal: String::new(),
            electronic: String::new(),
            points: String::new(),
            altitude: u.altitude,
        }
    }
    fn caption(&self) -> &'static str {
        if self.details {
            return "Состав машины";
        }
        match self.order.op {
            Repair => "Полевой ремонт",
            Refit => "Замена узлов",
            Attack => "Прицельный огонь",
            Collect => "Выбор из кучи",
            DropCargo => "Оставить груз",
            Supply => "Сменить магазин у соседа",
            Handoff => "Передать деталь",
            LoadId => "Загрузить со склада",
            LoadRaw => "Взять сырьё",
            PassRaw => "Передать сырьё",
            Stock => "Запасные магазины",
            Reload => "Смена магазина",
            Move => "Высота полёта",
            Service => "Обслуживание борта",
            op => order_name(op),
        }
    }

    fn raw(&mut self, ui: &mut Ui, p: &Pen, r: Rect, v: &View, u: &Unit) -> Result<String, &'static str> {
        let (s, c) = (p.s, p.c);
        let source = if self.order.op == LoadRaw {
            (v.metal, v.electronics)
        } else {
            (u.systems.metal, u.systems.electronics)
        };
        let recipient = if self.order.op == LoadRaw {
            u
        } else {
            v.unit(self.order.target).ok_or("MISSING")?
        };
        for (i, (key, label, amount, input)) in [
            ("metal", "Металл", source.0, &mut self.metal),
            ("cpu", "Электроника", source.1, &mut self.electronic),
        ]
        .into_iter()
        .enumerate()
        {
            let col = box_at(
                r.left() + i as f32 * (r.width() + 18. * s) / 2.,
                r.top(),
                r.width() * 0.5 - 9. * s,
                r.height(),
            );
            p.p.rect(col, 5. * s, c.field, (s, c.border), StrokeKind::Inside);
            let area = col.shrink(22. * s);
            p.icon(key, area.left_top() + vec2(13., 15.) * s, 27. * s, c.accent);
            p.text(
                area.left_top() + vec2(38., 15.) * s,
                Align2::LEFT_CENTER,
                label,
                bold(19. * s),
                c.text,
            );
            p.text(
                area.left_top() + vec2(0., 60.) * s,
                Align2::LEFT_CENTER,
                format!("Доступно  {} кг", kg(amount)),
                font(14.5 * s),
                c.soft,
            );
            let line = box_at(area.left(), area.top() + 88. * s, area.width(), 45. * s);
            p.edit(ui, key, line, input, "0,00", mono(21. * s), 8);
            p.right(
                Rect::from_min_max(line.min, line.max - vec2(12. * s, 0.)),
                "кг",
                bold(15. * s),
                c.muted,
            );
            let w = (area.width() + 8. * s) / 4.;
            for (j, (name, step)) in [("+ 0,1", 10), ("+ 1", 100), ("+ 5", 500), ("Сброс", 0)]
                .into_iter()
                .enumerate()
            {
                let button = box_at(
                    area.left() + j as f32 * w,
                    line.bottom() + 16. * s,
                    w - 8. * s,
                    32. * s,
                );
                if p.button(ui, ("raw", i, j), button, "", name, Kind::Normal) {
                    *input = if step == 0 {
                        String::new()
                    } else {
                        kg((hundredths(input).unwrap_or_default() + step).min(amount))
                    };
                }
            }
        }
        let m = hundredths(&self.metal).ok_or("QUANTITY")?;
        let e = hundredths(&self.electronic).ok_or("QUANTITY")?;
        if m + e == 0 {
            return Err("QUANTITY");
        }
        if m > source.0 || e > source.1 {
            return Err("RAW_MISSING");
        }
        if !carrying::raw(recipient, m + e) {
            return Err("CARGO_FULL");
        }
        self.order.metal = m;
        self.order.electronics = e;
        Ok(format!(
            "Груз  {} кг  ·  машина № {}",
            kg(m + e),
            recipient.body.id
        ))
    }
    fn height(&mut self, ui: &Ui, p: &Pen, r: Rect, u: &Unit) -> Result<String, &'static str> {
        let (s, c) = (p.s, p.c);
        let button = |x, w| box_at(r.left() + x * s, r.top() + 125. * s, w * s, 40. * s);
        p.text(
            r.center_top() + vec2(0., 19.) * s,
            Align2::CENTER_CENTER,
            if u.link_floor == 0 {
                format!(
                    "Сейчас  {:.1} м   ·   Высота по связи не ограничена",
                    u.altitude as f32 * 0.001
                )
            } else {
                format!(
                    "Сейчас  {:.1} м   ·   Для связи от {:.1} м",
                    u.altitude as f32 * 0.001,
                    u.link_floor as f32 * 0.001
                )
            }
            .replace('.', ","),
            font(15. * s),
            c.soft,
        );
        p.text(
            r.center_top() + vec2(0., 74.) * s,
            Align2::CENTER_CENTER,
            if self.altitude == 0 {
                "Посадка".into()
            } else {
                format!("{:.1} м", self.altitude as f32 * 0.001).replace('.', ",")
            },
            title(36. * s),
            c.text,
        );
        let width = r.width() / s;
        if p.button(ui, "lower", button(0., 44.), "minus", "", Kind::Normal) {
            self.altitude = (self.altitude - 1000).max(0)
        }
        if p.button(ui, "raise", button(width - 44., 44.), "plus", "", Kind::Normal) {
            self.altitude = (self.altitude + 1000).min(24000)
        }
        let track = button(65., width - 130.);
        let resp = ui.interact(
            track,
            egui::Id::unique("flight-altitude"),
            egui::Sense::click_and_drag(),
        );
        if (resp.clicked() || resp.dragged())
            && let Some(cursor) = resp.interact_pointer_pos()
        {
            self.altitude =
                (((cursor.x - track.left()) / track.width() * 24.).round() as i64).clamp(0, 24) * 1000;
        }
        let point = |z: i64| track.left_center() + vec2(track.width() * z as f32 / 24000., 0.);
        p.p.line_segment([point(0), point(24000)], (5. * s, c.rule));
        p.p.line_segment([point(0), point(self.altitude)], (5. * s, c.accent));
        p.p.line_segment([point(0), point(u.link_floor)], (5. * s, c.amber));
        for z in [0, 6000, 12000, 18000, 24000] {
            let at = point(z);
            p.p.circle_filled(at, 3.8 * s, c.soft);
            p.text(
                at + vec2(0., 18. * s),
                Align2::CENTER_TOP,
                z / 1000,
                mono(13. * s),
                c.soft,
            );
        }
        p.p.circle(point(self.altitude), 10. * s, c.accent, (2. * s, c.text));
        let w = (width + 10.) / 4.;
        for (i, name) in ["Посадка", "10 м", "16 м", "24 м"].into_iter().enumerate() {
            let b = button(i as f32 * w, w - 10.).translate(vec2(0., 88. * s));
            if p.button(ui, ("alt", i), b, "", name, Kind::Normal) {
                self.altitude = [0, 10000, 16000, 24000][i]
            }
        }
        self.order = height(u, self.altitude);
        Ok("Абсолютная высота   ·   PgUp / PgDn по 2 м".into())
    }
    fn lists(&mut self, ui: &mut Ui, p: &Pen, r: Rect, v: &View, u: &Unit) -> Result<String, &'static str> {
        let s = p.s;
        let mut both = |a: &str, items: &[Row], b: &str, other: &[Row], selected: Option<(Id, Id)>| {
            let width = (r.width() - 18. * s) * 0.5;
            let col = Rect::from_min_size(r.min, vec2(width, r.height()));
            (
                self.columns[0].draw(ui, p, col, 0, a, items, selected.map(|x| x.0)),
                self.columns[1].draw(
                    ui,
                    p,
                    col.translate(vec2(width + 18. * s, 0.)),
                    1,
                    b,
                    other,
                    selected.map(|x| x.1),
                ),
            )
        };
        if self.details {
            let mounted: Vec<_> = u
                .parts
                .iter()
                .map(|k| {
                    let station = u.stations().find(|a| a.mag == k.id || a.gun == k.id);
                    let tag = station.map_or_else(String::new, |a| {
                        if a.number == 1 {
                            "№1 · Основное".into()
                        } else {
                            format!("№{} · Вне брони", a.number)
                        }
                    });
                    let mut record = row(k, &tag);
                    if let Some(h) = &u.systems.last_hit
                        && let Some((_, amount)) = h.wear.iter().find(|f| f.0 == k.id)
                    {
                        record.note = format!("{}  ·  −{amount}", record.note);
                    }
                    record
                })
                .collect();
            let load: Vec<_> = u.cargo.iter().map(|k| row(k, "")).collect();
            both("Установлено", &mounted, "Груз и прицеп", &load, None);
            let (g, a) = carrying::used(u, 0);
            let mut note = format!(
                "Металл  {} кг   ·   Электроника  {} кг   ·   Груз  {} кг   ·   {:.2} / {:.2} м²",
                kg(u.systems.metal),
                kg(u.systems.electronics),
                hud::mass(g),
                a as f32 / 10000.,
                carrying::capacity(u) as f32 / 10000.
            )
            .replace('.', ",");
            if let Some(h) = &u.systems.last_hit {
                note += &format!(
                    "\nПоследнее попадание  {}   ·   Корпус  −{}   ·   Броня  −{}",
                    messages::clock(h.tick),
                    h.hull,
                    h.armor
                );
                if !h.detonations.is_empty() {
                    let blast = h.detonations.iter().map(|d| d.damage).sum::<i64>();
                    note += &format!("   ·   Из них от детонации  −{blast}");
                }
            } else if u.body.air {
                note += &format!(
                    "\nВысота  {:.1} м   ·   Ловушка  {}   ·   Связь  № {}",
                    u.altitude as f32 / 1000.,
                    if u.systems.flare {
                        "готова"
                    } else {
                        "израсходована"
                    },
                    u.relay
                )
                .replace('.', ",")
            }
            return Ok(note);
        }
        let o = &mut self.order;
        if matches!(o.op, Refit | Repair) {
            let b = v.unit(o.target).ok_or("FRIEND")?;
            let patch = o.op == Repair;
            let targets = b
                .parts
                .iter()
                .filter(|k| {
                    if patch {
                        (k.kind.hull().is_some() || maintenance::patchable(k.kind)) && k.condition < 80
                    } else {
                        carrying::replaceable(k.kind)
                    }
                })
                .map(|k| {
                    let mut pick = row(k, "");
                    if k.kind.hull().is_some() {
                        pick.id = 0;
                        pick.note = "Корпус".into()
                    }
                    pick
                })
                .collect::<Vec<_>>();
            let mut spare = Vec::new();
            for (source, tag) in [(u, "Мастер"), (b, "Цель")] {
                if !patch && source.body.id != u.body.id {
                    continue;
                }
                for k in &source.cargo {
                    let donor = k.condition < 75 && !k.kind.spec().unique && salvage(k) != (0, 0);
                    if !k.tow
                        && if patch {
                            donor
                        } else {
                            k.condition > 0 && carrying::replaceable(k.kind)
                        }
                    {
                        spare.push(row(k, tag))
                    }
                }
            }
            let (target, cargo) = both(
                &format!("Машина № {}  ·  узел", b.body.id),
                &targets,
                if patch {
                    "Донор  ·  по желанию"
                } else {
                    "Запчасть мастера"
                },
                &spare,
                Some((o.target_part, o.item)),
            );
            if let Some(id) = target {
                o.target_part = id
            }
            if let Some(id) = cargo {
                o.item = id
            }
            let work = Work::from_order(o);
            if patch {
                let plan = maintenance::patch(u, b, work)?;
                if plan.metal > u.systems.metal || plan.electronics > u.systems.electronics {
                    return Err("RAW_MISSING");
                }
                return Ok(format!(
                    "+{}   ·   Металл {} кг   ·   Электроника {} кг   ·   {:.1} с",
                    plan.increase,
                    kg(plan.metal),
                    kg(plan.electronics),
                    plan.duration as f32 / 60.
                )
                .replace('.', ","));
            }
            let plan = maintenance::refit(u, b, work)?;
            let action = if o.item == 0 {
                "Снять деталь"
            } else if o.target_part == 0 {
                "Добавить деталь"
            } else {
                "Заменить деталь"
            };
            return Ok(format!("{action}   ·   {} с", plan.duration / HZ));
        }

        let mut list = Vec::new();
        let mut add = |items: &[Item], origin: &str| {
            list.extend(
                items
                    .iter()
                    .filter(|k| match o.op {
                        Collect => true,
                        LoadId => carrying::fits(u, **k, 0) || u.walker() && k.kind == Cpu && k.acceptable(),
                        Handoff => !k.tow,
                        DropCargo => u.can_drop(k.id),
                        Service => k.kind == Drop && k.acceptable(),
                        _ => false,
                    })
                    .map(|i| row(i, origin)),
            )
        };
        let name = match o.op {
            Attack => {
                let contact = v.contact(o.target).filter(|c| c.visible).ok_or("CONTACT")?;
                for k in &contact.installed {
                    if k.kind.hull().is_none() && !matches!(k.kind, Plate | PlateLight) && k.condition > 0 {
                        list.push(Row {
                            kind: k.kind,
                            id: k.id,
                            note: format!("Машина № {}", o.target),
                            condition: k.condition,
                        })
                    }
                }
                "Видимые узлы противника"
            }
            Collect => {
                let pile = v.site(o.target).filter(|p| !p.empty).ok_or("PILE")?;
                for (i, k) in pile
                    .items
                    .iter()
                    .enumerate()
                    .filter(|(i, k)| *i == 0 || k.grams <= 25000)
                {
                    list.push(row(k, &format!("Слой {}", i + 1)))
                }
                "Доступно с осмотренной стороны"
            }
            Handoff | DropCargo => {
                add(&u.cargo, "");
                if o.op == DropCargo && !u.wagons.is_empty() {
                    "Кузов и последний прицеп"
                } else {
                    "Груз машины"
                }
            }
            Supply => {
                let b = v.unit(o.target).ok_or("FRIEND")?;
                for k in &u.cargo {
                    if carrying::field_stock(u, b, k.id).is_ok() {
                        list.push(row(k, "Груз"))
                    }
                }
                "Совместимые магазины в грузе"
            }
            Reload => {
                for (k, origin) in available(v, u, o.station.unwrap_or(1)) {
                    list.push(row(&k, origin))
                }
                "Подходящие магазины"
            }
            Stock => {
                let mut compatible = 0;
                for k in v.warehouse.iter().filter(|k| k.kind.ammo() && k.acceptable()) {
                    let usable = ammunition::compatible(u, k.kind);
                    compatible += usize::from(usable);
                    list.push(row(
                        k,
                        if u.body.weapon.is_none() {
                            "Склад"
                        } else if usable {
                            "К орудию"
                        } else {
                            "Для снабжения"
                        },
                    ));
                }
                list.sort_by_key(|r| (!ammunition::compatible(u, r.kind), r.kind, -r.condition, r.id));
                if u.body.weapon.is_none() {
                    "На складе"
                } else if compatible > 0 {
                    "Сначала к своему орудию"
                } else {
                    "Только для снабжения"
                }
            }
            _ => {
                add(&v.warehouse, "Склад");
                "На складе"
            }
        };
        let needle = self.search.trim().to_lowercase();
        let choice = if o.op == Attack {
            &mut o.target_part
        } else {
            &mut o.item
        };
        let changed = *choice != 0 && !list.iter().any(|k| k.id == *choice);
        if changed {
            *choice = 0
        }
        let filter = box_at(r.right() - 248. * s, r.top() - 46. * s, 248. * s, 34. * s);
        let all = list.len();
        if p.edit(
            ui,
            "serial-search",
            filter,
            &mut self.search,
            "Поиск по названию или №",
            font(13.5 * s),
            46,
        )
        .changed()
        {
            self.columns[0].offset = 0.;
        }
        let info = |k: &Row| format!("{}  ·  № {}  ·  {} %", k.kind.spec().name, k.id, k.condition);
        let previous = list.iter().find(|k| k.id == *choice).map(info);
        if !needle.is_empty() {
            list.retain(|k| {
                k.kind.spec().name.to_lowercase().contains(&needle) || k.id.to_string().contains(&needle)
            })
        }
        if o.op == Stock && *choice != 0 && !list.iter().any(|k| k.id == *choice) {
            *choice = 0;
        }
        if let Some(id) = self.columns[0].draw(ui, p, r, 0, name, &list, Some(*choice)) {
            *choice = id
        }
        if changed {
            return Err("RESCAN");
        }
        if o.op == Service && *choice == 0 && !u.systems.flare {
            return Ok("Восстановить только ловушку".into());
        }
        if *choice == 0 {
            if all == 0 {
                return Err(if matches!(o.op, Supply | Reload | Stock) {
                    "NO_AMMO"
                } else {
                    "MISSING"
                });
            }
            return Err("PICK");
        }
        if o.op == Stock {
            let plan = ammunition::load(u, &v.warehouse, o.item).ok_or("STOCK")?;
            o.kind = Some(plan.kind);
            if !plan.fits && plan.batch == 0 {
                return Err("CARGO_FULL");
            }
            let purpose = if u.body.weapon.is_none() {
                "Снабжение"
            } else if ammunition::compatible(u, plan.kind) {
                "Для орудия"
            } else {
                "Для другой машины"
            };
            return Ok(format!("{purpose}  ·  № {}\n{}", plan.item, plan.kind.name()));
        }
        if o.op == Collect {
            o.repeat = Some(false)
        }
        if o.op == Handoff {
            let target = v.unit(o.target).ok_or("FRIEND")?;
            let k = u.cargo.iter().find(|k| k.id == *choice).ok_or("MISSING")?;
            if !carrying::fits(target, *k, 0) && !(target.walker() && k.kind == Cpu && k.acceptable()) {
                return Err("CARGO_FULL");
            }
        }
        Ok(list
            .iter()
            .find(|k| k.id == *choice)
            .map(info)
            .or(previous)
            .unwrap_or_default())
    }
    pub fn show(&mut self, ui: &mut Ui, pen: &Pen, v: &View, out: &mut Vec<Action>) -> bool {
        let Some(u) = v.unit(self.order.units[0]) else {
            return false;
        };
        let op = self.order.op;
        let wide = self.details || matches!(op, Repair | Refit | LoadRaw | PassRaw);
        let (width, height) = match op {
            Move => (640., 473.),
            LoadRaw | PassRaw => (802., 462.),
            _ if wide => (980., 587.),
            _ => (712., 587.),
        };
        let s = pen
            .s
            .min((pen.bounds.width() - 24.) / width)
            .min((pen.bounds.height() - 22.) / height);
        let mut inner = pen.clip(pen.bounds);
        inner.s = s;
        let p = &inner;
        let c = p.c;
        let r = Rect::from_center_size(p.bounds.center(), vec2(width, height) * s);
        p.p.rect_filled(p.bounds, 0., Color::from_black_alpha(124));
        p.card(r);
        let left = r.left() + 26. * s;
        let top = r.top() + 21. * s;
        let hint = if self.order.target != 0 {
            format!("{}   № {}    →    № {}", u.name, u.body.id, self.order.target)
        } else {
            format!("{}   ·   № {}", u.name, u.body.id)
        };
        let title_rect = box_at(left, top, r.width() - 86. * s, 57. * s);
        p.heading(title_rect, self.caption(), &hint);
        if p.button(
            ui,
            "sheet-close",
            centred(r.right() - 37. * s, r.top() + 37. * s, 32. * s),
            "x",
            "",
            Kind::Normal,
        ) {
            return false;
        }
        let footer = r.bottom() - 73. * s;
        let mut content = Rect::from_min_max(
            pos2(left, top + 74. * s),
            pos2(r.right() - 26. * s, footer - 17. * s),
        );
        let mut valid = true;
        if op == Reload && !u.secondary.is_empty() {
            for a in u.stations() {
                let x = left + (a.number - 1) as f32 * 77. * s;
                let active = self.order.station == Some(a.number);
                let label = format!("№{} · {}", a.number, a.rounds(u));
                let kind = if a.barrel(u).is_none() {
                    Kind::Disabled
                } else if active {
                    Kind::Active
                } else {
                    Kind::Normal
                };
                if p.button(
                    ui,
                    ("mag-gun", a.number),
                    box_at(x, content.top(), 71. * s, 33. * s),
                    "",
                    &label,
                    kind,
                ) && !active
                {
                    self.order.station = Some(a.number);
                    self.order.item = 0;
                    self.columns[0].offset = 0.;
                }
            }
            content.min.y += 46. * s;
        }
        if op == Repair {
            let line = box_at(r.right() - 167. * s, top + 22. * s, 88. * s, 35. * s);
            p.edit(ui, "points", line, &mut self.points, "Авто", mono(14. * s), 4);
            p.right(
                line.translate(vec2(-98. * s, 0.)),
                "Очки ремонта",
                font(13.5 * s),
                c.soft,
            );
            valid = self.points.is_empty()
                || self
                    .points
                    .parse::<i64>()
                    .is_ok_and(|val| (1..=1920).contains(&val));
            self.order.points = self.points.parse().unwrap_or_default();
        }
        let status = match op {
            LoadRaw | PassRaw => self.raw(ui, p, content, v, u),
            Move => self.height(ui, p, content, u),
            _ => self.lists(ui, p, content, v, u),
        };
        let status = if !valid { Err("POINTS") } else { status };
        let (note, ink) = match status.as_ref().map_err(|e| *e) {
            Ok(text) => (text.as_str(), c.soft),
            Err("PICK") => ("Выберите конкретную деталь", c.muted),
            Err("INTENT") => ("Выберите узел, запчасть или оба варианта", c.muted),
            Err("POINTS") => ("Укажите положительное целое число", c.amber),
            Err("QUANTITY") => ("Укажите массу в кг с точностью до 0,01", c.muted),
            Err(reason) => (messages::why(reason), c.amber),
        };
        p.line(pos2(left, footer), pos2(content.right(), footer), c.rule);
        let button = if op == Stock {
            box_at(content.right() - 163. * s, footer + 17. * s, 163. * s, 38. * s)
        } else {
            box_at(content.right() - 186. * s, footer + 17. * s, 186. * s, 38. * s)
        };
        let one = box_at(button.left() - 152. * s, button.top(), 143. * s, button.height());
        let foot = Rect::from_min_max(
            pos2(left, footer + (if note.contains('\n') { 17. } else { 27. }) * s),
            pos2(
                (if op == Stock { one.left() } else { button.left() }) - 14. * s,
                r.bottom() - 4. * s,
            ),
        );
        p.paragraph(foot, note, font(13.4 * s), ink);
        if self.details {
            return !p.button(ui, "done", button, "ok", "Готово", Kind::Primary);
        }
        let mut order = self.order.clone();
        if order.op == Stock {
            let plan = ammunition::load(u, &v.warehouse, order.item).filter(|_| status.is_ok());
            let batch = plan.as_ref().map_or(0, |p| p.batch);
            let pick = plan.as_ref().filter(|p| p.fits).map(|p| Order {
                item: p.item,
                ..Order::new(LoadId).one(u.body.id)
            });
            if p.button(
                ui,
                "stock-single",
                one,
                "box",
                "Взять один",
                if pick.is_some() {
                    Kind::Primary
                } else {
                    Kind::Disabled
                },
            ) && let Some(pick) = pick
            {
                out.push(Action::Send(pick));
                return false;
            }
            let label = if batch == 0 {
                "По типу".to_string()
            } else {
                format!("По типу · {batch} шт.")
            };
            let enabled = batch > 0 && order.kind.is_some();
            if p.button(
                ui,
                "confirm-equipment",
                button,
                "load",
                &label,
                if enabled { Kind::Normal } else { Kind::Disabled },
            ) && enabled
            {
                order.item = 0;
                out.push(Action::Send(order));
                return false;
            }
            return true;
        }
        let live = status.is_ok() && order.check().is_ok();
        let kind = if !live {
            Kind::Disabled
        } else if matches!(op, DropCargo | Attack) {
            Kind::Danger
        } else {
            Kind::Primary
        };
        if p.button(
            ui,
            "confirm-equipment",
            button,
            "ok",
            if op == Move {
                "Задать высоту"
            } else {
                order_name(op)
            },
            kind,
        ) {
            out.push(Action::Send(order));
            return false;
        }
        true
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn amounts_round_trip_without_floating_point_or_negative_cargo() {
        for n in [0, 1, 7, 10, 305, 999999, 1000000] {
            assert_eq!(super::hundredths(&super::kg(n)), Some(n))
        }
        for s in ["1.111", "-2", "0,100", "10000,01", "94.2.0", "1e4", "NaN"] {
            assert_eq!(super::hundredths(s), None)
        }
        assert_eq!(super::hundredths("12.3"), Some(1230));
    }
}
