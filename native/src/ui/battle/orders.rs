use super::*;
use w22_protocol::orders::Op::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tool {
    Command(Op),
    Harvest,
    Personal(usize),
    Presets,
    Settings,
    Groups,
    More,
    Add,
    Open,
    Zoom,
    Overview,
    Roof,
    Free,
    Focus,
    Home,
    Details,
    Altitude,
    Chain,
    Module,
    Piece,
    Magazine,
    Mount(usize),
    Blank,
}
impl Tool {
    fn properties(self) -> (&'static str, &'static str, &'static str) {
        let key = match self {
            Self::Command(op) => op,
            Self::Harvest => return ("loop", "Автосбор", "auto"),
            Self::Personal(_) => return ("spark", "Мой приказ", ""),
            Self::Presets => return ("grid", "Пресеты", ""),
            Self::Settings => return ("gear", "Настройки", ""),
            Self::Groups => return ("people", "Все", ""),
            Self::More => return ("more", "Ещё", ""),
            Self::Add => return ("plus", "Добавить", ""),
            Self::Open => return ("shop", "Цех", "workshop"),
            Self::Zoom => return ("zoom", "Ближе", ""),
            Self::Overview => return ("map", "Обзор", "overview"),
            Self::Roof => return ("eye", "Крыша", ""),
            Self::Free => return ("pause", "Свободные", ""),
            Self::Focus => return ("focus", "К выбору", "focus"),
            Self::Details => return ("lists", "Состав", ""),
            Self::Altitude => return ("ship", "Высота", ""),
            Self::Chain => return ("signal", "Цепь связи", ""),
            Self::Module => return ("focus", "По узлу", ""),
            Self::Piece => return ("pin", "По номеру", ""),
            Self::Magazine => return ("tray", "Выбрать БК", ""),
            Self::Mount(_) => return ("focus", "Орудие", ""),
            Self::Blank => return ("", "", ""),
            Self::Home => return ("base", "Центр", ""),
        };
        let (icon, bind) = match key {
            Move => ("move", "move"),
            Patrol => ("route", "patrol"),
            AttackMove => ("flag", "advance"),
            Attack => ("attack", "attack"),
            Guard => ("guard", "guard"),
            Collect => ("load", "collect"),
            Inspect => ("eye", "inspect"),
            Filter => ("filter", "filter"),
            Pursue => ("focus", "auto"),
            AutoFire => ("attack", ""),
            Repeat => ("route", ""),
            Stop => ("stop", "stop"),
            Hold => ("hold", "hold"),
            Scan => ("scan", "scan"),
            Reload => ("ammo", "reload"),
            Deliver => ("unload", "deliver"),
            Return => ("return", "return"),
            Stock => ("box", ""),
            Supply => ("box", ""),
            Formation => ("formation", "formation"),
            Repair => ("wrench", ""),
            Rally => ("flag", ""),
            LoadId => ("box", ""),
            LoadRaw => ("metal", ""),
            UnloadRaw => ("tray", ""),
            Handoff => ("arrow", ""),
            PassRaw => ("metal", ""),
            DropCargo => ("unload", ""),
            DetachTrain => ("unload", ""),
            Refit => ("gear", ""),
            SwapCpu => ("cpu", ""),
            BoardSwap => ("join", ""),
            Touch => ("bolt", ""),
            Release => ("down", ""),
            Flare => ("spark", ""),
            Service => ("wrench", ""),
            Salvo => ("focus", ""),
            Pulse => ("wave", ""),
            _ => ("gear", ""),
        };
        (icon, order_name(key), bind)
    }
}
impl Battle {
    fn base_tools(&self, v: &View) -> [Tool; 12] {
        use Tool::{Add, Command as Do, Focus as Select, Free, Home, More, Open, Overview, Roof, Zoom};
        if self.selection.is_empty() {
            return [
                Open,
                Do(Rally),
                Roof,
                Free,
                Overview,
                Home,
                Select,
                Zoom,
                Tool::Groups,
                Tool::Presets,
                Tool::Settings,
                Add,
            ];
        }
        let arm = self.any(v, Collect);
        let gun = self.any(v, Attack);
        let scan = self.any(v, Scan);
        if self.any(v, BoardSwap) {
            return [
                Do(Move),
                Do(BoardSwap),
                Do(SwapCpu),
                Do(Patrol),
                Do(Return),
                Do(Stop),
                Do(Refit),
                Do(Repair),
                Do(LoadId),
                Tool::Details,
                More,
                Add,
            ];
        }
        let armed_carrier = self.selection.len() == 1
            && self
                .units(v)
                .any(|u| u.body.weapon.is_some() && u.component(Part::Manipulator));
        if armed_carrier && (self.any(v, Salvo) || gun) {
            let primary = if gun { Attack } else { Salvo };
            return [
                Do(Move),
                Do(primary),
                Do(Reload),
                Do(Stock),
                Do(Return),
                Do(Stop),
                if gun {
                    Do(Pursue)
                } else if scan {
                    Do(Scan)
                } else {
                    Do(Patrol)
                },
                if gun { Do(Guard) } else { Do(Hold) },
                Open,
                Tool::Details,
                More,
                Add,
            ];
        }
        if self.any(v, Salvo) || self.any(v, Pulse) || self.any(v, Touch) || self.any(v, Release) {
            let op = [Salvo, Pulse, Touch, Release]
                .into_iter()
                .find(|&k| self.any(v, k))
                .unwrap();
            let extra = if self.any(v, Reload) {
                Do(Reload)
            } else if self.any(v, Flare) {
                Do(Flare)
            } else {
                Do(Guard)
            };
            return [
                Do(Move),
                Do(op),
                extra,
                Do(Patrol),
                Do(Return),
                Do(Stop),
                if scan { Do(Scan) } else { Do(Hold) },
                if self.units(v).any(|u| u.body.air) {
                    Tool::Altitude
                } else {
                    Select
                },
                if self.any(v, Service) { Do(Service) } else { Open },
                Tool::Details,
                More,
                Add,
            ];
        }
        if self.any(v, Repair) && !gun {
            return [
                Do(Move),
                Do(Repair),
                Do(Refit),
                Do(LoadId),
                Do(Return),
                Do(Stop),
                Do(LoadRaw),
                Do(UnloadRaw),
                if arm { Do(Collect) } else { Do(Deliver) },
                Tool::Details,
                More,
                Add,
            ];
        }
        if arm {
            [
                Do(Move),
                Do(Collect),
                Do(Inspect),
                Do(Filter),
                Do(Deliver),
                Do(Stop),
                Tool::Harvest,
                if gun {
                    Do(Attack)
                } else if scan {
                    Do(Scan)
                } else if self.selection.len() == 1
                    && self
                        .lead(v)
                        .is_some_and(|u| u.cargo.iter().any(|k| k.kind.ammo() && k.acceptable()))
                {
                    Do(Supply)
                } else {
                    Do(Patrol)
                },
                if self.any(v, DetachTrain) {
                    Do(DetachTrain)
                } else {
                    Do(Return)
                },
                Open,
                More,
                Add,
            ]
        } else if gun {
            [
                Do(Move),
                Do(Attack),
                Do(Guard),
                Do(AttackMove),
                Do(Hold),
                Do(Stop),
                Do(Pursue),
                Do(Reload),
                if self.any(v, Flare) {
                    Do(Flare)
                } else if scan {
                    Do(Scan)
                } else {
                    Do(AutoFire)
                },
                Do(Return),
                More,
                Add,
            ]
        } else if self.units(v).any(|u| u.body.air) {
            [
                Do(Move),
                if scan { Do(Scan) } else { Do(Hold) },
                Do(Patrol),
                Tool::Altitude,
                Do(Return),
                Do(Stop),
                if self.any(v, Flare) {
                    Do(Flare)
                } else {
                    Do(Service)
                },
                if scan { Tool::Chain } else { Select },
                Open,
                Tool::Details,
                More,
                Add,
            ]
        } else {
            [
                Do(Move),
                Do(Scan),
                Do(Patrol),
                Do(Hold),
                Do(Return),
                Do(Stop),
                Select,
                Overview,
                Open,
                Free,
                More,
                Add,
            ]
        }
    }
    fn extras(&self, v: &View, layout: &Layout, initial: &[Tool; 12]) -> Vec<Tool> {
        use Tool::*;
        let mut list = Vec::new();
        if self.selection.is_empty() {
            return list;
        }
        let mut add = |t: Tool| {
            if !initial.contains(&t) && !list.contains(&t) {
                list.push(t)
            }
        };
        if self.selection.len() == 1
            && let Some(u) = self.lead(v).filter(|u| !u.secondary.is_empty())
        {
            for a in u.stations() {
                add(Mount(a.number));
            }
        }
        add(Details);
        if self
            .units(v)
            .any(|u| u.has_weapon(w22_protocol::catalog::Weapon::Precision))
        {
            add(Module)
        }
        if self.units(v).any(|u| u.body.air) {
            add(Altitude)
        }
        if self.units(v).any(|u| u.body.air && u.component(Part::Locator)) {
            add(Chain)
        }
        if self.units(v).any(|u| w22_protocol::carrying::arms(u) > 1) {
            add(Piece)
        }
        if self.any(v, Reload) {
            add(Magazine)
        }
        for op in [
            Flare,
            Service,
            Salvo,
            Release,
            Touch,
            BoardSwap,
            SwapCpu,
            Pulse,
            Attack,
            AttackMove,
            AutoFire,
            Scan,
            Refit,
            Repair,
            LoadId,
            Supply,
            Handoff,
            LoadRaw,
            PassRaw,
            UnloadRaw,
            DetachTrain,
            DropCargo,
            Stock,
            Collect,
            Inspect,
            Deliver,
            Filter,
            Repeat,
            Reload,
            Guard,
            Hold,
            Patrol,
            Formation,
            Pursue,
        ] {
            if (op != Formation || self.selection.len() > 1) && self.any(v, op) {
                add(Command(op))
            }
        }
        for i in 0..layout.buttons.len() {
            add(Personal(i))
        }
        add(Open);
        add(Add);
        list
    }
    fn available(&mut self, v: &View, layout: &Layout) -> ([Tool; 12], usize) {
        let mut tools = self.base_tools(v);
        if !self.selection.is_empty() && !layout.buttons.is_empty() {
            tools[11] = Tool::Personal(0)
        }
        let alternate = if self.any(v, Collect) && !tools.contains(&Tool::Harvest) {
            Some(std::mem::replace(&mut tools[6], Tool::Harvest))
        } else {
            None
        };
        let displaced = if self.selection.len() > 1 {
            Some(std::mem::replace(&mut tools[9], Tool::Command(Formation)))
        } else {
            None
        };
        let mut items = self.extras(v, layout, &tools);
        for old in [alternate, displaced].into_iter().flatten() {
            if !items.contains(&old) && !tools.contains(&old) {
                items.insert(0, old)
            }
        }
        // Keep a single overflow action in the last slot. Longer lists
        // are split into balanced groups, keeping Stop on those pages.
        let groups = if items.len() == 11 {
            1
        } else {
            items.len().div_ceil(10)
        };
        let pages = 1 + groups;
        if self.page >= pages {
            self.page = 0
        }
        if self.page > 0 {
            tools = [Tool::Blank; 12];
            let span = items.len().div_ceil(groups);
            tools[10] = Tool::More;
            tools[11] = Tool::Command(Stop);
            for (i, t) in items
                .into_iter()
                .skip((self.page - 1) * span)
                .take(span)
                .enumerate()
            {
                tools[if i == 10 { 11 } else { i }] = t
            }
        }
        (tools, pages)
    }
    pub(super) fn orders(
        &mut self,
        ui: &Ui,
        p: &Pen<'_>,
        area: Rect,
        s: f32,
        v: &View,
        profile: &Profile,
        layout: &Layout,
        enabled: bool,
        replay: bool,
        paused: bool,
        rate: u8,
        out: &mut Vec<Action>,
    ) {
        let c = p.c;
        if replay {
            let title = box_at(area.left() + 7. * s, area.top(), area.width() - 15. * s, 26. * s);
            p.left(title, "Просмотр записи", bold(14.5 * s), c.text);
            p.right(title, "Видимость одной стороны", font(11.9 * s), c.muted);
            for (i, (ic, label)) in [
                ("redo", "В начало"),
                (
                    if paused { "play" } else { "pause" },
                    if paused {
                        "Продолжить"
                    } else {
                        "Пауза"
                    },
                ),
                ("next", "Скорость"),
            ]
            .iter()
            .enumerate()
            {
                let w = area.width() / 3.;
                let rect = box_at(
                    area.left() + i as f32 * w + 3. * s,
                    area.top() + 40. * s,
                    w - 6. * s,
                    34. * s,
                );
                if enabled
                    && p.button(
                        ui,
                        ("film", i),
                        rect,
                        ic,
                        label,
                        if i == 1 { Kind::Primary } else { Kind::Normal },
                    )
                {
                    out.push(Action::Request(match i {
                        0 => Request::Again,
                        1 => Request::Pause { yes: !paused },
                        _ => Request::Speed {
                            rate: if rate >= 8 { 1 } else { rate * 2 },
                        },
                    }))
                }
            }
            p.text(
                area.center_bottom() - vec2(0., 14. * s),
                Align2::CENTER_BOTTOM,
                format!("{}×  ·  {}", rate, messages::clock(v.tick)),
                mono(13. * s),
                c.accent,
            );
            return;
        }
        if let Some(crew) = v.crew.as_ref().filter(|c| c.observer) {
            let at = |y: f32, h: f32| {
                box_at(
                    area.left() + 10. * s,
                    area.top() + y * s,
                    area.width() - 20. * s,
                    h * s,
                )
            };
            p.left(at(0., 25.), "Наблюдение", bold(14.5 * s), c.accent);
            p.right(
                at(0., 25.),
                format!("Командующих  {}", crew.commanders.len()),
                font(12. * s),
                c.soft,
            );
            if crew.orders.is_empty() {
                p.paragraph(
                    at(38., 64.),
                    "Видны поле, склад и приказы вашей стороны. Выберите дрон, чтобы изучить его задачи.",
                    font(13. * s),
                    c.soft,
                );
            }
            for (i, d) in crew.orders.iter().rev().take(4).enumerate() {
                let r = at(28. + i as f32 * 23., 22.);
                let object = if d.unit == 0 {
                    "Цех".into()
                } else {
                    format!("№ {}", d.unit)
                };
                let name = box_at(r.left(), r.top(), r.width() * 0.43, r.height());
                if p.fitted_left(name, d.name.clone(), bold(12.5 * s), c.text) && enabled {
                    p.hit(ui, ("order-author", i), name, false).on_hover_text(&d.name);
                }
                let label = box_at(
                    name.right() + 3. * s,
                    r.top(),
                    r.width() * 0.57 - 3. * s,
                    r.height(),
                );
                p.clip(label).right(
                    label,
                    format!("{object}  ·  {}", order_name(d.op)),
                    font(12. * s),
                    c.soft,
                );
            }
            return;
        }
        if self.mode == Some(Formation) {
            self.march_palette(ui, p, area, s, enabled);
            return;
        }
        let pad = 4.5 * s;
        let width = (area.width() + pad) / 6.;
        let height = (area.height() + pad) / 2.;
        let (tools, pages) = self.available(v, layout);
        for (i, tool) in tools.into_iter().enumerate() {
            if tool == Tool::Blank {
                continue;
            }
            let (ic, label, key) = tool.properties();
            let key = if tool == Tool::Command(Pursue) && self.any(v, Collect) {
                ""
            } else if tool == Tool::Command(Salvo) && !self.any(v, Attack) {
                "attack"
            } else {
                key
            };
            let custom = if let Tool::Personal(n) = tool {
                layout.buttons.get(n)
            } else {
                None
            };
            let shortcut = custom
                .and_then(|b| b.key.as_deref())
                .unwrap_or_else(|| profile.key(key));
            let mount = if let Tool::Mount(n) = tool {
                self.lead(v).and_then(|u| Some((u, u.station(n)?)))
            } else {
                None
            };
            let caption;
            let name = if let Some((_, a)) = mount {
                use w22_protocol::catalog::Weapon;
                let kind = match a.weapon {
                    Weapon::Light => "Лёгк.",
                    Weapon::Medium => "Сред.",
                    Weapon::Heavy => "Тяж.",
                    Weapon::Precision => "Точн.",
                    Weapon::Art => "Арт.",
                    Weapon::Aa => "ПВО",
                };
                caption = format!("№{} {kind}", a.number);
                &caption
            } else if let Some(b) = custom {
                b.label.as_str()
            } else if self.page > 0 && self.page + 1 >= pages && tool == Tool::More {
                "Назад"
            } else {
                label
            };
            let rect = box_at(
                area.left() + width * (i % 6) as f32,
                area.top() + height * (i / 6) as f32,
                width - pad,
                height - pad,
            );
            let mut active = false;
            let mut automatic = 0;
            let mut disabled = v.eliminated;
            let mut count = 0;
            match tool {
                Tool::Harvest => {
                    for u in self.units(v).filter(|u| usable(u, Collect)) {
                        count += 1;
                        automatic += usize::from(self.harvest.enabled(u));
                    }
                    active = automatic > 0 && automatic == count;
                    disabled |= count == 0;
                }
                Tool::Command(op) => {
                    count = self.units(v).filter(|u| usable(u, op)).count();
                    disabled |= op.unit() && count == 0 || op == Formation && self.selection.len() < 2;
                    if op == Handoff || op == Supply {
                        disabled |= !self.units(v).any(|u| {
                            usable(u, op)
                                && u.cargo
                                    .iter()
                                    .any(|k| !k.tow && (op == Handoff || k.kind.ammo() && k.acceptable()))
                        });
                    }
                    if matches!(op, UnloadRaw | PassRaw) {
                        disabled |= !self.units(v).any(|u| u.systems.metal + u.systems.electronics > 0)
                    }
                    if op == LoadRaw {
                        disabled |= v.metal + v.electronics == 0
                    }
                    if op == LoadId {
                        disabled |= v.warehouse.is_empty()
                    }
                    if op == Stock {
                        disabled |= !v.warehouse.iter().any(|k| k.kind.ammo() && k.acceptable())
                    }
                    active = self.mode == Some(op) && self.special == Mode::Normal
                        || count > 0 && self.units(v).filter(|u| usable(u, op)).all(|u| on(u, op));
                }
                Tool::Mount(n) => {
                    disabled |= mount.is_none_or(|(u, a)| a.barrel(u).is_none());
                    active = matches!(self.special,Mode::Mount(_,k) if n==k);
                }
                Tool::Personal(n) => active = self.custom == Some(n),
                Tool::Chain => active = self.special == Mode::Relay,
                Tool::Module => active = self.special == Mode::Component,
                Tool::Piece => active = self.special == Mode::Serial,
                Tool::More => disabled |= self.selection.is_empty(),
                Tool::Focus => disabled |= self.focus.is_none(),
                Tool::Free => disabled |= !v.units.iter().any(ready_for_orders),
                Tool::Roof => active = self.inspect,
                _ => {}
            }
            let hit = p.hit(ui, ("act", i), rect, enabled && !disabled);
            let hot = enabled && !disabled && hit.hovered();
            let dangerous = tool == Tool::Command(Stop);
            let mixed = automatic > 0 && automatic < count;
            let strong = if mixed {
                c.amber
            } else if dangerous {
                c.red
            } else if active {
                c.good
            } else {
                c.accent
            };
            let line = if hot {
                c.text
            } else if disabled {
                c.rule
            } else if dangerous || active || mixed {
                strong
            } else {
                c.border
            };
            let bg = if hot {
                c.raised
            } else if disabled {
                c.panel
            } else if tool == Tool::Harvest && (active || mixed) {
                strong.gamma_multiply(0.20)
            } else if active {
                c.focused
            } else if dangerous {
                c.red.gamma_multiply(0.13)
            } else {
                c.control
            };
            let ink = if disabled {
                c.muted.gamma_multiply(0.52)
            } else if dangerous || active || mixed {
                strong
            } else {
                c.text
            };
            p.p.rect(rect, 6.1 * s, bg, Stroke::new(s * 0.91, line), StrokeKind::Inside);
            if let Some(b) = custom {
                assistant::symbol(
                    p,
                    b,
                    rect.center() - vec2(0., 8.4 * s),
                    22. * s,
                    if disabled { ink } else { c.accent },
                )
            } else {
                p.icon(
                    if tool == Tool::More && name == "Назад" {
                        "back"
                    } else {
                        ic
                    },
                    rect.center() - vec2(0., 8.4 * s),
                    22. * s,
                    ink,
                )
            }
            if tool == Tool::Harvest {
                // A tick, dash, or hollow ring stays legible without colour.
                let at = rect.left_top() + vec2(9., 9.) * s;
                let mark = if disabled || automatic == 0 {
                    c.muted
                } else {
                    strong
                };
                let dot = Stroke::new(1.45 * s, mark);
                p.p.circle_stroke(at, 4.65 * s, dot);
                if active {
                    let bend = at + vec2(-0.55, 1.63) * s;
                    p.p.line_segment([at - vec2(2.42, 0.41) * s, bend], dot);
                    p.p.line_segment([bend, at + vec2(2.4, -1.68) * s], dot);
                } else if mixed {
                    let r = vec2(2.41 * s, 0.);
                    p.p.line_segment([at - r, at + r], dot);
                }
            }
            let scale = if name.chars().count() > 9 { 10.1 } else { 11.3 };
            let label_size = scale * hud::type_scale(p, s);
            let face = bold(label_size);
            let measure = p.p.layout_no_wrap(name.into(), face, ink);
            let factor = ((width - pad - 3. * s) / measure.size().x.max(1.)).min(1.);
            p.text(
                rect.center_bottom() - vec2(0., 6.4 * s),
                Align2::CENTER_BOTTOM,
                name,
                bold(label_size * factor),
                ink,
            );
            if !shortcut.is_empty() {
                p.text(
                    rect.right_top() + vec2(-4., 2.) * s,
                    Align2::RIGHT_TOP,
                    shortcut,
                    mono(9.6 * hud::type_scale(p, s)),
                    if disabled { ink } else { c.muted },
                );
            }
            if hot {
                let desc = if tool == Tool::Harvest {
                    if mixed {
                        format!("Автосбор у {automatic} из {count} сборщиков. Включить для всех выбранных")
                    } else if active {
                        "Автосбор включён. Сборщики сами выбирают ближайшую видимую кучу с подходящим грузом. Нажмите, чтобы выключить.".into()
                    } else {
                        "Включить автосбор. Сборщики ищут ближайшую доступную кучу в поле зрения локаторов и учитывают фильтр.".into()
                    }
                } else if let Some((u, a)) = mount {
                    let what = if a.weapon == w22_protocol::catalog::Weapon::Art {
                        "Указать точку залпа"
                    } else {
                        "Назначить отдельную цель"
                    };
                    format!(
                        "№{} · {} · В магазине {}. {what}. Остальные орудия продолжат работу.",
                        a.number,
                        a.weapon.module().name(),
                        a.rounds(u)
                    )
                } else if count > 0 && self.selection.len() > count {
                    format!("{}  ·  {} из {}", name, count, self.selection.len())
                } else if let Some(b) = custom {
                    b.hint.clone()
                } else {
                    match tool {
                        Tool::Add => "Настроить команды и помощника".into(),
                        Tool::More => "Другие приказы".into(),
                        Tool::Altitude => "Высота над нулевой отметкой карты  ·  PgUp / PgDn".into(),
                        Tool::Chain => "Разместить летающие локаторы от центра до точки".into(),
                        Tool::Module => "Выбрать узел видимой машины противника".into(),
                        Tool::Piece => "Забрать определённый предмет из осмотренной кучи".into(),
                        Tool::Magazine => "Выбрать магазин по номеру и остатку".into(),
                        Tool::Details => "Состав, груз, состояние и последние повреждения".into(),
                        Tool::Command(Touch) => "Подорвать заряд и носитель рядом с врагом".into(),
                        Tool::Command(Release) => "Сбросить заряд на текущей позиции".into(),
                        Tool::Command(Pulse) => "Удар по площади вокруг машины".into(),
                        Tool::Command(Rally) => {
                            "Место сбора новых машин · или выберите центр и укажите точку ПКМ".into()
                        }
                        Tool::Command(Repeat) => "Повторять рейсы до исчерпания кучи".into(),
                        Tool::Command(Supply) => {
                            "Выбрать магазин в кузове для другой машины с пустым магазином".into()
                        }
                        Tool::Command(Stock) => "Забрать в кузов один магазин или запас со склада".into(),
                        Tool::Command(Salvo) => {
                            "Один залп по точке под наблюдением локатора · 36–106 м".into()
                        }
                        Tool::Command(Formation) => {
                            "Выбрать строй и интервал · тяните ПКМ на карте для быстрого приказа".into()
                        }
                        Tool::Command(AttackMove) => "Двигаться и атаковать по пути".into(),
                        Tool::Command(Stop) => "Прервать все приказы выделенных машин".into(),
                        _ => name.to_string(),
                    }
                };
                let label = p.p.layout(desc, bold(12.2 * s), c.text, 370. * s);
                let d = Rect::from_center_size(
                    area.center_top() - vec2(0., label.size().y * 0.5 + 16. * s),
                    label.size() + vec2(24., 12.) * s,
                );
                p.p.rect_filled(d, 7. * s, c.field);
                p.p.galley(d.center() - label.size() * 0.5, label, c.text);
            }
            if enabled && !disabled && hit.clicked() {
                match tool {
                    Tool::Harvest => self.toggle_harvest(v, out),
                    Tool::Command(op) => self.arm(v, op, out),
                    Tool::Personal(n) => self.personal(v, layout, n, out),
                    Tool::Settings => out.push(Action::Open(Page::Settings)),
                    Tool::Presets => out.push(Action::Open(Page::Presets)),
                    Tool::Groups => {
                        self.selection = v.units.iter().map(|u| u.body.id).collect();
                        self.focus = self.selection.first().copied().map(Focus::Unit)
                    }
                    Tool::Add => out.push(Action::Open(Page::Assistant)),
                    Tool::More => self.page = (self.page + 1) % pages,
                    Tool::Details => self.open_sheet(v, None, 0, out),
                    Tool::Altitude => self.open_sheet(v, Some(Move), 0, out),
                    Tool::Magazine => self.open_sheet(v, Some(Reload), 0, out),
                    Tool::Mount(n) => {
                        if let Some((u, a)) = mount {
                            let which = Mode::Mount(u.body.id, n);
                            let op = if a.weapon == w22_protocol::catalog::Weapon::Art {
                                Salvo
                            } else {
                                Attack
                            };
                            self.custom = None;
                            self.mode = (self.special != which).then_some(op);
                            self.special = if self.mode.is_some() { which } else { Mode::Normal };
                        }
                    }
                    Tool::Chain | Tool::Module | Tool::Piece => {
                        let (op, flag) = match tool {
                            Tool::Chain => (Move, Mode::Relay),
                            Tool::Module => (Attack, Mode::Component),
                            _ => (Collect, Mode::Serial),
                        };
                        self.custom = None;
                        if self.special == flag {
                            self.mode = None;
                            self.special = Mode::Normal
                        } else {
                            self.mode = Some(op);
                            self.special = flag
                        }
                    }
                    Tool::Blank => {}
                    Tool::Open => out.push(Action::Open(Page::Workshop)),
                    Tool::Focus => {
                        self.focus_camera(v, hit.double_clicked() || ui.input(|i| i.modifiers.shift))
                    }
                    Tool::Roof => self.inspect = !self.inspect,
                    Tool::Overview => self.cam.overview(),
                    Tool::Zoom => self.cam.zoom(self.cam.area.center(), 0.74),
                    Tool::Free => self.idle_units(v, ui.input(|i| i.modifiers.shift), out),
                    Tool::Home => self.jump(v, Focus::Center, true),
                }
            }
        }
    }

    pub(super) fn groups_panel(
        &mut self,
        ui: &Ui,
        p: &Pen<'_>,
        frames: Frames,
        v: &View,
        enabled: bool,
        replay: bool,
        profile: &Profile,
    ) {
        let s = frames.s;
        let area = frames.area.shrink(10. * s);
        let mut left = area.left();
        let unit = crate::scene::frame::by_id(&v.units, |u| u.body.id);
        for n in (1..=9).chain(std::iter::once(0)) {
            let ids = &self.groups[n];
            if ids.is_empty() {
                continue;
            }
            let count = ids.len();
            let kind = if !self.fixed[n] {
                n
            } else {
                let Some(first) = unit(ids[0]) else {
                    continue;
                };
                let k = role(first);
                if ids
                    .iter()
                    .skip(1)
                    .all(|&id| unit(id).is_some_and(|u| role(u) == k))
                {
                    k
                } else {
                    0
                }
            };
            let name = match kind {
                1 => "Сбор",
                2 => "Разведка",
                3 => "Бой",
                _ => "Группа",
            };
            let w = if name == "Разведка" { 116. } else { 98. };
            let r = box_at(left, area.top(), w * s, 24. * s);
            let selected = *ids == self.selection;
            let response = p.hit(ui, ("group", n), r, enabled);
            let ink = p.c.text;
            let bg = if response.hovered() && enabled {
                p.c.raised
            } else {
                p.c.panel
            };
            p.p.rect(
                r,
                4.2 * s,
                bg.gamma_multiply(0.96),
                (s, if selected { p.c.text } else { p.c.border }),
                StrokeKind::Inside,
            );
            let key = centred(r.left() + 12.5 * s, r.center().y, 16. * s);
            p.p.rect_filled(key, 2. * s, if selected { p.c.brand } else { p.c.raised });
            p.text(
                key.center(),
                Align2::CENTER_CENTER,
                n,
                mono(10.9 * s),
                if selected { p.c.action } else { ink },
            );
            p.left(
                Rect::from_min_max(r.min + vec2(27. * s, 0.), r.max),
                name,
                bold(11.5 * s),
                ink,
            );
            p.right(
                Rect::from_min_max(r.min, r.max - vec2(8. * s, 0.)),
                count,
                mono(11. * s),
                ink,
            );
            if enabled && response.clicked() {
                self.group(v, n, ui.input(|i| i.modifiers.command), false)
            }
            left = r.right() + 5. * s;
        }
        for (i, key) in ["plus", "minus", "focus", "map", "eye", "attack", "pin", "lists"]
            .iter()
            .enumerate()
        {
            if i == 6 && (replay || v.eliminated) {
                continue;
            }
            let r = if i == 7 {
                frames.journal_button(replay || v.eliminated)
            } else {
                frames.view_button(i)
            };
            let active = i == 3 && self.cam.icons
                || i == 2 && self.cam.follow.is_some()
                || i == 4 && self.inspect
                || i == 5 && self.ranges
                || i == 6 && self.watch.open
                || i == 7 && self.journal.open;
            let hit = p.hit(ui, ("view", i), r, enabled);
            let kind = if active { Kind::Active } else { Kind::Normal };
            p.paint_button(r, kind, enabled && hit.hovered());
            p.icon(key, r.center(), 16.4 * s, p.ink(kind));
            if i == 7 && self.journal.unread(v) {
                let at = r.right_top() + vec2(-3., 3.) * s;
                p.p.circle(at, 3.7 * s, p.c.brand, (1.2 * s, p.c.panel));
            }
            if enabled && hit.clicked() {
                match i {
                    0 => self.cam.zoom(area.center(), 0.76),
                    1 => self.cam.zoom(area.center(), 1.3158),
                    2 => self.focus_camera(v, hit.double_clicked() || ui.input(|i| i.modifiers.shift)),
                    3 => self.cam.overview(),
                    4 => self.inspect = !self.inspect,
                    5 => self.ranges = !self.ranges,
                    6 => self.toggle_watch(),
                    _ => self.journal.toggle(v),
                }
            }
            if enabled && hit.hovered() && !self.journal.open {
                let note = format!("Детали · {}", profile.key("stock"));
                let focus = if self.cam.follow.is_some() {
                    "Отпустить камеру".to_owned()
                } else {
                    format!("Слежение · Shift+{}", profile.key("focus"))
                };
                let name = [
                    "Приблизить",
                    "Отдалить",
                    &focus,
                    "Вся карта",
                    "Заглянуть в цех",
                    "Дальность · Alt",
                    &note,
                    "События",
                ][i];
                let width = if i == 2 { 196. } else { 131. };
                let info = box_at(r.left() - (width + 8.) * s, r.top(), width * s, r.height());
                p.p.rect_filled(info, 5. * s, p.c.panel);
                p.text(
                    info.center(),
                    Align2::CENTER_CENTER,
                    name,
                    bold(11.7 * s),
                    p.c.text,
                );
            }
        }
        let length = if self.cam.icons {
            96.
        } else if self.cam.scale < 0.008 {
            10.
        } else if self.cam.scale < 0.016 {
            5.
        } else {
            2.
        };
        let w = length * 1000. * self.cam.scale;
        let start = area.right_bottom() - vec2(w + 9. * s, 8. * s);
        let end = start + vec2(w, 0.);
        for a in [start, end] {
            p.p.line_segment([a - vec2(0., 3.7 * s), a + vec2(0., 3.7 * s)], (s, WHITE));
        }
        p.p.line_segment([start, end], (s, WHITE));
        p.text(
            start + vec2(w * 0.5, -4. * s),
            Align2::CENTER_BOTTOM,
            format!("{length} м"),
            mono(10.3 * s),
            WHITE,
        );
    }
}

// Use one of the public, synthetic snapshots written by the yards example.
// The probe never runs a game or reads a personal match recording.
#[cfg(test)]
#[test]
#[ignore = "set W22_WORKSHOP_VIEW to bay-0-1.json produced by the yards example"]
fn command_bar_scaling() {
    use std::{hint::black_box, time::Instant};
    let path = std::env::var_os("W22_WORKSHOP_VIEW").expect("missing test snapshot");
    let mut v: View = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let seed = v.units[0].clone();
    let layout = Layout::default();
    let mut battle = Battle::new(&v);
    for n in [2, 32, 128, 420] {
        v.units = (0..n)
            .map(|i| {
                let mut u = seed.clone();
                u.body.id = 50000 + (n - i) * 3;
                u
            })
            .collect();
        battle.roster(&v);
        battle.selection = v.units.iter().rev().map(|u| u.body.id).collect();
        let mut time = [0u128; 81];
        for ns in &mut time {
            let start = Instant::now();
            battle.validate(black_box(&v));
            let (tools, pages) = battle.available(black_box(&v), &layout);
            assert!(pages >= 2);
            for t in tools {
                if let Tool::Command(op) = t {
                    black_box(battle.units(&v).filter(|u| usable(u, op)).count());
                }
            }
            *ns = start.elapsed().as_nanos();
        }
        time.sort_unstable();
        eprintln!("commands n={n} median={} ns p95={} ns", time[40], time[76]);
        assert_eq!(battle.eligible(&v, Move), battle.selection);
        // Reorder the view, change selection between publications and
        // destroy the first selected unit. No stale index may retarget it.
        v.units.reverse();
        battle.selection.rotate_left(1);
        assert_eq!(battle.eligible(&v, Move), battle.selection);
        let gone = battle.selection[0];
        v.units.retain(|u| u.body.id != gone);
        battle.roster(&v);
        battle.validate(&v);
        assert!(!battle.selection.contains(&gone));
        assert_eq!(battle.eligible(&v, Move), battle.selection);
    }
}
