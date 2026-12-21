use super::*;
use egui::{Color32 as C, Pos2, TextureOptions};
use rand_core::{OsRng, RngCore};
use w22_protocol::{
    math::EDGE,
    orders::clean,
    terrain::{Map, SIDE},
};

pub(super) fn suggested_name(profile: &str) -> String {
    if profile == "Север" {
        // Fresh installations share the same training name. This visible
        // suggestion belongs to the guest only, never to the saved profile.
        format!("Север-{:04}", OsRng.next_u32() % 10000)
    } else {
        profile.to_owned()
    }
}

pub(super) fn board(ctx: &Context, seed: u64) -> TextureHandle {
    let map = Map::new(seed);
    let at = |x: usize, y: usize| map.heights[y.min(SIDE - 1) * SIDE + x.min(SIDE - 1)] as f32;
    let mut rgba = Vec::with_capacity(SIDE * SIDE * 4);
    for y in 0..SIDE {
        for x in 0..SIDE {
            let z = at(x, y);
            let edge =
                (at(x + 1, y) + at(x, y + 1) - at(x.saturating_sub(1), y) - at(x, y.saturating_sub(1)))
                    .clamp(-4000., 4000.);
            let contour = if x % 32 == 0 || y % 32 == 0 { 14. } else { 0. };
            let t = (z / 115. + edge / 87. + contour).clamp(-8., 118.);
            rgba.extend([
                (11. + t * 0.52) as u8,
                (37. + t * 0.85) as u8,
                (68. + t) as u8,
                255,
            ]);
        }
    }
    for b in map.rocks {
        let pixel =
            |d: i64| (((d + EDGE) * (SIDE as i64 - 1)) / (EDGE * 2)).clamp(0, SIDE as i64 - 1) as usize;
        for y in pixel(b.at.y - b.d)..=pixel(b.at.y + b.d) {
            for x in pixel(b.at.x - b.w)..=pixel(b.at.x + b.w) {
                let i = (y * SIDE + x) * 4;
                rgba[i..i + 4].copy_from_slice(&[50, 100, 147, 255]);
            }
        }
    }
    ctx.load_texture(
        "Горизонт",
        egui::ColorImage::from_rgba_unmultiplied([SIDE, SIDE], &rgba),
        TextureOptions::LINEAR,
    )
}

impl Client {
    fn clipboard(&mut self) {
        if let Ok(mut clipboard) = arboard::Clipboard::new()
            && let Ok(raw) = clipboard.get_text()
            && let Some(addr) = parse_address(&raw, &self.connect.port)
        {
            self.connect.issue = None;
            self.connect.ip = addr.ip().to_string();
            self.connect.port = addr.port().to_string();
            return;
        }
        self.report("В буфере обмена нет IP-адреса", true)
    }
    fn enter(&mut self, open: bool) {
        if self.connect.busy {
            return;
        }
        self.connect.issue = None;
        let name = if open {
            self.profile.name.clone()
        } else {
            let name = self.connect.guest.trim().to_owned();
            if !clean(&name, 24) {
                self.connect.issue = Some("Введите имя в матче. Можно использовать до 24 символов.");
                return;
            }
            name
        };
        let seed = self.connect.seed.trim().to_owned();
        if open && seed_number(&seed).is_err() {
            self.report(messages::why("SEED"), true);
            return;
        }
        let request = if !open {
            let Some(address) = parse_address(&self.connect.ip, &self.connect.port) else {
                self.report("Проверьте IP-адрес и порт", true);
                return;
            };
            Request::Join { name, address }
        } else if self.connect.local {
            Request::Local {
                name,
                seed,
                count: self.connect.seats,
            }
        } else {
            let Some(port) = self.connect.port.parse::<u16>().ok().filter(|n| *n != 0) else {
                self.report(messages::why("PORT"), true);
                return;
            };
            self.profile.port = port;
            self.save();
            Request::Host {
                name,
                seed,
                capacity: self.connect.seats,
                port,
            }
        };
        self.connect.busy = self.request(request)
    }
    pub(super) fn connect_page(&mut self, ui: &mut Ui, pen: &Pen) {
        let create = self.page == Page::Create;
        let (s, c) = (pen.s, pen.c);
        let bounds = pen.bounds;
        let x = bounds.width() * 0.122;
        let y = bounds.center().y - 245. * s;
        let width = (424. * s).min(bounds.width() * 0.39);
        let anchor = pos2(bounds.width() * 0.685, bounds.center().y + 8. * s);
        let diameter = (bounds.width() * 0.52).min(bounds.height() * 0.95);
        self.film(pen, anchor, diameter, true);
        let frame = |a: f32, b: f32, w: f32, h: f32| box_at(x + a * s, y + b * s, w * s, h * s);
        pen.heading(
            frame(0., 0., 440., 72.),
            if create {
                "Создать матч"
            } else {
                "Подключиться"
            },
            if create && self.connect.local {
                "ТРЕНИРОВКА"
            } else {
                "СЕТЕВАЯ ИГРА"
            },
        );
        pen.text(
            pos2(x, y + 87. * s),
            Align2::LEFT_CENTER,
            if create {
                "Полное уничтожение  ·  Плато 768 × 768 м"
            } else {
                "Введите адрес участника, который создал матч."
            },
            font(15. * s),
            c.soft,
        );
        let card = box_at(x, y + 122. * s, width, if create { 277. * s } else { 293. * s });
        pen.card(card);
        let x1 = card.left() + 19. * s;
        let available = width - 38. * s;
        let prompt = |at: Pos2, name: &str| {
            pen.text(at, Align2::LEFT_CENTER, name, bold(13. * s), c.soft);
        };
        let row = |b: f32| box_at(x1, card.top() + b * s, available, 39. * s);
        let submit;
        if create {
            if let Some(choice) = pen.segment(
                ui,
                "match-type",
                row(16.),
                &["По сети", "С компьютером"],
                self.connect.local as usize,
            ) {
                self.connect.local = choice == 1
            }
            prompt(pos2(x1, card.top() + 82. * s), "Участники");
            let count = Rect::from_min_max(
                pos2(card.right() - 196. * s, card.top() + 65. * s),
                pos2(card.right() - 18. * s, card.top() + 100. * s),
            );
            if let Some(n) = pen.segment(ui, "capacity", count, &["2", "3", "4"], self.connect.seats - 2) {
                self.connect.seats = n + 2
            }
            prompt(pos2(x1, card.top() + 122. * s), "Сид матча");
            let seed = box_at(x1, card.top() + 138. * s, available - 45. * s, 39. * s);
            let edit = pen.edit(
                ui,
                "seed",
                seed,
                &mut self.connect.seed,
                "482731",
                mono(15. * s),
                20,
            );
            submit = edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if pen.button(
                ui,
                "random",
                centred(seed.right_center().x + 25. * s, seed.center().y, 37. * s),
                "dice",
                "",
                Kind::Normal,
            ) {
                self.connect.seed = OsRng.next_u64().to_string()
            }
            if self.connect.local {
                pen.left(
                    row(180.),
                    format!("Другие стороны ведёт компьютер  ·  {}", self.connect.seats - 1),
                    font(13. * s),
                    c.muted,
                );
            } else {
                prompt(pos2(x1, card.top() + 201. * s), "Порт");
                pen.edit(
                    ui,
                    "port-local",
                    box_at(card.right() - 135. * s, card.top() + 185. * s, 116. * s, 32. * s),
                    &mut self.connect.port,
                    "22022",
                    mono(15. * s),
                    5,
                );
            }
        } else {
            let ipw = available * 0.69;
            prompt(pos2(x1, card.top() + 30. * s), "IP-адрес");
            prompt(pos2(x1 + ipw + 12. * s, card.top() + 30. * s), "Порт");
            let ip = pen.edit(
                ui,
                "peer",
                box_at(x1, card.top() + 44. * s, ipw, 39. * s),
                &mut self.connect.ip,
                "192.168.1.27",
                mono(15. * s),
                69,
            );
            let port = pen.edit(
                ui,
                "remote",
                box_at(
                    x1 + ipw + 12. * s,
                    card.top() + 44. * s,
                    available - ipw - 12. * s,
                    39. * s,
                ),
                &mut self.connect.port,
                "22022",
                mono(15. * s),
                5,
            );
            prompt(pos2(x1, card.top() + 105. * s), "Имя в матче");
            let name = pen.edit(
                ui,
                "guest",
                box_at(x1, card.top() + 120. * s, available, 37. * s),
                &mut self.connect.guest,
                "Как вас называть",
                bold(15. * s),
                24,
            );
            submit = (ip.lost_focus() || port.lost_focus() || name.lost_focus())
                && ui.input(|i| i.key_pressed(Key::Enter));
            if ip.changed() || port.changed() || name.changed() {
                self.connect.issue = None
            }
            if ip.changed()
                && self.connect.ip.contains(':')
                && let Ok(full) = self.connect.ip.trim().parse::<std::net::SocketAddr>()
            {
                self.connect.ip = full.ip().to_string();
                self.connect.port = full.port().to_string()
            }
            if pen.button(
                ui,
                "paste",
                box_at(x1, card.top() + 172. * s, 173. * s, 32. * s),
                "copy",
                "Вставить адрес",
                Kind::Normal,
            ) {
                self.clipboard()
            }
            pen.line(
                pos2(x1, card.top() + 219. * s),
                pos2(x1 + available, card.top() + 219. * s),
                c.rule,
            );
        }
        let allowed = self.online || create && self.connect.local;
        let button = box_at(x1, card.bottom() - 55. * s, available * 0.55, 38. * s);
        let label = if self.connect.busy {
            "Подключение…"
        } else if create {
            "Создать"
        } else {
            "Подключиться"
        };
        let k = if !allowed || self.connect.busy {
            Kind::Disabled
        } else {
            Kind::Primary
        };
        if (pen.button(
            ui,
            "connect",
            button,
            if create { "plus" } else { "join" },
            label,
            k,
        ) || submit)
            && allowed
        {
            self.enter(create)
        }
        if pen.button(
            ui,
            "cancel-connect",
            box_at(
                button.right() + 9. * s,
                button.top(),
                available * 0.45 - 9. * s,
                button.height(),
            ),
            "",
            "Отмена",
            Kind::Normal,
        ) {
            self.back()
        }
        let hint = if !create && let Some(message) = self.connect.issue {
            message
        } else if !allowed {
            "Для сетевой игры требуется проверенный официальный выпуск."
        } else if create && self.connect.local {
            "Для тренировки подключение к интернету не требуется."
        } else if create {
            "Адрес для друзей можно скопировать в комнате."
        } else {
            "Для игры через интернет IP-адрес и порт должны быть доступны извне."
        };
        let warning = !allowed || (!create && self.connect.issue.is_some());
        pen.icon(
            "info",
            pos2(x + 10. * s, card.bottom() + 35. * s),
            16. * s,
            if warning { c.amber } else { c.accent },
        );
        pen.paragraph(
            box_at(x + 28. * s, card.bottom() + 26. * s, width - 30. * s, 43. * s),
            hint,
            font(13. * s),
            if warning { c.amber } else { c.soft },
        );
        if !create || !self.connect.local {
            let at = card.bottom() + 71. * s;
            pen.text(
                pos2(x, at + 16. * s),
                Align2::LEFT_CENTER,
                format!("Ядро  {}", w22_protocol::VERSION),
                mono(13. * s),
                c.soft,
            );
            if pen.button(
                ui,
                "room-updates",
                box_at(card.right() - 172. * s, at, 172. * s, 32. * s),
                "redo",
                "Обновления",
                if self.connect.busy {
                    Kind::Disabled
                } else {
                    Kind::Normal
                },
            ) {
                self.push(Page::Updates)
            }
        }
    }

    pub(super) fn lobby(&mut self, ui: &mut Ui, pen: &Pen) {
        let Some(room) = self.room.clone() else { return };
        let (s, c) = (pen.s, pen.c);
        let b = pen.page(1130., 545.);
        let header = box_at(b.left(), b.top(), b.width(), 52. * s);
        let head = pen.text(
            header.left_center(),
            Align2::LEFT_CENTER,
            "Полное уничтожение",
            title(33. * s),
            c.text,
        );
        pen.label(
            box_at(
                head.right() + 22. * s,
                header.center().y - 12. * s,
                49. * s,
                24. * s,
            ),
            "FFA",
            c.accent,
        );
        if let Some(addr) = room.address {
            if pen.button(
                ui,
                "my-ip",
                box_at(
                    header.right() - 264. * s,
                    header.top() + 6. * s,
                    262. * s,
                    35. * s,
                ),
                "copy",
                &addr.to_string(),
                Kind::Normal,
            ) {
                ui.ctx().copy_text(addr.to_string());
                self.report("Адрес скопирован", false)
            }
        } else if room.mode == Mode::Local {
            pen.right(header, "Тренировка", bold(15. * s), c.accent);
        } else {
            pen.right(
                header,
                format!("Код комнаты  {}", room.code),
                mono(14. * s),
                c.accent,
            );
        }
        let card = box_at(b.left(), b.top() + 72. * s, b.width() * 0.574, 374. * s);
        let map = Rect::from_min_max(
            pos2(card.right() + 16. * s, card.top()),
            pos2(b.right(), card.bottom()),
        );
        pen.card(card);
        pen.card(map);
        let left = card.left() + 21. * s;
        let width = card.width() - 42. * s;
        let row = |y: f32, h: f32| box_at(left, card.top() + y * s, width, h * s);
        pen.left(row(15., 32.), "Участники", bold(18. * s), c.text);
        let ready = room.members.iter().filter(|v| v.ready).count();
        let badge = box_at(left + width - 120. * s, card.top() + 18. * s, 120. * s, 25. * s);
        pen.label(
            badge,
            &format!("{ready} из {} готовы", room.members.len()),
            if ready == room.members.len() {
                c.good
            } else {
                c.accent
            },
        );
        pen.left(row(56., 28.), "Игрок", bold(12. * s), c.muted);
        pen.text(
            pos2(left + width * 0.7, row(56., 28.).center().y),
            Align2::CENTER_CENTER,
            "Задержка",
            bold(12. * s),
            c.muted,
        );
        pen.right(row(56., 28.), "Статус", bold(12. * s), c.muted);
        for i in 0..4 {
            let area = row(91. + 45. * i as f32, 40.);
            if i >= room.capacity {
                continue;
            }
            let Some(seat) = room.members.get(i) else {
                pen.icon("people", area.left_center() + vec2(16. * s, 0.), 17. * s, c.muted);
                pen.text(
                    area.left_center() + vec2(38. * s, 0.),
                    Align2::LEFT_CENTER,
                    "Свободное место",
                    font(14. * s),
                    c.muted,
                );
                continue;
            };
            let own = seat.side == room.local;
            if own {
                pen.p
                    .rect_filled(area.expand2(vec2(8. * s, 0.)), 8. * s, c.focused);
            }
            let color = TEAM[seat.side];
            let spot = area.left_center() + vec2(13. * s, 0.);
            pen.p
                .circle(spot, 11. * s, color.gamma_multiply(0.13), Stroke::new(s, color));
            pen.icon(["plus", "x", "box", "flag"][seat.side], spot, 12. * s, color);
            let name = if own {
                format!("{}  ·  Вы", seat.name)
            } else {
                seat.name.clone()
            };
            pen.left(
                box_at(left + 35. * s, area.top(), width * 0.56, area.height()),
                name,
                bold(15. * s),
                c.text,
            );
            let ping = if own {
                "—".to_string()
            } else {
                seat.ms.map_or("—".into(), |ms| format!("{ms} мс"))
            };
            pen.text(
                pos2(left + width * 0.7, area.center().y),
                Align2::CENTER_CENTER,
                ping,
                font(13. * s),
                c.soft,
            );
            pen.right(
                area,
                if seat.ready {
                    "Готов"
                } else {
                    "Ожидание"
                },
                bold(13. * s),
                if seat.ready { c.good } else { c.muted },
            );
            if seat.ready {
                pen.icon("ok", area.right_center() - vec2(54. * s, 0.), 14. * s, c.good)
            }
        }
        let status = if room.mode == Mode::Local {
            "Тренировка с компьютером"
        } else if room.checked {
            "Правила совпадают · Старт проверен"
        } else {
            "Ожидаем подключения"
        };
        pen.line(row(288., 1.).left_center(), row(288., 1.).right_center(), c.rule);
        pen.icon(
            "guard",
            row(304., 36.).left_center() + vec2(11. * s, 0.),
            22. * s,
            c.accent,
        );
        pen.text(
            row(308., 20.).left_center() + vec2(33. * s, 0.),
            Align2::LEFT_CENTER,
            status,
            bold(14. * s),
            c.text,
        );
        let extra = if room.mode == Mode::Local {
            "Все атаки доступны с начала игры".into()
        } else {
            format!(
                "Код комнаты  {}    ·    Ядро  {}",
                room.code,
                w22_protocol::VERSION
            )
        };
        pen.text(
            row(330., 18.).left_center() + vec2(33. * s, 0.),
            Align2::LEFT_CENTER,
            extra,
            font(12. * s),
            c.soft,
        );
        pen.text(
            map.min + vec2(21., 30.) * s,
            Align2::LEFT_CENTER,
            "Плато",
            bold(17. * s),
            c.text,
        );
        pen.text(
            map.right_top() + vec2(-21., 30.) * s,
            Align2::RIGHT_CENTER,
            "768 × 768 м",
            mono(13. * s),
            c.soft,
        );
        let square = centred(map.center().x, map.center().y + 19. * s, 300. * s);
        if self
            .connect
            .map
            .as_ref()
            .is_none_or(|(seed, _)| seed != &room.seed)
        {
            self.connect.map = Some((
                room.seed.clone(),
                board(ui.ctx(), seed_number(&room.seed).unwrap_or(0)),
            ));
        }
        if let Some((_, texture)) = &self.connect.map {
            pen.p
                .image(texture.id(), square, box_at(0., 0., 1., 1.), C::WHITE);
            pen.p
                .rect_stroke(square, 4. * s, Stroke::new(1., c.border), StrokeKind::Outside);
        }
        let editable = room.mode != Mode::Join;
        let bottom = b.top() + 471. * s;
        pen.text(
            pos2(left - 19. * s, bottom),
            Align2::LEFT_CENTER,
            "Сид матча",
            bold(12. * s),
            c.soft,
        );
        let seed = box_at(b.left(), bottom + 12. * s, 234. * s, 40. * s);
        if editable {
            let edit = pen.edit(
                ui,
                "match-seed",
                seed,
                &mut self.connect.seed,
                "0",
                mono(15. * s),
                20,
            );
            let generate = pen.button(
                ui,
                "roll",
                centred(seed.right() + 26. * s, seed.center().y, 38. * s),
                "dice",
                "",
                Kind::Normal,
            );
            if generate {
                self.connect.seed = OsRng.next_u64().to_string()
            }
            if generate || (edit.lost_focus() && room.seed != self.connect.seed) {
                self.request(Request::Edit {
                    seed: self.connect.seed.clone(),
                    capacity: room.capacity,
                });
            }
        } else {
            pen.left(seed, &room.seed, mono(16. * s), c.text);
        }
        let goal = pos2(seed.right() + 69. * s, bottom + 17. * s);
        pen.text(
            goal,
            Align2::LEFT_CENTER,
            "Побеждает владелец последнего уцелевшего центра.",
            bold(13.5 * s),
            c.text,
        );
        pen.text(
            goal + vec2(0., 23. * s),
            Align2::LEFT_CENTER,
            "Матч идёт без ограничения времени.",
            font(13. * s),
            c.muted,
        );
        let own = room.members[room.local].ready;
        let btn = box_at(b.right() - 193. * s, bottom + 7. * s, 193. * s, 45. * s);
        if room.mode == Mode::Local || room.mode == Mode::Host && own {
            let can = room.can_start && room.seed == self.connect.seed;
            if pen.button(
                ui,
                "start",
                btn,
                "play",
                "Начать игру",
                if can { Kind::Primary } else { Kind::Disabled },
            ) {
                self.request(Request::Start);
            }
            if room.mode == Mode::Host
                && pen.button(
                    ui,
                    "cancel-ready",
                    box_at(btn.left() - 120. * s, btn.center().y - 17. * s, 110. * s, 34. * s),
                    "",
                    "Не готов",
                    Kind::Quiet,
                )
            {
                self.request(Request::Ready { yes: false });
            }
        } else if pen.button(
            ui,
            "ready",
            btn,
            "ok",
            if own { "Не готов" } else { "Я готов" },
            if own { Kind::Active } else { Kind::Primary },
        ) {
            self.request(Request::Ready { yes: !own });
        }
    }

    pub(super) fn player_name(&mut self, ui: &mut Ui, pen: &Pen) {
        let (s, c) = (pen.s, pen.c);
        let panel = pen.page(455., 230.);
        pen.card(panel);
        let x = panel.left() + 26. * s;
        pen.text(
            pos2(x, panel.top() + 41. * s),
            Align2::LEFT_CENTER,
            "Имя игрока",
            title(24. * s),
            c.text,
        );
        let field = panel.shrink(27. * s);
        let edit = pen.edit(
            ui,
            "profile-name",
            box_at(x, panel.center().y - 26. * s, field.width(), 45. * s),
            &mut self.connect.name,
            "Как вас называть",
            bold(17. * s),
            24,
        );
        let valid = clean(self.connect.name.trim(), 24);
        let save = pen.button(
            ui,
            "name-save",
            box_at(x, panel.bottom() - 69. * s, 207. * s, 41. * s),
            "ok",
            "Сохранить",
            if valid { Kind::Primary } else { Kind::Disabled },
        );
        if valid && (save || edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))) {
            self.profile.name = self.connect.name.trim().to_owned();
            self.connect.guest = lobby::suggested_name(&self.profile.name);
            self.save();
            self.back()
        }
        if pen.button(
            ui,
            "name-cancel",
            box_at(
                field.right() - 169. * s,
                panel.bottom() - 69. * s,
                169. * s,
                41. * s,
            ),
            "",
            "Отмена",
            Kind::Normal,
        ) {
            self.back()
        }
    }
}
