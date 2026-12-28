use super::*;

pub(super) fn health_bar(p: &Pen<'_>, area: Rect, s: f32, n: i64) {
    let text = area.shrink2(vec2(1., 0.));
    let color = tone(p, n);
    p.left(text, format!("{n}%"), mono(12.1 * s), color);
    let r = box_at(
        text.left(),
        text.bottom() - 5. * s,
        text.width().min(55. * s),
        2.6 * s,
    );
    p.bar(r, n as f32 / 100., color);
}
fn slot_preview(
    p: &Pen<'_>,
    r: Rect,
    s: f32,
    kind: Part,
    k: Option<Item>,
    stock: bool,
    marker: Option<(usize, bool)>,
    missing: &str,
) {
    let c = p.c;
    if let Some((n, gun)) = marker {
        let at = column(r, 3. * s, 42. * s).shrink2(vec2(0., 4. * s));
        let color = if n == 1 { c.good } else { c.amber };
        if gun {
            p.label(at, &format!("№{n}"), color);
        } else {
            p.text(
                at.center(),
                Align2::CENTER_CENTER,
                format!("№{n}"),
                mono(12.5 * s),
                color,
            );
        }
    } else {
        p.art.part(&p.p, kind.key(), column(r, 4. * s, 43. * s));
    }
    let text = column(r, 52. * s, r.width() - 52. * s);
    let pp = &p.clip(text);
    pp.left(row(text, 3.8 * s, 18. * s), kind.name(), bold(12.7 * s), c.text);
    let detail = match (k, stock) {
        (Some(t), true) => {
            let suffix = if kind.ammo() {
                format!("  ·  {} шт.", t.rounds)
            } else if kind.battery() {
                format!("  ·  {} Вт·ч", t.energy_display())
            } else {
                String::new()
            };
            format!("{} · {}{}", label_item(t), kilogram(t.grams), suffix)
        }
        (None, true) => missing.into(),
        _ => {
            if kind.hull().is_some() {
                format!("{} · {}", kilogram(kind.spec().grams), "Основание")
            } else {
                format!("{} · {} м²", kilogram(kind.spec().grams), size(kind.spec().cm2))
            }
        }
    };
    pp.left(
        row(text, 22. * s, 16. * s),
        detail,
        font(11.4 * s),
        if k.is_none() && stock { c.amber } else { c.muted },
    );
}

impl Editor {
    pub(super) fn detail(&mut self, mode: Detail) {
        self.detail = mode;
        self.detail_y = 0.;
        self.term.clear();
        if !matches!(mode, Detail::Rows | Detail::Review) {
            self.editing = true
        }
    }
    pub(super) fn rows(
        &mut self,
        ui: &mut Ui,
        p: &Pen<'_>,
        area: Rect,
        stock: Option<&View>,
        eval: &Evaluation,
    ) -> Option<Part> {
        let s = p.s;
        let c = p.c;
        if self.detail == Detail::Review {
            if eval.problems.is_empty() {
                self.detail = Detail::Rows;
            } else {
                return self.checklist(ui, p, area, eval);
            }
        }
        if self.detail != Detail::Rows {
            self.pick_part(ui, p, area, stock, eval);
            return None;
        }
        let title = row(area, 0., 30. * s);
        p.left(
            title,
            if stock.is_some() {
                "Детали со склада"
            } else {
                "Состав пресета"
            },
            bold(15.7 * s),
            c.text,
        );
        let good = eval.problems.is_empty();
        let badge = column(title, title.width() - 118. * s, 118. * s);
        if good {
            p.label(badge, "Совместимо", c.good);
        } else if p.button(
            ui,
            "review-draft",
            badge,
            "warn",
            &format!("Проверить · {}", eval.problems.len()),
            Kind::Normal,
        ) {
            self.detail(Detail::Review);
            return None;
        }
        let list = Rect::from_min_max(
            title.left_bottom() + vec2(0., 13. * s),
            area.max - vec2(0., 84. * s),
        );
        let dy = 43.7 * s;
        p.scroll(ui, list, self.draft.parts.len() as f32 * dy, &mut self.vertical);
        let pp = &p.clip(list);
        if self.draft.parts.is_empty() {
            pp.paragraph(
                list,
                "Начните с корпуса. Можно сохранить черновик и вернуться к сборке позже.",
                font(13.9 * s),
                c.soft,
            );
        }
        let arms = w22_protocol::fitting::pairs(&self.draft.parts);
        let complete = arms.iter().all(|(_, mag)| mag.is_some());
        let mut primary = None;
        let mut action = None;
        let mut remove = None;
        for (i, &part) in self.draft.parts.iter().enumerate() {
            let item = eval.choice.slots[i];
            let line = box_at(
                list.left(),
                list.top() + dy * i as f32 - self.vertical,
                list.width() - 7. * s,
                dy - 1. * s,
            );
            if !line.intersects(list) {
                continue;
            }
            let locked = self.locks.contains_key(&i);
            let block = if stock.is_some() { 181. } else { 77. };
            let label = column(line, 0., line.width() - block * s);
            let marker = if arms.len() > 1 {
                arms.iter()
                    .enumerate()
                    .find_map(|(n, &(gun, mag))| (gun == i || mag == Some(i)).then_some((n + 1, gun == i)))
            } else {
                None
            };
            let mut clickable = label;
            if let Some((number, true)) = marker {
                let badge = column(label, 0., 49. * s);
                clickable.min.x = badge.right();
                let text = if number == 1 {
                    "Основное орудие. Защищено бронёй при её наличии"
                } else if complete {
                    "Орудие и магазин вынесены за броню. Нажмите, чтобы сделать орудие основным"
                } else {
                    "Поставьте магазины ко всем орудиям, чтобы сменить основное"
                };
                if pp
                    .hit(ui, ("main-gun", number), badge, number > 1 && complete)
                    .on_hover_text(text)
                    .clicked()
                {
                    primary = Some(number - 1);
                }
            }
            let hot = pp.hit(ui, ("row", i), clickable, true);
            if hot.hovered() || locked {
                pp.p.rect_filled(line, 1.5 * s, if locked { c.focused } else { c.control });
            }
            if hot.clicked() {
                action = Some(if stock.is_some() {
                    Detail::Manual(i)
                } else {
                    Detail::Replace(i)
                })
            }
            let missing = eval.notes.get(i).map_or("", String::as_str);
            slot_preview(pp, label, s, part, item, stock.is_some(), marker, missing);
            if stock.is_some() {
                let left = line.width() - 174. * s;
                let health = column(line, left, 53. * s);
                if let Some(item) = item {
                    health_bar(pp, health, s, item.condition)
                } else {
                    pp.left(health, "—", mono(12. * s), c.red);
                }
                let select = centred(line.right() - 102. * s, line.center().y, 25. * s);
                if pp.button(
                    ui,
                    ("pick-instance", i),
                    select,
                    if locked { "lock" } else { "lists" },
                    "",
                    if locked { Kind::Active } else { Kind::Normal },
                ) {
                    if locked {
                        self.locks.remove(&i);
                    } else {
                        action = Some(Detail::Manual(i))
                    }
                }
            }
            if pp.button(
                ui,
                ("replace", i),
                centred(line.right() - 57. * s, line.center().y, 25. * s),
                "edit",
                "",
                Kind::Normal,
            ) {
                action = Some(Detail::Replace(i))
            }
            if pp.button(
                ui,
                ("remove", i),
                centred(line.right() - 19. * s, line.center().y, 25. * s),
                "minus",
                "",
                Kind::Quiet,
            ) {
                remove = Some(i)
            }
            pp.line(line.left_bottom(), line.right_bottom(), c.rule);
        }
        if let Some(i) = primary {
            self.promote(i);
        }
        if let Some(i) = remove {
            self.detach(i)
        }
        if let Some(mode) = action {
            self.detail(mode)
        }
        let foot = row(area, area.height() - 73. * s, 32. * s);
        let width = area.width();
        let button = column(foot, 0., 150. * s);
        if p.button(
            ui,
            "add-part",
            button,
            "plus",
            "Добавить деталь",
            if self.draft.parts.len() < 58 {
                Kind::Normal
            } else {
                Kind::Disabled
            },
        ) {
            self.detail(Detail::Add)
        }
        let check = column(foot, width - 203. * s, 203. * s);
        if p.check(
            ui,
            "choose-best",
            check,
            "Ставить лучшие детали",
            &mut self.draft.best,
        ) {
            if stock.is_some() && !self.draft.best {
                self.locks = eval.choice.assigned()
            } else if self.draft.best {
                self.locks.clear()
            }
            self.editing = true;
        }
        let note = if arms.len() > 1 {
            "№1 — основное. Для смены нажмите номер другого орудия."
        } else if stock.is_none() {
            "Номинальные размеры. Экземпляры выбираются в цехе."
        } else if self.draft.best {
            "Нажмите на деталь, чтобы закрепить её. Ресурс от 75%."
        } else {
            "Складские номера выбираются вручную."
        };
        p.paragraph(
            row(area, area.height() - 34. * s, 34. * s),
            note,
            font(11.9 * s),
            c.muted,
        );
        None
    }

    fn pick_part(&mut self, ui: &mut Ui, p: &Pen<'_>, area: Rect, stock: Option<&View>, eval: &Evaluation) {
        let c = p.c;
        let s = p.s;
        let header = row(area, 0., 32. * s);
        let title = match self.detail {
            Detail::Manual(_) => "Выбрать экземпляр",
            Detail::Replace(_) => "Заменить деталь",
            _ => "Добавить деталь",
        };
        p.left(header, title, bold(16. * s), c.text);
        if p.button(
            ui,
            "cancel-part",
            column(header, area.width() - 109. * s, 109. * s),
            "back",
            "К списку",
            Kind::Normal,
        ) {
            self.detail(Detail::Rows);
            return;
        }
        let edit = row(area, 45. * s, 33. * s);
        p.edit(
            ui,
            "part-filter",
            edit,
            &mut self.term,
            "Название или складской номер",
            font(13.4 * s),
            38,
        );
        let list = Rect::from_min_max(area.min + vec2(0., 90. * s), area.max);
        let query = self.term.trim().to_lowercase();
        let dy = 45.4 * s;
        let manual = if let Detail::Manual(i) = self.detail {
            Some(i)
        } else {
            None
        };
        let swap = if let Detail::Replace(i) = self.detail {
            Some(i)
        } else {
            None
        };
        let hull = swap.is_some_and(|i| self.draft.parts[i].hull().is_some());
        let mut choices = Vec::new();
        if let Some(i) = manual {
            if let Some(store) = stock {
                let kind = self.draft.parts[i];
                let pinned = self
                    .locks
                    .iter()
                    .filter(|(index, _)| **index != i)
                    .map(|p| *p.1)
                    .collect::<BTreeSet<_>>();
                let mut all = store
                    .warehouse
                    .iter()
                    .copied()
                    .filter(|k| {
                        k.kind == kind
                            && (query.is_empty()
                                || k.id.to_string().contains(&query)
                                || k.kind.name().to_lowercase().contains(&query))
                    })
                    .collect::<Vec<_>>();
                all.sort_by_key(|i| (std::cmp::Reverse(i.condition), i.id));
                for k in all {
                    choices.push((k.kind, Some(k), k.acceptable() && !pinned.contains(&k.id)))
                }
            }
        } else {
            for kind in PARTS {
                if kind.industrial() || swap.is_some() && hull != kind.hull().is_some() {
                    continue;
                }
                if kind.hull().is_some() && !hull && self.draft.parts.iter().any(|k| k.hull().is_some()) {
                    continue;
                }
                if !query.is_empty() && !kind.name().to_lowercase().contains(&query) {
                    continue;
                }
                choices.push((kind, None, true))
            }
        }
        if choices.is_empty() {
            p.paragraph(
                list,
                "Подходящих деталей нет. Измените поиск или вернитесь к списку.",
                font(13.6 * s),
                c.muted,
            )
        }
        p.scroll(ui, list, dy * choices.len() as f32, &mut self.detail_y);
        let pp = &p.clip(list);
        for (n, (kind, k, enabled)) in choices.into_iter().enumerate() {
            let line = box_at(
                list.left(),
                list.top() + n as f32 * dy - self.detail_y,
                list.width() - 6. * s,
                dy - 1. * s,
            );
            if !line.intersects(list) {
                continue;
            }
            let hit = pp
                .hit(ui, ("choose-part", n), line, enabled)
                .on_hover_text(super::purpose::purpose(kind));
            let current = manual.is_some_and(|i| eval.choice.slots[i] == k)
                || swap.is_some_and(|i| self.draft.parts[i] == kind);
            if current || hit.hovered() {
                pp.p.rect_filled(line, 1.5 * s, if current { c.focused } else { c.control });
            }
            let text = column(line, 0., line.width() - 105. * s);
            slot_preview(pp, text, s, kind, k, manual.is_some(), None, "");
            let right = column(line, line.width() - 97. * s, 58. * s);
            if let Some(item) = k {
                health_bar(pp, right, s, item.condition)
            } else if let Some(v) = stock {
                let free = v
                    .warehouse
                    .iter()
                    .filter(|i| i.kind == kind && i.acceptable())
                    .count();
                pp.right(
                    right,
                    format!("{free} шт."),
                    font(11.9 * s),
                    if free == 0 { c.muted } else { c.good },
                );
            }
            pp.icon(
                if !enabled {
                    "lock"
                } else if manual.is_some() {
                    "ok"
                } else {
                    "plus"
                },
                line.right_center() - vec2(16. * s, 0.),
                17. * s,
                if enabled { c.accent } else { c.muted },
            );
            pp.line(line.left_bottom(), line.right_bottom(), c.rule);
            if enabled && hit.clicked() {
                if let Some(i) = manual
                    && let Some(item) = k
                {
                    self.pick_lock(i, item.id);
                } else {
                    self.insert(kind, swap)
                }
                break;
            }
        }
    }
}
