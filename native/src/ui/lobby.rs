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
                (25. + t * 0.78) as u8,
                (31. + t * 0.80) as u8,
                (34. + t * 0.79) as u8,
                255,
            ]);
        }
    }
    for b in map.rocks.into_iter().chain(map.shafts) {
        let pixel =
            |d: i64| (((d + EDGE) * (SIDE as i64 - 1)) / (EDGE * 2)).clamp(0, SIDE as i64 - 1) as usize;
        for y in pixel(b.at.y - b.d)..=pixel(b.at.y + b.d) {
            for x in pixel(b.at.x - b.w)..=pixel(b.at.x + b.w) {
                let i = (y * SIDE + x) * 4;
                rgba[i..i + 4].copy_from_slice(&[115, 128, 132, 255]);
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
    fn accept_invitation(&mut self, raw: &str) -> bool {
        let mut words = raw.split_whitespace();
        let Some(first) = words.next() else {
            return false;
        };
        let (address, code) = if Invitations::observer(first).is_some() {
            if words.next().is_some() {
                return false;
            }
            (None, first)
        } else {
            let Some(addr) = parse_address(first, &self.connect.port) else {
                return false;
            };
            (Some(addr), words.next().unwrap_or_default())
        };
        if words.next().is_some() || !code.is_empty() && Invitations::observer(code).is_none() {
            return false;
        }
        if let Some(addr) = address {
            self.connect.ip = addr.ip().to_string();
            self.connect.port = addr.port().to_string();
        }
        self.connect.invitation = code.to_owned();
        self.connect.issue = None;
        true
    }
    fn clipboard(&mut self) {
        if let Ok(mut clipboard) = arboard::Clipboard::new()
            && let Ok(raw) = clipboard.get_text()
            && self.accept_invitation(&raw)
        {
            return;
        }
        self.report("В буфере обмена нет адреса или приглашения", true)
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
            let invitation = self.connect.invitation.trim().to_owned();
            if invitation.is_empty() {
                Request::Join { name, address }
            } else if Invitations::observer(&invitation).is_some() {
                Request::JoinTeam {
                    name,
                    address,
                    invitation,
                }
            } else {
                self.connect.issue = Some("Проверьте код приглашения или оставьте поле пустым.");
                return;
            }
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
        let x = menu::inset(pen);
        let y = bounds.center().y - 245. * s;
        let width = (424. * s).min(bounds.width() * 0.39);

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
                "Вставьте приглашение или введите IP и порт."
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
            prompt(pos2(x1, card.top() + 82. * s), "Стороны");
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
            let top = |y: f32| card.top() + y * s;
            let field = |y: f32, w: f32| box_at(x1, top(y), w, 32. * s);
            prompt(pos2(x1, top(18.)), "IP-адрес");
            prompt(pos2(x1 + ipw + 12. * s, top(18.)), "Порт");
            let ip = pen.edit(
                ui,
                "peer",
                field(30., ipw),
                &mut self.connect.ip,
                "192.168.1.27",
                mono(14. * s),
                96,
            );
            let port = pen.edit(
                ui,
                "remote",
                box_at(x1 + ipw + 12. * s, top(30.), available - ipw - 12. * s, 32. * s),
                &mut self.connect.port,
                "22022",
                mono(14. * s),
                5,
            );
            prompt(pos2(x1, top(81.)), "Имя в матче");
            let name = pen.edit(
                ui,
                "guest",
                field(93., available),
                &mut self.connect.guest,
                "Как вас называть",
                bold(14. * s),
                24,
            );
            prompt(pos2(x1, top(144.)), "Код стороны");
            if pen.button(
                ui,
                "paste",
                box_at(x1 + available - 189. * s, top(130.), 189. * s, 24. * s),
                "copy",
                "Вставить приглашение",
                Kind::Quiet,
            ) {
                self.clipboard();
            }
            let code = pen.edit(
                ui,
                "invitation",
                field(158., available),
                &mut self.connect.invitation,
                "Без кода — новая сторона",
                mono(13. * s),
                34,
            );
            submit = (ip.lost_focus() || port.lost_focus() || name.lost_focus() || code.lost_focus())
                && ui.input(|i| i.key_pressed(Key::Enter));
            if ip.changed() || port.changed() || name.changed() || code.changed() {
                self.connect.issue = None;
            }
            if ip.changed() && (self.connect.ip.contains(':') || self.connect.ip.contains(' ')) {
                let raw = self.connect.ip.clone();
                if raw.contains(' ') || raw.parse::<std::net::SocketAddr>().is_ok() {
                    self.accept_invitation(&raw);
                }
            }
            let (role, tint) = match Invitations::observer(self.connect.invitation.trim()) {
                Some(true) => ("Наблюдатель  ·  Только обзор своей стороны", c.accent),
                Some(false) => ("Командующий  ·  Совместное управление", c.good),
                None if self.connect.invitation.trim().is_empty() => {
                    ("Командующий  ·  Новая сторона", c.soft)
                }
                None => ("Неполный код приглашения", c.amber),
            };
            pen.left(field(193., available), role, font(13. * s), tint);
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
            match self.core_diagnostic.as_deref() {
                _ if !self.core_ready => "Проверяем установленное ядро…",
                Some("MISSING") => "Нет файлов подписи. Для сети откройте игру из полного архива выпуска.",
                Some("ACCESS") => "Нет доступа к файлам ядра. Проверьте права на чтение приложения.",
                Some("SELF_TEST") => "Не совпал контрольный расчёт ядра. Код SELF_TEST.",
                Some("VERSION") => "Версии ядра и подписи различаются. Восстановите выпуск в «Обновлениях».",
                Some("PLATFORM") => "Ядро не подписано для этой платформы.",
                Some("CORE_NAME") => "Изменено имя файла ядра. Восстановите выпуск в «Обновлениях».",
                Some("INTEGRITY") => {
                    "Контрольная сумма ядра не совпала. Восстановите выпуск в «Обновлениях»."
                }
                Some("READ") => "Ошибка чтения установленного ядра. Проверьте файлы приложения.",
                _ => "Подпись ядра не подтверждена. Восстановите выпуск в «Обновлениях».",
            }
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
        let saved = room.continuation.as_ref();
        let continuing = saved.is_some();
        let (s, c) = (pen.s, pen.c);
        let b = pen.page(1130., 545.);
        let header = box_at(b.left(), b.top(), b.width(), 52. * s);
        let head = pen.text(
            header.left_center(),
            Align2::LEFT_CENTER,
            "Полное уничтожение",
            display(29. * s),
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
        let ready = room
            .members
            .iter()
            .filter(|v| (continuing || !v.observer) && v.ready)
            .count();
        let count = saved.map_or_else(
            || room.members.iter().filter(|v| !v.observer).count(),
            |save| save.required,
        );
        let role = if room.mode == Mode::Local {
            "Участники"
        } else if room.observer() {
            "Вы наблюдаете"
        } else {
            "Вы командуете"
        };
        pen.left(row(12., 32.), role, bold(18. * s), c.text);
        pen.right(
            row(12., 32.),
            format!(
                "Стороны  {} / {}     ·     Готовы  {ready} / {count}",
                room.sides(),
                room.capacity
            ),
            bold(14. * s),
            if ready == count { c.good } else { c.soft },
        );
        let mut members = room.members.iter().enumerate().collect::<Vec<_>>();
        members.sort_by_key(|(i, m)| (m.side, m.observer, *i));
        let total = saved
            .map_or(
                members.len() + room.capacity.saturating_sub(room.sides()),
                |save| save.required,
            )
            .min(w22_protocol::wire::MAX_SEATS);
        let columns = if total > 6 { 2 } else { 1 };
        let gap = 16. * s;
        let w = (width - gap * (columns - 1) as f32) / columns as f32;
        let pitch = if total <= 4 { 46. } else { 36. };
        let start = if total <= 4 { 65. } else { 52. };
        for n in 0..total {
            let area = box_at(
                left + (n / 6) as f32 * (w + gap),
                card.top() + (start + pitch * (n % 6) as f32) * s,
                w,
                (pitch - 3.) * s,
            );
            let Some(&(i, seat)) = members.get(n) else {
                let wait = saved.and_then(|save| save.missing.get(n - members.len()));
                pen.icon(
                    if wait.is_some() { "clock" } else { "plus" },
                    area.left_center() + vec2(13. * s, 0.),
                    13. * s,
                    c.muted,
                );
                pen.fitted_left(
                    Rect::from_min_max(area.left_top() + vec2(32. * s, 0.), area.max),
                    wait.map_or_else(|| "Свободная сторона".into(), |name| format!("Ждём  ·  {name}")),
                    font(13. * s),
                    c.muted,
                );
                continue;
            };
            let own = i == room.seat;
            if own {
                pen.p
                    .rect_filled(area.expand2(vec2(5. * s, 0.)), 6. * s, c.focused);
            }
            let spot = area.left_center() + vec2(12. * s, 0.);
            pen.side_mark(spot, 10. * s, seat.side, room.deployment.colors[seat.side]);
            let local = if own { "Вы  ·  " } else { "" };
            let name = box_at(
                area.left() + 32. * s,
                area.top(),
                w * if columns == 1 { 0.49 } else { 0.68 } - 36. * s,
                area.height(),
            );
            pen.fitted_left(
                name,
                format!("{local}{}", seat.name),
                bold(if columns == 1 { 15. } else { 13. } * s),
                c.text,
            );
            let role = if seat.observer {
                "Наблюдатель"
            } else if room.mode == Mode::Local && !own {
                "Автомат"
            } else {
                "Командующий"
            };
            let ping = if own {
                String::new()
            } else {
                seat.ms.map_or(String::new(), |ms| format!("{ms} мс"))
            };
            if columns == 1 {
                pen.left(
                    box_at(area.left() + w * 0.49, area.top(), w * 0.24, area.height()),
                    role,
                    font(13. * s),
                    c.soft,
                );
                pen.right(
                    box_at(area.left() + w * 0.71, area.top(), w * 0.105, area.height()),
                    &ping,
                    mono(12. * s),
                    c.muted,
                );
            }
            let (label, tint) = if seat.observer && !continuing {
                ("Зритель", c.accent)
            } else if seat.ready {
                ("Готов", c.good)
            } else {
                ("Ожидание", c.muted)
            };
            pen.right(area, label, bold(13. * s), tint);
            pen.hit(ui, ("row-member", i), area, false).on_hover_text(format!(
                "{}  ·  {role}  ·  {}  {ping}",
                seat.name,
                messages::side(room.deployment.colors[seat.side])
            ));
        }
        pen.line(row(277., 1.).left_center(), row(277., 1.).right_center(), c.rule);
        let status = if continuing {
            "Для продолжения каждый участник подтверждает готовность"
        } else if room.mode == Mode::Local {
            "Все атаки доступны с начала игры"
        } else if room.observer() {
            "Матч начнётся, когда командующие будут готовы"
        } else if room.checked {
            "Правила совпадают  ·  Старт проверен"
        } else {
            "Ожидаем вторую сторону"
        };
        pen.icon(
            "guard",
            row(286., 29.).left_center() + vec2(10. * s, 0.),
            18. * s,
            c.accent,
        );
        pen.text(
            row(286., 29.).left_center() + vec2(28. * s, 0.),
            Align2::LEFT_CENTER,
            status,
            bold(13.5 * s),
            c.text,
        );
        if let Some(keys) = room.invitations.as_ref() {
            let y = card.top() + 322. * s;
            pen.left(row(322., 34.), "Пригласить", bold(13.5 * s), c.soft);
            for (i, (label, code)) in [("Командующего", &keys.command), ("Наблюдателя", &keys.watch)]
                .into_iter()
                .enumerate()
            {
                if pen.button(
                    ui,
                    ("invite", i),
                    box_at(left + (142. + i as f32 * 235.) * s, y, 225. * s, 34. * s),
                    "copy",
                    label,
                    if !w22_protocol::wire::party_space(room.members.len(), room.sides()) {
                        Kind::Disabled
                    } else {
                        Kind::Normal
                    },
                ) {
                    let addr = room
                        .address
                        .or_else(|| parse_address(&self.connect.ip, &self.connect.port));
                    ui.ctx()
                        .copy_text(addr.map_or_else(|| code.clone(), |ip| format!("{ip} {code}")));
                    self.report(
                        if i == 0 {
                            "Скопировано приглашение командующего"
                        } else {
                            "Скопировано приглашение наблюдателя"
                        },
                        false,
                    );
                }
            }
        } else {
            pen.fitted_left(
                row(322., 34.),
                saved.map_or_else(
                    || format!("Ядро  {}", w22_protocol::VERSION),
                    |save| format!("{}  ·  {}", messages::clock(save.tick), save.title),
                ),
                mono(13. * s),
                c.muted,
            );
        }
        pen.text(
            map.min + vec2(21., 30.) * s,
            Align2::LEFT_CENTER,
            if continuing {
                "Сохранённые позиции"
            } else if room.observer() {
                "Плато"
            } else {
                "Выберите старт"
            },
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
        let square = centred(map.center().x, map.center().y - 1. * s, 258. * s);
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
        let slots = room.sides();
        let local = room.mode == Mode::Local;
        let mine = room.local;
        let edit = !continuing && !room.observer() && room.mode != Mode::Replay;
        for i in 0..TEAM.len() {
            let at = crate::scene::camera::mini(square, w22_protocol::terrain::Home::new(i).at);
            let owner = room.deployment.corners[..slots].iter().position(|&n| n == i);
            let enabled = edit && owner != Some(mine);
            let hit = pen
                .hit(ui, ("spawn", i), centred(at.x, at.y, 44. * s), enabled)
                .on_hover_text(match owner {
                    Some(n) if n == mine => "Ваш старт",
                    _ if !edit => "Места участников уже определены",
                    Some(_) if local => "Поменяться местами с соперником",
                    Some(_) => "Обменяться углами. Все заново подтвердят готовность",
                    None => "Начать в этом углу",
                });
            if let Some(n) = owner {
                pen.side_mark(at, 16. * s, n, room.deployment.colors[n]);
            } else {
                pen.p.circle(at, 16. * s, STEEL, (1.4 * s, SILVER));
                pen.p.circle_filled(at, 3. * s, SILVER);
            }
            if owner == Some(mine) {
                pen.p.circle_stroke(at, 20. * s, (2. * s, WHITE));
            } else if enabled && hit.hovered() {
                pen.p.circle_stroke(at, 17. * s, (1.5 * s, WHITE));
            }
            if enabled && hit.clicked() {
                self.request(Request::Placement {
                    color: false,
                    value: i,
                });
            }
        }
        let y = map.bottom() - 31. * s;
        pen.text(
            pos2(square.left(), y),
            Align2::LEFT_CENTER,
            "Цвет стороны",
            bold(13. * s),
            c.soft,
        );
        for (i, &tint) in TEAM.iter().enumerate() {
            let at = pos2(square.right() - (13. + (3 - i) as f32 * 37.) * s, y);
            let selected = room.deployment.colors[mine] == i;
            let enabled = edit && !selected;
            let hit = pen
                .hit(ui, ("color", i), centred(at.x, at.y, 32. * s), enabled)
                .on_hover_text(
                    if edit && !local && !selected && room.deployment.colors[..slots].contains(&i) {
                        "Обменяться цветами. Все заново подтвердят готовность"
                    } else {
                        messages::side(i)
                    },
                );
            pen.p.circle_filled(
                at,
                10. * s,
                if enabled || selected {
                    tint
                } else {
                    tint.gamma_multiply(0.28)
                },
            );
            if selected || enabled && hit.hovered() {
                pen.p.circle_stroke(at, 14. * s, (s * 1.6, c.text));
            }
            if enabled && hit.clicked() {
                self.request(Request::Placement {
                    color: true,
                    value: i,
                });
            }
        }
        let editable = !continuing && room.mode != Mode::Join;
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
            "Побеждает сторона с последним уцелевшим центром.",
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
        let own = room.members[room.seat].ready;
        let btn = box_at(b.right() - 193. * s, bottom + 7. * s, 193. * s, 45. * s);
        if room.observer() && !continuing {
            pen.right(btn, "Наблюдение", bold(16. * s), c.accent);
        } else if room.mode == Mode::Local || room.mode == Mode::Host && own {
            let can = room.can_start && (continuing || room.seed == self.connect.seed);
            if pen.button(
                ui,
                "start",
                btn,
                "play",
                if continuing {
                    "Продолжить"
                } else {
                    "Начать игру"
                },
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
