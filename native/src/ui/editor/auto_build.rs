use super::*;
use crate::ui::fabrication::{Plan, Quote};

fn materials(p: &Pen<'_>, r: Rect, s: f32, label: &str, amounts: (i64, i64), color: Color32) {
    // Match the metal and electronics symbols in the resource bar.
    let count = usize::from(amounts.0 > 0) + usize::from(amounts.1 > 0);
    let s = s.min(r.width() / (52. + count as f32 * 94.));
    let mut x = r.left();
    p.fitted_left(column(r, 0., 50. * s), label.into(), bold(12.9 * s), color);
    x += 52. * s;
    let width = ((r.right() - x) / count.max(1) as f32).min(106. * s);
    for (icon, value) in [("metal", amounts.0), ("cpu", amounts.1)] {
        if value > 0 {
            p.icon(icon, pos2(x + 8. * s, r.center().y), 15. * s, color);
            p.fitted_left(
                column(r, x - r.left() + 21. * s, width - 21. * s),
                format!("{} кг", cost(value)),
                mono(12. * s),
                color,
            );
            x += width;
        }
    }
}

impl Plan {
    pub(in crate::ui) fn paint_status(&self, p: &Pen<'_>, line: Rect, s: f32, color: Color32) {
        if let Some(shortage) = self.shortage {
            materials(p, line, s, "Ждём", shortage, p.c.amber);
        } else {
            p.fitted_left(line, self.status.clone(), font(12.4 * s), color);
        }
    }
}

impl Editor {
    pub(in crate::ui) fn accept_assembly(&mut self, plan: &Plan) {
        if plan.same(&self.draft) {
            self.locks.retain(|i, id| !plan.used_lock(*i, *id));
            self.cache = None;
        }
    }

    pub(super) fn auto_build(
        &mut self,
        ui: &Ui,
        p: &Pen<'_>,
        area: Rect,
        v: &View,
        plan: &mut Option<Plan>,
    ) -> Option<(String, bool)> {
        let (s, c) = (p.s, p.c);
        let control = column(row(area, 10. * s, 36. * s), 0., 188. * s);
        let info = Rect::from_min_max(pos2(control.right() + 13. * s, area.top() + 6. * s), area.max);
        let header = row(info, 0., 21. * s);
        let caption = row(info, 21. * s, 21. * s);
        p.line(area.min, area.right_top(), c.rule);
        if let Some(active) = plan {
            let finishing = active.assembling();
            p.fitted_left(
                header,
                format!("{}  ·  {}", active.progress(), active.project.name),
                bold(13.6 * s),
                c.good,
            );
            active.paint_status(p, caption, s, c.text);
            if p.button(
                ui,
                "stop-fabrication",
                control,
                "stop",
                if finishing {
                    "Сборка…"
                } else {
                    "Остановить заказ"
                },
                if finishing { Kind::Disabled } else { Kind::Danger },
            ) {
                *plan = None;
                return Some((
                    "Автоизготовление остановлено. Принятые цехом заказы остаются в «Линиях»".into(),
                    false,
                ));
            }
            if ui.rect_contains_pointer(area) {
                let tip = egui::Tooltip::always_open(
                    ui.ctx().clone(),
                    ui.layer_id(),
                    ui.scope_id().with("auto-order-tip"),
                    area,
                );
                tip.show(|ui| {
                    ui.strong(format!("{}  ·  1 дрон", active.project.name));
                    ui.label(&active.status);
                    ui.label(format!(
                        "На складе {}. В работе и на приёмке {}",
                        active.progress(),
                        active.quote.waiting
                    ));
                    if !active.quote.missing.is_empty() {
                        ui.label(format!(
                            "Осталось изготовить {} шт. Потребуется {}",
                            active.quote.missing.len(),
                            active.quote.total()
                        ));
                    }
                    ui.label("Заказ продолжится и при закрытом цехе.");
                    ui.label("После остановки принятые заказы можно снять на вкладке «Линии».");
                });
            }
            return None;
        }
        let q = Quote::from(&self.draft, &self.locks, v);
        let none = q.missing.is_empty();
        let ready = none && q.waiting == 0;
        let allowed = q.blocked.is_none() && !ready && self.built.is_none();
        let caption_text = if let Some(problem) = &q.blocked {
            problem.clone()
        } else if ready {
            "Можно собирать вручную".into()
        } else if none {
            "Собрать после поступления деталей".into()
        } else if v.recycler.is_none() {
            "«Линии» → Секция утилизации".into()
        } else {
            q.due(v)
        };
        if none {
            let summary = if ready {
                "Все детали на складе".into()
            } else {
                format!("Ожидаем {} шт.  →  1 дрон", q.waiting)
            };
            p.fitted_left(header, summary, bold(13.6 * s), c.text);
        } else {
            materials(
                p,
                header,
                s,
                &format!("{} шт.", q.missing.len()),
                (q.metal, q.electronics),
                c.text,
            );
        }
        p.fitted_left(
            caption,
            caption_text.clone(),
            font(12.4 * s),
            if q.blocked.is_some() || (!none && v.recycler.is_none()) || q.shortage(v).is_some() {
                c.amber
            } else {
                c.soft
            },
        );
        if p.button(
            ui,
            "auto-fabricate",
            control,
            "wrench",
            "Автоизготовление",
            if allowed { Kind::Normal } else { Kind::Disabled },
        ) {
            let mut active = Plan::new(&self.draft, &self.locks, q);
            if let Err(why) = active.forecast(v) {
                return Some((format!("Заказ не начат. {}", refusal(why)), true));
            }
            active.status = caption_text;
            *plan = Some(active);
            return Some((
                format!("{} · соберём одного дрона по готовности деталей", self.draft.name),
                false,
            ));
        }
        if ui.rect_contains_pointer(area) {
            let tip = egui::Tooltip::always_open(
                ui.ctx().clone(),
                ui.layer_id(),
                ui.scope_id().with("auto-start-tip"),
                area,
            );
            tip.show(|ui| {
                ui.strong("Изготовить недостающее и собрать одного дрона");
                ui.label(caption_text);
                if !none {
                    ui.label(format!("Расход на детали — {}", q.total()));
                    let mut kinds = BTreeMap::<Part, usize>::new();
                    for &k in &q.missing {
                        *kinds.entry(k).or_default() += 1;
                    }
                    for (k, n) in kinds {
                        ui.label(format!("{} × {n}", k.name()));
                    }
                    if v.recycler.is_none() {
                        ui.label("Заказ дождётся установки секции утилизации на вкладке «Линии».");
                    }
                }
                ui.label("Сначала изготовим доступные детали. Для остальных дождёмся сырья.");
                ui.label("Учтём склад, приёмку и очередь цеха. Закреплённые детали сохранятся.");
                ui.label("Для свободных мест подберём лучшие. Можно закрыть цех.");
            });
        }
        None
    }
}
