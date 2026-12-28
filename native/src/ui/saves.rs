//! Player-facing save library. Metadata is the only part of the save the
//! desktop can read. A network vote never interrupts the simulation.
use super::*;
use messages::clock;

#[derive(Default)]
pub(super) struct Saves {
    pub items: Vec<SaveInfo>,
    pub skipped: usize,
    pub pending: Option<SaveVote>,
    pub writing: bool,
    pub collection: Vec<(Id, bool)>,
    pub title: String,
    pub last: Option<SaveInfo>,
    pub name_open: bool,
    selected: usize,
    offset: f32,
    join: bool,
    area: Option<Rect>,
}

impl Saves {
    pub fn hit(&self, p: egui::Pos2) -> bool {
        self.area.is_some_and(|r| r.contains(p))
    }
    pub fn clear(&mut self) {
        self.pending = None;
        self.last = None;
        self.writing = false;
        self.area = None;
        self.collection.clear();
        self.name_open = false;
        self.title.clear();
    }
    pub fn replace(&mut self, items: Vec<SaveInfo>, skipped: usize) {
        let key = self.items.get(self.selected).map(|i| i.key.as_str());
        self.selected = items
            .iter()
            .position(|v| Some(v.key.as_str()) == key)
            .unwrap_or(0);
        self.items = items;
        self.skipped = skipped;
    }
}

impl Client {
    pub(super) fn quick_key_free(&self) -> bool {
        crate::profile::KEYS
            .iter()
            .all(|(name, _, _)| self.profile.key(name) != "F5")
            && !self
                .ai
                .state
                .layout
                .buttons
                .iter()
                .any(|b| b.key.as_deref() == Some("F5"))
    }
    pub(super) fn save_now(&mut self, title: String) {
        if self.read_only()
            || self
                .view
                .as_ref()
                .is_none_or(|v| v.finished.is_some() || v.eliminated)
        {
            return;
        }
        if self.saves.writing || self.saves.pending.is_some() {
            self.report(messages::why("SAVE_BUSY"), false);
            return;
        }
        let title = title.trim().to_owned();
        if !title.is_empty() && !w22_protocol::orders::clean(&title, 48) {
            self.report(messages::why("SAVE_TITLE"), true);
            return;
        }
        if self.request(Request::SaveGame { title }) {
            self.saves.writing = true;
            self.saves.name_open = false;
            self.saves.title.clear();
        }
    }

    pub(super) fn name_save(&mut self, ui: &mut Ui, p: &Pen, online: bool) {
        let s = p.s;
        let c = p.c;
        let panel = p.page(512., 277.);
        p.card(panel);
        let b = panel.shrink(27. * s);
        let row = |y: f32, h: f32| box_at(b.left(), b.top() + y * s, b.width(), h * s);
        settings::heading(
            p,
            b,
            "save",
            if online {
                "Предложить сохранение"
            } else {
                "Сохранить тренировку"
            },
        );
        let hint = self
            .view
            .as_ref()
            .map_or_else(String::new, |v| format!("Матч  ·  {}", clock(v.tick)));
        let name = p.edit(
            ui,
            "slot-name",
            row(47., 41.),
            &mut self.saves.title,
            &hint,
            font(16. * s),
            48,
        );
        let message = if online {
            "Игра продолжится, пока участники отвечают. Для сохранения нужно согласие каждого."
        } else {
            "Создаётся отдельная запись. Если оставить поле пустым, в названии будет время матча."
        };
        p.paragraph(row(105., 57.), message, font(14. * s), c.soft);
        let btn = row(181., 41.);
        if p.button(
            ui,
            "cancel-save",
            box_at(btn.left(), btn.top(), 148. * s, btn.height()),
            "",
            "Отмена",
            Kind::Quiet,
        ) {
            self.saves.name_open = false;
        }
        if p.button(
            ui,
            "store-save",
            box_at(btn.right() - 236. * s, btn.top(), 236. * s, btn.height()),
            "save",
            if online {
                "Предложить"
            } else {
                "Сохранить"
            },
            Kind::Primary,
        ) || name.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
        {
            self.save_now(self.saves.title.clone());
        }
    }
    pub(super) fn save_prompt(&mut self, ui: &mut Ui, p: &Pen) {
        self.saves.area = None;
        let Some(vote) = self.saves.pending.as_ref() else {
            return;
        };
        if self.view.as_ref().is_none_or(|v| v.finished.is_some()) {
            return;
        }
        let s = p.s;
        let c = p.c;
        let h = if vote.voted { 91. } else { 145. };
        let screen = p.bounds;
        let rect = box_at(screen.right() - 394. * s, screen.top() + 91. * s, 374. * s, h * s);
        self.saves.area = Some(rect);
        let mut answer = None;
        egui::Area::new(egui::Id::unique("network-save-vote"))
            .order(egui::Order::Foreground)
            .fixed_pos(rect.min)
            .movable(false)
            .show(ui.ctx(), |ui| {
                ui.set_min_size(rect.size());
                let mut p = p.clip(rect);
                p.p = ui.painter().clone();
                p.card(rect);
                let row = |y: f32, h: f32| {
                    box_at(
                        rect.left() + 15. * s,
                        rect.top() + y * s,
                        rect.width() - 30. * s,
                        h * s,
                    )
                };
                p.left(
                    row(8., 22.),
                    if vote.voted {
                        "Ждём подтверждения"
                    } else {
                        "Сохранить матч?"
                    },
                    bold(15. * s),
                    c.text,
                );
                p.right(
                    row(8., 22.),
                    format!("{} / {}  ·  {} с", vote.approved, vote.total, vote.seconds),
                    mono(13. * s),
                    c.accent,
                );
                p.fitted_left(row(33., 21.), vote.title.clone(), bold(14. * s), c.text);
                p.fitted_left(
                    row(55., 22.),
                    format!("{}  ·  {}", vote.proposer, clock(vote.tick)),
                    font(13. * s),
                    c.soft,
                );
                if vote.voted {
                    return;
                }
                let bounds = row(89., 38.);
                for (i, (caption, style)) in [("Отклонить", Kind::Normal), ("Подтвердить", Kind::Primary)]
                    .into_iter()
                    .enumerate()
                {
                    let w = (bounds.width() - 10. * s) * 0.5;
                    let btn = box_at(
                        bounds.left() + i as f32 * (w + 10. * s),
                        bounds.top(),
                        w,
                        bounds.height(),
                    );
                    if p.button(ui, ("save-vote", &vote.id, i), btn, "", caption, style) {
                        answer = Some(i == 1);
                    }
                }
            });
        if let Some(yes) = answer {
            self.request(Request::SaveVote {
                id: vote.id.clone(),
                yes,
            });
        }
    }

    pub(super) fn load_page(&mut self, ui: &mut Ui, p: &Pen) {
        let (s, c) = (p.s, p.c);
        let frame = p.page(1130., 624.);
        let header = box_at(frame.left(), frame.top(), frame.width(), 43. * s);
        p.left(header, "Сохранения", display(28. * s), c.text);
        let refresh = box_at(header.right() - 158. * s, frame.top() + 5. * s, 158. * s, 34. * s);
        if p.button(ui, "refresh-positions", refresh, "redo", "Обновить", Kind::Normal) {
            self.request(Request::Saves);
        }
        if self.saves.skipped > 0 {
            let warning = Rect::from_min_max(
                pos2(header.center().x, header.top()),
                pos2(refresh.left() - 16. * s, header.bottom()),
            );
            p.right(
                warning,
                format!("Повреждённых записей  {}", self.saves.skipped),
                font(13. * s),
                c.amber,
            );
        }
        if self.saves.items.is_empty() {
            let at = frame.center();
            p.icon("save", at - vec2(0., 84. * s), 60. * s, c.accent);
            p.text(
                at,
                Align2::CENTER_CENTER,
                "Нет сохранённых матчей",
                title(24. * s),
                c.text,
            );
            p.text(
                at + vec2(0., 39. * s),
                Align2::CENTER_CENTER,
                if self.quick_key_free() {
                    "В игре нажмите F5 или выберите «Сохранить» в меню паузы."
                } else {
                    "В игре выберите «Сохранить» в меню паузы."
                },
                font(16. * s),
                c.soft,
            );
            p.text(
                at + vec2(0., 68. * s),
                Align2::CENTER_CENTER,
                "В сетевой игре нужно согласие всех участников.",
                font(14. * s),
                c.soft,
            );
            if p.button(
                ui,
                "save-first",
                Rect::from_center_size(at + vec2(0., 133. * s), vec2(228., 41.) * s),
                "plus",
                "Создать матч",
                Kind::Primary,
            ) {
                self.connect.local = !self.online;
                self.push(Page::Create);
            }
            return;
        }
        let [a, b] = settings::cards(p, frame, 0.535);
        settings::heading(p, a, "save", "Мои матчи");
        p.right(
            box_at(a.left(), a.top(), a.width(), 30. * s),
            self.saves.items.len().to_string(),
            mono(15. * s),
            c.muted,
        );
        let list = Rect::from_min_max(a.min + vec2(0., 46. * s), a.max);
        let line = 73. * s;
        p.scroll(
            ui,
            list,
            self.saves.items.len() as f32 * line,
            &mut self.saves.offset,
        );
        let cut = p.clip(list);
        for (i, item) in self.saves.items.iter().enumerate() {
            let r = box_at(
                list.left(),
                list.top() + line * i as f32 - self.saves.offset,
                list.width() - 9. * s,
                line - 5. * s,
            );
            if !r.intersects(list) {
                continue;
            }
            let hit = p.hit(
                ui,
                ("saved-match", item.key.as_str()),
                r.intersect(list),
                !self.connect.busy,
            );
            if hit.clicked() {
                self.saves.selected = i;
                self.saves.join = item.observer;
            }
            cut.list_row(r, i == self.saves.selected, hit.hovered());
            let top = box_at(r.left() + 15. * s, r.top() + 7. * s, r.width() - 30. * s, 25. * s);
            let label = if item.online {
                "По сети"
            } else if item.automatic {
                "Авто"
            } else {
                "Тренировка"
            };
            let clip = Rect::from_min_max(top.min, top.max - vec2(110. * s, 0.));
            if cut.fitted_left(clip, item.title.clone(), bold(15. * s), c.text) {
                hit.on_hover_text(&item.title);
            }
            cut.right(
                top,
                label,
                font(13. * s),
                if item.online { c.accent } else { c.soft },
            );
            let lower = top.translate(vec2(0., 26. * s));
            cut.left(lower, w22_delivery::date(item.saved), font(13. * s), c.soft);
            cut.right(lower, clock(item.tick), mono(13. * s), c.text);
        }
        let chosen = &self.saves.items[self.saves.selected];
        let row = |y: f32, h: f32| box_at(b.left(), b.top() + y * s, b.width(), h * s);
        let online = chosen.online;
        settings::heading(
            p,
            b,
            if online { "signal" } else { "flag" },
            if online {
                "Сетевой матч"
            } else {
                "Тренировка"
            },
        );
        p.right(
            row(0., 30.),
            format!("Ядро  {}", chosen.core),
            mono(13. * s),
            c.soft,
        );
        p.left(
            row(39., 28.),
            format!("Сид  {}", chosen.seed),
            mono(14. * s),
            c.soft,
        );
        p.right(row(39., 28.), clock(chosen.tick), mono(15. * s), c.accent);
        for (i, name) in chosen.names.iter().enumerate() {
            let r = row(76. + 29. * i as f32, 27.);
            p.icon(SIDE_ICON[i], r.left_center() + vec2(9. * s, 0.), 15. * s, c.soft);
            p.fitted_left(
                Rect::from_min_max(r.min + vec2(25. * s, 0.), r.max - vec2(117. * s, 0.)),
                name.clone(),
                font(14.5 * s),
                c.text,
            );
            if i == chosen.side {
                p.right(
                    r,
                    if chosen.observer {
                        "Наблюдаете"
                    } else {
                        "Ваша сторона"
                    },
                    bold(13. * s),
                    c.accent,
                );
            }
        }
        p.line(row(203., 1.).left_center(), row(203., 1.).right_center(), c.rule);
        let mut allowed = chosen.core == w22_protocol::VERSION && self.core_ready && !self.connect.busy;
        let mut port = None;
        let mut address = None;
        let mut action = "Продолжить тренировку";
        if online {
            if chosen.observer {
                self.saves.join = true;
            }
            if chosen.observer {
                p.left(
                    row(218., 35.),
                    "Наблюдение с прежней стороны",
                    bold(15. * s),
                    c.text,
                );
            } else if let Some(tab) = p.segment(
                ui,
                "restore-mode",
                row(217., 36.),
                &["Создать комнату", "Подключиться"],
                usize::from(self.saves.join),
            ) {
                self.saves.join = tab == 1;
            }
            let target = row(287., 36.);
            if self.saves.join {
                let w = target.width() * 0.68;
                p.left(row(259., 25.), "IP-адрес", font(13. * s), c.soft);
                p.edit(
                    ui,
                    "restore-ip",
                    box_at(target.left(), target.top(), w, target.height()),
                    &mut self.connect.ip,
                    "192.168.1.27",
                    mono(14. * s),
                    96,
                );
                address = parse_address(&self.connect.ip, &self.connect.port);
                allowed &= address.is_some();
                action = "Подключиться";
            } else {
                port = self.connect.port.parse::<u16>().ok().filter(|n| *n != 0);
                allowed &= port.is_some();
                action = "Создать комнату";
            }
            let left = if self.saves.join {
                target.left() + target.width() * 0.68 + 12. * s
            } else {
                target.left()
            };
            p.left(
                box_at(left, target.top() - 28. * s, target.right() - left, 25. * s),
                "Порт",
                font(13. * s),
                c.soft,
            );
            p.edit(
                ui,
                "restore-port",
                Rect::from_min_max(pos2(left, target.top()), target.max),
                &mut self.connect.port,
                "22022",
                mono(14. * s),
                5,
            );
            p.paragraph(
                row(337., 55.),
                format!(
                    "Участников  {}. Каждый открывает свою копию этого сохранения и подтверждает готовность.",
                    chosen.participants
                ),
                font(14. * s),
                c.soft,
            );
            allowed &= self.online;
        } else {
            p.left(
                row(222., 31.),
                "Возврат к моменту сохранения",
                bold(16. * s),
                c.text,
            );
            p.paragraph(row(268.,85.),"Партия откроется на паузе. Приказы, заказы цеха и планы соперника сохранятся. Вы сможете осмотреть поле перед продолжением.",font(15.*s),c.soft);
        }
        let bottom = box_at(frame.left(), frame.bottom() - 41. * s, frame.width(), 41. * s);
        let status = if chosen.core != w22_protocol::VERSION {
            "Для этого сохранения требуется прежняя версия ядра."
        } else if online && !self.online {
            "Для продолжения по сети требуется официальное ядро."
        } else if online {
            "Места, роли и цвета сохранятся."
        } else {
            "Три автосохранения. Каждые 5 минут и при выходе после 30 секунд игры."
        };
        p.fitted_left(
            Rect::from_min_max(bottom.min, bottom.max - vec2(301. * s, 0.)),
            status.to_owned(),
            font(13.5 * s),
            c.soft,
        );
        let start = box_at(bottom.right() - 274. * s, bottom.top(), 274. * s, bottom.height());
        if p.button(
            ui,
            "load-save",
            start,
            "play",
            if self.connect.busy {
                "Подготовка…"
            } else {
                action
            },
            if allowed { Kind::Primary } else { Kind::Disabled },
        ) {
            let key = chosen.key.clone();
            self.connect.busy = self.request(Request::Restore { key, port, address });
        }
    }
}
