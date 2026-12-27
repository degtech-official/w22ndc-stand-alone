//! This log belongs to the viewer. Only the core can change the match,
//! identify a divergent peer or decide whether to resume after a pause.
use super::*;
use std::io::Write;
use w22_protocol::math::HZ;
mod panel;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Reason {
    Battle,
    Stock,
    Drive,
    Fog,
    Seed,
    World,
    History,
    Conflict,
    Packet,
    Outcome,
    Restored,
}

impl Reason {
    fn parse(code: &str) -> Option<Self> {
        Some(match code {
            "COMBAT_DRIFT" => Self::Battle,
            "STOCK_DRIFT" => Self::Stock,
            "DRIVE_DRIFT" => Self::Drive,
            "FOG_DRIFT" => Self::Fog,
            "SEED_DRIFT" => Self::Seed,
            "DRIFT" => Self::World,
            "HISTORY" => Self::History,
            "CONFLICT" => Self::Conflict,
            "INVALID_PACKET" => Self::Packet,
            "UNCONFIRMED" => Self::Outcome,
            "RESTORED" => Self::Restored,
            _ => return None,
        })
    }

    fn title(self) -> &'static str {
        match self {
            Self::Battle => "Разошёлся расчёт боя",
            Self::Stock => "Разошёлся расчёт цеха и склада",
            Self::Drive => "Разошёлся расчёт движения",
            Self::Fog => "Разошёлся расчёт видимости",
            Self::Seed => "Не совпали данные сида и тика",
            Self::World => "Разошлось состояние мира",
            Self::History => "Различается история приказов",
            Self::Conflict => "Противоречивые подтверждения",
            Self::Packet => "Полученные данные отклонены",
            Self::Outcome => "Итог не подтверждён всеми",
            Self::Restored => "Локальный расчёт восстановлен",
        }
    }

    fn detail(self) -> &'static str {
        match self {
            Self::Battle => {
                "Различаются данные о бое. По этой сверке нельзя определить величину урона или причину расхождения."
            }
            Self::Stock => {
                "Различаются данные производства или запасов. Состав чужого склада остаётся скрытым."
            }
            Self::Drive => {
                "Различаются данные о технике и её действиях. Скрытые позиции противника остаются неизвестными."
            }
            Self::Fog => {
                "Компьютеры по-разному рассчитали обзор. Игроку по-прежнему доступны только сведения своей стороны."
            }
            Self::Seed => "Компьютеры получили разные данные для одного игрового шага.",
            Self::World => "Журнал приказов совпал, но расчёты мира различаются.",
            Self::History => "Не все участники подтвердили одну и ту же последовательность приказов.",
            Self::Conflict => {
                "Получены разные подписанные сообщения за один шаг. Подтверждение хода остановлено."
            }
            Self::Packet => "Игра отклонила данные, не прошедшие проверку. Кто их создал, не установлено.",
            Self::Outcome => {
                "К концу матча компьютеры не подтвердили общий итог. Личный результат сохранён на этой машине."
            }
            Self::Restored => "Этот компьютер заново рассчитал мир по журналу приказов.",
        }
    }

    // An invalid envelope may have been forwarded. Never present the
    // transport peer as its author or infer blame from a missing response.
    fn identifies(self) -> bool {
        !matches!(
            self,
            Self::Packet | Self::History | Self::Outcome | Self::Restored
        )
    }
}

struct Notice {
    reason: Reason,
    side: Option<usize>,
    observed: i64,
    count: u32,
    restored: bool,
}

impl Notice {
    fn subject(&self, room: &Room) -> String {
        if let Some(side) = self.side {
            return player(room, side);
        }
        match self.reason {
            Reason::Restored => "Этот компьютер",
            Reason::Outcome => "Итог партии",
            Reason::History => "Журнал матча",
            Reason::Packet => "Обмен данными",
            _ => "Участник не определён",
        }
        .into()
    }
}

fn player(room: &Room, side: usize) -> String {
    let color = messages::side(room.deployment.colors.get(side).copied().unwrap_or(side));
    if room
        .members
        .iter()
        .filter(|r| r.side == side && !r.observer)
        .count()
        > 1
    {
        return format!("Сторона  ·  {color}");
    }
    let Some(row) = room.members.iter().find(|r| r.side == side && !r.observer) else {
        return color.into();
    };
    format!("{color}  ·  {}", row.name)
}

fn elapsed(seconds: u64) -> String {
    messages::clock(seconds as i64 * HZ)
}

#[derive(Default)]
pub(super) struct Link {
    notices: Vec<Notice>,
    expanded: Option<Instant>,
    waiting_from: Option<Instant>,
    pauses: u32,
    waited: Duration,
    scroll: f32,
    roster_scroll: f32,
    path: Option<PathBuf>,
}

impl Link {
    pub(super) fn receive(&mut self, code: &str, side: Option<usize>, observed: i64) -> bool {
        let Some(reason) = Reason::parse(code) else {
            return false;
        };
        if reason == Reason::Restored
            && let Some(n) = self.notices.last_mut()
        {
            n.restored = true;
            return true;
        }
        let side = side.filter(|s| reason.identifies() && *s < TEAM.len());
        // A bounded row per kind and colour, in last-received order.
        let prior = self
            .notices
            .iter()
            .position(|n| n.reason == reason && n.side == side);
        let count = prior.map_or(1, |i| self.notices.remove(i).count.saturating_add(1));
        self.notices.push(Notice {
            reason,
            side,
            observed,
            count,
            restored: reason == Reason::Restored,
        });
        if count == 1 || self.expanded.is_none() {
            self.expanded = Some(Instant::now());
        }
        self.scroll = 0.;
        true
    }

    pub(super) fn waiting(&mut self, paused: bool, now: Instant) -> bool {
        match (self.waiting_from, paused) {
            (None, true) => {
                self.waiting_from = Some(now);
                self.pauses = self.pauses.saturating_add(1);
            }
            (Some(start), false) => {
                self.waiting_from = None;
                let duration = now.saturating_duration_since(start);
                self.waited += duration;
                return duration >= Duration::from_secs(2);
            }
            _ => {}
        }
        false
    }

    pub(super) fn warned(&self) -> bool {
        !self.notices.is_empty()
    }

    pub(super) fn is_waiting(&self) -> bool {
        self.waiting_from.is_some()
    }

    fn duration(&self) -> Duration {
        self.waiting_from.map_or(Duration::ZERO, |start| start.elapsed())
    }

    // Whitelist the fields in an export. No player names, addresses, keys,
    // inventory, world snapshots, packets or undisclosed positions.
    fn summary(&self, seed: &str, tick: i64) -> String {
        use std::fmt::Write as _;
        let mut lines = format!(
            "W22NDC Stand-alone {}\nЯдро {}\nСид матча {}\nНаблюдаемый тик {}\nСетевые паузы {}\nОбщее ожидание {}\n",
            w22_protocol::CLIENT_VERSION,
            w22_protocol::VERSION,
            seed,
            tick,
            self.pauses,
            elapsed((self.waited + self.duration()).as_secs())
        );
        if self.is_waiting() {
            lines.push_str("Сейчас игра ждёт данные.\n");
        }
        if self.notices.is_empty() {
            lines.push_str("Сообщений о расхождениях нет.\n");
        }
        for entry in &self.notices {
            let _ = writeln!(
                lines,
                "\n{} · {} · сообщений {}",
                entry.reason.title(),
                entry.side.map_or("Общее сообщение", messages::side),
                entry.count
            );
            let _ = writeln!(
                lines,
                "Последнее уведомление на экране около тика {}",
                entry.observed
            );
            let _ = writeln!(lines, "{}", entry.reason.detail());
            if entry.restored && entry.reason != Reason::Restored {
                lines.push_str("Локальный расчёт восстановлен по журналу.\n");
            }
        }
        lines.push_str("\nОтчёт отражает сообщения этого клиента. Расхождение само по себе не доказывает подмену правил.\n");
        lines
    }

    fn save(&mut self, seed: &str, tick: i64) -> Result<()> {
        let dir = w22_protocol::user::data()?.join("Reports");
        std::fs::create_dir_all(&dir)?;
        let time = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?;
        let path = dir.join(format!("W22NDC-{}.txt", time.as_millis()));
        let mut file = std::fs::File::create_new(&path)?;
        file.write_all(self.summary(seed, tick).as_bytes())?;
        file.flush()?;
        self.path = Some(path);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unrelated_alerts_do_not_enter_the_report() {
        let mut link = Link::default();
        for code in ["BUSY", "PORT", "DISCONNECTED", "ORDER", "CORE", "\nprivate"] {
            assert!(!link.receive(code, Some(1), 5));
        }
        assert!(!link.warned());
        assert!(link.receive("INVALID_PACKET", Some(1), 6));
        assert!(link.receive("COMBAT_DRIFT", None, 12));
        assert!(link.receive("DRIFT", Some(98), 18));
        assert!(!link.summary("10", 28).contains("Красный"));
        assert!(link.notices.iter().all(|n| n.side.is_none()));
    }
    #[test]
    fn summaries_preserve_only_observed_categories() {
        let mut link = Link::default();
        for reason in [
            "STOCK_DRIFT",
            "CONFLICT",
            "COMBAT_DRIFT",
            "FOG_DRIFT",
            "DRIVE_DRIFT",
            "SEED_DRIFT",
            "HISTORY",
            "DRIFT",
            "UNCONFIRMED",
        ] {
            assert!(link.receive(reason, Some(2), 18));
        }
        for tick in 1..=64 {
            assert!(link.receive("STOCK_DRIFT", Some(2), tick * 6));
        }
        assert_eq!(link.notices.len(), 9);
        let last = link.notices.last().unwrap();
        assert_eq!(last.observed, 384);
        assert_eq!(last.count, 65);
        assert_eq!(last.side, Some(2));
        assert!(link.receive("RESTORED", None, 400));
        assert!(link.notices.last().unwrap().restored);
        let text = link.summary("10", 420);
        assert!(text.contains("цеха и склада") && text.contains("расчёт восстановлен"));
    }
    #[test]
    fn one_stall_can_wait_for_several_different_peers() {
        let mut link = Link::default();
        let now = Instant::now();
        assert!(!link.waiting(true, now));
        assert!(!link.waiting(true, now + Duration::from_secs(10)));
        assert!(link.waiting(false, now + Duration::from_secs(68)));
        assert!(!link.waiting(false, now + Duration::from_secs(69)));
        assert_eq!(link.pauses, 1);
        assert_eq!(link.waited, Duration::from_secs(68));
        assert!(!link.warned());
    }
}
