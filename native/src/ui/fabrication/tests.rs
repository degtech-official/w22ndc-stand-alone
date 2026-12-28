use super::*;
use w22_protocol::catalog::Part::*;

#[test]
fn count_only_usable_instances_and_only_the_uncovered_deficit() {
    let mut broken = Item::new(TrackLight, 17);
    broken.condition = 74;
    let mut empty = Item::new(AmmoLight, 21);
    empty.rounds = 0;
    let shelf = [broken, Item::new(TrackLight, 16), empty];
    let arriving = [Item::new(TrackLight, 19), Item::new(Cpu, 20)];
    let project = [TrackLight, TrackLight, TrackLight, TrackLight, AmmoLight, Cpu];
    let q = Quote::count(&project, &shelf, arriving.iter(), [TrackLight].into_iter());
    assert_eq!(q.ready, 1);
    assert_eq!(q.waiting, 3);
    assert_eq!(q.missing, [TrackLight, AmmoLight]);
    assert_eq!(q.metal, TrackLight.spec().metal + AmmoLight.spec().metal);
    assert_eq!(
        q.electronics,
        TrackLight.spec().electronics + AmmoLight.spec().electronics
    );
}

#[test]
fn the_first_unaffordable_part_does_not_block_the_line() {
    let q = Quote::count(&[HullXs, Wave, Cell], &[], std::iter::empty(), std::iter::empty());
    assert_eq!(q.affordable(0, 0), None);
    assert_eq!(q.affordable(Wave.spec().metal, Wave.spec().electronics - 1), None);
    assert_eq!(
        q.affordable(Wave.spec().metal, Wave.spec().electronics),
        Some(Wave)
    );
    assert_eq!(
        q.affordable(HullXs.spec().metal, HullXs.spec().electronics),
        Some(HullXs)
    );
    assert_eq!(q.affordable(q.metal, q.electronics), Some(Wave));
}

#[test]
fn new_cells_charge_on_the_shelf_instead_of_being_duplicated() {
    let mut cell = Item::new(Cell, 40);
    cell.charge = 0;
    let mut worn = cell;
    worn.condition = 50;
    let q = Quote::count(
        &[Cell, Cell, Cell],
        &[cell, worn],
        [cell].iter(),
        std::iter::empty(),
    );
    assert!(q.needs_charge);
    assert_eq!((q.ready, q.waiting), (0, 2));
    assert_eq!(q.missing, [Cell]);
    cell.charge = 1;
    let q = Quote::count(&[Cell], &[cell], std::iter::empty(), std::iter::empty());
    assert_eq!((q.ready, q.waiting), (1, 0));
    assert!(q.missing.is_empty());
}

#[test]
fn changing_the_open_preset_leaves_the_order_and_pins_alone() {
    let mut project = w22_protocol::catalog::defaults().remove(0);
    project.best = false;
    let locks = Locks::from([(0, 71)]);
    let q = Quote::count(&project.parts, &[], std::iter::empty(), std::iter::empty());
    let p = Plan::new(&project, &locks, q);
    assert!(p.used_lock(0, 71) && p.same(&project) && p.project.best);
    project.parts.pop();
    project.name.push('!');
    assert!(!p.same(&project));
    assert_eq!(p.project.parts.len(), 6);
    assert!(!project.best);
}
