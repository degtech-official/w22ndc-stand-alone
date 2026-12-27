use super::*;
use settings::{cards, heading};
use w22_delivery::{Action, Job, Offer, Report, run};
use w22_protocol::release::platform;

struct Running {
    job: Job,
    action: Action,
    since: Instant,
    base: u64,
}
#[derive(Default)]
pub(super) struct Updates {
    opened: bool,
    running: Option<Running>,
    known: Option<Box<Offer>>,
    message: Option<(String, bool)>,
}
fn size(bytes: u64) -> String {
    let mb = bytes as f64 / 1048576.;
    if mb >= 100. {
        format!("{mb:.0} МБ")
    } else {
        format!("{mb:.1} МБ")
    }
}
impl Updates {
    fn begin(&mut self, action: Action) {
        if self.running.is_some() {
            return;
        }
        self.message = None;
        let base = if matches!(action, Action::Download) {
            self.known.as_ref().map_or(0, |p| p.done)
        } else {
            0
        };
        match run(action.clone()) {
            Ok(job) => {
                self.running = Some(Running {
                    job,
                    action,
                    since: Instant::now(),
                    base,
                })
            }
            Err(_) => self.message = Some(("Не удалось запустить проверку.".into(), true)),
        }
    }
    #[cfg(all(test, debug_assertions))]
    pub(super) fn settled(&self) -> bool {
        self.opened && self.running.is_none()
    }
    pub(super) fn installing(&self) -> bool {
        self.running
            .as_ref()
            .is_some_and(|r| matches!(r.action, Action::Install))
    }
    pub(super) fn leave(&mut self) {
        if let Some(task) = &self.running
            && matches!(task.action, Action::Download | Action::Check | Action::Import(_))
        {
            task.job.cancel()
        }
    }
    pub(super) fn poll(&mut self) -> bool {
        while let Some(task) = &self.running {
            let report = match task.job.inbox.try_recv() {
                Ok(m) => m,
                Err(std::sync::mpsc::TryRecvError::Empty) => return false,
                Err(_) => Report::Failed("Проверка прервана.".into()),
            };
            match report {
                Report::Progress(n) => {
                    if matches!(task.action, Action::Download)
                        && let Some(p) = &mut self.known
                    {
                        p.done = n
                    }
                    continue;
                }
                Report::Inspected => self.message = Some(("Подпись и файлы ядра проверены.".into(), false)),
                Report::Offer(offer) => {
                    self.known = Some(offer);
                    self.message = None;
                }
                Report::Empty => self.known = None,
                Report::Failed(s) => self.message = Some((s, true)),
                Report::Prepared => {
                    self.running = None;
                    return true;
                }
            }
            self.running = None;
        }
        false
    }
}
impl Client {
    pub(super) fn update_page(&mut self, ui: &mut Ui, p: &Pen, frame: Rect) {
        let s = p.s;
        let c = p.c;
        let [a, b] = cards(p, frame, 0.428);
        let row = |r: Rect, y: f32, h: f32| box_at(r.left(), r.top() + y * s, r.width(), h * s);
        let locked = self.room.is_some() || self.view.is_some() || self.connect.busy;
        let updates = &mut self.updates;
        if !updates.opened {
            updates.opened = true;
            updates.begin(Action::Cached);
        }
        let busy = updates.running.is_some();
        let kind = |k| if busy || locked { Kind::Disabled } else { k };
        let on_disk = updates.known.as_ref().is_some_and(|p| p.local);
        let stamp = updates
            .known
            .as_ref()
            .map(|p| w22_delivery::date(p.checked))
            .unwrap_or_else(|| "Ещё не проверяли".to_owned());
        heading(p, a, "lock", "Ядро игры");
        p.headline(row(a, 54., 65.), w22_protocol::VERSION, 32. * s);
        p.label(
            box_at(a.left(), a.top() + 131. * s, 196. * s, 30. * s),
            if self.online {
                "Подпись проверена"
            } else {
                "Нужна проверка ядра"
            },
            if self.online { c.good } else { c.amber },
        );
        let os = match platform() {
            "win32-x64" => "Windows  ·  x64",
            "darwin-x64" => "macOS  ·  Intel",
            "darwin-arm64" => "macOS  ·  Apple Silicon",
            _ => "—",
        };
        let last = if on_disk {
            "Локальный пакет"
        } else {
            "Выпуски на GitHub"
        };
        for (i, (k, v)) in [
            ("Клиент", w22_protocol::CLIENT_VERSION),
            ("Платформа", os),
            ("Источник", last),
            ("Последняя проверка", stamp.as_str()),
        ]
        .into_iter()
        .enumerate()
        {
            let r = row(a, 178. + i as f32 * 39., 39.);
            p.line(r.left_top(), r.right_top(), c.rule);
            p.left(r, k, font(14. * s), c.soft);
            p.right(r, v, bold(13.5 * s), c.text);
        }
        let end = b.height() / s;
        let info = row(a, end - 96., 96.);
        p.p.rect_filled(info, 6. * s, c.field);
        p.icon("info", info.left_center() + vec2(23. * s, 0.), 17. * s, c.accent);
        p.paragraph(Rect::from_min_max(info.min+vec2(46.,18.)*s,info.max-vec2(13.,6.)*s),
            "Личные кнопки, пресеты и повторы хранятся отдельно. После обновления они останутся на компьютере.",font(13.7*s),c.soft);
        if p.button(
            ui,
            "verify-installed",
            box_at(frame.left(), frame.bottom() - 38. * s, 238. * s, 36. * s),
            "lock",
            "Проверить файлы ядра",
            kind(Kind::Normal),
        ) {
            updates.begin(Action::Inspect)
        }
        let mut next = None;
        if locked {
            heading(p, b, "lock", "Обновление между матчами");
            p.paragraph(row(b,70.,106.),"Выйдите в главное меню, чтобы проверить выпуск или установить игру из файла. До конца партии все участники используют текущую версию.",font(16.*s),c.soft);
            return;
        }
        let current = updates.known.as_ref();
        if let Some(offer) = current {
            let pack = &offer.package;
            let newer = pack.fresh();
            let text = if offer.ready {
                "Пакет проверен"
            } else if newer {
                "Доступен выпуск"
            } else {
                "Версия в каталоге"
            };
            heading(p, b, "redo", &format!("{text}  {}", pack.edition));
            let header = row(b, 50., 31.);
            p.left(header, "Изменения", bold(15. * s), c.text);
            p.right(header, "degtech-official", font(13. * s), c.soft);
            p.paragraph(row(b, 86., 95.), &pack.note, font(14. * s), c.soft);
            let block = row(b, 185., 69.);
            let half = block.width() * 0.5;
            for (i, (prompt, amount)) in [
                ("Пакет", pack.bytes),
                (
                    "Свободное место",
                    pack.expanded + 64 * 1024 * 1024 + pack.bytes - offer.done,
                ),
            ]
            .into_iter()
            .enumerate()
            {
                let r = box_at(
                    block.left() + half * i as f32,
                    block.top(),
                    half - 6. * s,
                    block.height(),
                );
                p.p.rect_filled(r, 5. * s, c.field);
                p.left(
                    row(r, 7., 24.).shrink2(vec2(14. * s, 0.)),
                    prompt,
                    font(13. * s),
                    c.soft,
                );
                p.left(
                    row(r, 30., 31.).shrink2(vec2(14. * s, 0.)),
                    size(amount),
                    bold(18. * s),
                    c.text,
                );
            }
            let transfer = updates
                .running
                .as_ref()
                .filter(|task| matches!(task.action, Action::Download));
            let bar = row(b, 277., 5.);
            p.bar(
                bar,
                offer.done as f32 / pack.bytes as f32,
                if offer.ready { c.good } else { c.accent },
            );
            let status = if let Some(download) = transfer {
                let speed = (offer.done.saturating_sub(download.base) as f32
                    / download.since.elapsed().as_secs_f32().max(0.3)) as u64;
                format!(
                    "{} из {}   ·   {}/с   ·   Осталось {}",
                    size(offer.done),
                    size(pack.bytes),
                    size(speed),
                    size(pack.bytes - offer.done)
                )
            } else if offer.ready {
                "Подписи и содержимое пакета проверены.".to_owned()
            } else if !newer {
                "Установленная версия совпадает с версией на дату проверки.".to_owned()
            } else if offer.done > 0 {
                format!("Сохранено {}. Продолжите, когда будет удобно.", size(offer.done))
            } else {
                "Скачивание начнётся только после нажатия кнопки.".to_owned()
            };
            p.left(row(b, 292., 30.), status, font(13.7 * s), c.soft);
            let main = box_at(b.left(), b.top() + 336. * s, 289. * s, 39. * s);
            if let Some(task) = transfer {
                if p.button(ui, "cancel-update", main, "x", "Отмена", Kind::Normal) {
                    task.job.cancel()
                }
            } else if offer.ready {
                if p.button(
                    ui,
                    "install-release",
                    main,
                    "redo",
                    "Установить и перезапустить",
                    kind(Kind::Primary),
                ) {
                    next = Some(Action::Install)
                }
            } else if newer || !self.online {
                let title = if offer.done > 0 {
                    "Продолжить"
                } else if newer {
                    "Скачать"
                } else {
                    "Скачать заново"
                };
                if p.button(ui, "download-release", main, "down", title, kind(Kind::Primary)) {
                    next = Some(Action::Download)
                }
            }
        } else {
            p.icon("redo", b.left_top() + vec2(21., 52.) * s, 41. * s, c.accent);
            p.left(row(b, 107., 56.), "Проверить обновления", title(27. * s), c.text);
            p.paragraph(row(b,179.,91.),"Игра обращается к каталогу только по вашей команде. Сначала вы увидите версию, изменения и размер пакета.",font(15.7*s),c.soft);
        }
        let button = if current.is_none() {
            box_at(b.left(), b.top() + 286. * s, 277. * s, 40. * s)
        } else {
            box_at(b.right() - 243. * s, b.top() + 336. * s, 243. * s, 39. * s)
        };
        if p.button(
            ui,
            "query",
            button,
            "redo",
            "Проверить обновления",
            kind(if current.is_none() {
                Kind::Primary
            } else {
                Kind::Normal
            }),
        ) {
            next = Some(Action::Check)
        }
        let msg = row(b, end - 113., 57.);
        if let Some(task) = &updates.running {
            let text = match task.action {
                Action::Cached => "Проверка сохранённого каталога…",
                Action::Check => "Проверка подписей выпуска…",
                Action::Inspect => "Проверка файлов ядра…",
                Action::Import(_) => "Проверка локального пакета…",
                Action::Download => "Загрузка пакета…",
                Action::Install => "Подготовка новой версии и контрольный запуск…",
            };
            p.left(msg, text, bold(14. * s), c.accent);
        } else if let Some((text, error)) = &updates.message {
            p.paragraph(
                msg.translate(vec2(0., 8. * s)),
                text,
                font(14. * s),
                if *error { c.amber } else { c.good },
            );
        }
        let bottom = row(b, end - 44., 44.);
        p.line(bottom.left_top(), bottom.right_top(), c.rule);
        p.left(bottom, "Официальный пакет на диске", font(14. * s), c.soft);
        if p.button(
            ui,
            "choose-file",
            box_at(
                bottom.right() - 196. * s,
                bottom.top() + 7. * s,
                196. * s,
                35. * s,
            ),
            "box",
            "Выбрать файл",
            kind(Kind::Normal),
        ) && let Some(path) = rfd::FileDialog::new()
            .set_title("Архив W22NDC рядом с catalog.json")
            .add_filter("W22NDC", &["zip"])
            .pick_file()
        {
            next = Some(Action::Import(path))
        }
        if let Some(action) = next {
            updates.begin(action)
        }
    }
}
