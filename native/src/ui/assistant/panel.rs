use super::*;
use egui::{Color32, Pos2};
use settings::{cards, heading};
use w22_companion::{
    controls::{Button, MapSide, Monitor},
    link::config,
};
fn row(r: Rect, s: f32, y: f32, h: f32) -> Rect {
    box_at(r.left(), r.top() + s * y, r.width(), h * s)
}
fn chip(p: &Pen<'_>, r: Rect, icon: &str, label: &str, active: bool) {
    let (c, s) = (p.c, p.s);
    let color = if active { c.good } else { c.soft };
    p.p.rect(
        r,
        5. * s,
        p.c.field,
        (1., if active { c.good } else { c.border }),
        StrokeKind::Inside,
    );
    p.icon(icon, r.left_center() + vec2(19. * s, 0.), 17. * s, color);
    p.left(r.shrink2(vec2(35. * s, 0.)), label, bold(13.6 * s), color);
}
pub(in crate::ui) fn symbol(p: &Pen<'_>, icon: &Button, mid: Pos2, size: f32, ink: Color32) {
    let pos = |&[x, y]: &[u8; 2]| mid + vec2(x as f32 - 12., y as f32 - 12.) * (size / 24.);
    for strip in &icon.icon {
        p.p.add(egui::Shape::line(
            strip.iter().map(pos).collect(),
            Stroke::new((size / 10.8).max(1.25), ink),
        ));
    }
}
fn info_line(p: &Pen<'_>, r: Rect, label: &str, value: String) {
    p.left(r, label, font(13.5 * p.s), p.c.soft);
    p.right(r, value, bold(13.5 * p.s), p.c.text);
}
fn modifications(p: &Pen<'_>, ui: &Ui, r: Rect, a: &mut Assistant) {
    let (c, s) = (p.c, p.s);
    let layout = &a.state.layout;
    heading(p, r, "spark", "Мои изменения");
    let mark = if layout.revision == a.saved {
        "Сохранено"
    } else {
        "Временно"
    };
    if layout.revision > 0 {
        p.right(
            row(r, s, 2., 26.),
            format!("{}  ·  {}", mark, layout.revision),
            font(13.4 * s),
            c.accent,
        );
    }
    if a.local_error {
        p.paragraph(
            row(r, s, 44., 58.),
            "Не удалось прочитать сохранённые настройки. Включено исходное оформление.",
            font(13.9 * s),
            c.red,
        )
    } else if layout.revision == 0 {
        let rect = row(r, s, 50., 152.);
        p.p.rect(rect, 6. * s, c.field, (1., c.rule), StrokeKind::Inside);
        p.icon(
            "formation",
            rect.left_top() + vec2(37., 42.) * s,
            39. * s,
            c.accent,
        );
        let b = Rect::from_min_max(rect.min + vec2(78., 17.) * s, rect.max - vec2(12., 9.) * s);
        p.left(
            row(b, s, 0., 26.),
            "Например, своя кнопка «Строй»",
            bold(15. * s),
            c.text,
        );
        p.paragraph(
            row(b, s, 34., 74.),
            "Попросите модель добавить клин, подобрать интервал между машинами и ждать отстающих.",
            font(14.1 * s),
            c.soft,
        );
        p.left(
            row(rect.shrink(16. * s), s, 87., 32.),
            "Приказ начнётся только после вашего нажатия.",
            font(13.5 * s),
            c.accent,
        );
        p.paragraph(
            row(r, s, 228., 65.),
            "Здесь появятся добавленные команды и пресеты. Любую правку можно отменить без перезапуска игры.",
            font(14.4 * s),
            c.soft,
        );
    } else {
        let list = row(r, s, 44., 218.);
        let height = 56. * s;
        let count = layout.buttons.len() + layout.presets.len();
        p.scroll(ui, list, height * count as f32, &mut a.scroll);
        let q = &p.clip(list);
        if count == 0 {
            q.left(
                row(list, s, 14., 34.),
                "Стандартный набор приказов",
                font(15. * s),
                c.soft,
            );
        }
        for i in 0..count {
            let rect = box_at(
                list.left(),
                list.top() + height * i as f32 - a.scroll,
                list.width() - 6. * s,
                height - 6. * s,
            );
            if !rect.intersects(list) {
                continue;
            }
            let b = layout.buttons.get(i);
            let area = rect.shrink2(vec2(51. * s, 0.));
            if let Some(b) = b {
                let hot = q.hit(ui, ("custom-details", i), rect.intersect(list), true);
                if hot.clicked() {
                    a.details = if a.details == Some(i) { None } else { Some(i) }
                }
                q.p.rect_filled(rect, 7. * s, if hot.hovered() { c.raised } else { c.field });
                symbol(q, b, rect.left_center() + vec2(25. * s, 0.), 27. * s, c.accent);
                q.left(row(area, s, 2., 24.), &b.label, bold(14. * s), c.text);
                let caption = if a.details == Some(i) {
                    b.steps
                        .iter()
                        .map(|t| battle::command_name(t.action))
                        .collect::<Vec<_>>()
                        .join("  →  ")
                } else {
                    b.hint.clone()
                };
                q.clip(area)
                    .left(row(area, s, 24., 21.), caption, font(12.5 * s), c.soft);
                if let Some(key) = &b.key {
                    q.right(rect.shrink(14. * s), key, mono(13. * s), c.accent);
                }
            } else {
                let project = &layout.presets[i - layout.buttons.len()];
                q.icon("grid", rect.left_center() + vec2(25. * s, 0.), 24. * s, c.accent);
                q.clip(area).left(area, &project.name, bold(14. * s), c.text);
                q.right(rect, "Пресет", font(12. * s), c.soft);
            }
        }
        let theme = match layout.theme {
            Theme::Ocean => "Основная",
            Theme::Ember => "Коралл",
            Theme::Mint => "Мята",
            Theme::Amber => "Янтарь",
            Theme::Violet => "Сирень",
        };
        let monitor = match layout.monitor {
            Monitor::Events => "События справа",
            Monitor::Integrity => "Прочность",
            Monitor::Energy => "Энергия",
            Monitor::Cargo => "Груз",
            Monitor::Production => "Цех",
            Monitor::None => "Скрыта",
        };
        info_line(
            p,
            row(r, s, 273., 26.),
            "Акцент и карта",
            format!(
                "{}  ·  {}",
                theme,
                if layout.map_side == MapSide::Left {
                    "слева"
                } else {
                    "справа"
                }
            ),
        );
        info_line(p, row(r, s, 300., 26.), "Сводка", monitor.to_string());
    }
    p.line(
        r.left_top() + vec2(0., 341. * s),
        r.right_top() + vec2(0., 341. * s),
        c.rule,
    );
    let summary = if a.state.calls == 0 {
        "Запросов ещё не было".to_owned()
    } else {
        format!("{}  ·  {}", a.state.calls, a.state.last_call)
    };
    info_line(p, row(r, s, 356., 28.), "MCP", summary);
    p.paragraph(
        row(r, s, 398., 46.),
        "Доступ действует до конца матча или отключения MCP. После перезапуска потребуется новое разрешение.",
        font(13.7 * s),
        c.muted,
    );
}
impl Client {
    pub(in crate::ui) fn assistant_page(&mut self, ui: &mut Ui, pen: &Pen<'_>) {
        let mut fit = pen.clip(pen.bounds);
        fit.s = fit
            .s
            .min(fit.bounds.width() / 1236.)
            .min(fit.bounds.height() / 792.);
        let p = &fit;
        let (c, s) = (p.c, p.s);
        let frame = p.page(1130., 667.);
        let head = row(frame, s, 0., 45.);
        p.headline(head, "Нейросеть", 27. * s);
        let role = self.ai.state.role;
        let enabled = role != Role::Off;
        let status = if !enabled {
            "MCP отключён"
        } else if self.ai.state.calls == 0 {
            "Ожидание модели"
        } else {
            "MCP подключён"
        };
        chip(
            p,
            box_at(head.right() - 190. * s, head.top() + 6. * s, 190. * s, 34. * s),
            "link",
            status,
            enabled,
        );
        let [left, right] = cards(p, frame, 0.50);
        heading(p, left, "ai", "Управление стороной");
        let replay = self.is_replay();
        let observer = self.read_only() && !replay;
        let caption = if observer {
            "Наблюдателю доступен только обзор своей стороны."
        } else if replay {
            "В повторе управление отключено."
        } else if let Some(v) = &self.view {
            if v.eliminated {
                "Ваш центр уничтожен."
            } else {
                "Видны только сведения вашей стороны."
            }
        } else {
            "Выберите режим и подключите нейросеть через MCP."
        };
        p.left(row(left, s, 35., 29.), caption, font(14. * s), c.soft);
        let mut change = None;
        for (i, (level, icon, hint)) in [
            (
                Role::Advisor,
                "chat",
                "Предлагает действия. Вы решаете, что выполнить.",
            ),
            (Role::Pilot, "people", "Управляет дронами, цехом и складом."),
        ]
        .into_iter()
        .enumerate()
        {
            let r = row(left, s, 79. + 80. * i as f32, 71.);
            let active = level == role;
            let allowed = !replay && (!observer || level != Role::Pilot);
            let response = p.hit(ui, ("granted", i), r, allowed);
            p.list_row(r, active, response.hovered());
            let ink = if active { c.accent } else { c.soft };
            p.icon(icon, r.left_center() + vec2(27. * s, 0.), 23. * s, ink);
            let inner = r.shrink2(vec2(54. * s, 0.));
            p.left(row(inner, s, 9., 25.), level.label(), bold(15.8 * s), c.text);
            p.left(row(inner, s, 34., 24.), hint, font(13.1 * s), c.soft);
            let radio = r.right_center() - vec2(23. * s, 0.);
            p.p.circle_stroke(radio, 8. * s, (1.4 * s, ink));
            if active {
                p.p.circle_filled(radio, 4.7 * s, c.accent);
            }
            if response.clicked() && !active && allowed {
                change = Some((level, self.ai.state.edit))
            }
        }
        let mut edit = self.ai.state.edit;
        if enabled {
            if p.check(
                ui,
                "allow-module",
                row(left, s, 251., 30.),
                "Разрешить менять клиент",
                &mut edit,
            ) {
                change = Some((role, edit))
            }
        } else {
            p.icon("lock", left.left_top() + vec2(10., 266.) * s, 19. * s, c.muted);
            p.left(
                row(left.shrink2(vec2(33. * s, 0.)), s, 251., 30.),
                "Сначала выберите режим",
                bold(14.2 * s),
                c.muted,
            );
        }
        p.paragraph(row(left,s,287.,52.),"Кнопки, пресеты, подсказки и поведение приказов меняются только у вас. Правила игры и обзор остаются общими.",font(13.5*s),c.soft);
        if role == Role::Pilot {
            let manual = self.ai.state.manual.len();
            p.left(
                row(left, s, 348., 32.),
                format!("Под вашим управлением  ·  {}", manual),
                font(14. * s),
                c.soft,
            );
            if manual > 0
                && p.button(
                    ui,
                    "release-manual",
                    box_at(left.right() - 159. * s, left.top() + 347. * s, 159. * s, 32. * s),
                    "redo",
                    "Вернуть модели",
                    Kind::Normal,
                )
            {
                self.ai.state.manual.clear();
            }
        } else {
            p.paragraph(
                row(left, s, 350., 48.),
                "Скопируйте настройки MCP и добавьте их в приложение, из которого будете управлять игрой.",
                font(13.7 * s),
                c.muted,
            );
        }
        let bottom = left.bottom() - 39. * s;
        if role == Role::Pilot {
            if p.button(
                ui,
                "take-control",
                box_at(left.left(), bottom, 235. * s, 39. * s),
                "ok",
                "Забрать управление",
                Kind::Primary,
            ) {
                change = Some((Role::Advisor, edit))
            }
            p.left(
                row(left, s, 390., 25.),
                if cfg!(target_os = "macos") {
                    "Cmd + Shift + Пробел  ·  отключить MCP"
                } else {
                    "Ctrl + Shift + Пробел  ·  отключить MCP"
                },
                font(12.9 * s),
                c.muted,
            );
        } else if p.button(
            ui,
            "copy-mcp",
            box_at(left.left(), bottom, 250. * s, 39. * s),
            "copy",
            "Настройки MCP",
            Kind::Primary,
        ) {
            match config() {
                Ok(text) => {
                    ui.ctx().copy_text(text);
                    self.report("Настройки MCP скопированы", false)
                }
                Err(_) => self.report("Не найден локальный адаптер MCP", true),
            }
        }
        if p.button(
            ui,
            "close-mcp",
            box_at(left.right() - 203. * s, bottom, 203. * s, 39. * s),
            "power",
            "Отключить MCP",
            if enabled { Kind::Normal } else { Kind::Disabled },
        ) {
            change = Some((Role::Off, false))
        }
        if let Some((r, e)) = change {
            self.change_access(r, e)
        }
        modifications(p, ui, right, &mut self.ai);
        let base = self.ai.state.layout.revision;
        let keys = open_keys(&self.profile);
        if p.button(
            ui,
            "undo-personal",
            box_at(right.left(), bottom, 157. * s, 39. * s),
            "undo",
            "Откатить",
            if self.ai.state.history.is_empty() {
                Kind::Disabled
            } else {
                Kind::Normal
            },
        ) {
            if self.ai.state.undo(base, &keys).is_ok() {
                self.report("Правка отменена", false)
            } else {
                self.report("Нельзя восстановить занятое сочетание клавиш", true)
            }
        }
        if p.button(
            ui,
            "keep-personal",
            box_at(right.left() + 167. * s, bottom, right.width() - 167. * s, 39. * s),
            "save",
            "Сохранить для следующих матчей",
            if base == self.ai.saved {
                Kind::Disabled
            } else if role == Role::Pilot || self.ai.state.offer.is_some() {
                Kind::Normal
            } else {
                Kind::Primary
            },
        ) {
            let save = || -> Result<()> {
                self.ai.state.layout.check(&keys).map_err(anyhow::Error::msg)?;
                profile::atomic(
                    &Profile::folder()?,
                    FILE,
                    &serde_json::to_vec_pretty(&self.ai.state.layout)?,
                )
            };
            if save().is_ok() {
                self.ai.saved = base;
                self.ai.local_error = false;
                self.report("Правки сохранены в личном профиле", false)
            } else {
                self.report("Не удалось сохранить правки", true)
            }
        }
        let y = frame.bottom() - 38. * s;
        if self.ai.state.offer.is_some()
            && !self.ai.review
            && p.button(
                ui,
                "open-plan",
                box_at(frame.left(), y, 215. * s, 37. * s),
                "chat",
                "Предложенный план",
                Kind::Primary,
            )
        {
            self.ai.review = true
        }
        if p.button(
            ui,
            "factory-ui",
            box_at(frame.right() - 438. * s, y, 248. * s, 37. * s),
            "redo",
            "Исходный интерфейс",
            if base == 0 && !self.ai.local_error {
                Kind::Disabled
            } else {
                Kind::Normal
            },
        ) {
            self.ai.state.publish(Layout {
                revision: base + 1,
                ..Layout::default()
            });
            self.ai.local_error = false;
            self.report("Возвращён исходный интерфейс", false)
        }
        if p.button(
            ui,
            "return-ai",
            box_at(frame.right() - 180. * s, y, 180. * s, 37. * s),
            "back",
            "Назад",
            Kind::Normal,
        ) {
            self.back()
        }
    }
}

impl Client {
    pub(in crate::ui) fn review_plan(&mut self, ui: &Ui, p: &Pen<'_>) {
        let Some(plan) = &self.ai.state.offer else {
            self.ai.review = false;
            return;
        };
        let r = p.page(956., 562.);
        let (s, c) = (p.s, p.c);
        p.card(r);
        let b = r.shrink(32. * s);
        p.left(row(b, s, 1., 38.), "Предложенный план", title(27. * s), c.text);
        p.right(
            row(b, s, 1., 38.),
            messages::clock(plan.tick),
            mono(14. * s),
            c.muted,
        );
        p.paragraph(row(b, s, 52., 78.), &plan.message, font(15.7 * s), c.soft);
        let map = box_at(b.left(), b.top() + 141. * s, 281. * s, 281. * s);
        p.p.rect(map, 7. * s, c.field, (1., c.rule), StrokeKind::Inside);
        let point = |at| crate::scene::camera::mini(map, at);
        if let Some(v) = &self.view {
            if let Some(texture) = self.battle.as_ref().and_then(|b| b.mini.as_ref()) {
                p.p.image(
                    texture.id(),
                    map,
                    Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                    Color32::WHITE,
                );
            }
            p.icon("base", point(v.center.at), 18. * s, BLUE);
            for u in &v.units {
                p.p.circle_filled(point(u.body.at), 3.7 * s, BLUE);
            }
            for o in &v.contacts {
                if o.visible {
                    p.p.circle_filled(point(o.body.at), 3.7 * s, RED);
                }
            }
            for pts in plan.points.windows(2) {
                p.p.line_segment([point(pts[0]), point(pts[1])], (s * 2., AMBER));
            }
            for at in &plan.points {
                p.p.circle_filled(point(*at), 4. * s, AMBER);
            }
            for order in &plan.orders {
                if let Some(at) = order.point() {
                    p.p.circle_stroke(point(at), 5. * s, (1.6 * s, GREEN));
                }
            }
        }
        let area = Rect::from_min_max(map.right_top() + vec2(34. * s, 0.), pos2(b.right(), map.bottom()));
        let count = plan.orders.len();
        p.left(
            row(area, s, 0., 30.),
            if count == 0 {
                "Без приказов".to_owned()
            } else {
                format!("Приказы к исполнению   ·   {count}")
            },
            bold(17. * s),
            c.text,
        );
        let list = Rect::from_min_max(area.min + vec2(0., 43. * s), area.max);
        p.scroll(ui, list, count as f32 * 50. * s, &mut self.ai.offer_scroll);
        let q = &p.clip(list);
        for (i, o) in plan.orders.iter().enumerate() {
            let slot = box_at(
                list.left(),
                list.top() + i as f32 * 50. * s - self.ai.offer_scroll,
                list.width() - 6. * s,
                47. * s,
            );
            if !slot.intersects(list) {
                continue;
            }
            let risk = matches!(
                o.op,
                Op::Cancel
                    | Op::CancelJob
                    | Op::Scrap
                    | Op::AutoScrap
                    | Op::Build
                    | Op::Expand
                    | Op::Make
                    | Op::InstallRecycler
            );
            q.left(
                row(slot, s, 0., 22.),
                format!("{}   {}", i + 1, battle::command_name(o.op)),
                bold(14.5 * s),
                if risk { c.amber } else { c.text },
            );
            let mut fields = Vec::<String>::new();
            if !o.units.is_empty() {
                fields.push(format!("Машин  {}", o.units.len()))
            }
            if let Some(p) = o.point() {
                fields.push(format!(
                    "({:.1}, {:.1}) м",
                    p.x as f32 / 1000.,
                    p.y as f32 / 1000.
                ))
            }
            if o.target != 0 {
                fields.push(format!("Цель  {}", o.target))
            }
            if o.item != 0 {
                fields.push(format!("Деталь  {}", o.item))
            }
            if o.job != 0 {
                fields.push(format!("Заявка  {}", o.job))
            }
            if o.command != 0 {
                fields.push(format!("Приказ  {}", o.command))
            }
            if let Some(kind) = o.kind {
                fields.push(kind.name().into())
            }
            if !o.items.is_empty() {
                fields.push(format!("{}  ·  деталей  {}", o.name, o.items.len()))
            }
            if let Some(n) = o.station {
                fields.push(format!("Орудие №{n}"))
            }
            if let Some(n) = o.threshold {
                fields.push(format!("Ниже {n}%"))
            }
            if let Some(kinds) = &o.exclude {
                fields.push(format!("Исключений  {}", kinds.len()))
            }
            if let Some(on) = o.on {
                fields.push(if on {
                    "Включить".into()
                } else {
                    "Отключить".into()
                })
            }
            q.left(
                row(slot, s, 21., 22.),
                fields.join("   ·   "),
                font(13.4 * s),
                c.soft,
            );
            q.line(slot.left_bottom(), slot.right_bottom(), c.rule);
        }
        let foot = b.bottom() - 39. * s;
        if p.button(
            ui,
            "review-hide",
            box_at(b.left(), foot, 154. * s, 39. * s),
            "back",
            "Позже",
            Kind::Normal,
        ) {
            self.ai.review = false
        }
        let accept = count > 0 && self.view.is_some() && self.waiting.is_empty() && !self.paused;
        if p.button(
            ui,
            "review-close",
            box_at(b.right() - 443. * s, foot, 173. * s, 39. * s),
            "x",
            if count > 0 {
                "Отклонить"
            } else {
                "Закрыть"
            },
            Kind::Normal,
        ) {
            self.ai.state.offer = None;
            self.ai.review = false;
        } else if count > 0
            && p.button(
                ui,
                "review-accept",
                box_at(b.right() - 259. * s, foot, 259. * s, 39. * s),
                "ok",
                "Выполнить приказы",
                if accept { Kind::Primary } else { Kind::Disabled },
            )
        {
            self.ai.review = false;
            if let Some(v) = &self.view {
                match self.ai.state.accept(v) {
                    Ok(orders) => {
                        for order in orders {
                            self.order(order)
                        }
                    }
                    Err(_) => self.report("План устарел. Запросите новый.", true),
                }
            }
        }
    }
}
