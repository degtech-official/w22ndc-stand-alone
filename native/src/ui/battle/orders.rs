use super::*;
use w22_protocol::orders::Op::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tool {
    Command(Op),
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
    Blank,
}
impl Tool {
    fn properties(self) -> (&'static str, &'static str, &'static str) {
        let key = match self {
            Self::Command(op) => op,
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
            Self::Blank => return ("", "", ""),
            Self::Home => return ("base", "Центр", ""),
        };
        let (icon, bind) = match key {
            Move => ("move", "move"),
            Patrol => ("route", "patrol"),
            AttackMove => ("flag", ""),
            Attack => ("attack", "attack"),
            Guard => ("guard", "guard"),
            Collect => ("load", "collect"),
            Inspect => ("eye", "inspect"),
            Filter => ("filter", "filter"),
            Pursue => ("focus", "auto"),
            AutoFire => ("attack", ""),
            Repeat => ("loop", "auto"),
            Stop => ("stop", "stop"),
            Hold => ("hold", "hold"),
            Scan => ("scan", "scan"),
            Reload => ("ammo", "reload"),
            Deliver => ("unload", "deliver"),
            Return => ("return", "return"),
            Stock => ("ammo", ""),
            Supply => ("box", ""),
            Formation => ("formation", ""),
            Repair => ("wrench", ""),
            Rally => ("flag", ""),
            LoadId => ("box", ""),
            LoadRaw => ("metal", ""),
            UnloadRaw => ("tray", ""),
            Handoff => ("arrow", ""),
            PassRaw => ("metal", ""),
            DropCargo => ("unload", ""),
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
                Do(Repeat),
                if gun {
                    Do(Attack)
                } else if scan {
                    Do(Scan)
                } else {
                    Do(Patrol)
                },
                Do(Return),
                Open,
                More,
                Add,
            ]
        } else if gun {
            [
                Do(Move),
                Do(Attack),
                Do(Guard),
                Do(Patrol),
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
        add(Details);
        if self
            .units(v)
            .any(|u| u.body.weapon == Some(w22_protocol::catalog::Weapon::Precision))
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
            Flare, Service, Salvo, Release, Touch, BoardSwap, SwapCpu, Pulse, Attack, AttackMove, AutoFire,
            Scan, Refit, Repair, LoadId, Supply, Handoff, LoadRaw, PassRaw, UnloadRaw, DropCargo, Stock,
            Collect, Inspect, Deliver, Filter, Repeat, Reload, Guard, Hold, Patrol, Formation, Pursue,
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
        let items = self.extras(v, layout, &tools);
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
        let pad = 4.5 * s;
        let width = (area.width() + pad) / 6.;
        let height = (area.height() + pad) / 2.;
        let (tools, pages) = self.available(v, layout);
        for (i, tool) in tools.into_iter().enumerate() {
            if tool == Tool::Blank {
                continue;
            }
            let (ic, label, key) = tool.properties();
            let custom = if let Tool::Personal(n) = tool {
                layout.buttons.get(n)
            } else {
                None
            };
            let shortcut = custom
                .and_then(|b| b.key.as_deref())
                .unwrap_or_else(|| profile.key(key));
            let name = if let Some(b) = custom {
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
            let mut disabled = v.eliminated;
            let mut count = 0;
            match tool {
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
                Tool::Personal(n) => active = self.custom == Some(n),
                Tool::Chain => active = self.special == Mode::Relay,
                Tool::Module => active = self.special == Mode::Component,
                Tool::Piece => active = self.special == Mode::Serial,
                Tool::More => disabled |= self.selection.is_empty(),
                Tool::Focus => disabled |= self.focus.is_none(),
                Tool::Free => disabled |= !v.units.iter().any(|u| u.idle()),
                Tool::Roof => active = self.inspect,
                _ => {}
            }
            let hit = p.hit(ui, ("act", i), rect, enabled && !disabled);
            let hot = enabled && !disabled && hit.hovered();
            let dangerous = tool == Tool::Command(Stop);
            let strong = if dangerous {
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
            } else if dangerous || active {
                strong
            } else {
                c.border
            };
            let bg = if hot {
                c.raised
            } else if disabled {
                c.panel
            } else if active {
                c.focused
            } else if dangerous {
                c.red.gamma_multiply(0.13)
            } else {
                c.control
            };
            let ink = if disabled {
                c.muted.gamma_multiply(0.52)
            } else if dangerous || active {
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
            let scale = if name.chars().count() > 9 { 10.1 } else { 11.3 };
            let face = bold(scale * s);
            let measure = p.p.layout_no_wrap(name.into(), face, ink);
            let factor = ((width - pad - 3. * s) / measure.size().x.max(1.)).min(1.);
            p.text(
                rect.center_bottom() - vec2(0., 6.4 * s),
                Align2::CENTER_BOTTOM,
                name,
                bold(scale * s * factor),
                ink,
            );
            if !shortcut.is_empty() {
                p.text(
                    rect.right_top() + vec2(-4., 2.) * s,
                    Align2::RIGHT_TOP,
                    shortcut,
                    mono(9.6 * s),
                    if disabled { ink } else { c.muted },
                );
            }
            if hot {
                let desc = if count > 0 && self.selection.len() > count {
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
                        Tool::Command(Repeat) => "Повторять рейсы до исчерпания кучи".into(),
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
                        if let Some(f) = self.focus {
                            self.jump(v, f, false)
                        }
                    }
                    Tool::Roof => self.inspect = !self.inspect,
                    Tool::Overview => self.cam.overview(),
                    Tool::Zoom => self.cam.zoom(self.cam.area.center(), 0.74),
                    Tool::Free => {
                        if let Some(u) = v.units.iter().find(|u| u.idle()) {
                            self.jump(v, Focus::Unit(u.body.id), true)
                        }
                    }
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
        _out: &mut Vec<Action>,
    ) {
        let s = frames.s;
        let area = frames.area.shrink(10. * s);
        let mut left = area.left();
        for n in (1..=9).chain(std::iter::once(0)) {
            let ids = &self.groups[n];
            if ids.is_empty() {
                continue;
            }
            let count = ids.iter().filter(|&&id| v.unit(id).is_some()).count();
            if count == 0 {
                continue;
            }
            let name = if ids
                .iter()
                .all(|&id| v.unit(id).is_some_and(|u| u.component(Part::Manipulator)))
            {
                "Сбор"
            } else if ids.iter().all(|&id| v.unit(id).is_some_and(|u| u.body.air)) {
                "Разведка"
            } else if ids
                .iter()
                .all(|&id| v.unit(id).is_some_and(|u| u.body.weapon.is_some()))
            {
                "Бой"
            } else {
                "Группа"
            };
            let w = if name == "Разведка" { 116. } else { 98. };
            let r = box_at(left, area.top(), w * s, 24. * s);
            let ink = if *ids == self.selection { BLUE } else { WHITE };
            p.p.rect(
                r,
                4.2 * s,
                Color::from_rgba_premultiplied(4, 23, 48, 207),
                (s, ink.gamma_multiply(0.47)),
                StrokeKind::Inside,
            );
            let key = centred(r.left() + 12.5 * s, r.center().y, 16. * s);
            p.p.rect_filled(key, 2. * s, ink);
            p.text(key.center(), Align2::CENTER_CENTER, n, mono(10.9 * s), DARK);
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
            if enabled && p.hit(ui, ("group", n), r, true).clicked() {
                self.group(v, n, ui.input(|i| i.modifiers.command), false)
            }
            left = r.right() + 5. * s;
        }
        for (i, key) in ["plus", "minus", "focus", "map", "eye"].iter().enumerate() {
            let r = centred(
                area.right() - 13. * s,
                area.top() + (14. + 32. * i as f32) * s,
                27. * s,
            );
            let color = if i == 3 && self.cam.icons || i == 4 && self.inspect {
                GREEN
            } else {
                WHITE
            };
            p.p.rect(
                r,
                5. * s,
                Color::from_rgba_premultiplied(4, 24, 52, 213),
                (s, BLUE.gamma_multiply(0.56)),
                StrokeKind::Inside,
            );
            p.icon(key, r.center(), 16.4 * s, color);
            let hit = p.hit(ui, ("view", i), r, enabled);
            if enabled && hit.clicked() {
                match i {
                    0 => self.cam.zoom(area.center(), 0.76),
                    1 => self.cam.zoom(area.center(), 1.3158),
                    2 => {
                        if let Some(f) = self.focus {
                            self.jump(v, f, false)
                        } else {
                            self.cam.jump(v.center.at)
                        }
                    }
                    3 => self.cam.overview(),
                    _ => self.inspect = !self.inspect,
                }
            }
            if enabled && hit.hovered() {
                let name = [
                    "Приблизить",
                    "Отдалить",
                    "К выделению",
                    "Вся карта",
                    "Заглянуть в цех",
                ][i];
                let info = box_at(r.left() - 139. * s, r.top(), 131. * s, r.height());
                p.p.rect_filled(info, 5. * s, DARK);
                p.text(info.center(), Align2::CENTER_CENTER, name, bold(11.7 * s), WHITE);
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

    pub(super) fn filter_dialog(&mut self, ui: &Ui, p: &Pen<'_>, v: &View, out: &mut Vec<Action>) {
        let Some(mut filter) = self.filters.take() else {
            return;
        };
        let (s, c) = (p.s, p.c);
        let r = p.page(1048., 634.);
        p.p.rect_filled(p.bounds, 0., Color::from_black_alpha(117));
        p.card(r);
        let left = r.left() + 29. * s;
        let top = r.top() + 24. * s;
        p.heading(
            box_at(left, top, r.width() - 60. * s, 58. * s),
            "Что забирать",
            "ФИЛЬТР СБОРЩИКА",
        );
        if p.button(
            ui,
            "filter-cancel",
            centred(r.right() - 34. * s, r.top() + 36. * s, 32. * s),
            "x",
            "",
            Kind::Normal,
        ) {
            return;
        }
        let height = (r.height() - 187. * s) / 14.;
        let width = (r.width() - 55. * s) / 3.;
        for (i, part) in w22_protocol::catalog::PARTS.into_iter().enumerate() {
            let rect = box_at(
                left + (i / 14) as f32 * width,
                top + 84. * s + (i % 14) as f32 * height,
                width - 14. * s,
                height,
            );
            let mut selected = filter.contains(&part);
            if p.check(ui, ("filter", i), rect, part.spec().name, &mut selected) {
                if selected {
                    filter.push(part)
                } else {
                    filter.retain(|p| *p != part)
                }
            }
        }
        let bottom = r.bottom() - 55. * s;
        if p.button(
            ui,
            "filter-any",
            box_at(left, bottom, 144. * s, 34. * s),
            "redo",
            "Брать всё",
            Kind::Normal,
        ) {
            filter.clear()
        }
        let count = if filter.is_empty() {
            "Без ограничений".to_string()
        } else {
            format!("Выбрано  {} из 42", filter.len())
        };
        p.left(
            box_at(left + 166. * s, bottom, 257. * s, 34. * s),
            count,
            font(14. * s),
            c.soft,
        );
        if p.button(
            ui,
            "filter-apply",
            box_at(r.right() - 234. * s, bottom, 204. * s, 34. * s),
            "ok",
            "Применить",
            Kind::Primary,
        ) {
            out.push(Action::Send(Order {
                filter: Some(filter),
                ..Order::new(Filter).group(self.eligible(v, Filter))
            }));
        } else {
            self.filters = Some(filter)
        }
    }
}
