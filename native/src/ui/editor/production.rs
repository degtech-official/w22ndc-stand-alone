use super::picking::health_bar;
use super::*;
use w22_protocol::orders::Op::*;

fn kind(enabled: bool) -> Kind {
    if enabled { Kind::Primary } else { Kind::Disabled }
}
fn money(m: i64, e: i64) -> String {
    format!("{} кг металла   ·   {} кг электроники", cost(m), cost(e))
}
fn warn(p: &Pen<'_>, area: Rect, label: &str) {
    p.paragraph(area, label, font(13.3 * p.s), p.c.amber);
}
fn shortage(stock: &[Item], needed: &[Part]) -> String {
    let mut counts = BTreeMap::new();
    for &part in needed {
        *counts.entry(part).or_insert(0i32) += 1;
    }
    for item in stock.iter().filter(|p| p.acceptable()) {
        if let Some(q) = counts.get_mut(&item.kind) {
            *q -= 1
        }
    }
    counts
        .into_iter()
        .filter(|(_, count)| *count > 0)
        .map(|(p, n)| {
            if n > 1 {
                format!("{} ×{n}", p.name())
            } else {
                p.name().to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

impl Editor {
    fn inventory(&mut self, ui: &mut Ui, p: &Pen<'_>, area: Rect, v: &View, orders: &mut Option<Order>) {
        let s = p.s;
        let c = p.c;
        let stock = self.tab == Tab::Storage;
        let list = column(area, 0., area.width() * 0.59);
        let info = Rect::from_min_max(pos2(list.right() + 45. * s, area.top()), area.max);
        p.line(
            info.left_top() - vec2(23. * s, 0.),
            info.left_bottom() - vec2(23. * s, 0.),
            c.rule,
        );
        let header = row(list, 0., 37. * s);
        p.left(
            header,
            if stock {
                "Свободные детали"
            } else {
                "Изготовить деталь"
            },
            bold(17.5 * s),
            c.text,
        );
        let search = column(header, header.width() - 300. * s, 300. * s);
        p.edit(
            ui,
            "stock-query",
            search,
            &mut self.stock_term,
            "Поиск по наименованию или номеру",
            font(13.1 * s),
            40,
        );
        let query = self.stock_term.trim().to_lowercase();
        let data = if stock {
            v.warehouse.clone()
        } else {
            PARTS.iter().map(|&kind| Item::new(kind, 0)).collect()
        };
        let filtered: Vec<_> = data
            .iter()
            .filter(|k| {
                query.is_empty()
                    || k.kind.name().to_lowercase().contains(&query)
                    || stock && k.id.to_string().contains(&query)
            })
            .collect();
        let labels = if stock {
            ["Деталь", "Номер", "Масса", "Ресурс", "Заряд / шт."]
        } else {
            ["Деталь", "Класс", "Металл", "Электроника", "Время"]
        };
        let columns = [0.009, 0.43, 0.54, 0.67, 0.86, 1.];
        let col = |r: Rect, n: usize| {
            column(
                r,
                columns[n] * r.width(),
                (columns[n + 1] - columns[n]) * r.width(),
            )
        };
        for (i, label) in labels.into_iter().enumerate() {
            p.left(
                col(row(list, 48. * s, 30. * s), i),
                label,
                bold(11.9 * s),
                c.muted,
            );
        }
        let table = Rect::from_min_max(list.min + vec2(0., 80. * s), list.max);
        let dy = 41. * s;
        let scroll = if stock {
            &mut self.stock_y
        } else {
            &mut self.scroll_parts
        };
        p.scroll(ui, table, filtered.len() as f32 * dy, scroll);
        if filtered.is_empty() {
            let label = if stock && v.warehouse.is_empty() {
                "На складе пока пусто. Отправьте сборщик к куче или изготовьте деталь в цехе."
            } else {
                "Нет совпадений."
            };
            p.paragraph(table.shrink(8. * s), label, font(14.1 * s), c.soft);
            if stock
                && p.button(
                    ui,
                    "make-first",
                    row(table, 92. * s, 36. * s),
                    "wrench",
                    "К изготовлению деталей",
                    Kind::Normal,
                )
            {
                self.stock_term.clear();
                self.tab = Tab::Parts
            }
        }
        let pp = &p.clip(table);
        for (n, item) in filtered.iter().enumerate() {
            let line = box_at(
                list.left(),
                table.top() + n as f32 * dy - *scroll,
                table.width() - 7. * s,
                dy - 1. * s,
            );
            if !line.intersects(table) {
                continue;
            }
            let hit = pp
                .hit(ui, ("inventory", n), line, true)
                .on_hover_text(super::purpose::purpose(item.kind));
            let selected = if stock {
                Some(item.id) == self.selected
            } else {
                item.kind == self.pick
            };
            pp.list_row(line, selected, hit.hovered());
            let key = item.kind;
            let part = key.spec();
            let label = col(line, 0);
            pp.art.part(&pp.p, key.key(), column(label, 2. * s, 47. * s));
            let name = column(label, 56. * s, label.width() - 63. * s);
            pp.clip(name).left(name, key.name(), bold(12.9 * s), c.text);
            let print = |n, value: String, c| {
                pp.left(col(line, n), value, mono(12.1 * s), c);
            };
            if stock {
                print(1, item.id.to_string(), c.muted);
                print(2, kilogram(item.grams), c.soft);
                health_bar(pp, col(line, 3), s, item.condition);
                print(
                    4,
                    if key.battery() {
                        format!("{}%", item.charge / 100)
                    } else if key.ammo() {
                        item.rounds.to_string()
                    } else {
                        "—".into()
                    },
                    c.good,
                );
            } else {
                print(
                    1,
                    level(part.tier).into(),
                    if part.tier <= v.tier { c.good } else { c.amber },
                );
                print(
                    2,
                    cost(part.metal),
                    if v.metal >= part.metal { c.text } else { c.red },
                );
                print(
                    3,
                    cost(part.electronics),
                    if v.electronics >= part.electronics {
                        c.text
                    } else {
                        c.red
                    },
                );
                print(4, time(part.make), c.soft);
            }
            if hit.clicked() {
                self.scrap = None;
                if stock {
                    self.selected = Some(item.id)
                } else {
                    self.pick = key
                }
            }
        }
        let Some(item) = filtered
            .iter()
            .find(|k| {
                if stock {
                    self.selected == Some(k.id)
                } else {
                    k.kind == self.pick
                }
            })
            .or_else(|| filtered.first())
        else {
            return;
        };
        let key = item.kind;
        let part = key.spec();
        let title = row(info, 0., 36. * s);
        p.left(title, key.name(), bold(19. * s), c.text);
        let image = row(info, 45. * s, 119. * s);
        p.art.part(&p.p, key.key(), image);
        ui.interact(
            title.union(image),
            egui::Id::unique(("purpose", key)),
            egui::Sense::hover(),
        )
        .on_hover_text(super::purpose::purpose(key));
        let summary = if stock {
            format!(
                "{} · {}% · {}",
                label_item(**item),
                item.condition,
                kilogram(item.grams)
            )
        } else {
            format!(
                "Класс {} · {} · {} м²",
                level(part.tier),
                kilogram(part.grams),
                size(part.cm2)
            )
        };
        p.text(
            row(info, 175. * s, 29. * s).center(),
            Align2::CENTER_CENTER,
            summary,
            mono(13.6 * s),
            c.accent,
        );
        let metric = |y| row(info, y * s, 31. * s);
        let control = |y| row(info, y * s, 36. * s);
        if stock {
            let status = if key.battery() {
                format!("Заряд  {} Вт·ч", item.watt_hours())
            } else if key.ammo() {
                format!("Выстрелы  {} / {}", item.rounds, key.capacity())
            } else if part.tow {
                "Перевозка на сцепке".into()
            } else {
                format!("Площадь  {} м²", size(item.cm2))
            };
            p.left(metric(221.), status, bold(15. * s), c.text);
            let advice = if part.unique {
                "После разборки вы сможете восстановить один экземпляр."
            } else if !item.acceptable() {
                "Пока не подходит для сборки."
            } else {
                "Можно включить в сборку или погрузить на дрон."
            };
            p.paragraph(row(info, 257. * s, 80. * s), advice, font(13. * s), c.soft);
            let (m, e) = salvage(item);
            p.left(metric(355.), "Переработка", bold(15. * s), c.text);
            p.left(
                metric(384.),
                format!("Вернётся {}", money(m, e)),
                font(12.8 * s),
                c.soft,
            );
            if v.recycler.is_none() {
                warn(p, metric(425.), "Добавьте секцию утилизации на вкладке «Линии»");
            } else if self.scrap == Some(item.id) {
                let r = control(425.);
                let half = r.width() / 2. - 4. * s;
                if p.button(
                    ui,
                    "no-scrap",
                    column(r, 0., half),
                    "close",
                    "Назад",
                    Kind::Normal,
                ) {
                    self.scrap = None
                }
                if p.button(
                    ui,
                    "yes-scrap",
                    column(r, half + 8. * s, half),
                    "bin",
                    "Разобрать",
                    Kind::Danger,
                ) {
                    *orders = Some(Order {
                        item: item.id,
                        ..Order::new(Scrap)
                    });
                    self.scrap = None
                }
            } else if p.button(
                ui,
                "scrap",
                control(425.),
                "bin",
                &format!("Разобрать за {}", time(part.cut)),
                Kind::Danger,
            ) {
                self.scrap = Some(item.id)
            }
        } else {
            p.left(metric(233.), "На одну деталь", bold(15. * s), c.text);
            p.left(
                metric(267.),
                money(part.metal, part.electronics),
                font(13.5 * s),
                c.soft,
            );
            let why = if v.recycler.is_none() {
                Some(messages::why("RECYCLER"))
            } else if part.unique && !v.originals.contains(&key) {
                Some(messages::why("ORIGINAL_REQUIRED"))
            } else if part.tier > v.tier {
                Some("Сначала повысьте класс цеха")
            } else if v.metal < part.metal || v.electronics < part.electronics {
                Some(messages::why("COST"))
            } else {
                None
            };
            if let Some(note) = why {
                warn(p, metric(314.), note)
            }
            let label = format!("Изготовить за {}", time(part.make));
            if p.button(
                ui,
                "make-one",
                control(374.),
                "wrench",
                &label,
                kind(why.is_none()),
            ) {
                *orders = Some(Order::new(Make).part(key))
            }
        }
    }

    fn lines(
        &mut self,
        ui: &Ui,
        p: &Pen<'_>,
        area: Rect,
        v: &View,
        orders: &mut Option<Order>,
    ) -> Option<usize> {
        let mut show = None;
        let s = p.s;
        let c = p.c;
        let left = column(area, 0., area.width() * 0.54);
        let right = Rect::from_min_max(pos2(left.right() + 42. * s, left.top()), area.max);
        p.left(
            row(left, 0., 38. * s),
            format!("Производственные линии  ·  {}", v.lines.len()),
            bold(17.5 * s),
            c.text,
        );
        p.left(row(right, 0., 38. * s), "Развитие цеха", bold(17.5 * s), c.text);
        let rows: Vec<_> = v
            .lines
            .iter()
            .enumerate()
            .map(|(i, l)| (format!("Линия {}", i + 1), l.job.as_ref()))
            .chain(v.recycler.iter().map(|l| {
                let name = if l.job.as_ref().is_some_and(|j| j.automatic) {
                    "Авторазбор"
                } else {
                    "Утилизация"
                };
                (name.into(), l.job.as_ref())
            }))
            .chain(
                v.queue
                    .iter()
                    .enumerate()
                    .map(|(i, j)| (format!("Ожидание {}", i + 1), Some(j))),
            )
            .collect();
        let table = Rect::from_min_max(left.min + vec2(0., 54. * s), left.max);
        let dy = 61. * s;
        p.scroll(ui, table, rows.len() as f32 * dy, &mut self.export_y);
        let pp = &p.clip(table);
        for (i, (name, job)) in rows.into_iter().enumerate() {
            let line = box_at(
                table.left(),
                table.top() + i as f32 * dy - self.export_y,
                table.width() - 8. * s,
                dy - 6. * s,
            );
            if !line.intersects(table) {
                continue;
            }
            pp.p.rect(line, 1.5 * s, c.field, (s, c.rule), StrokeKind::Inside);
            pp.left(column(line, 14. * s, 110. * s), name, bold(13.8 * s), c.text);
            let work = column(line, 145. * s, line.width() - 228. * s);
            if let Some(j) = job {
                let desc = row(work, 5. * s, 22. * s);
                let label = column(desc, 0., desc.width() - 126. * s);
                pp.clip(label).left(label, &j.name, bold(13.25 * s), c.text);
                let color = if j.blocked {
                    c.red
                } else if j.remaining == j.total {
                    c.soft
                } else {
                    c.accent
                };
                pp.right(
                    desc,
                    if j.blocked {
                        "Выезд занят ›".into()
                    } else {
                        time(j.remaining)
                    },
                    mono(12.4 * s),
                    color,
                );
                if j.blocked && i < v.lines.len() && pp.hit(ui, ("show-gate", i), work, true).clicked() {
                    show = Some(i);
                }
                pp.bar(
                    row(work, 35. * s, 6. * s),
                    1. - j.remaining as f32 / j.total.max(1) as f32,
                    color,
                );
                if pp.button(
                    ui,
                    ("cancel-job", j.id),
                    centred(line.right() - 33. * s, line.center().y, 30. * s),
                    "x",
                    "",
                    Kind::Danger,
                ) {
                    *orders = Some(Order {
                        job: j.id,
                        ..Order::new(CancelJob)
                    })
                }
            } else {
                pp.left(work, "Свободна", font(13.8 * s), c.good);
            }
        }
        let upgrade = UPGRADE.get(v.tier as usize).map_or(&[][..], std::slice::from_ref);
        let kind_next = if v.tier >= 2 {
            "Высший класс L".to_owned()
        } else {
            format!("Следующий класс · {}", level(v.tier + 1))
        };
        let done = |op| v.jobs().any(|j| j.op == op);
        let levels = [
            (None, kind_next.as_str(), upgrade, "factory", v.tier >= 2, 0),
            (
                Some(Expand),
                "Открыть ещё одну линию",
                EXTEND,
                "plus",
                v.lines.len() + v.jobs().filter(|j| j.op == Expand).count() >= 5,
                24,
            ),
            (
                Some(InstallRecycler),
                "Секция утилизации",
                RECYCLER,
                "bin",
                v.recycler.is_some() || done(InstallRecycler),
                18,
            ),
        ];
        let height = (right.height() - 44. * s) / 3.;
        for (n, (op, title, recipe, icon, locked, secs)) in levels.into_iter().enumerate() {
            let panel = row(right, 45. * s + n as f32 * height, height - 9. * s);
            p.p.rect(panel, 5. * s, c.field, (s, c.rule), StrokeKind::Inside);
            let rect = panel.shrink2(vec2(14., 10.) * s);
            let head = row(rect, 0., 25. * s);
            p.icon(icon, head.left_center() + vec2(9. * s, 0.), 17. * s, c.accent);
            p.left(column(head, 28. * s, 285. * s), title, bold(15. * s), c.text);
            let Some(op) = op else {
                let note = if let Some(part) = upgrade.first() {
                    format!(
                        "Доставьте в цех «{}» с ресурсом от 75%. Оборудование установится автоматически.",
                        part.name()
                    )
                } else {
                    "Конвейер и подъёмники установлены. Доступны все корпуса.".to_owned()
                };
                p.paragraph(
                    row(rect, 32. * s, rect.height() - 35. * s),
                    note,
                    font(13. * s),
                    if locked { c.good } else { c.soft },
                );
                continue;
            };
            p.right(head, format!("{secs} с"), mono(12.9 * s), c.soft);
            let absent = shortage(&v.warehouse, recipe);
            let text = if locked {
                if done(op) {
                    "Заказ в работе"
                } else if op == InstallRecycler {
                    "Установлена"
                } else {
                    "Достигнут предел"
                }
            } else if op == Expand && v.tier == 0 {
                "Нужен цех класса M"
            } else if absent.is_empty() {
                "Комплект есть на складе"
            } else {
                &absent
            };
            let ready = !locked && absent.is_empty() && (op != Expand || v.tier >= 1);
            let note = if !locked && !absent.is_empty() && !(op == Expand && v.tier == 0) {
                format!("Нужны {text}")
            } else {
                text.to_string()
            };
            p.paragraph(
                row(rect, 32. * s, rect.height() - 70. * s),
                note,
                font(12.15 * s),
                if ready { c.good } else { c.soft },
            );
            if p.button(
                ui,
                ("upgrade", n),
                row(rect, rect.height() - 30. * s, 30. * s),
                "plus",
                "Поставить в очередь",
                kind(ready),
            ) {
                *orders = Some(Order::new(op))
            }
        }
        show
    }

    pub(super) fn production(
        &mut self,
        ui: &mut Ui,
        p: &Pen<'_>,
        area: Rect,
        footer: Rect,
        v: &View,
        orders: &mut Option<Order>,
    ) -> Option<usize> {
        let s = p.s;
        let c = p.c;
        if let Some(panel) = &mut self.recycling {
            if panel.show(ui, p, area, footer, v, orders) {
                self.recycling = None;
            }
            return None;
        }
        let show = if self.tab == Tab::Factory {
            self.lines(ui, p, area, v, orders)
        } else {
            self.inventory(ui, p, area, v, orders);
            None
        };
        let summary = |x: f32, key: &str, text: String| {
            p.icon(key, footer.left_center() + vec2(x * s, 0.), 18.7 * s, c.accent);
            p.left(
                column(footer, (x + 18.) * s, 189. * s),
                text,
                font(13.3 * s),
                c.text,
            );
        };
        summary(12., "metal", format!("Металл   {} кг", cost(v.metal)));
        summary(234., "cpu", format!("Электроника   {} кг", cost(v.electronics)));
        let tools = Rect::from_min_size(footer.right_center() - vec2(506., 17.) * s, vec2(289., 34.) * s);
        if footer.width() > 1165. * s {
            summary(472., "box", format!("На складе   {}", v.warehouse.len()));
        }
        let rule = &v.auto_scrap;
        let mut on = rule.on;
        let label = format!("Автопереработка  < {}%", rule.threshold);
        if p.check(ui, "auto-scrap", column(tools, 0., 245. * s), &label, &mut on) {
            *orders = Some(Order::new(AutoScrap).toggle(on));
        }
        let gear = column(tools, 251. * s, 38. * s);
        if p.button(ui, "scrap-settings", gear, "gear", "", Kind::Normal) {
            self.recycling = Some(recycling::Panel::new(rule));
        }
        if ui.rect_contains_pointer(tools) {
            egui::Tooltip::always_open(ui.ctx().clone(), ui.layer_id(), ui.scope_id().with("scrap-tip"),
                tools).show(|ui| {
                ui.label(if v.recycler.is_none() {
                    "Начнёт работу после установки секции утилизации на вкладке «Линии»."
                } else {
                    "Настроить порог и исключения для всей стороны. Текущий разбор завершится после отключения."
                });
            });
        }
        let r = box_at(
            footer.right() - 201. * s,
            footer.center().y - 17. * s,
            201. * s,
            34. * s,
        );
        if p.button(ui, "to-drones", r, "grid", "К сборке дрона", Kind::Normal) {
            self.tab = Tab::Rig
        }
        show
    }
}
