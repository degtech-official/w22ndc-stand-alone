//! Live references in the selection and task panels. Do not treat old
//! contacts or a drone's last radio report as a currently tracked object.
use super::*;
use w22_protocol::state::Task;

pub(super) struct Escort<'a> {
    pub id: Id,
    pub name: &'a str,
    pub at: Pos,
    pub center: bool,
}

impl Escort<'_> {
    pub fn short(&self, from: Pos) -> String {
        let d = ranges::metres(from.dist(self.at));
        if self.center {
            format!("Центр · {d}")
        } else {
            format!("№{} · {d}", self.id)
        }
    }
}

pub(super) fn escort<'a>(v: &'a View, u: &Unit) -> Option<Escort<'a>> {
    if !u.linked || u.guard <= 0 {
        return None;
    }
    if u.guard == v.center.id {
        return (v.center.hp > 0).then_some(Escort {
            id: u.guard,
            name: "Командный центр",
            at: v.center.at,
            center: true,
        });
    }
    let protected = v.unit(u.guard).filter(|a| a.linked && a.body.hp > 0)?;
    Some(Escort {
        id: u.guard,
        name: &protected.name,
        at: protected.body.at,
        center: false,
    })
}

pub(super) fn aim(v: &View, u: &Unit, t: &Task) -> Option<Pos> {
    if !u.linked {
        return None;
    }
    match t.kind {
        TaskKind::Fire => match u.station(t.station)?.weapon {
            w22_protocol::catalog::Weapon::Aa => v
                .radar
                .iter()
                .find(|r| r.unit == t.target && r.defense == u.body.id)
                .map(|r| r.at),
            w22_protocol::catalog::Weapon::Art => None,
            _ => v.contact(t.target).filter(|c| c.visible).map(|c| c.body.at),
        },
        // An artillery order points to the chosen coordinates. It does not
        // track a vehicle that has since left that location.
        TaskKind::Salvo => t.to,
        _ => None,
    }
}

pub(super) fn describe(ui: &mut Ui, v: &View, u: &Unit) {
    if !u.linked {
        ui.label("Нет связи · Последние полученные данные");
        return;
    }
    if let Some(b) = escort(v, u) {
        ui.label(format!(
            "Охрана · {} · {}",
            b.name,
            ranges::metres(u.body.at.dist(b.at))
        ));
    } else if u.guard > 0 {
        ui.label("Охрана · Нет связи с объектом");
    }
    for t in u.queue.iter().filter(|t| t.running) {
        if let Some(at) = aim(v, u, t) {
            ui.label(format!(
                "{} · {}",
                step_name(t),
                ranges::metres(u.body.at.dist(at))
            ));
        }
    }
}

#[cfg(all(test, debug_assertions))]
pub(in crate::ui) fn check(v: &View, guard: &Unit) {
    use w22_protocol::state::Contact;
    let protected = v.unit(guard.guard).unwrap();
    let at = protected.body.at;
    assert_eq!(escort(v, guard).unwrap().at, at);
    let mut stale = v.clone();
    stale
        .units
        .iter_mut()
        .find(|u| u.body.id == guard.guard)
        .unwrap()
        .linked = false;
    assert!(escort(&stale, guard).is_none());
    let mut t = Task::new(TaskKind::Fire);
    let mut body = protected.body;
    body.id = 777000;
    body.side = 1;
    t.target = body.id;
    stale.contacts = vec![Contact {
        loading: None,
        body,
        visible: false,
        seen: 0,
        wagons: vec![],
        modules: vec![],
        secondary: vec![],
        installed: vec![],
    }];
    assert!(aim(&stale, guard, &t).is_none());
    stale.contacts[0].visible = true;
    assert_eq!(aim(&stale, guard, &t), Some(at));
    let mut offline = guard.clone();
    offline.linked = false;
    assert!(aim(&stale, &offline, &t).is_none());
    assert!(escort(v, &offline).is_none());
}
