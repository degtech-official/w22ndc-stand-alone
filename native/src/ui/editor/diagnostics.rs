use super::*;
use crate::ui::stock::Available;
use w22_protocol::fitting::{Issue, issues};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Fix {
    Add(Part),
    Remove(usize),
    RemoveGun(usize, Option<usize>),
    Hull,
    Drive,
    Select(usize),
    Unpin(usize),
    Find(Part),
    Receiving(Part),
    None,
}
#[derive(Clone)]
pub(super) struct Problem {
    pub text: String,
    pub fix: Fix,
}

/// The first line is shown under the model, so it must also make sense alone.
fn quantity(kind: Part, have: usize, need: usize) -> String {
    use Part::*;
    let message = if need > have {
        match kind {
            MotorHeavy => "Не хватает мощного электродвигателя".into(),
            MotorLight => "Не хватает лёгкого электродвигателя".into(),
            Cpu => "Не хватает процессора".into(),
            Wave => "Не хватает модуля связи WaveSpeedlink".into(),
            LeftLight => "Не хватает левой лёгкой гусеницы".into(),
            RightLight => "Не хватает правой лёгкой гусеницы".into(),
            LeftMedium => "Не хватает левой средней гусеницы".into(),
            RightMedium => "Не хватает правой средней гусеницы".into(),
            LeftLarge => "Не хватает левой тяжёлой гусеницы".into(),
            RightLarge => "Не хватает правой тяжёлой гусеницы".into(),
            _ => format!("Нужна деталь «{}»", kind.name()),
        }
    } else if kind.tracks() {
        format!("Лишняя {}", kind.name().to_lowercase())
    } else if kind.ammo() && need == 0 {
        format!("Нет орудия для детали «{}»", kind.name())
    } else {
        format!("Лишняя деталь «{}»", kind.name())
    };
    if need == 0 {
        if have == 1 {
            message
        } else {
            format!("{message}. Снимите {have} шт.")
        }
    } else {
        if need < have {
            format!("{message}. Нужно {need}, установлено {have}")
        } else {
            format!("{message}. Установлено {have} из {need}")
        }
    }
}

fn rejected(item: Item) -> String {
    if item.condition < 75 {
        format!("состояние {}%, нужно от 75%", item.condition)
    } else if item.kind.ammo() {
        "магазин пуст".into()
    } else {
        "нет заряда".into()
    }
}

// Ignore the carrier's changing position and job timers in the editor
// cache. Only the counts of suitable parts affect the hints.
#[derive(PartialEq, Eq)]
pub(super) struct Supply {
    incoming: Available,
    reserved: Available,
}
impl From<&View> for Supply {
    fn from(v: &View) -> Self {
        Self {
            incoming: Available::incoming(v),
            reserved: Available::reserved(v),
        }
    }
}

/// Keep repair hints on the same stock snapshot as the selector. A row
/// about to be removed must never ask the player to procure that part.
#[derive(Default)]
struct Stock {
    free: usize,
    occupied: usize,
    rejected: Option<Item>,
    missing: Vec<usize>,
}
fn inventory(
    b: &Blueprint,
    eval: &mut Evaluation,
    stock: &[Item],
    supply: &Supply,
    locks: &Locks,
    surplus: &BTreeSet<usize>,
    list: &mut Vec<Problem>,
) {
    let mut notes = vec![String::new(); b.parts.len()];
    let mut groups = BTreeMap::<Part, Stock>::new();
    let taken: BTreeSet<_> = eval.choice.slots.iter().flatten().map(|k| k.id).collect();
    // A co-commander can reserve the last suitable serial. In that case
    // opening an empty picker leaves the player with no next action.
    let replacement = |i: usize| {
        if stock
            .iter()
            .any(|k| k.kind == b.parts[i] && k.acceptable() && !taken.contains(&k.id))
        {
            Fix::Select(i)
        } else {
            Fix::Unpin(i)
        }
    };
    for (i, &kind) in b.parts.iter().enumerate() {
        let item = eval.choice.slots[i];
        if surplus.contains(&i) {
            notes[i] = "Лишняя деталь".into();
            continue;
        }
        if let Some(k) = item {
            if !k.acceptable() {
                list.push(Problem {
                    text: format!("{} №{} — {}", kind.name(), k.id, rejected(k)),
                    fix: replacement(i),
                });
            }
        } else if let Some(id) = locks.get(&i) {
            notes[i] = format!("№{id} уже недоступен");
            let fix = replacement(i);
            let advice = if matches!(fix, Fix::Unpin(_)) {
                "Свободной замены нет. Отвяжите номер"
            } else {
                "Выберите другой экземпляр"
            };
            list.push(Problem {
                text: format!("{} №{id} уже нет на складе. {advice}", kind.name()),
                fix,
            });
        } else {
            groups.entry(kind).or_default().missing.push(i);
        }
    }
    for &item in stock {
        let Some(g) = groups.get_mut(&item.kind) else {
            continue;
        };
        if taken.contains(&item.id) {
            g.occupied += 1;
        } else if item.acceptable() {
            g.free += 1;
        } else if g.rejected.is_none_or(|k| k.condition < item.condition) {
            g.rejected = Some(item);
        }
    }
    for (kind, g) in groups {
        let manual = g.free.min(g.missing.len());
        let (select, short) = g.missing.split_at(manual);
        if let Some(&first) = select.first() {
            list.push(Problem {
                text: format!("Выберите со склада «{}» × {manual}", kind.name()),
                fix: Fix::Select(first),
            });
            for &i in select {
                notes[i] = "Выберите экземпляр".into();
            }
        }
        let (receiving, short) = short.split_at(supply.incoming.copies(kind).min(short.len()));
        if !receiving.is_empty() {
            list.push(Problem {
                text: format!(
                    "{} × {}. На приёмке, дождитесь доставки на склад",
                    kind.name(),
                    receiving.len()
                ),
                fix: Fix::Receiving(kind),
            });
            for &i in receiving {
                notes[i] = "На приёмке".into();
            }
        }
        if !short.is_empty() {
            let mut reason = format!("{} × {}", kind.name(), short.len());
            let note = if let Some(k) = g.rejected {
                let why = rejected(k);
                reason.push_str(&format!(". У №{} {why}", k.id));
                format!("№{} · {why}", k.id)
            } else if supply.reserved.copies(kind) > 0 {
                reason.push_str(&format!(
                    ". В других заказах {} шт.",
                    supply.reserved.copies(kind)
                ));
                "Занято в другом заказе".into()
            } else if !receiving.is_empty() {
                reason.push_str(". Не хватает даже с учётом поставки");
                "Нужно найти".into()
            } else if g.occupied + manual > 0 {
                reason.push_str(". Все подходящие экземпляры уже учтены");
                "Нет свободного экземпляра".into()
            } else {
                reason.push_str(". Нет на складе");
                "Нет на складе".into()
            };
            for &i in short {
                notes[i] = note.clone();
            }
            list.push(Problem {
                text: reason,
                fix: Fix::Find(kind),
            });
        }
    }
    eval.notes = notes.into();
}

/// A class S shop cannot become L on receipt of the lifts alone. Give
/// each step its own row, including a kit saved for the later upgrade.
fn upgrades(
    tier: i64,
    required: i64,
    shelf: Available,
    incoming: Available,
) -> impl Iterator<Item = Problem> {
    (tier..required).filter_map(move |n| {
        let kit = *UPGRADE.get(usize::try_from(n).ok()?)?;
        let (detail, fix) = if shelf.copies(kit) > 0 {
            (format!("«{}» уже на складе", kit.name()), Fix::None)
        } else if incoming.copies(kit) > 0 {
            (format!("«{}» уже на приёмке", kit.name()), Fix::Receiving(kit))
        } else {
            (format!("Доставьте «{}» от 75%", kit.name()), Fix::Find(kit))
        };
        Some(Problem {
            text: format!("Цех {} → {}. {detail}", level(n), level(n + 1)),
            fix,
        })
    })
}

pub(super) fn explain(b: &Blueprint, eval: &mut Evaluation, stock: Option<&View>, locks: &Locks) {
    let mut list = Vec::new();
    let mut push = |text, fix| list.push(Problem { text, fix });
    let installed = |kind| b.parts.iter().filter(|&&k| k == kind).count();
    let mut surplus = BTreeSet::new();
    let mut handled = BTreeSet::new();
    let preferred = |choices: &[Part]| {
        stock
            .and_then(|v| {
                choices.iter().copied().find(|k| {
                    v.warehouse.iter().any(|item| {
                        item.kind == *k
                            && item.acceptable()
                            && !eval.choice.slots.iter().flatten().any(|p| p.id == item.id)
                    })
                })
            })
            .unwrap_or(choices[0])
    };
    for item in issues(&b.parts) {
        use Issue::*;
        let (text, fix) = match item {
            Hull => ("Выберите корпус дрона".into(), Fix::Hull),
            Slots { max } => (
                format!(
                    "Занято {} из {max} мест. Снимите ещё {} шт.",
                    b.parts.len(),
                    b.parts.len() - max
                ),
                Fix::None,
            ),
            Power => (
                "Не хватает аккумулятора".into(),
                Fix::Add(preferred(&[Part::Cell, Part::TractionCell])),
            ),
            Drive => (
                "Выберите ходовую для XS. Для ходьбы нужны мультитул и два процессора, для полёта — двигатель".into(),
                Fix::Drive,
            ),
            Missing { kind, count } => (
                quantity(kind, installed(kind), installed(kind) + count),
                Fix::Add(kind),
            ),
            Excess { kind, count } => {
                if !handled.insert(kind) {
                    continue;
                }
                let mut candidates: Vec<usize> =
                    (0..b.parts.len()).rev().filter(|&i| b.parts[i] == kind).collect();
                // Preserve installed magazine pairings. For interchangeable
                // parts remove an unassigned row before a manual selection.
                if !kind.ammo() && kind.hull().is_none() {
                    candidates.sort_by_key(|i| (locks.contains_key(i), eval.choice.slots[*i].is_some()));
                }
                let i = candidates[0];
                surplus.extend(candidates.iter().take(count).copied());
                let message = match kind {
                    Part::Jet if installed(Part::HullL) + installed(Part::HullM) > 0 => {
                        "Полётный двигатель подходит только для XS и S".into()
                    }
                    Part::Plate if installed(Part::HullS) > 0 => {
                        "Для гусеничного S подходит только лёгкая бронеплита".into()
                    }
                    Part::Drop if installed(Part::Jet) == 0 => {
                        "Сброс заряда доступен только на воздушном дроне".into()
                    }
                    _ => quantity(kind, installed(kind), installed(kind) - count),
                };
                (message, Fix::Remove(i))
            }
            Workshop { kind } => {
                let i = b.parts.iter().rposition(|&p| p == kind).unwrap();
                surplus.extend((0..b.parts.len()).filter(|&j| b.parts[j] == kind));
                (
                    format!("«{}» используется только в цехе", kind.name()),
                    Fix::Remove(i),
                )
            }
            Armor { max } => {
                let mut slots: Vec<_> = (0..b.parts.len())
                    .rev()
                    .filter(|&i| matches!(b.parts[i], Part::Plate | Part::PlateLight))
                    .collect();
                if installed(Part::HullS) > 0 {
                    slots.sort_by_key(|&i| b.parts[i] == Part::PlateLight);
                }
                let i = slots[0];
                surplus.extend(slots.iter().take(slots.len() - max).copied());
                (
                    if max == 0 {
                        "На это шасси нельзя поставить броню".to_owned()
                    } else {
                        format!("Лишняя бронеплита. Установлено {} из {max}", slots.len())
                    },
                    Fix::Remove(i),
                )
            }
            Weapons { hull, max } => {
                let arms = w22_protocol::fitting::pairs(&b.parts);
                for &(i, mag) in &arms[max..] {
                    surplus.insert(i);
                    surplus.extend(mag);
                }
                let (i, mag) = arms[arms.len() - 1];
                let pair = if mag.is_some() {
                    " с магазином"
                } else {
                    ""
                };
                (
                    format!(
                        "Корпус {hull:?} · Орудий {} из {max}. Снимите «{}»{pair}",
                        arms.len(),
                        b.parts[i].name()
                    ),
                    Fix::RemoveGun(i, mag),
                )
            }
            Magazine { gun, number } => {
                let ammo = gun.gun().unwrap().spec().ammo;
                let choices: Vec<_> = ammo.iter().map(|k| k.name()).collect();
                (
                    format!(
                        "№{number} · {} без магазина. Добавьте «{}»",
                        gun.name(),
                        choices.join("» или «")
                    ),
                    Fix::Add(preferred(ammo)),
                )
            }
            Special => {
                let i = b
                    .parts
                    .iter()
                    .rposition(|p| matches!(p, Part::Press | Part::Drop | Part::Contact))
                    .unwrap();
                if !surplus.insert(i) {
                    continue;
                }
                (
                    format!(
                        "Можно установить только один заряд или пресс. Снимите «{}»",
                        b.parts[i].name()
                    ),
                    Fix::Remove(i),
                )
            }
            PressHull => ("Для ударного пресса нужен корпус L".into(), Fix::Hull),
        };
        push(text, fix);
    }
    let totals = measures(&eval.actual);
    if let Some(h) = b.parts.iter().find_map(|k| k.hull()) {
        let cap = h.spec();
        if totals.area > cap.cm2 {
            push(
                format!(
                    "Освободите ещё {} м² монтажной площади",
                    size(totals.area - cap.cm2)
                ),
                Fix::None,
            );
        }
        if totals.mass > cap.grams {
            push(
                format!("Превышена допустимая масса на {} г", totals.mass - cap.grams),
                Fix::None,
            );
        }
        if let Some(v) = stock.filter(|v| cap.tier > v.tier) {
            for step in upgrades(
                v.tier,
                cap.tier,
                Available::from(&v.warehouse),
                Available::incoming(v),
            ) {
                push(step.text, step.fix);
            }
        }
    }
    if !clean(&b.name, 40) {
        push(
            if b.name.trim() != b.name {
                "Уберите пробелы в начале и конце названия".into()
            } else {
                "Введите название пресета от 1 до 40 символов".into()
            },
            Fix::None,
        );
    }
    if !surplus.is_empty() {
        eval.shopping = Some(
            b.parts
                .iter()
                .enumerate()
                .filter_map(|(i, &part)| (!surplus.contains(&i)).then_some(part))
                .collect(),
        );
    }
    if let Some(view) = stock {
        inventory(
            b,
            eval,
            &view.warehouse,
            &Supply::from(view),
            locks,
            &surplus,
            &mut list,
        );
    }
    if list.is_empty()
        && let Err(code) = eval.choice.status
    {
        list.push(Problem {
            text: messages::why(code).to_owned(),
            fix: Fix::None,
        });
    }
    eval.problems = list.into();
}

impl Editor {
    pub(super) fn checklist(&mut self, ui: &Ui, p: &Pen<'_>, area: Rect, eval: &Evaluation) -> Option<Part> {
        let (s, c) = (p.s, p.c);
        let head = row(area, 0., 34. * s);
        p.left(head, "Проверка сборки", bold(16. * s), c.text);
        if p.button(
            ui,
            "check-back",
            column(head, head.width() - 115. * s, 115. * s),
            "back",
            "К списку",
            Kind::Normal,
        ) {
            self.detail = Detail::Rows;
            return None;
        }
        let list = Rect::from_min_max(area.min + vec2(0., 48. * s), area.max);
        let h = 74. * s;
        p.scroll(ui, list, eval.problems.len() as f32 * h, &mut self.detail_y);
        let q = p.clip(list);
        for (i, problem) in eval.problems.iter().enumerate() {
            let line = row(list, i as f32 * h - self.detail_y, h);
            if !line.intersects(list) {
                continue;
            }
            let (label, icon) = match problem.fix {
                Fix::Add(_) => ("Добавить", "plus"),
                Fix::Remove(_) | Fix::RemoveGun(_, _) => ("Снять", "minus"),
                Fix::Hull => ("Корпус", "lists"),
                Fix::Drive => ("Ходовая", "plus"),
                Fix::Select(_) => ("Выбрать", "lists"),
                Fix::Unpin(_) => ("Отвязать", "lock"),
                Fix::Find(_) => ("Найти", "filter"),
                Fix::None | Fix::Receiving(_) => ("", ""),
            };
            let kind = match problem.fix {
                Fix::Add(k) | Fix::Find(k) | Fix::Receiving(k) => Some(k),
                Fix::Remove(i) | Fix::RemoveGun(i, _) | Fix::Select(i) | Fix::Unpin(i) => {
                    self.draft.parts.get(i).copied()
                }
                _ => None,
            };
            let inset = if let Some(k) = kind {
                q.art.part(
                    &q.p,
                    k.key(),
                    column(line, 0., 43. * s).shrink2(vec2(0., 14. * s)),
                );
                51. * s
            } else {
                0.
            };
            let description = column(
                line,
                inset,
                line.width() - inset - if label.is_empty() { 12. } else { 128. } * s,
            );
            if let Some((title, detail)) = problem.text.split_once(". ") {
                q.fitted_left(
                    row(description, 9. * s, 23. * s),
                    title.to_owned(),
                    bold(13.6 * s),
                    c.text,
                );
                q.paragraph(row(description, 34. * s, 37. * s), detail, font(12.7 * s), c.soft);
            } else {
                q.paragraph(
                    description.shrink2(vec2(0., 14.) * s),
                    &problem.text,
                    font(13.1 * s),
                    c.text,
                );
            }
            q.line(line.left_bottom(), line.right_bottom(), c.rule);
            let button = box_at(
                line.right() - 116. * s,
                line.center().y - 16. * s,
                107. * s,
                32. * s,
            );
            if problem.fix == Fix::Drive {
                // Both choices are valid. Do not silently convert an XS walker
                // into a scout just because its tool was removed.
                for (offset, part, title) in [(3., Part::Tool, "Ходьба"), (39., Part::Jet, "Полёт")]
                {
                    let pick = box_at(button.left(), line.top() + offset * s, button.width(), 30. * s);
                    if q.button(
                        ui,
                        ("drive", part.key()),
                        pick,
                        "plus",
                        title,
                        if self.draft.parts.len() >= 58 {
                            Kind::Disabled
                        } else {
                            Kind::Normal
                        },
                    ) {
                        self.insert(part, None);
                        self.detail = Detail::Review;
                        return None;
                    }
                }
                continue;
            }
            if !label.is_empty()
                && q.button(
                    ui,
                    ("remedy", i),
                    button,
                    icon,
                    label,
                    if matches!(problem.fix, Fix::Add(_)) && self.draft.parts.len() >= 58 {
                        Kind::Disabled
                    } else {
                        Kind::Normal
                    },
                )
            {
                match problem.fix {
                    Fix::Add(k) => self.insert(k, None),
                    Fix::Remove(at) => self.detach(at),
                    Fix::RemoveGun(g, Some(m)) => {
                        self.detach(g.max(m));
                        self.detach(g.min(m));
                    }
                    Fix::RemoveGun(g, None) => self.detach(g),
                    Fix::Hull => {
                        let mode = self
                            .draft
                            .parts
                            .iter()
                            .position(|k| k.hull().is_some())
                            .map_or(Detail::Add, Detail::Replace);
                        self.detail(mode);
                        self.term = "Корпус".into();
                        return None;
                    }
                    Fix::Select(at) => {
                        self.detail(Detail::Manual(at));
                        return None;
                    }
                    Fix::Unpin(at) => {
                        self.locks.remove(&at);
                    }
                    Fix::Find(part) => return Some(part),
                    Fix::None | Fix::Receiving(_) | Fix::Drive => {}
                }
                self.detail = Detail::Review;
                return None;
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn choose_how_an_xs_moves_before_discarding_its_second_cpu() {
        let mut b = defaults().remove(5);
        b.parts.retain(|p| *p != Part::Tool);
        let report = Evaluation::new(&b, None, &Locks::new());
        assert_eq!(report.problems.len(), 1);
        assert_eq!(report.problems[0].fix, Fix::Drive);
        assert!(report.shopping.is_none());
        assert_eq!(report.choice.status, Err("DRIVE"));

        b.parts.push(Part::Jet);
        let flying = Evaluation::new(&b, None, &Locks::new());
        assert!(matches!(flying.problems[0].fix, Fix::Remove(i) if b.parts[i] == Part::Cpu));
        b.parts.pop();
        b.parts.push(Part::Tool);
        assert!(Evaluation::new(&b, None, &Locks::new()).problems.is_empty());
    }
    #[test]
    fn large_chassis_needs_both_shop_upgrades_in_order() {
        let empty = Available::from(&[]);
        let mut steps = upgrades(0, Hull::L.spec().tier, empty, empty);
        assert_eq!(steps.next().unwrap().fix, Fix::Find(Part::ConveyorComponents));
        assert_eq!(steps.next().unwrap().fix, Fix::Find(Part::BridgeCrane));
        assert!(steps.next().is_none());
        let waiting = Available::from(&[Item::new(Part::ConveyorComponents, 400)]);
        let shelf = Available::from(&[Item::new(Part::BridgeCrane, 401)]);
        let steps = upgrades(0, 2, shelf, waiting).collect::<Vec<_>>();
        assert_eq!(steps[0].fix, Fix::Receiving(Part::ConveyorComponents));
        assert_eq!(steps[1].fix, Fix::None);
        assert!(steps[1].text.contains("уже на складе"));
        assert_eq!(upgrades(1, 2, empty, empty).count(), 1);
        assert_eq!(upgrades(2, 2, empty, empty).count(), 0);
    }
    #[test]
    fn never_ask_for_ammo_or_stock_for_a_surplus_mount() {
        let mut b = defaults().remove(2);
        b.parts.extend([Part::AntiAir, Part::AmmoAa, Part::GunHeavy]);
        let eval = Evaluation::new(&b, None, &Locks::new());
        assert!(
            eval.problems
                .iter()
                .any(|e| matches!(e.fix, Fix::RemoveGun(_, None)))
        );
        assert!(
            !eval
                .problems
                .iter()
                .any(|e| matches!(e.fix, Fix::Add(Part::AmmoHeavy)))
        );
        b.parts.extend([Part::AmmoLight, Part::AmmoLight]);
        let wanted = shopping_list(&b).unwrap();
        assert_eq!(&*wanted, &b.parts[..b.parts.len() - 3]);
        assert!(!wanted.contains(&Part::GunHeavy));
        let issues = issues(&b.parts);
        assert!(issues.contains(&Issue::Excess {
            kind: Part::AmmoLight,
            count: 2
        }));
    }
    #[test]
    fn a_missing_motor_can_be_reserved_worn_or_waiting_for_manual_selection() {
        let mut b = defaults().remove(3);
        b.best = false;
        let motor = Part::MotorHeavy;
        let mut old = Item::new(motor, 902);
        old.condition = 62;
        let stock = [Item::new(motor, 901), old];
        let mut value = Evaluation::new(&b, None, &Locks::new());
        value.choice = choose(&b, &stock, 4, &Locks::new());
        let check = |eval: &mut Evaluation, locks: &Locks| {
            let mut list = vec![];
            inventory(
                &b,
                eval,
                &stock,
                &Supply {
                    incoming: Available::from(&[]),
                    reserved: Available::from(&[]),
                },
                locks,
                &BTreeSet::new(),
                &mut list,
            );
            list.into_iter()
                .filter(|x| x.text.contains(motor.name()))
                .collect::<Vec<_>>()
        };
        let problems = check(&mut value, &Locks::new());
        assert_eq!(problems.len(), 2);
        assert_eq!(problems[0].fix, Fix::Select(5));
        assert!(
            problems[1].text.contains("№902")
                && problems[1].text.contains("62%")
                && problems[1].text.contains("75%")
        );
        let locks = Locks::from([(5, 901), (6, 903)]);
        value.choice = choose(&b, &stock, 4, &locks);
        let problems = check(&mut value, &locks);
        assert_eq!(problems.len(), 1);
        assert!(problems[0].text.contains("№903"));
        assert_eq!(problems[0].fix, Fix::Unpin(6));
        assert!(problems[0].text.contains("Свободной замены нет"));
        let remaining = Locks::from([(5, 901)]);
        value.choice = choose(&b, &stock, 4, &remaining);
        assert_eq!(check(&mut value, &remaining)[0].fix, Fix::Find(motor));

        let free = Locks::from([(6, 903)]);
        value.choice = choose(&b, &stock, 4, &free);
        assert_eq!(check(&mut value, &free)[0].fix, Fix::Select(6));
    }
    #[test]
    fn only_source_the_shortfall_after_acceptance_and_do_not_spend_undelivered_items() {
        let b = defaults().remove(3);
        let motor = Part::MotorHeavy;
        let mut value = Evaluation::new(&b, None, &Locks::new());
        value.choice = choose(&b, &[], 4, &Locks::new());
        let mut items = [Item::new(motor, 8), Item::new(motor, 9)];
        let mut check = |delivered: &[Item], held: &[Item]| {
            let supply = Supply {
                incoming: Available::from(delivered),
                reserved: Available::from(held),
            };
            let mut list = vec![];
            inventory(
                &b,
                &mut value,
                &[],
                &supply,
                &Locks::new(),
                &BTreeSet::new(),
                &mut list,
            );
            list.into_iter()
                .filter(|x| x.text.contains(motor.name()))
                .collect::<Vec<_>>()
        };
        let problems = check(&items[..1], &items[1..]);
        assert_eq!(problems.len(), 2);
        assert_eq!(problems[0].fix, Fix::Receiving(motor));
        assert_eq!(problems[1].fix, Fix::Find(motor));
        assert!(problems[1].text.contains("других заказах 1"));
        assert_eq!(check(&items, &[]).len(), 1);
        items[1].condition = 68;
        assert_eq!(check(&items, &[])[1].fix, Fix::Find(motor));
        assert_eq!(value.choice.status, Err("MISSING"));
    }
    #[test]
    fn report_identifies_each_bad_slot_even_before_a_match() {
        let mut draft = defaults().remove(3);
        draft.parts.push(Part::RightMedium);
        draft
            .parts
            .remove(draft.parts.iter().position(|k| *k == Part::MotorHeavy).unwrap());
        draft
            .parts
            .extend([Part::AntiAir, Part::GunLight, Part::AmmoLight]);
        let eval = Evaluation::new(&draft, None, &Locks::new());
        assert_eq!(eval.problems.len(), 3);
        assert!(
            eval.problems
                .iter()
                .any(|n| n.text == "Не хватает мощного электродвигателя. Установлено 1 из 2")
        );
        assert!(
            eval.problems
                .iter()
                .any(|n| n.text == "Лишняя правая средняя гусеница. Нужно 1, установлено 2")
        );
        assert!(eval.problems.iter().any(|n| n.fix == Fix::Add(Part::MotorHeavy)));
        assert!(
            eval.problems
                .iter()
                .any(|n| matches!(n.fix, Fix::Remove(i) if draft.parts[i] == Part::RightMedium))
        );
        assert!(
            eval.problems
                .iter()
                .any(|n| n.fix == Fix::Add(Part::AmmoAa) && n.text.contains("№2"))
        );
    }
}
