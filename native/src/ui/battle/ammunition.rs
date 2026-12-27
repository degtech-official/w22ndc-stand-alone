//! Information available to the owner. Never reserve or consume an item here.
use super::{Id, Part, Unit};
use w22_protocol::{carrying, catalog::Item};

/// Preview the next magazines after the mounted one runs dry. Checking a
/// field swap immediately would hide every spare while a round remains.
pub(super) fn spares(u: &Unit) -> impl Iterator<Item = &Item> {
    let arm = !u.cargo.is_empty() && u.component(Part::Manipulator);
    u.cargo
        .iter()
        .filter(move |k| arm && k.kind.ammo() && carrying::magazine(u, **k, false).is_ok())
}

pub(super) fn available(u: &Unit) -> i64 {
    spares(u).map(|k| k.rounds).sum()
}

pub(super) fn empty(u: &Unit) -> bool {
    u.stations().any(|a| {
        a.barrel(u).is_some()
            && a.rounds(u) == 0
            && !a.busy(u, super::TaskKind::Reload)
            && !u
                .cargo
                .iter()
                .any(|k| k.kind.ammo() && carrying::field_stock_for(u, u, k.id, Some(a.number)).is_ok())
    })
}

pub(super) fn compatible(u: &Unit, kind: Part) -> bool {
    u.stations()
        .any(|a| a.weapon.spec().ammo.contains(&kind) && a.barrel(u).is_some())
}

pub(super) struct Load {
    pub item: Id,
    pub kind: Part,
    pub fits: bool,
    pub batch: usize,
}

/// An exact pick is independent of the order of the warehouse. Stock uses
/// the chosen series in warehouse order until one does not fit.
pub(super) fn load(u: &Unit, stock: &[Item], id: Id) -> Option<Load> {
    let item = stock
        .iter()
        .find(|k| k.id == id && k.kind.ammo() && k.acceptable())?;
    let mut room = carrying::capacity(u) - carrying::used(u, 0).1;
    let batch = stock
        .iter()
        .filter(|k| k.kind == item.kind && k.acceptable())
        .take(6usize.saturating_sub(u.cargo.len()))
        .take_while(|k| {
            room -= k.cm2;
            room >= 0
        })
        .count();
    Some(Load {
        item: id,
        kind: item.kind,
        fits: carrying::fits(u, *item, 0),
        batch,
    })
}

/// The ordinary right click remains "Guard" for a fighter. A single
/// unarmed carrier can resupply a linked vehicle without a picker. Keep
/// explicit Supply available for other types and hand-picked serials.
pub(super) fn for_recipient<'a>(carrier: &'a Unit, gunner: &Unit) -> Option<&'a Item> {
    if carrier.body.id == gunner.body.id
        || carrier.body.side != gunner.body.side
        || carrier.body.weapon.is_some()
        || carrier.cargo.is_empty()
        || !carrier.linked
        || !gunner.linked
        || !carrier.online()
        || carrier.body.riding != 0
        || gunner.body.riding != 0
        || gunner.body.lift > 100
        || !empty(gunner)
    {
        return None;
    }
    let was = gunner.parts.iter().find(|k| k.id == gunner.mag)?.kind;
    carrier
        .cargo
        .iter()
        .filter(|m| m.kind.ammo() && carrying::field_stock(carrier, gunner, m.id).is_ok())
        .max_by_key(|m| (m.kind == was, m.rounds, m.condition, std::cmp::Reverse(m.id)))
}
