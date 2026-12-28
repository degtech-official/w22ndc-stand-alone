mod report;
use super::*;
use messages::clock;
use w22_protocol::state::ResultView;

#[derive(Default)]
pub(super) struct Sessions {
    pub resume: bool,
    pub(super) show_report: bool,
    confirm_leave: bool,
    confirm_surrender: bool,
    requested: bool,
    pub(super) rematch_closed: bool,
    pub saved: Option<String>,
    index: usize,
    offset: f32,
    pub open_library: bool,
}

fn number(n: i64) -> String {
    let mut text = n.max(0).to_string();
    for x in (1..text.len()).rev().skip(2).step_by(3) {
        text.insert(x, ' ')
    }
    text
}
impl Client {
    pub(super) fn pause_game(&mut self) {
        self.saves.name_open = false;
        self.sessions.confirm_leave = false;
        self.sessions.confirm_surrender = false;
        self.sessions.resume = self
            .room
            .as_ref()
            .is_some_and(|r| matches!(r.mode, Mode::Replay | Mode::Local))
            && !self.paused;
        if self.sessions.resume {
            self.request(Request::Pause { yes: true });
        }
    }
    pub(super) fn unpause(&mut self) -> bool {
        if std::mem::take(&mut self.saves.name_open) {
            return false;
        }
        if std::mem::take(&mut self.sessions.confirm_leave)
            || std::mem::take(&mut self.sessions.confirm_surrender)
        {
            return false;
        }
        if std::mem::take(&mut self.sessions.resume) {
            self.request(Request::Pause { yes: false });
        }
        true
    }
    pub(super) fn pause_page(&mut self, ui: &mut Ui, p: &Pen) {
        let Some(room) = &self.room else { return };
        let replay = room.mode == Mode::Replay;
        let online = matches!(room.mode, Mode::Join | Mode::Host);
        let seed = room.seed.clone();
        let crew = self.view.as_ref().and_then(|v| v.crew.as_ref());
        let observer = room.observer();
        let count = crew.map_or(0, |c| c.commanders.len());
        let votes = crew.map_or(0, |c| c.votes());
        let seconds = crew.map_or(0, |c| c.vote_seconds);
        let voted = crew.is_some_and(|c| c.voted());
        let may_vote = online
            && !observer
            && count > 0
            && self
                .view
                .as_ref()
                .is_some_and(|v| !v.eliminated && v.finished.is_none());
        let surrender = self.sessions.confirm_surrender && may_vote;
        let confirm = self.sessions.confirm_leave || surrender;
        let (c, s) = (p.c, p.s);
        let can_save = !observer
            && !replay
            && self
                .view
                .as_ref()
                .is_some_and(|v| !v.eliminated && v.finished.is_none());
        if self.saves.name_open && can_save {
            self.name_save(ui, p, online);
            return;
        }
        let card = p.page(
            520.,
            if confirm {
                270.
            } else if can_save {
                530.
            } else {
                480.
            },
        );
        p.card(card);
        let box_ = card.shrink(32. * s);
        let row = |y: f32, h: f32| box_at(box_.left(), box_.top() + y * s, box_.width(), h * s);
        if confirm {
            p.headline(
                row(0., 42.),
                if surrender {
                    if count > 1 {
                        "Голосовать за сдачу?"
                    } else {
                        "Сдаться?"
                    }
                } else if online {
                    "Покинуть матч?"
                } else {
                    "Завершить тренировку?"
                },
                23. * s,
            );
            let note = if surrender {
                if count > 1 {
                    "Сторона сдастся, если за 30 секунд согласятся все её командующие. До этого вы можете отозвать голос."
                } else {
                    "Вы единственный командующий. Ваша сторона сразу проиграет."
                }
            } else if online && (observer || count == 0) {
                "Вы завершите просмотр. Остальные участники продолжат матч."
            } else if online && count > 1 {
                "Вы покинете матч. Союзники продолжат управлять всеми дронами и цехом."
            } else if online {
                "Вы последний командующий. При выходе ваша сторона проиграет, даже если с ней остались наблюдатели."
            } else if self.view.as_ref().is_some_and(|v| {
                v.tick >= 30 * 60
                    || self
                        .saves
                        .last
                        .as_ref()
                        .is_some_and(|i| !i.online && i.tick == v.tick)
            }) {
                "Вернуться к партии можно в разделе «Сохранения». Тренировка также останется в повторах."
            } else {
                "Прошло меньше 30 секунд. Чтобы вернуться к этому моменту позже, сохраните игру вручную в меню паузы."
            };
            p.paragraph(row(60., 84.), note, font(16. * s), c.soft);
            let rect = row(159., 39.);
            let half = rect.width() * 0.5 - 6. * s;
            if p.button(
                ui,
                "stay",
                box_at(rect.left(), rect.top(), half, rect.height()),
                "back",
                "Остаться",
                Kind::Primary,
            ) {
                self.sessions.confirm_leave = false;
                self.sessions.confirm_surrender = false;
            }
            if p.button(
                ui,
                "confirm-leave",
                box_at(rect.right() - half, rect.top(), half, rect.height()),
                "power",
                if surrender && count > 1 {
                    "Голосовать"
                } else if surrender {
                    "Сдаться"
                } else {
                    "Выйти"
                },
                if surrender && self.link.is_waiting() {
                    Kind::Disabled
                } else {
                    Kind::Danger
                },
            ) {
                if surrender {
                    self.local_input(Order::new(Op::Resign));
                    self.sessions.confirm_surrender = false;
                } else {
                    self.request(Request::Leave);
                }
            }
            return;
        }
        let title_text = if replay {
            "Повтор"
        } else if online {
            "Меню матча"
        } else {
            "Пауза"
        };
        p.headline(row(0., 43.), title_text, 28. * s);
        p.right(
            row(0., 43.),
            clock(self.view.as_ref().map_or(0, |v| v.tick)),
            mono(20. * s),
            c.accent,
        );
        if online {
            let bar = row(49., 32.);
            let details = if self.link.warned() {
                "Разбор матча"
            } else {
                "Связь"
            };
            p.left(
                bar,
                if self.link.is_waiting() {
                    "Игра ждёт данные"
                } else {
                    "Сетевой матч продолжается"
                },
                font(14.5 * s),
                c.amber,
            );
            if p.button(
                ui,
                "pause-network",
                box_at(bar.right() - 171. * s, bar.top(), 171. * s, bar.height()),
                "signal",
                details,
                if self.link.warned() {
                    Kind::Danger
                } else {
                    Kind::Normal
                },
            ) {
                self.push(Page::MatchNetwork);
                return;
            }
        } else {
            p.left(
                row(49., 32.),
                if replay {
                    "Запись вашей стороны"
                } else {
                    "Тренировка  ·  Полное уничтожение"
                },
                font(14.5 * s),
                c.soft,
            );
        }
        let seed_row = row(92., 31.);
        p.left(seed_row, "Сид матча", font(14. * s), c.soft);
        if p.button(
            ui,
            "pause-seed",
            box_at(
                seed_row.right() - 227. * s,
                seed_row.top(),
                227. * s,
                seed_row.height(),
            ),
            "copy",
            &seed,
            Kind::Normal,
        ) {
            ui.ctx().copy_text(seed);
            self.report("Сид скопирован", false);
        }
        p.line(row(141., 0.).min, row(141., 0.).max, c.rule);
        if !online {
            let at = row(162., 34.);
            p.left(at, "Скорость", bold(15. * s), c.text);
            let pos = Rect::from_min_max(pos2(at.left() + 137. * s, at.top()), at.max);
            if let Some(i) = p.segment(
                ui,
                "session-speed",
                pos,
                &["1×", "2×", "4×", "8×"],
                self.rate.ilog2() as usize,
            ) {
                self.request(Request::Speed { rate: 1 << i });
            }
        } else if may_vote {
            let at = row(158., 40.);
            let half = at.width() / 2. - 5. * s;
            if p.button(
                ui,
                "assistant",
                box_at(at.left(), at.top(), half, at.height()),
                "ai",
                "Нейросеть",
                Kind::Normal,
            ) {
                self.push(Page::Assistant)
            }
            let label = if voted {
                format!("Отозвать  {votes}/{count}  ·  {seconds} с")
            } else if votes > 0 {
                format!("За сдачу  {votes}/{count}  ·  {seconds} с")
            } else if count > 1 {
                "Голосовать за сдачу".into()
            } else {
                "Сдаться".into()
            };
            if p.button(
                ui,
                "surrender",
                box_at(at.right() - half, at.top(), half, at.height()),
                "flag",
                &label,
                if self.link.is_waiting() {
                    Kind::Disabled
                } else if votes > 0 {
                    Kind::Active
                } else {
                    Kind::Normal
                },
            ) {
                if voted {
                    self.local_input(Order::new(Op::Resign).toggle(false))
                } else {
                    self.sessions.confirm_surrender = true
                }
            }
        } else if p.button(ui, "assistant", row(158., 40.), "ai", "Нейросеть", Kind::Normal) {
            self.push(Page::Assistant)
        }
        if p.button(
            ui,
            "resume",
            row(216., 41.),
            "play",
            if self.sessions.resume || (online && !self.link.is_waiting()) {
                "Продолжить"
            } else {
                "Вернуться на поле"
            },
            Kind::Primary,
        ) {
            self.back()
        }
        if p.button(
            ui,
            "open-settings",
            row(266., 40.),
            "gear",
            "Настройки",
            Kind::Normal,
        ) {
            self.push(Page::Settings)
        }
        if replay {
            if p.button(
                ui,
                "review-from-start",
                row(316., 40.),
                "redo",
                "С начала",
                Kind::Normal,
            ) {
                self.request(Request::Again);
            }
        } else if p.button(
            ui,
            "pause-blueprints",
            row(316., 40.),
            "grid",
            "Пресеты",
            Kind::Normal,
        ) {
            self.push(Page::Presets)
        }
        let caption = match (online, self.quick_key_free()) {
            (true, true) => "Предложить сохранение  ·  F5",
            (true, false) => "Предложить сохранение",
            (false, true) => "Сохранить  ·  F5",
            (false, false) => "Сохранить",
        };
        if can_save
            && p.button(
                ui,
                "pause-save",
                row(366., 40.),
                "save",
                caption,
                if self.saves.writing || self.saves.pending.is_some() {
                    Kind::Disabled
                } else {
                    Kind::Normal
                },
            )
        {
            self.saves.name_open = true;
        }
        if p.button(
            ui,
            "pause-home",
            row(if can_save { 419. } else { 369. }, 40.),
            "home",
            if replay {
                "К повторам"
            } else {
                "Выйти из матча"
            },
            Kind::Quiet,
        ) {
            if replay {
                self.sessions.open_library = true;
                self.request(Request::Leave);
            } else {
                self.sessions.confirm_leave = true
            }
        }
    }

    pub(super) fn results_page(&mut self, ui: &mut Ui, p: &Pen) {
        let Some(v) = self.view.as_deref() else { return };
        let Some(
            result @ ResultView {
                winner,
                tick,
                stats,
                incomplete,
            },
        ) = &v.finished
        else {
            return;
        };
        let me = v.side;
        let data = stats.get(me).unwrap_or(&v.stats);
        let outcome = *winner;
        let mine = outcome == Some(me);
        let winner_text = outcome.map(|i| format!("Победитель — {}", report::player(self.room.as_ref(), i)));
        let online = self
            .room
            .as_ref()
            .is_some_and(|r| matches!(r.mode, Mode::Host | Mode::Join));
        let replay = self.is_replay();
        let seed = v.seed.clone();
        let (s, c) = (
            p.s.min(p.bounds.width() / 1320.).min(p.bounds.height() / 792.),
            p.c,
        );
        let x = menu::inset(p);
        let y = p.bounds.height() * 0.52 - 288. * s;
        let col = |top: f32, height: f32| box_at(x, y + top * s, 488. * s, height * s);
        let (heading, subtitle, color) = if *incomplete {
            if replay {
                (
                    "Конец записи",
                    "Запись закончилась до подтверждения результата.",
                    c.amber,
                )
            } else {
                (
                    "Матч завершён",
                    "Результат не подтверждён всеми участниками.",
                    c.amber,
                )
            }
        } else if mine {
            ("Победа", "Ваш центр остался последним на плато.", c.good)
        } else if outcome.is_none() {
            ("Ничья", "На поле не осталось действующих центров.", c.soft)
        } else {
            (
                "Поражение",
                winner_text.as_deref().unwrap_or("Командный центр уничтожен."),
                c.red,
            )
        };
        let tag = box_at(x, y, if replay { 128. } else { 213. } * s, 27. * s);
        p.label(
            tag,
            if replay {
                "Повтор"
            } else {
                "Полное уничтожение"
            },
            color,
        );
        p.headline(col(44., 80.), heading, 43. * s);
        let caption = col(126., 36.);
        if p.fitted_left(caption, subtitle.to_owned(), font(16.5 * s), c.soft) {
            p.hit(ui, "result-caption", caption, false)
                .on_hover_text(subtitle);
        }
        let available = report::available(result, me, v.participants);
        if available
            && p.button(
                ui,
                "result-sides",
                box_at(x + 283. * s, y - 5. * s, 205. * s, 37. * s),
                if self.sessions.show_report {
                    "user"
                } else {
                    "graph"
                },
                if self.sessions.show_report {
                    "Личные итоги"
                } else {
                    "Все игроки"
                },
                Kind::Normal,
            )
        {
            self.sessions.show_report = !self.sessions.show_report;
        }
        let card = col(189., 220.);
        if available && self.sessions.show_report {
            let board = box_at(
                card.left(),
                card.top(),
                (p.bounds.width() - 2. * x).min(1180. * s),
                card.height(),
            );
            let total = box_at(board.right() - 308. * s, y + 126. * s, 308. * s, 36. * s);
            p.right(
                total,
                format!("Время матча    {}", clock(*tick)),
                mono(16. * s),
                c.soft,
            );
            report::draw(ui, p, board, self.room.as_ref(), result, me);
        } else {
            p.card(card);
            let lines = [
                ("timer", "Время матча", clock(*tick)),
                ("box", "Доставлено деталей", number(data.gathered)),
                ("factory", "Собрано дронов", number(data.built)),
                (
                    "guard",
                    "Осталось в строю",
                    number(v.units.iter().filter(|u| u.body.hp > 0).count() as i64),
                ),
            ];
            for (i, (ic, text, score)) in lines.iter().enumerate() {
                let row = box_at(
                    card.left() + 22. * s,
                    card.top() + (10. + 50. * i as f32) * s,
                    card.width() - 44. * s,
                    50. * s,
                );
                if i != 0 {
                    p.line(row.left_top(), row.right_top(), c.rule)
                }
                p.icon(ic, row.left_center() + vec2(9. * s, 0.), 18. * s, c.accent);
                p.left(
                    Rect::from_min_max(row.min + vec2(32. * s, 0.), row.max),
                    *text,
                    font(15. * s),
                    c.text,
                );
                p.right(row, score, mono(16. * s), c.text);
            }
        }
        p.left(col(428., 37.), "Сид матча", font(14. * s), c.soft);
        let seed_width = (seed.len() as f32 * 9.7 + 49.) * s;
        if p.button(
            ui,
            "copy-result-seed",
            box_at(x + 107. * s, y + 428. * s, seed_width, 37. * s),
            "copy",
            &seed,
            Kind::Normal,
        ) {
            ui.ctx().copy_text(seed);
            self.report("Сид скопирован", false);
        }
        if online
            && p.button(
                ui,
                "result-network",
                box_at(x + 359. * s, y + 428. * s, 129. * s, 37. * s),
                "signal",
                if self.link.warned() {
                    "Разбор"
                } else {
                    "Связь"
                },
                if self.link.warned() {
                    Kind::Danger
                } else {
                    Kind::Normal
                },
            )
        {
            self.push(Page::MatchNetwork);
            return;
        }
        let a = col(494., 45.);
        let again = box_at(x, a.top(), 225. * s, a.height());
        let next = if self.sessions.rematch_closed {
            "Комната закрыта"
        } else if self.sessions.requested {
            "Ждём участников"
        } else if replay {
            "Смотреть снова"
        } else {
            "Реванш"
        };
        if p.button(
            ui,
            "rematch",
            again,
            "redo",
            next,
            if self.sessions.requested || self.sessions.rematch_closed {
                Kind::Disabled
            } else {
                Kind::Primary
            },
        ) {
            self.sessions.requested = self.request(Request::Again) && online
        }
        if p.button(
            ui,
            "main-after",
            box_at(x + 239. * s, a.top(), 225. * s, a.height()),
            "home",
            if replay {
                "К повторам"
            } else {
                "Главное меню"
            },
            Kind::Normal,
        ) {
            self.sessions.open_library = replay;
            self.request(Request::Leave);
        }
        if self.sessions.rematch_closed {
            p.left(
                col(555., 33.),
                "Чтобы посмотреть новую партию, запросите новое приглашение.",
                font(13. * s),
                c.soft,
            );
        } else if self.sessions.requested {
            p.left(
                col(555., 33.),
                "Новый матч начнётся после подтверждения готовности.",
                font(13. * s),
                c.soft,
            );
        } else if self.sessions.saved.is_some() && !replay {
            p.left(
                col(555., 33.),
                "Запись сохранена в разделе «Повторы».",
                font(13. * s),
                c.soft,
            );
        }
    }

    pub(super) fn records(&mut self, ui: &mut Ui, p: &Pen) {
        let (s, c) = (p.s, p.c);
        let frame = p.page(1130., 628.);
        p.left(
            box_at(frame.left(), frame.top(), frame.width(), 43. * s),
            "Повторы",
            display(28. * s),
            c.text,
        );
        let refresh = box_at(frame.right() - 156. * s, frame.top() + 5. * s, 156. * s, 34. * s);
        if p.button(ui, "refresh-library", refresh, "redo", "Обновить", Kind::Normal) {
            self.request(Request::Library);
        }
        if self.library.is_empty() {
            let center = frame.center();
            p.icon("clock", center - vec2(0., 75. * s), 61. * s, c.accent);
            p.text(
                center,
                Align2::CENTER_CENTER,
                "Пока нет записей",
                title(27. * s),
                c.text,
            );
            p.text(
                center + vec2(0., 44. * s),
                Align2::CENTER_CENTER,
                "Здесь появятся сыгранные матчи и тренировки.",
                font(16. * s),
                c.soft,
            );
            let area = Rect::from_center_size(center + vec2(0., 119. * s), vec2(210., 42.) * s);
            if p.button(ui, "first-game", area, "plus", "Создать матч", Kind::Primary) {
                self.connect.local = !self.online;
                self.push(Page::Create)
            }
            return;
        }
        let [a, b] = settings::cards(p, frame, 0.57);
        settings::heading(p, a, "clock", "Мои записи");
        let list = Rect::from_min_max(a.min + vec2(0., 48. * s), a.max);
        let h = 71. * s;
        self.sessions.index = self.sessions.index.min(self.library.len() - 1);
        p.scroll(ui, list, self.library.len() as f32 * h, &mut self.sessions.offset);
        let cut = p.clip(list);
        for (i, item) in self.library.iter().enumerate() {
            let area = box_at(
                list.left(),
                list.top() + i as f32 * h - self.sessions.offset,
                list.width() - 9. * s,
                h - 6. * s,
            );
            if !area.intersects(list) {
                continue;
            }
            let res = p.hit(ui, ("entry", item.key.as_str()), area.intersect(list), true);
            if res.clicked() {
                self.sessions.index = i
            }
            cut.list_row(area, i == self.sessions.index, res.hovered());
            let label = if !item.complete {
                "Не завершён"
            } else if item.winner == Some(item.side) {
                "Победа"
            } else if item.winner.is_none() {
                "Ничья"
            } else {
                "Поражение"
            };
            let tint = if !item.complete || item.winner.is_none() {
                c.soft
            } else if item.winner == Some(item.side) {
                c.good
            } else {
                c.red
            };
            let top = box_at(
                area.left() + 17. * s,
                area.top() + 6. * s,
                area.width() - 34. * s,
                25. * s,
            );
            cut.left(top, w22_delivery::date(item.started), bold(15. * s), c.text);
            cut.right(top, label, bold(13.5 * s), tint);
            let note = top.translate(vec2(0., 26. * s));
            cut.left(
                note,
                format!(
                    "{}  ·  Сторон {}  ·  Сид {}",
                    clock(item.ticks),
                    item.names.len(),
                    item.seed
                ),
                font(13. * s),
                c.soft,
            );
            cut.icon("chev", note.right_center() - vec2(6. * s, 0.), 15. * s, c.muted);
        }
        settings::heading(p, b, "flag", "Полное уничтожение");
        let item = &self.library[self.sessions.index];
        for (i, name) in item.names.iter().enumerate() {
            let r = box_at(b.left(), b.top() + (52. + 39. * i as f32) * s, b.width(), 38. * s);
            // The archive index knows the side, but the colour is in the recording.
            p.icon(SIDE_ICON[i], r.left_center() + vec2(8. * s, 0.), 16. * s, c.soft);
            let area = Rect::from_min_max(r.min + vec2(24. * s, 0.), r.max - vec2(66. * s, 0.));
            if p.fitted_left(area, name.clone(), bold(14. * s), c.text) {
                p.hit(ui, ("replay-name", i), area, false).on_hover_text(name);
            }
            if i == item.side {
                p.right(r, "Вы", bold(13. * s), c.accent);
            }
            if item.winner == Some(i) && item.complete {
                p.icon("trophy", r.right_center() - vec2(49. * s, 0.), 20. * s, c.amber)
            }
            p.line(r.left_bottom(), r.right_bottom(), c.rule);
        }
        let text = box_at(b.left(), b.top() + 230. * s, b.width(), 70. * s);
        p.paragraph(
            text,
            "В записи видны те же машины и разведанные участки, которые вы видели во время матча.",
            font(14.5 * s),
            c.soft,
        );
        let row = box_at(b.left(), b.bottom() - 139. * s, b.width(), 35. * s);
        let seed = item.seed.clone();
        let seats = item.names.len();
        let key = item.key.clone();
        p.left(row, "Сид матча", font(14. * s), c.soft);
        if p.button(
            ui,
            "copy-replay-seed",
            box_at(row.right() - 224. * s, row.top(), 224. * s, row.height()),
            "copy",
            &seed,
            Kind::Normal,
        ) {
            ui.ctx().copy_text(seed.clone());
            self.report("Сид скопирован", false);
        }
        if p.button(
            ui,
            "start-review",
            box_at(b.left(), b.bottom() - 84. * s, b.width(), 37. * s),
            "play",
            "Смотреть",
            Kind::Primary,
        ) {
            self.request(Request::Replay { key });
        }
        if p.button(
            ui,
            "start-new",
            box_at(b.left(), b.bottom() - 37. * s, b.width(), 37. * s),
            "redo",
            "Тренировка с этим сидом",
            Kind::Normal,
        ) {
            self.request(Request::Local {
                name: self.profile.name.clone(),
                seed,
                count: seats,
            });
        }
        p.left(
            box_at(frame.left(), frame.bottom() - 47. * s, frame.width(), 42. * s),
            "Повторы хранятся на этом компьютере.",
            font(14. * s),
            c.soft,
        );
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn groups() {
        assert_eq!(super::number(1_000_055), "1 000 055");
        assert_eq!(super::number(73), "73")
    }
}
