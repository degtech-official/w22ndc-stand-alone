use super::*;
use w22_protocol::orders::AutoScrap;

pub(super) struct Panel {
    original: AutoScrap,
    draft: AutoScrap,
    scroll: f32,
    search: String,
}

impl Panel {
    pub fn new(policy: &AutoScrap) -> Self {
        Self {
            original: policy.clone(),
            draft: policy.clone(),
            scroll: 0.,
            search: String::new(),
        }
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        p: &Pen<'_>,
        area: Rect,
        footer: Rect,
        v: &View,
        order: &mut Option<Order>,
    ) -> bool {
        let (s, c) = (p.s, p.c);
        let left = column(area, 0., area.width() * 0.365);
        let right = Rect::from_min_max(left.right_top() + vec2(42. * s, 0.), area.max);
        p.line(
            left.right_top() + vec2(21. * s, 0.),
            left.right_bottom() + vec2(21. * s, 0.),
            c.rule,
        );
        let band = |y, h| row(left, y * s, h * s);
        p.left(band(0., 36.), "Автопереработка", title(21. * s), c.text);
        p.check(
            ui,
            "recycle-on",
            band(48., 34.),
            "Включить для всей стороны",
            &mut self.draft.on,
        );
        p.left(
            band(103., 28.),
            "Разбирать при состоянии ниже",
            bold(14. * s),
            c.soft,
        );
        let adjust = band(139., 38.);
        let width = adjust.width() / 5.;
        for (i, by) in [(0, -10), (1, -1), (3, 1), (4, 10)] {
            if p.button(
                ui,
                ("threshold", by),
                column(adjust, i as f32 * width, width - 5. * s),
                "",
                &format!("{by:+}"),
                Kind::Normal,
            ) {
                self.draft.threshold = (self.draft.threshold + by).clamp(1, 100);
            }
        }
        p.text(
            adjust.center(),
            Align2::CENTER_CENTER,
            format!("{}%", self.draft.threshold),
            mono(17. * s),
            c.text,
        );
        let count = v.warehouse.iter().filter(|k| self.draft.accepts(k)).count();
        p.left(
            band(198., 28.),
            format!("Подходит на складе   {count}"),
            bold(15. * s),
            c.text,
        );
        let next = self.draft.candidate(&v.warehouse);
        if let Some(item) = next {
            p.fitted_left(
                band(227., 26.),
                format!(
                    "Сначала   {} №{}   ·   {}%",
                    item.kind.name(),
                    item.id,
                    item.condition
                ),
                font(13. * s),
                c.soft,
            );
        }
        let warn = v.recycler.is_none() || self.draft.threshold > 75;
        let advice = if v.recycler.is_none() {
            "Установите секцию утилизации на вкладке «Линии». До этого автомат ждёт."
        } else if self.draft.threshold > 75 {
            "При этом пороге разбор затронет и пригодные для сборки детали."
        } else {
            "Секция берёт по одной свободной детали. Ручные заказы идут первыми. Начатый разбор можно отменить на вкладке «Линии»."
        };
        p.paragraph(
            band(264., 88.),
            advice,
            font(13.4 * s),
            if warn { c.amber } else { c.soft },
        );
        p.left(
            row(right, 0., 36. * s),
            format!("Не разбирать   ·   {}", self.draft.exclude.len()),
            bold(17. * s),
            c.text,
        );
        let search = column(
            row(right, 0., 36. * s),
            right.width() * 0.48,
            right.width() * 0.52,
        );
        if p.edit(
            ui,
            "exclusion-search",
            search,
            &mut self.search,
            "Найти тип детали",
            font(13.4 * s),
            40,
        )
        .changed()
        {
            self.scroll = 0.;
        }
        let table = Rect::from_min_max(right.min + vec2(0., 54. * s), right.max);
        let query = self.search.trim().to_lowercase();
        let parts: Vec<_> = PARTS
            .into_iter()
            .filter(|k| query.is_empty() || k.name().to_lowercase().contains(&query))
            .collect();
        let cols = if table.width() > 594. * s { 2 } else { 1 };
        let dy = 36. * s;
        let dx = (table.width() - 6. * s) / cols as f32;
        p.scroll(
            ui,
            table,
            parts.len().div_ceil(cols) as f32 * dy,
            &mut self.scroll,
        );
        let q = p.clip(table);
        for (i, part) in parts.iter().enumerate() {
            let r = box_at(
                table.left() + dx * (i % cols) as f32,
                table.top() + dy * (i / cols) as f32 - self.scroll,
                dx - 6. * s,
                dy,
            );
            if !table.intersects(r) {
                continue;
            }
            let mut excluded = self.draft.exclude.contains(part);
            if q.check(ui, ("exclude", part), r, part.name(), &mut excluded) {
                self.draft.exclude.retain(|p| p != part);
                if excluded {
                    self.draft.exclude.push(*part);
                    self.draft.exclude.sort_unstable();
                }
            }
        }
        if parts.is_empty() {
            p.left(row(table, 0., 34. * s), "Нет совпадений", font(14. * s), c.muted);
        }
        let action = |x, w| {
            box_at(
                footer.right() - x * s,
                footer.center().y - 18. * s,
                w * s,
                36. * s,
            )
        };
        let stale = self.original != v.auto_scrap;
        if stale {
            p.left(
                column(footer, 0., footer.width() - 420. * s),
                "Настройки изменились у союзника",
                bold(13.4 * s),
                c.amber,
            );
        } else if p.button(
            ui,
            "recycle-reset",
            box_at(footer.left(), footer.center().y - 18. * s, 180. * s, 36. * s),
            "undo",
            "По умолчанию",
            Kind::Quiet,
        ) {
            self.draft = AutoScrap::default();
        }
        if p.button(
            ui,
            "recycle-back",
            action(345., 145.),
            "back",
            "Назад",
            Kind::Normal,
        ) {
            return true;
        }
        if p.button(
            ui,
            "recycle-apply",
            action(188., 188.),
            if stale { "loop" } else { "check" },
            if stale {
                "Обновить"
            } else {
                "Применить"
            },
            Kind::Primary,
        ) {
            if stale {
                *self = Self::new(&v.auto_scrap);
            } else {
                *order = Some(Order {
                    on: Some(self.draft.on),
                    threshold: Some(self.draft.threshold),
                    exclude: Some(self.draft.exclude.clone()),
                    ..Order::new(Op::AutoScrap)
                });
                return true;
            }
        }
        false
    }
}
