use super::*;

impl Link {
    pub(in crate::ui) fn banner(&self, ui: &Ui, p: &Pen<'_>, room: &Room, missing: &[usize]) -> (bool, bool) {
        let c = p.c;
        let s = p.s;
        let warning = self.notices.last();
        let detailed = self
            .expanded
            .is_some_and(|t| t.elapsed() < Duration::from_secs(8));
        let waiting = self.is_waiting();
        if !detailed && !waiting {
            if warning.is_none() {
                return (false, false);
            }
            let r = box_at(
                p.bounds.right() - 210. * s,
                p.bounds.top() + 45. * s,
                156. * s,
                31. * s,
            );
            let click = p.button(ui, "link-chip", r, "warn", "Разбор матча", Kind::Danger);
            return (false, click);
        }
        let card = Rect::from_center_size(p.bounds.center_top() + vec2(0., 104. * s), vec2(622., 78.) * s);
        let (icon, headline, text, tone, side) = if let Some(issue) = warning.filter(|_| detailed) {
            let topic = if issue.count == 1 {
                issue.reason.title().to_string()
            } else {
                format!("{}  ×{}", issue.reason.title(), issue.count)
            };
            let mut note = issue.subject(room);
            if issue.restored {
                note.push_str("  ·  Локальный расчёт восстановлен")
            } else if waiting {
                note.push_str("  ·  Пауза ");
                note.push_str(&elapsed(self.duration().as_secs()));
            }
            ("warn", topic, note, c.red, issue.side)
        } else {
            let title = format!("Ожидаем данные  ·  {}", elapsed(self.duration().as_secs()));
            let names = missing
                .iter()
                .copied()
                .filter(|&i| i != room.local && i < TEAM.len())
                .collect::<Vec<_>>();
            let hint = match names.as_slice() {
                _ if warning.is_some_and(|n| n.reason == Reason::Conflict) => {
                    "Подтверждение хода остановлено".into()
                }
                [] => "Сверяем ход с другими участниками".into(),
                [i] => player(room, *i),
                _ => names
                    .iter()
                    .map(|&i| messages::side(i))
                    .collect::<Vec<_>>()
                    .join("  ·  "),
            };
            ("signal", title, hint, c.amber, None)
        };
        p.p.rect(card, 13. * s, c.field, (1.4 * s, tone), StrokeKind::Inside);
        p.icon(icon, card.left_center() + vec2(33. * s, 0.), 29. * s, tone);
        let left = card.left() + 61. * s;
        p.left(
            box_at(left, card.top() + 8. * s, 410. * s, 35. * s),
            headline,
            bold(21. * s),
            tone,
        );
        let mut detail = box_at(left, card.top() + 42. * s, 410. * s, 24. * s);
        if let Some(tint) = side.and_then(|i| TEAM.get(i)) {
            p.p.circle_filled(detail.left_center() + vec2(5. * s, 0.), 4.5 * s, *tint);
            detail.min.x += 16. * s;
        }
        p.left(detail, text, font(14. * s), c.text);
        let pressed = p.button(
            ui,
            "link-info",
            box_at(
                card.right() - 132. * s,
                card.center().y - 18. * s,
                114. * s,
                36. * s,
            ),
            "info",
            if detailed || self.warned() {
                "Разбор"
            } else {
                "Подробнее"
            },
            Kind::Normal,
        );
        (true, pressed)
    }
}

impl Client {
    pub(in crate::ui) fn link_page(&mut self, ui: &mut Ui, p: &Pen<'_>) {
        let (Some(room), Some(view)) = (&self.room, self.view.as_deref()) else {
            return;
        };
        let (s, c) = (p.s, p.c);
        let card = p.page(980., 576.);
        p.card(card);
        let b = card.shrink(30. * s);
        let rect = |x: f32, y: f32, w: f32, h: f32| box_at(b.left() + x * s, b.top() + y * s, w * s, h * s);
        p.left(
            rect(0., 0., 620., 45.),
            "Связь и сверка матча",
            title(31. * s),
            c.text,
        );
        let stalled = self.link.is_waiting();
        let (status, ink) = if let Some(end) = &view.finished {
            if end.incomplete {
                ("Итог не подтверждён".into(), c.amber)
            } else {
                ("Матч завершён".into(), c.good)
            }
        } else if stalled {
            (
                format!("Пауза  ·  {}", elapsed(self.link.duration().as_secs())),
                c.amber,
            )
        } else {
            (format!("Матч идёт  ·  {}", messages::clock(view.tick)), c.good)
        };
        p.right(rect(610., 0., 310., 45.), status, bold(17. * s), ink);
        p.line(rect(0., 60., 920., 0.).min, rect(0., 60., 920., 0.).max, c.rule);
        p.left(rect(0., 73., 380., 36.), "Участники", bold(17. * s), c.text);
        p.right(rect(240., 73., 140., 36.), "Отклик", font(13. * s), c.soft);
        for (i, u) in room.members.iter().take(4).enumerate() {
            let top = 120. + 41. * i as f32;
            let name = rect(19., top, 239., 29.);
            let tint = TEAM.get(u.side).copied().unwrap_or(c.soft);
            p.p.circle_filled(name.left_center() - vec2(13. * s, 0.), 4.7 * s, tint);
            p.left(name, player(room, u.side), bold(14. * s), c.text);
            let (label, tint) = if u.left {
                ("Вышел".to_owned(), c.soft)
            } else if u.side == room.local {
                ("Вы".to_owned(), c.accent)
            } else if self.waiting.contains(&u.side) {
                ("Ждём данные".to_owned(), c.amber)
            } else if let Some(ms) = u.ms {
                (format!("{ms} мс"), c.good)
            } else {
                ("—".to_owned(), c.soft)
            };
            p.right(rect(256., top, 124., 29.), label, font(14. * s), tint);
        }
        p.line(rect(0., 293., 380., 0.).min, rect(0., 293., 380., 0.).max, c.rule);
        let t = self.link.waited + self.link.duration();
        p.left(
            rect(0., 303., 253., 29.),
            format!("Сетевые паузы   {}", self.link.pauses),
            bold(14. * s),
            c.text,
        );
        p.right(
            rect(252., 303., 128., 29.),
            elapsed(t.as_secs()),
            mono(14. * s),
            c.accent,
        );
        let hint = if view.finished.is_some() {
            "Отчёт содержит сид, время ожидания и сообщения проверки. Имена, адреса и данные о чужих машинах в файл не попадают."
        } else if stalled {
            "Игра ждёт согласованного хода. Клиенты сами восстанавливают связь. После минуты без игрока матч может продолжиться при согласии большинства. В дуэли потребуется второй участник."
        } else {
            "Это окно не останавливает сетевую партию. Если связь прервётся, игра дождётся общего хода. Время боя, производство и движение при этом остановятся."
        };
        p.paragraph(rect(0., 343., 374., 106.), hint, font(14. * s), c.soft);
        p.line(
            rect(405., 82., 0., 357.).min,
            rect(405., 82., 0., 357.).max,
            c.rule,
        );
        p.left(
            rect(430., 73., 480., 36.),
            "Сообщения ядра",
            bold(17. * s),
            c.text,
        );
        let list = rect(430., 118., 490., 282.);
        if self.link.notices.is_empty() {
            p.icon("guard", rect(430., 123., 44., 44.).center(), 31. * s, c.good);
            p.left(
                rect(483., 123., 435., 44.),
                "Сообщений о расхождениях нет",
                bold(16. * s),
                c.text,
            );
            p.paragraph(rect(430.,183.,459.,108.),"Задержка ответа сама по себе не означает, что кто-то изменил правила. При несовпадении расчётов здесь появится причина.",font(14.5*s),c.soft);
        } else {
            let height = 138. * s;
            p.scroll(
                ui,
                list,
                self.link.notices.len() as f32 * height,
                &mut self.link.scroll,
            );
            let q = p.clip(list);
            for (i, issue) in self.link.notices.iter().rev().enumerate() {
                let top = 118. + i as f32 * 138. - self.link.scroll / s;
                let b = rect(430., top, 475., 131.);
                if !b.intersects(list) {
                    continue;
                }
                q.p.rect_filled(b, 7. * s, c.field);
                q.left(
                    rect(443., top + 6., 396., 26.),
                    issue.reason.title(),
                    bold(16. * s),
                    c.red,
                );
                q.right(
                    rect(833., top + 6., 60., 26.),
                    format!("×{}", issue.count),
                    mono(12.5 * s),
                    c.soft,
                );
                let tint = issue.side.and_then(|i| TEAM.get(i)).copied().unwrap_or(c.accent);
                q.left(
                    rect(443., top + 33., 303., 22.),
                    issue.subject(room),
                    bold(13.5 * s),
                    tint,
                );
                q.right(
                    rect(742., top + 33., 150., 22.),
                    format!("~ {}", messages::clock(issue.observed)),
                    mono(12.5 * s),
                    c.soft,
                );
                q.paragraph(
                    rect(443., top + 61., 449., 66.),
                    format!(
                        "{}{}",
                        issue.reason.detail(),
                        if issue.restored && issue.reason != Reason::Restored {
                            " Локальный расчёт восстановлен."
                        } else {
                            ""
                        }
                    ),
                    font(13.3 * s),
                    c.text,
                );
            }
        }
        p.paragraph(
            rect(430., 409., 486., 41.),
            "Цвет показывает, чей результат отличался при сверке. Причиной может быть ошибка программы.",
            font(13. * s),
            c.soft,
        );
        p.line(rect(0., 460., 920., 0.).min, rect(0., 460., 920., 0.).max, c.rule);
        let back = p.button(
            ui,
            "link-back",
            rect(0., 477., 170., 39.),
            "back",
            "Вернуться",
            Kind::Normal,
        );
        let copy = p.button(
            ui,
            "link-copy",
            rect(427., 477., 224., 39.),
            "copy",
            "Копировать отчёт",
            Kind::Normal,
        );
        let save = p.button(
            ui,
            "link-save",
            rect(665., 477., 255., 39.),
            "save",
            "Сохранить отчёт",
            Kind::Primary,
        );
        if let Some(path) = &self.link.path {
            let at = rect(183., 477., 230., 39.);
            let hit = p.hit(ui, "link-path", at, true);
            p.left(at, "Копировать путь к файлу", font(14. * s), c.accent);
            if hit.clicked() {
                ui.ctx().copy_text(path.to_string_lossy().to_string());
            }
            hit.on_hover_text(path.display().to_string());
        }
        if copy {
            ui.ctx().copy_text(self.link.summary(&room.seed, view.tick));
            self.report("Отчёт скопирован", false);
        } else if save {
            let ok = self.link.save(&room.seed, view.tick).is_ok();
            self.report(
                if ok {
                    "Отчёт сохранён в папке Reports"
                } else {
                    "Не удалось сохранить отчёт"
                },
                !ok,
            );
        } else if back {
            self.back();
        }
    }
}
