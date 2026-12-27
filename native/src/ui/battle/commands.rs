use super::*;
use w22_protocol::state::Task;
pub(super) fn usable(u: &Unit, op: Op) -> bool {
    use Op::*;
    match op {
        Collect | Inspect | Stock | Supply | Filter | PassRaw | Handoff => u.component(Part::Manipulator),
        Deliver => !u.cargo.is_empty() || u.component(Part::Manipulator) || u.component(Part::Tool),
        LoadId | LoadRaw | UnloadRaw => u.component(Part::Manipulator) || u.component(Part::Tool),
        DropCargo => !u.cargo.is_empty(),
        DetachTrain => u.body.trailer.is_some() && u.body.lift <= 100 && u.body.riding == 0,
        Repair | Refit => u.component(Part::Tool),
        Attack | AttackMove | AutoFire | Pursue => u
            .stations()
            .any(|a| a.weapon != w22_protocol::catalog::Weapon::Art && a.barrel(u).is_some()),
        Reload => u.body.weapon.is_some(),
        Salvo => u.has_weapon(w22_protocol::catalog::Weapon::Art),
        Service => u.body.air && (u.systems.dropped || !u.systems.flare),
        Flare => u.body.air && u.systems.flare,
        Touch => u.component(Part::Contact),
        Release => u.component(Part::Drop) && !u.systems.dropped,
        SwapCpu | BoardSwap => {
            u.walker() && u.spare_cpu().is_some_and(|k| k.condition >= 75) && u.component(Part::Tool)
        }
        Pulse => u.component(Part::Press) && u.systems.strikes < 3,
        Repeat => u.program.is_some_and(|p| p.op == Collect),
        Scan => u.component(Part::Locator),
        _ => true,
    }
}
pub(super) fn on(u: &Unit, op: Op) -> bool {
    match op {
        Op::Repeat => u.program.is_some_and(|p| p.repeat),
        Op::Pursue => u.pursue,
        Op::AutoFire => u.auto_fire,
        Op::Hold => u.held,
        _ => false,
    }
}

pub(super) fn order_name(op: Op) -> &'static str {
    use Op::*;
    match op {
        Move => "Переместить",
        AttackMove => "В бой",
        Patrol => "Патруль",
        Attack => "Атаковать",
        Guard => "Охранять",
        Collect => "Собирать",
        Inspect => "Осмотреть",
        Cancel => "Отменить",
        Filter => "Фильтр",
        Pursue => "Погоня",
        AutoFire => "Автоогонь",
        Repeat => "Повторять",
        Stop => "Стоп",
        Hold => "Сдерживать",
        Scan => "Сканировать",
        Reload => "Магазин",
        Deliver => "Разгрузить",
        Return => "На базу",
        Stock => "Пополнить",
        Supply => "Передать",
        Formation => "Строй",
        Repair => "Ремонт",
        Build => "Сборка",
        Expand => "Ещё линия",
        LoadId => "Со склада",
        LoadRaw => "Взять сырьё",
        UnloadRaw => "Сдать сырьё",
        Handoff => "Дать деталь",
        PassRaw => "Дать сырьё",
        DropCargo => "Оставить",
        DetachTrain => "Отцепить сцепку",
        Refit => "Заменить",
        SwapCpu => "Перехват",
        BoardSwap => "Прыжок",
        Flare => "Ловушка",
        Service => "Обслужить",
        Touch => "Контакт",
        Release => "Сброс",
        Salvo => "Залп",
        Pulse => "Удар",
        InstallRecycler => "Переработка",
        Make => "Изготовление",
        Scrap => "Разборка",
        AutoScrap => "Автопереработка",
        CancelJob => "Отмена",
        Rally => "Сбор у точки",
        Resign => "Сдаться",
    }
}
pub(super) fn step_name(t: &Task) -> &'static str {
    use TaskKind::*;
    match t.kind {
        Move if t.chase => "Погоня",
        Move if t.follow => "Охрана",
        Move if t.attack_move => "Движение с боем",
        Move => "В пути",
        Fire => "Атака",
        Reload => "Смена магазина",
        Scan => "Сканирование",
        Inspect => "Осмотр",
        Load => "Погрузка",
        Unload => "Разгрузка",
        Stock => "Пополнение",
        Supply => "Передача",
        Repair => "Ремонт",
        LoadId => "Погрузка",
        LoadRaw => "Загрузка сырья",
        UnloadRaw => "Сдача сырья",
        Handoff => "Передача детали",
        PassRaw => "Передача сырья",
        DropCargo => "Выгрузка",
        DetachTrain => "Отцепка тележек",
        Refit => "Замена узла",
        SwapCpu => "Перехват",
        BoardSwap => "Перехват с крыши",
        Service => "Обслуживание",
        Salvo => "Залп",
        Pulse => "Подготовка удара",
    }
}
pub(super) fn wait_name(wait: Wait) -> &'static str {
    match wait {
        Wait::None => "",
        Wait::Busy => "Занято",
        Wait::Carrier => "Ждёт доставщика",
        Wait::Berth => "Ждёт места у цеха",
        Wait::Power => "Нет заряда",
        Wait::Drive => "Привод",
        Wait::Slope => "Склон",
        Wait::Takeoff => "Взлёт",
        Wait::Engaging => "Бой",
        Wait::Path => "Объезд",
        Wait::Traffic => "Проезд",
        Wait::Turn => "Поворот",
        Wait::Radio => "Нет связи",
        Wait::Cooldown => "Ожидание",
        Wait::Cover => "Преграда",
        Wait::Range => "Далеко",
        Wait::EmptyMag => "Нет патронов",
        Wait::Cycle | Wait::Aim => "Готовится",
        Wait::Contact => "Поиск",
        Wait::Lock => "Захват цели",
        Wait::Decoy => "Ловушка",
    }
}
impl Battle {
    pub(super) fn lead<'a>(&self, v: &'a View) -> Option<&'a Unit> {
        self.selection.first().and_then(|&id| v.unit(id))
    }
    pub(super) fn units<'a>(&'a self, v: &'a View) -> impl Iterator<Item = &'a Unit> + 'a {
        self.selection.iter().enumerate().filter_map(move |(n, &id)| {
            self.selected_rows
                .get(n)
                .and_then(|&i| v.units.get(i))
                .filter(|u| u.body.id == id)
                .or_else(|| v.unit(id))
        })
    }
    pub(super) fn eligible(&self, v: &View, op: Op) -> Vec<Id> {
        self.units(v)
            .filter(|u| usable(u, op))
            .map(|u| u.body.id)
            .collect()
    }
    pub(super) fn any(&self, v: &View, op: Op) -> bool {
        self.units(v).any(|u| usable(u, op))
    }
    pub(super) fn quick_stock<'a>(&self, v: &'a View, id: Id) -> Option<&'a w22_protocol::catalog::Item> {
        if self.selection.len() != 1 || self.mode.is_some() || self.custom.is_some() {
            return None;
        }
        let car = self.lead(v)?;
        let gunner = v.unit(id)?;
        ammunition::for_recipient(car, gunner)
    }

    pub(super) fn context(&self, v: &View, hover: Option<Focus>) -> Op {
        if let Some(op) = self.mode {
            return op;
        }
        if self.selection.is_empty() && matches!(self.focus, Some(Focus::Center | Focus::Workshop)) {
            return Op::Rally;
        }
        match hover {
            Some(Focus::Pile(_)) if self.any(v, Op::Collect) => Op::Collect,
            Some(Focus::Workshop) if self.units(v).any(|u| !u.cargo.is_empty()) => Op::Deliver,
            Some(Focus::Workshop)
                if self
                    .units(v)
                    .any(|u| u.systems.metal + u.systems.electronics > 0 && usable(u, Op::UnloadRaw)) =>
            {
                Op::UnloadRaw
            }
            Some(Focus::Workshop | Focus::Center) => Op::Return,
            Some(Focus::Unit(id)) if !self.selection.contains(&id) && self.any(v, Op::Attack) => Op::Guard,
            Some(Focus::Unit(id)) if self.quick_stock(v, id).is_some() => Op::Supply,
            Some(Focus::Contact(id))
                if self.observed(v, id) && self.units(v).any(|u| self.targetable(v, u, id)) =>
            {
                Op::Attack
            }
            Some(Focus::Contact(id))
                if self.any(v, Op::Salvo) && v.contact(id).is_some_and(|c| c.visible && !c.body.air) =>
            {
                Op::Salvo
            }
            // A click on a plane without a suitable gun should explain the
            // incompatibility, never launch an area strike beneath it.
            Some(Focus::Contact(id))
                if self.observed(v, id) && (self.any(v, Op::Attack) || self.any(v, Op::Salvo)) =>
            {
                Op::Attack
            }
            Some(Focus::Contact(id))
                if self.any(v, Op::BoardSwap)
                    && v.contact(id)
                        .is_some_and(|c| c.visible && !c.body.air && !c.body.is_center()) =>
            {
                Op::BoardSwap
            }
            _ => Op::Move,
        }
    }
    pub(super) fn observed(&self, v: &View, id: Id) -> bool {
        v.contact(id).is_some_and(|c| c.visible)
            || v.radar
                .iter()
                .any(|r| r.unit == id && self.selection.contains(&r.defense))
    }
    pub(super) fn open_sheet(&mut self, v: &View, op: Option<Op>, target: Id, out: &mut Vec<Action>) {
        self.special = Mode::Normal;
        self.mode = None;
        self.custom = None;
        let candidate = self
            .units(v)
            .find(|u| {
                op.is_none_or(|k| usable(u, k))
                    && u.body.id != target
                    && match op {
                        Some(Op::Move) => u.body.air,
                        Some(Op::Attack) => u.has_weapon(w22_protocol::catalog::Weapon::Precision),
                        _ => true,
                    }
            })
            .map(|u| u.body.id);
        let Some(id) = candidate else {
            out.push(Action::Tip("Выберите подходящую машину"));
            return;
        };
        self.sheet = Some(Sheet::new(v, id, op, target));
    }
    pub(super) fn arm(&mut self, v: &View, op: Op, out: &mut Vec<Action>) {
        let already = self.mode == Some(op) && self.special == Mode::Normal;
        self.special = Mode::Normal;
        self.custom = None;
        self.dragging = None;
        self.march.quick = false;
        if op == Op::Formation && !(2..=32).contains(&self.selection.len()) {
            out.push(Action::Tip("Для строя выберите от 2 до 32 машин"));
            return;
        }
        if op == Op::Filter {
            if !self.open_filter(v, None) {
                out.push(Action::Tip("Выберите сборщик"))
            }
            return;
        }
        let group = self.eligible(v, op);
        if op.unit() && group.is_empty() {
            return;
        }
        if matches!(op, Op::LoadId | Op::LoadRaw | Op::DropCargo | Op::Stock)
            || op == Op::Service && self.units(v).any(|u| u.systems.dropped)
        {
            self.open_sheet(v, Some(op), 0, out);
            return;
        }
        if op == Op::Reload {
            let orders = equipment::reload_orders(v, &group, &self.pending.entries);
            if orders.is_empty() {
                let busy = self
                    .units(v)
                    .filter(|u| u.body.weapon.is_some())
                    .all(|u| u.stations().all(|a| a.busy(u, TaskKind::Reload)));
                out.push(Action::Tip(if busy {
                    "Магазин уже меняется"
                } else {
                    "Нет подходящей замены. Проверьте запас в кузове и на складе."
                }));
            } else {
                let partial = group
                    .iter()
                    .any(|id| !orders.iter().any(|o| o.units.contains(id)));
                out.extend(orders.into_iter().map(Action::Send));
                if partial {
                    out.push(Action::Tip(
                        "Смена магазина назначена только машинам с доступной заменой.",
                    ));
                }
            }
            self.mode = None;
            return;
        }
        if op.destination() || op.object() {
            self.mode = (!already).then_some(op);
            return;
        }
        self.mode = None;
        let mut order = Order::new(op).group(group);
        if matches!(op, Op::Repeat | Op::Pursue | Op::AutoFire) {
            let next = !self.units(v).filter(|u| usable(u, op)).all(|u| on(u, op));
            order = order.toggle(next);
        }
        out.push(Action::Send(order));
    }
    // Preview and order must agree on the surface position, especially
    // when the pointer is over the upper part of a building or drone.
    pub(super) fn destination(v: &View, hover: Option<Focus>, point: Pos) -> Pos {
        match hover {
            Some(Focus::Contact(id)) => v.contact(id).map_or_else(|| point.bounded(0), |c| c.body.at),
            _ => point.bounded(0),
        }
    }
    pub(super) fn execute(
        &mut self,
        v: &View,
        hover: Option<Focus>,
        point: Pos,
        append: bool,
        out: &mut Vec<Action>,
    ) {
        if self.mode == Some(Op::Formation) {
            self.commit_march(
                v,
                Gesture {
                    at: point.bounded(0),
                    ..Default::default()
                },
                out,
            );
            return;
        }
        if self.special == Mode::Relay && self.mode == Some(Op::Move) {
            let moves = w22_orders::relay::deploy(v, &self.selection, point.bounded(0));
            let goal = point.bounded(0);
            let start = w22_orders::relay::origin(v, &self.selection, goal);
            let steps = w22_orders::relay::positions(start, goal).len();
            if steps == 0 {
                out.push(Action::Tip("Участок уже в пределах одного перелёта"))
            } else if moves.is_empty() {
                out.push(Action::Tip("Выберите летающие локаторы на связи"))
            } else {
                if moves.len() < steps {
                    out.push(Action::Tip("Локаторов хватило только на часть пути"))
                }
                out.extend(moves.into_iter().map(Action::Send));
            }
            self.special = Mode::Normal;
            self.mode = None;
            return;
        }
        let op = self.context(v, hover);
        let mut order = Order::new(op);
        if let Mode::Mount(id, number) = self.special {
            if self.selection != [id] || !matches!(op, Op::Attack | Op::Salvo) {
                return;
            }
            order.station = Some(number);
        }
        if op.unit() {
            let ids = self.eligible(v, op);
            if ids.is_empty() {
                if op == Op::Attack {
                    out.push(Action::Tip("По воздуху стреляют только лёгкий модуль и ПВО"));
                }
                return;
            }
            order = order.group(ids)
        }
        let mut at = point.bounded(0);
        if op.destination() {
            at = Self::destination(v, hover, at);
            order = order.at(at);
            order.append = append && op == Op::Move;
        } else if op.object() {
            let entity = match (op, hover) {
                (Op::Attack, Some(Focus::Contact(id))) if self.observed(v, id) => id,
                (Op::Touch | Op::SwapCpu | Op::BoardSwap, Some(Focus::Contact(id)))
                    if v.contact(id)
                        .is_some_and(|c| c.visible && !c.body.air && !c.body.is_center()) =>
                {
                    id
                }
                (
                    Op::Guard | Op::Supply | Op::Repair | Op::PassRaw | Op::Handoff | Op::Refit,
                    Some(Focus::Unit(id)),
                ) => id,
                (Op::Guard, Some(Focus::Center)) => v.center.id,
                (Op::Collect | Op::Inspect, Some(Focus::Pile(id))) => id,
                _ => {
                    out.push(Action::Tip(match op {
                        Op::Collect | Op::Inspect => "Укажите кучу деталей",
                        Op::Attack => "Укажите видимого противника",
                        Op::Touch | Op::BoardSwap | Op::SwapCpu => {
                            "Укажите видимую наземную машину противника"
                        }
                        _ => "Укажите свою машину",
                    }));
                    return;
                }
            };
            if op == Op::Attack {
                order
                    .units
                    .retain(|&id| v.unit(id).is_some_and(|u| self.targetable(v, u, entity)));
                if order.units.is_empty() {
                    let air = v.contact(entity).is_some_and(|c| c.body.air && c.body.lift > 0)
                        || v.radar.iter().any(|r| r.unit == entity);
                    out.push(Action::Tip(if air {
                        "Нужен лёгкий модуль или захват цели ПВО"
                    } else {
                        "ПВО поражает только цели в воздухе"
                    }));
                    return;
                }
            }
            at = Self::where_is(v, hover).unwrap_or(at);
            if op == Op::Supply && self.mode.is_none() {
                let Some(mag) = self.quick_stock(v, entity) else {
                    return;
                };
                order.item = mag.id;
            } else if matches!(
                op,
                Op::Supply | Op::Repair | Op::Refit | Op::Handoff | Op::PassRaw
            ) || matches!(self.special, Mode::Component | Mode::Serial)
            {
                if self.special == Mode::Serial && v.site(entity).is_none_or(|p| p.items.is_empty()) {
                    out.push(Action::Tip("Сначала осмотрите кучу"));
                    return;
                }
                self.open_sheet(v, Some(op), entity, out);
                return;
            }
            order = order.target(entity);
        }
        self.target = Some((at, Instant::now(), op));
        self.mode = None;
        self.special = Mode::Normal;
        out.push(Action::Send(order));
    }
}
