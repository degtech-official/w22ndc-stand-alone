//! Tactical opportunities in a training match, derived solely from one
//! player's current view. An opportunity is never a condition for victory.
use crate::relay;
use w22_protocol::{
    carrying,
    catalog::{Part, Weapon},
    math::*,
    orders::{Op, Order},
    state::*,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Objective {
    Defend,
    Assault,
    Contact,
    Escort,
    Salvage,
    Recon,
    Equipment,
    Resupply,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Project {
    Scout,
    Guard,
    Collector,
    Tank,
}

#[derive(Debug)]
pub struct Brief {
    pub kind: Objective,
    pub at: Pos,
    pub title: &'static str,
    pub reason: String,
    pub health: Option<(i64, i64)>,
    pub selection: Vec<Id>,
    pub project: Project,
}

fn live(u: &Unit) -> bool {
    u.online() && u.linked && u.body.riding == 0
}

fn scout(u: &Unit) -> bool {
    live(u)
        && u.body.air
        && u.component(Part::Locator)
        && u.body.weapon.is_none()
        && !u.component(Part::Manipulator)
}

fn combat(u: &Unit) -> bool {
    live(u) && u.stations().any(|a| a.barrel(u).is_some())
}

fn soldiers(v: &View, at: Pos, air: bool, assault: bool) -> Vec<Id> {
    let mut fighters = v
        .units
        .iter()
        .filter(|u| {
            combat(u)
                && u.stations()
                    .any(|a| a.weapon.can_target(air && !assault) && a.rounds(u) > 0 && a.barrel(u).is_some())
                && u.program.is_none()
                && !u.held
                && u.guard == 0
        })
        .collect::<Vec<_>>();
    fighters.sort_unstable_by_key(|u| {
        let here = u.body.at;
        let rank = if assault {
            usize::from(u.body.air)
        } else {
            usize::from(air && !u.body.air)
        };
        (here.dist(at) / 85000, rank, here.range2(at), u.body.id)
    });
    fighters.iter().take(6).map(|u| u.body.id).collect()
}

fn carrier(u: &Unit) -> bool {
    live(u) && u.component(Part::Manipulator) && u.body.weapon.is_none()
}

fn defense(v: &View, enemy: Option<&Contact>) -> Brief {
    let base = v.center;
    let at = enemy.map_or(base.at, |c| c.body.at);
    let air = enemy.is_some_and(|c| c.body.air && c.body.lift > 0);
    let reason = match enemy {
        Some(c) if c.modules.contains(&Part::Art) => "Уничтожьте артиллерию и её наводчика.".into(),
        Some(_) if air => format!(
            "Цель в {} м от центра. Прикройте цех ПВО.",
            base.at.dist(at) / 1000
        ),
        Some(_) => format!("До центра {} м. Перехватите прорыв.", base.at.dist(at) / 1000),
        None => "Прикройте центр и проверьте подступы.".into(),
    };
    Brief {
        kind: Objective::Defend,
        at,
        title: "Удержать центр",
        reason,
        health: Some((base.hp, base.max_hp)),
        selection: soldiers(v, at, air, false),
        project: Project::Guard,
    }
}

fn project(v: &View, armed: bool) -> Brief {
    let guard = v.units.iter().find(|u| carrier(u));
    let (title, reason, kind) = if guard.is_none() {
        (
            "Возобновить добычу",
            "Верните в строй сборщика с манипулятором.",
            Project::Collector,
        )
    } else if armed && v.tier > 0 {
        (
            "Подготовить штурм",
            "Снарядите гусеничный М для атаки на базу.",
            Project::Tank,
        )
    } else {
        (
            "Прикрыть сборщика",
            "Соберите боевой S и назначьте охрану.",
            Project::Guard,
        )
    };
    Brief {
        kind: Objective::Equipment,
        at: guard.map_or(v.home.at, |u| u.body.at),
        title,
        reason: reason.into(),
        project: kind,
        selection: vec![],
        health: None,
    }
}

fn convoy(v: &View) -> Option<Brief> {
    let u = v.units.iter().filter(|u| carrier(u)).find(|u| {
        let returning = u
            .cargo
            .iter()
            .any(|k| matches!(k.kind, Part::Art | Part::GunHeavy | Part::AmmoArt));
        let outbound = u.program.is_some_and(|p| {
            p.op == Op::Collect
                && v.site(p.target)
                    .is_some_and(|s| s.zone.shared() || s.zone == Zone::Center)
        });
        (returning || outbound) && u.body.at.dist(v.home.at) > 20000
    })?;
    Some(Brief {
        kind: Objective::Escort,
        at: u.body.at,
        title: "Провести колонну",
        reason: format!("Прикройте сборщика №{} до цеха.", u.body.id),
        selection: soldiers(v, u.body.at, false, false),
        project: Project::Guard,
        health: None,
    })
}

fn prize(v: &View) -> Option<Brief> {
    let site = v
        .piles
        .iter()
        .filter(|p| {
            p.visible
                && !p.empty
                && (p.zone.shared() || p.zone == Zone::Center)
                && !v
                    .units
                    .iter()
                    .any(|u| u.linked && u.program.is_some_and(|b| b.target == p.id))
        })
        .min_by_key(|p| (p.at.range2(v.home.at), p.id))?;
    let item = site.top.filter(|k| k.acceptable());
    let crew = v
        .units
        .iter()
        .filter(|u| {
            carrier(u)
                && !u.body.air
                && !u.held
                && u.cargo.is_empty()
                && (u.idle() || u.program.is_some_and(|p| p.assisted))
                && item.is_none_or(|k| carrying::load(u, k).is_some() && carrying::haul_margin(u) >= k.grams)
        })
        .min_by_key(|u| (u.body.at.range2(site.at), u.body.id));
    let reason = match item.map(|k| k.kind) {
        Some(Part::Art) => "На поверхности артиллерийский модуль.",
        Some(Part::GunHeavy) => "Здесь есть тяжёлое орудие для корпуса L.",
        Some(Part::AmmoArt) => "Перехватите боезапас для артиллерии.",
        Some(Part::ConveyorComponents) => "Заберите комплект для модернизации цеха.",
        _ => "Проверьте груз раньше соперника.",
    };
    Some(Brief {
        kind: Objective::Salvage,
        at: site.at,
        title: "Забрать общие запасы",
        reason: reason.into(),
        selection: crew.map(|u| vec![u.body.id]).unwrap_or_default(),
        project: Project::Collector,
        health: None,
    })
}

fn scouting(v: &View) -> Option<Brief> {
    let explored = v.piles.iter().any(|p| p.zone == Zone::Center);
    let objective = if explored {
        (0..v.participants)
            .filter(|i| *i != v.side && !v.defeated.contains(i))
            .map(|i| v.deployment.home(i).at)
            .min_by_key(|p| p.range2(v.home.at))?
    } else {
        Pos::default()
    };
    let line = chain(v, objective);
    let ready = line.iter().filter(|p| p.ready || p.unit.is_some()).count();
    let title = if explored {
        "Разведать дальний рубеж"
    } else {
        "Выйти к центру карты"
    };
    let reason = if ready == line.len() {
        if explored {
            "Прикройте разведчиков на пути к базе."
        } else {
            "Найдите запасы для осады до соперника."
        }
    } else if explored {
        "Ищите базу. Цепь связи удержит отряд."
    } else {
        "В центре ищите артиллерию и боезапас."
    };
    Some(Brief {
        kind: Objective::Recon,
        at: objective,
        title,
        reason: reason.into(),
        selection: vec![],
        project: Project::Scout,
        health: None,
    })
}

pub fn opportunities(v: &View) -> Vec<Brief> {
    if v.tick < 180 * HZ || v.stats.cycles < 3 || v.eliminated || v.finished.is_some() {
        return vec![];
    }
    let mut list = Vec::with_capacity(6);
    let known = v
        .contacts
        .iter()
        .filter(|c| c.visible && c.body.hp > 0 && !v.defeated.contains(&c.body.side));
    let center = known
        .clone()
        .filter(|c| c.body.is_center())
        .min_by_key(|c| (c.body.hp, c.body.id));
    let close = known
        .clone()
        .filter(|c| !c.body.is_center() && c.body.weapon.is_some() && c.body.at.dist(v.center.at) <= 112000)
        .min_by_key(|c| {
            (
                !c.modules.contains(&Part::Art),
                c.body.at.range2(v.center.at),
                c.body.id,
            )
        });
    let alarm = v
        .log
        .iter()
        .any(|e| e.code == "UNDER_ATTACK" && e.object == v.center.id && v.tick - e.tick < 10 * HZ)
        || v.aim
            .iter()
            .any(|a| a.at.dist(v.center.at) <= a.radius + v.center.radius);
    if close.is_some() || alarm {
        list.push(defense(v, close));
    }
    if let Some(c) = center {
        let b = c.body;
        list.push(Brief {
            kind: Objective::Assault,
            at: b.at,
            title: "Штурм базы",
            reason: "Удерживайте обзор и подвозите магазины.".into(),
            health: Some((b.hp, b.max_hp)),
            selection: soldiers(v, b.at, false, true),
            project: Project::Tank,
        });
    }
    if let Some(c) = known
        .filter(|c| !c.body.is_center() && close.is_none_or(|d| d.body.id != c.body.id))
        .min_by_key(|c| (c.body.weapon.is_none(), c.body.at.range2(v.home.at), c.body.id))
    {
        let b = c.body;
        let (title, reason) = if b.weapon.is_some() {
            ("Встречный бой", "Сосредоточьте огонь на одной цели.")
        } else if c.modules.contains(&Part::Manipulator) || b.trailer.is_some() {
            ("Перехватить груз", "Не дайте сборщику вернуться в цех.")
        } else if c.modules.contains(&Part::Locator) {
            ("Оборвать связь", "Сбейте локатор, чтобы ослабить разведку.")
        } else {
            ("Проверить контакт", "Узнайте, что охраняет противник.")
        };
        list.push(Brief {
            kind: Objective::Contact,
            at: b.at,
            title,
            reason: reason.into(),
            selection: soldiers(v, b.at, b.air, false),
            project: Project::Guard,
            health: None,
        });
    }
    let armed = v.units.iter().any(combat);
    let building = v
        .jobs()
        .any(|j| j.op == Op::Build && j.items.iter().any(|k| k.kind.gun().is_some()));
    if !v.units.iter().any(carrier) || (!armed && !building) {
        list.push(project(v, armed))
    }
    if let Some(c) = convoy(v) {
        list.push(c)
    }
    if let Some(b) = prize(v) {
        list.push(b)
    }
    let empty = v
        .units
        .iter()
        .filter(|u| {
            combat(u)
                && u.total_rounds() == 0
                && u.program.is_none()
                && !u.has(TaskKind::Reload)
                && !u.cargo.iter().any(|k| carrying::field_stock(u, u, k.id).is_ok())
        })
        .map(|u| u.body.id)
        .collect::<Vec<_>>();
    if let Some(u) = empty.first().and_then(|id| v.unit(*id)) {
        list.push(Brief {
            kind: Objective::Resupply,
            at: u.body.at,
            title: "Пополнить боезапас",
            reason: "Верните бойцов или подвезите магазины.".into(),
            health: None,
            selection: empty,
            project: Project::Guard,
        })
    }
    if center.is_none()
        && let Some(s) = scouting(v)
    {
        list.push(s)
    }
    if armed
        && v.tier > 0
        && !list.iter().any(|s| s.kind == Objective::Equipment)
        && !v.units.iter().any(|u| {
            combat(u)
                && !u.body.air
                && u.stations()
                    .any(|a| a.weapon != Weapon::Aa && a.barrel(u).is_some())
        })
    {
        list.push(project(v, true))
    }
    list
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Post {
    pub at: Pos,
    pub ready: bool,
    pub inbound: bool,
    pub unit: Option<Id>,
}

/// Keep deployed scouts and crews on other assignments in place. A partial
/// line must end at the first missing hop, never send a scout beyond it.
pub fn chain(v: &View, goal: Pos) -> Vec<Post> {
    let mut line = relay::positions(v.home.at, goal)
        .into_iter()
        .map(|at| Post {
            at,
            ready: false,
            inbound: false,
            unit: None,
        })
        .collect::<Vec<_>>();
    let mut supply: Vec<_> = v.units.iter().filter(|u| scout(u) && !u.held).collect();
    for post in &mut line {
        let here = supply.iter().position(|u| {
            u.body.at.dist(post.at) <= 2400
                && u.sight() >= relay::HOP
                && u.program.is_none()
                && !u.has(TaskKind::Move)
                && u.guard == 0
        });
        if let Some(i) = here {
            post.unit = Some(supply.remove(i).body.id);
            post.ready = true;
        }
    }
    // An accepted flight is already staffing this post. Do not recruit
    // a duplicate or overwrite a scout's unrelated mission.
    for post in line.iter_mut().filter(|p| !p.ready) {
        if let Some(i) = supply.iter().position(|u| {
            u.guard == 0
                && u.program.is_none()
                && u.queue
                    .iter()
                    .any(|t| t.kind == TaskKind::Move && t.to == Some(post.at) && t.z == Some(24000))
        }) {
            post.unit = Some(supply.remove(i).body.id);
            post.inbound = true;
        }
    }
    supply.retain(|u| {
        // A previous launch may still occupy the standard stopping point.
        // Leave explicit rally orders and all player assignments untouched.
        let exiting = u.guard == 0
            && u.program.is_none()
            && u.queue.len() == 1
            && u.queue.iter().any(|t| {
                t.automatic
                    && t.kind == TaskKind::Move
                    && v.shop
                        .lanes
                        .iter()
                        .any(|lane| t.to == Some(lane.exit.offset(0, -v.shop.sy * 11500)))
            });
        (u.idle() || exiting)
            && u.body.at.dist(v.home.at) <= 54000
            && u.energy * 100 >= u.max_energy * 35
            && !v.units.iter().any(|d| d.linked && d.relay == u.body.id)
    });
    for post in line.iter_mut().filter(|p| p.unit.is_none()) {
        let Some((i, _)) = supply
            .iter()
            .enumerate()
            .min_by_key(|(_, u)| (u.body.at.range2(post.at), u.body.id))
        else {
            break;
        };
        post.unit = Some(supply.remove(i).body.id);
    }
    line
}

pub fn dispatch(v: &View, goal: Pos) -> Vec<Order> {
    let line = chain(v, goal);
    if line.iter().any(|p| p.unit.is_none()) {
        return vec![];
    }
    line.into_iter()
        .filter(|p| !p.ready && !p.inbound)
        .filter_map(|p| {
            Some(Order {
                z: Some(24000),
                ..Order::new(Op::Move).one(p.unit?).at(p.at)
            })
        })
        .collect()
}
