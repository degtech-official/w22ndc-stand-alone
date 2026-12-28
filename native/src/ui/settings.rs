use super::*;
use crate::{
    profile::{KEYS, LEVELS},
    scene::Renderer,
};
use egui::{Event, Sense};
use w22_protocol::catalog::STARTER;

pub(super) struct Draft {
    values: Profile,
    port: String,
    capture: Option<usize>,
    keys: f32,
    message: Option<String>,
    close_up: bool,
}
impl Draft {
    pub fn from(p: &Profile) -> Self {
        Self {
            values: p.clone(),
            port: p.port.to_string(),
            capture: None,
            keys: 0.,
            message: None,
            close_up: false,
        }
    }
    pub fn cancel_key(&mut self) -> bool {
        self.message = None;
        self.capture.take().is_some()
    }
    fn reset(&mut self, section: Page, auto: Quality) {
        let first = Profile::default();
        let data = &mut self.values;
        match section {
            Page::Settings => {
                data.invert = first.invert;
                data.scroll_speed = first.scroll_speed;
                data.control_click = first.control_click;
                data.edge = first.edge;
                data.keys.clear();
                self.capture = None;
                self.message = None;
            }
            Page::Graphics => {
                data.quality = auto;
                data.auto_quality = true;
                data.reduced = false;
                data.fps = first.fps;
                data.scale = 100;
                data.fullscreen = false;
            }
            Page::Sound => {
                data.music = first.music;
                data.volume = first.volume;
                data.muted = false;
                data.subtitles = true;
            }
            Page::Network => self.port = first.port.to_string(),
            _ => {}
        }
    }
    fn commit(&mut self, live: &mut Profile) -> std::result::Result<(), &'static str> {
        let mut next = self.values.clone();
        next.port = self
            .port
            .trim()
            .parse::<u16>()
            .ok()
            .filter(|n| *n > 0)
            .ok_or("Укажите порт от 1 до 65535")?;
        next.projects.clone_from(&live.projects);
        next.name.clone_from(&live.name);
        next.light = live.light;
        next.save().map_err(|_| "Не удалось сохранить настройки")?;
        *live = next;
        Ok(())
    }
}
impl Page {
    pub(super) fn preferences(self) -> bool {
        matches!(
            self,
            Self::Settings | Self::Graphics | Self::Updates | Self::Network | Self::Sound
        )
    }
}
pub(super) fn detect(adapter: &wgpu::Adapter) -> Quality {
    let card = adapter.get_info();
    let name = card.name.to_lowercase();
    let light = matches!(
        card.device_type,
        wgpu::DeviceType::Cpu | wgpu::DeviceType::VirtualGpu | wgpu::DeviceType::IntegratedGpu
    ) || ["gt 1030", "gt 710", "intel(r) hd"]
        .iter()
        .any(|v| name.contains(v));
    let fast = [
        "rtx 30", "rtx 40", "rtx 50", "rx 67", "rx 68", "rx 69", "rx 7", "rx 9", "apple m3", "apple m4",
        "apple m5", "apple m6",
    ]
    .iter()
    .any(|v| name.contains(v));
    Quality::level(if fast {
        2
    } else if light {
        0
    } else {
        1
    })
}

pub(super) fn cards(p: &Pen, frame: Rect, ratio: f32) -> [Rect; 2] {
    let s = p.s;
    let bounds = Rect::from_min_max(frame.min + vec2(0., 65. * s), frame.max - vec2(0., 64. * s));
    let split = bounds.left() + (bounds.width() - 16. * s) * ratio;
    let a = Rect::from_min_max(bounds.min, pos2(split, bounds.bottom()));
    let b = Rect::from_min_max(pos2(split + 16. * s, bounds.top()), bounds.max);
    p.card(a);
    p.card(b);
    [a, b].map(|r| r.shrink(23. * s))
}
pub(super) fn heading(p: &Pen, r: Rect, icon: &str, label: &str) {
    let s = p.s;
    let at = r.left_top() + vec2(10., 15.) * s;
    p.icon(icon, at, 19.5 * s, p.c.accent);
    p.text(
        at + vec2(19., 0.) * s,
        Align2::LEFT_CENTER,
        label,
        bold(18.5 * s),
        p.c.text,
    );
}
fn row(r: Rect, s: f32, y: f32, h: f32) -> Rect {
    box_at(r.left(), r.top() + s * y, r.width(), h * s)
}
fn adjust(p: &Pen, ui: &Ui, r: Rect, id: &str, label: &str, value: &mut u16, min: u16, max: u16, step: u16) {
    let (c, s) = (p.c, p.s);
    p.left(r, label, font(14. * s), c.text);
    p.right(r, format!("{value} %"), mono(13.5 * s), c.accent);
    let a = box_at(
        r.right() - r.width() * 0.49,
        r.center().y - 9. * s,
        r.width() * 0.49 - 65. * s,
        18. * s,
    );
    let response = ui
        .interact(a, egui::Id::unique(("slider", id)), Sense::click_and_drag())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if (response.dragged() || response.clicked())
        && let Some(pointer) = response.interact_pointer_pos()
    {
        let x = ((pointer.x - a.left()) / a.width()).clamp(0., 1.);
        *value = min + ((max - min) as f32 * x / step as f32).round() as u16 * step;
    }
    let fraction = (*value - min) as f32 / (max - min) as f32;
    p.bar(
        box_at(a.left(), a.center().y - 2.5 * s, a.width(), 5. * s),
        fraction,
        c.accent,
    );
    let thumb = if response.hovered() || response.dragged() {
        12.
    } else {
        9.
    };
    p.p.rect_filled(
        Rect::from_center_size(
            a.left_center() + vec2(a.width() * fraction, 0.),
            vec2(thumb, 17.) * s,
        ),
        2. * s,
        c.brand,
    );
}
fn keyboard(p: &Pen, ui: &Ui, frame: Rect, form: &mut Draft) {
    let (c, s) = (p.c, p.s);
    let [a, b] = cards(p, frame, 0.5);
    heading(p, a, "mouse", "Мышь и камера");
    let values = &mut form.values;
    let main = if cfg!(target_os = "macos") {
        "Cmd + 1–9"
    } else {
        "Ctrl + 1–9"
    };
    let rows = [
        ("Выделить объект или группу", "ЛКМ или рамка"),
        ("Изменить выделение", "Shift + ЛКМ"),
        ("Приказ по цели", "ПКМ"),
        ("Добавить точку маршрута", "Shift + ПКМ"),
        ("Сдвинуть камеру", "Средняя кнопка или стрелки"),
        ("Изменить масштаб", "Колесо или щипок"),
        ("Запомнить группу", main),
        ("Выбрать или найти группу", "1–9 или дважды 1–9"),
    ];
    let room = (a.height() / s - 202.) / rows.len() as f32;
    for (i, (k, v)) in rows.into_iter().enumerate() {
        let r = row(a, s, 43. + i as f32 * room, room);
        p.line(r.left_top(), r.right_top(), c.rule);
        p.left(r, k, font(14. * s), c.text);
        p.right(r, v, bold(13.2 * s), c.soft);
    }
    let end = a.height() / s;
    adjust(
        p,
        ui,
        row(a, s, end - 144., 33.),
        "motion",
        "Скорость камеры",
        &mut values.scroll_speed,
        40,
        200,
        5,
    );
    p.check(
        ui,
        "edge",
        row(a, s, end - 104., 30.),
        "Прокрутка у края экрана",
        &mut values.edge,
    );
    p.check(
        ui,
        "invert",
        row(a, s, end - 68., 30.),
        "Обратить направление масштабирования",
        &mut values.invert,
    );
    p.check(
        ui,
        "ctrl",
        row(a, s, end - 32., 30.),
        "Ctrl + щелчок для приказа",
        &mut values.control_click,
    );
    heading(p, b, "keyboard", "Быстрые команды");
    if let Some(i) = form.capture {
        let captured = ui.input(|s| {
            s.events.iter().find_map(|e| {
                if let Event::Key {
                    key,
                    physical_key,
                    pressed: true,
                    repeat: false,
                    modifiers,
                    ..
                } = e
                    && !modifiers.ctrl
                    && !modifiers.alt
                    && !modifiers.command
                {
                    Some(physical_key.unwrap_or(*key))
                } else {
                    None
                }
            })
        });
        if let Some(key) = captured {
            if key == Key::Escape {
                form.capture = None
            } else if !crate::profile::assignable(key) {
                form.message = Some("Занята системой. Нажмите букву, Tab, пробел или F1–F12.".to_owned())
            } else {
                match values.bind(KEYS[i].0, key.name()) {
                    Err(conflict) => {
                        form.message =
                            Some(format!("{} уже назначена для команды «{}»", key.name(), conflict))
                    }
                    Ok(()) => {
                        form.message = None;
                        form.capture = None
                    }
                }
            }
        }
    }
    let list = Rect::from_min_max(b.min + vec2(0., 39. * s), b.max - vec2(0., 62. * s));
    let height = 37. * s;
    p.scroll(ui, list, KEYS.len() as f32 * height, &mut form.keys);
    let pen = p.clip(list);
    for (i, (id, name, _)) in KEYS.iter().enumerate() {
        let r = box_at(
            list.left(),
            list.top() + height * i as f32 - form.keys,
            list.width() - 13. * s,
            height,
        );
        if !r.intersects(list) {
            continue;
        }
        let active = form.capture == Some(i);
        let hit = pen.hit(ui, ("bind", i), r, true);
        if hit.clicked() {
            form.capture = if active { None } else { Some(i) };
            form.message = None
        }
        pen.line(r.left_top(), r.right_top(), c.rule);
        pen.left(r, name, font(14. * s), if active { c.accent } else { c.text });
        let key = box_at(r.right() - 91. * s, r.top() + 6. * s, 91. * s, 25. * s);
        let ink = if active || hit.hovered() {
            c.accent
        } else {
            c.border
        };
        pen.p
            .rect(key, 5. * s, c.field, Stroke::new(s, ink), StrokeKind::Inside);
        pen.text(
            key.center(),
            Align2::CENTER_CENTER,
            if active { "…" } else { values.key(id) },
            mono(13. * s),
            c.accent,
        );
    }
    let help = row(b, s, end - 51., 51.);
    p.p.rect_filled(help, 7. * s, c.field);
    p.icon("info", help.left_center() + vec2(19. * s, 0.), 15. * s, c.accent);
    p.paragraph(
        Rect::from_min_max(help.min + vec2(37., 9.) * s, help.max - vec2(7., 0.) * s),
        form.message.as_deref().unwrap_or(if form.capture.is_some() {
            "Нажмите новую клавишу. Esc отменяет назначение."
        } else {
            "Выберите команду и нажмите новую клавишу. Колесо прокручивает список команд."
        }),
        font(13. * s),
        if form.message.is_some() { c.amber } else { c.soft },
    );
}

fn choices(p: &Pen, ui: &Ui, r: Rect, key: &str, label: &str, names: &[&str], i: usize) -> Option<usize> {
    p.left(r, label, font(14. * p.s), p.c.text);
    let list = Rect::from_min_max(
        pos2(r.left() + r.width() * 0.345, r.top() + 3. * p.s),
        r.max - vec2(0., 3. * p.s),
    );
    p.segment(ui, key, list, names, i)
}
fn graphics(client: &mut Client, p: &Pen, ui: &Ui, frame: Rect, form: &mut Draft) {
    let (c, s) = (p.c, p.s);
    let [a, b] = cards(p, frame, 0.54);
    heading(p, a, "sun", "Качество графики");
    let values = &mut form.values;
    let mut display = if values.auto_quality && client.view.is_some() {
        client.adaptive.plan(values.quality).quality
    } else {
        values.quality
    };
    let q = &mut display;
    let mode = if values.auto_quality {
        0
    } else {
        q.preset().map_or(5, |n| n as usize + 1)
    };
    if let Some(i) = p.segment(
        ui,
        "quality",
        row(a, s, 41., 35.),
        &["Авто", LEVELS[0], "Баланс", LEVELS[2]],
        mode,
    ) {
        values.auto_quality = i == 0;
        *q = if i == 0 {
            detect(&client.graphics.adapter)
        } else {
            Quality::level(i as u8 - 1)
        };
        values.quality = *q;
    }
    let h = ((a.height() / s - 167.) / 7.).min(45.);
    for (i, (key, label, settings, slot)) in [
        (
            "models",
            "Модели",
            ["Простые", "Средние", "Детальные"],
            &mut q.models,
        ),
        (
            "surface",
            "Текстуры",
            ["Низкие", "Средние", "Высокие"],
            &mut q.materials,
        ),
        (
            "light",
            "Освещение",
            ["Простое", "Обычное", "Полное"],
            &mut q.lights,
        ),
        (
            "shadow",
            "Тени",
            ["Простые", "Мягкие", "Детальные"],
            &mut q.shadows,
        ),
        ("fx", "Эффекты", ["Минимум", "Средние", "Полные"], &mut q.effects),
        (
            "far",
            "Переход к значкам",
            ["Раньше", "Обычно", "Позже"],
            &mut q.distance,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let r = row(a, s, 88. + i as f32 * h, h);
        if let Some(v) = choices(p, ui, r, key, label, &settings, *slot as usize) {
            *slot = v as u8;
            values.auto_quality = false;
        }
    }
    let end = a.height() / s;
    let mut res = q.scale as u16;
    adjust(
        p,
        ui,
        row(a, s, 88. + 6. * h, h),
        "resolution",
        "Разрешение поля",
        &mut res,
        50,
        100,
        5,
    );
    if res != q.scale as u16 {
        q.scale = res as u8;
        values.auto_quality = false
    }
    if !values.auto_quality {
        values.quality = *q
    }
    p.line(
        a.min + vec2(0., (end - 65.) * s),
        a.right_top() + vec2(0., (end - 65.) * s),
        c.rule,
    );
    p.check(
        ui,
        "gentle",
        row(a, s, end - 58., 27.),
        "Меньше движения и вспышек",
        &mut values.reduced,
    );
    p.left(
        row(a, s, end - 28., 27.),
        if values.auto_quality {
            "Авто подбирает нагрузку на процессор и видеокарту в бою."
        } else {
            "Сглаживает переходы и останавливает видео в меню."
        },
        font(12.5 * s),
        c.soft,
    );

    heading(p, b, "eye", "Предпросмотр");
    let preview = row(b, s, 42., end - 223.);
    p.p.rect(
        preview,
        6. * s,
        c.field,
        Stroke::new(s, c.border),
        StrokeKind::Inside,
    );
    let time = if values.reduced {
        0.
    } else {
        ui.input(|i| i.time) as f32
    };
    let borders = preview.shrink(2. * s);
    let scene = client.scene.get_or_insert_with(|| {
        Renderer::acquire(&mut client.preparing, &client.graphics, &client.assets, *q)
    });
    let physical = borders.size() * ui.ctx().pixels_per_point() * (q.scale as f32 / 100.);
    let wh = [
        physical.x.round().max(1.) as u32,
        physical.y.round().max(1.) as u32,
    ];
    let canvas = if form.close_up {
        let size = borders.size() * 1.46;
        Rect::from_center_size(borders.center(), size)
    } else {
        borders
    };
    if let Some(id) = scene.preview(STARTER, 1, *q, wh, 0.61 + time * 0.19, time) {
        if scene.preparing_preview() {
            p.text(
                borders.center(),
                Align2::CENTER_CENTER,
                "Подготовка сборки…",
                bold(15. * s),
                c.soft,
            );
        } else {
            p.p.with_clip_rect(borders)
                .image(id, canvas, box_at(0., 0., 1., 1.), egui::Color32::WHITE);
        }
    }
    let chip = box_at(
        preview.left() + 12. * s,
        preview.top() + 11. * s,
        110. * s,
        25. * s,
    );
    p.p.rect_filled(chip, 5. * s, c.panel);
    p.label(chip, "Сборщик M", c.accent);
    if p.button(
        ui,
        "zoom-test",
        box_at(
            preview.right() - 124. * s,
            preview.top() + 11. * s,
            111. * s,
            26. * s,
        ),
        "zoom",
        if form.close_up {
            "Целиком"
        } else {
            "Крупнее"
        },
        Kind::Normal,
    ) {
        form.close_up = !form.close_up
    }
    let fps = [30, 60, 90, 120, 144];
    let index = fps.iter().position(|f| *f == values.fps).unwrap_or(1);
    if let Some(n) = choices(
        p,
        ui,
        row(b, s, end - 168., 36.),
        "fps",
        "Кадры в секунду",
        &["30", "60", "90", "120", "144"],
        index,
    ) {
        values.fps = fps[n]
    }
    adjust(
        p,
        ui,
        row(b, s, end - 124., 34.),
        "scale",
        "Масштаб интерфейса",
        &mut values.scale,
        80,
        130,
        5,
    );
    p.check(
        ui,
        "fullscreen",
        row(b, s, end - 80., 27.),
        "На весь экран",
        &mut values.fullscreen,
    );
    let adapter = client.graphics.adapter.get_info();
    let note = if let Some(error) = scene.error() {
        error.into()
    } else if values.auto_quality {
        if client.view.is_some() {
            let plan = client.adaptive.plan(*q);
            let cpu = client.adaptive.cpu_ms;
            let info = if cpu <= 0. {
                String::new()
            } else if let Some(gpu) = client.adaptive.gpu_ms {
                format!(" · ЦП {cpu:.1} мс · ГП {gpu:.1} мс")
            } else {
                format!(" · ЦП {cpu:.1} мс")
            };
            format!("{} · Поле {} %{info}", plan.path.short(), plan.quality.scale)
        } else {
            format!(
                "{} · Авто · На старте {}",
                adapter.name, LEVELS[q.models as usize]
            )
        }
    } else {
        format!("{} · {:?}", adapter.name, adapter.backend)
    };
    p.clip(b).left(
        row(b, s, end - 38., 32.),
        &note,
        font(13. * s),
        if scene.error().is_some() { c.amber } else { c.soft },
    );
}

fn network(p: &Pen, ui: &mut Ui, frame: Rect, form: &mut Draft, online: bool) {
    let (c, s) = (p.c, p.s);
    let [a, b] = cards(p, frame, 0.51);
    heading(p, a, "signal", "Прямое подключение");
    p.left(
        row(a, s, 59., 31.),
        "Порт для новых комнат",
        bold(15. * s),
        c.text,
    );
    p.edit(
        ui,
        "port-default",
        row(a, s, 98., 42.),
        &mut form.port,
        "22022",
        mono(18. * s),
        5,
    );
    p.paragraph(row(a,s,158.,94.),"При создании комнаты сообщите друзьям свой IP-адрес и этот порт. Подключиться можно по локальной сети или через интернет, если ваш адрес и порт доступны снаружи.",font(14.5*s),c.soft);
    if p.button(
        ui,
        "default-port",
        box_at(a.left(), a.top() + 266. * s, 196. * s, 33. * s),
        "undo",
        "Вернуть порт 22022",
        Kind::Normal,
    ) {
        form.port = DEFAULT_PORT.to_string()
    }
    heading(p, b, "lock", "Проверка ядра");
    let status = if online {
        "Подпись проверена"
    } else {
        "Доступна тренировка"
    };
    let col = if online { c.good } else { c.amber };
    p.label(
        box_at(b.left(), b.top() + 57. * s, 212. * s, 32. * s),
        status,
        col,
    );
    p.left(
        row(b, s, 100., 39.),
        w22_protocol::VERSION,
        title(24. * s),
        c.text,
    );
    p.paragraph(row(b,s,158.,122.),if online{"Все участники матча используют совместимые правила. Игроки могут выбирать разные стили интерфейса и свои программы управления."}else{"Для игры по сети требуется официальное ядро с действительной подписью. В этой сборке можно тренироваться с компьютером."},font(15.*s),c.soft);
    p.paragraph(row(b,s,304.,92.),"Сетевой матч продолжается, пока кто-то из игроков смотрит настройки. Тренировку можно поставить на паузу.",font(14.*s),c.soft);
}
fn sound(p: &Pen, ui: &Ui, frame: Rect, form: &mut Draft) {
    let (c, s) = (p.c, p.s);
    let [a, b] = cards(p, frame, 0.5);
    heading(p, a, "sound", "Громкость");
    let v = &mut form.values;
    let (mut volume, mut music) = (v.volume as u16, v.music as u16);
    adjust(
        p,
        ui,
        row(a, s, 64., 50.),
        "sound",
        "Звуки игры",
        &mut volume,
        0,
        100,
        1,
    );
    adjust(
        p,
        ui,
        row(a, s, 132., 50.),
        "music",
        "Музыка",
        &mut music,
        0,
        100,
        1,
    );
    v.volume = volume as u8;
    v.music = music as u8;
    p.check(
        ui,
        "mute",
        row(a, s, 222., 36.),
        "Отключить звук игры",
        &mut v.muted,
    );
    heading(p, b, "wave", "События на поле");
    p.check(
        ui,
        "captions",
        row(b, s, 69., 36.),
        "Показывать короткие уведомления",
        &mut v.subtitles,
    );
    p.paragraph(row(b,s,127.,130.),"Сообщения о выпуске машин и нападении на базу появляются поверх поля. В журнале событий всегда остаются последние сообщения.",font(15.*s),c.soft);
}
impl Client {
    pub fn observe_fullscreen(&mut self, fullscreen: bool) {
        if self.profile.fullscreen != fullscreen {
            self.profile.fullscreen = fullscreen;
            if let Some(draft) = &mut self.prefs {
                draft.values.fullscreen = fullscreen;
            }
        }
    }

    pub(super) fn settings_page(&mut self, ui: &mut Ui, pen: &Pen) {
        let mut fit = pen.clip(pen.bounds);
        fit.s = fit
            .s
            .min(fit.bounds.width() / 1256.)
            .min(fit.bounds.height() / 792.);
        let p = &fit;
        let s = p.s;
        let frame = p.page(1180., 676.);
        let head = row(frame, s, 0., 45.);
        p.headline(head, "Настройки", 27. * s);
        let sections = [
            (Page::Settings, "keyboard", "Управление", 154.),
            (Page::Graphics, "sun", "Изображение", 168.),
            (Page::Updates, "redo", "Обновления", 157.),
            (Page::Network, "signal", "Сеть", 97.),
            (Page::Sound, "sound", "Звук", 97.),
        ];
        let mut x = frame.right() - (sections.iter().map(|t| t.3).sum::<f32>() + 32.) * s;
        let mut form = self.prefs.take().unwrap_or_else(|| Draft::from(&self.profile));
        for (page, icon, title, w) in sections {
            let active = self.page == page;
            let pos = box_at(x, head.top() + 5. * s, w * s, 35. * s);
            if p.button(
                ui,
                ("preferences", title),
                pos,
                icon,
                title,
                if active { Kind::Active } else { Kind::Quiet },
            ) && !self.updates.installing()
            {
                if self.page == Page::Updates && page != Page::Updates {
                    self.updates.leave()
                }
                self.page = page;
                form.cancel_key();
            }
            x += (w + 8.) * s;
        }
        let section = self.page;
        match section {
            Page::Settings => keyboard(p, ui, frame, &mut form),
            Page::Graphics => graphics(self, p, ui, frame, &mut form),
            Page::Sound => sound(p, ui, frame, &mut form),
            Page::Network => network(p, ui, frame, &mut form, self.online),
            Page::Updates => self.update_page(ui, p, frame),
            _ => return,
        }
        let bottom = frame.bottom() - 38. * s;
        if section != Page::Updates
            && p.button(
                ui,
                "reset-section",
                box_at(frame.left(), bottom, 228. * s, 36. * s),
                "undo",
                "Вернуть по умолчанию",
                Kind::Normal,
            )
        {
            form.reset(section, detect(&self.graphics.adapter));
        }
        if p.button(
            ui,
            "preferences-cancel",
            box_at(frame.right() - 367. * s, bottom, 144. * s, 36. * s),
            "back",
            if section == Page::Updates {
                "Позже"
            } else {
                "Отмена"
            },
            if self.updates.installing() {
                Kind::Disabled
            } else {
                Kind::Normal
            },
        ) {
            self.back();
            return;
        }
        if p.button(
            ui,
            "preferences-save",
            box_at(frame.right() - 211. * s, bottom, 211. * s, 36. * s),
            "ok",
            "Применить",
            if self.updates.installing() {
                Kind::Disabled
            } else if section == Page::Updates {
                Kind::Normal
            } else {
                Kind::Primary
            },
        ) {
            if self
                .ai
                .state
                .layout
                .buttons
                .iter()
                .filter_map(|b| b.key.as_ref())
                .any(|key| KEYS.iter().any(|(id, _, _)| form.values.key(id) == key))
            {
                self.report("Клавиша уже назначена личному приказу", true);
                self.prefs = Some(form);
                return;
            }
            match form.commit(&mut self.profile) {
                Ok(()) => {
                    self.connect.port = self.profile.port.to_string();
                    self.back();
                    self.report("Настройки сохранены", false);
                    return;
                }
                Err(reason) => {
                    self.page = Page::Network;
                    self.report(reason, true)
                }
            }
        }
        self.prefs = Some(form)
    }
}
