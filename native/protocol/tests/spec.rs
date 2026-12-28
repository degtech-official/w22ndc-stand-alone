use w22_protocol::{catalog::*, fitting::*, math::*, orders::*, state::*, terrain::*};

#[test]
fn same_full_width_seed_reproduces_terrain_and_independent_events() {
    assert_eq!(HZ, 60);
    assert_eq!(2 * EDGE, 768_000);
    assert_eq!(CENTER_HP, 1920);
    assert_eq!(Weapon::Aa.against_center(false), 0);
    for seed in [0, 1, 0x1_0000_0000, u64::MAX] {
        assert_eq!(seed_number(&seed.to_string()), Ok(seed));
        let map = Map::new(seed);
        assert_eq!(Map::new(seed), map);
        assert_eq!(map.heights.len(), 257 * 257);
        let sample = tick_seed(seed, 98);
        assert_ne!(sample, tick_seed(seed, 99));
        let a = draw(sample, Domain::Crate, 3414, 1, 1_000_000);
        let b = draw(sample, Domain::Crate, 3415, 1, 1_000_000);
        assert_ne!(a, b);
        assert_eq!(a, draw(sample, Domain::Crate, 3414, 1, 1_000_000));
        assert_eq!(b, draw(sample, Domain::Crate, 3415, 1, 1_000_000));
    }
    assert!(seed_number("18446744073709551616").is_err());
    assert!(seed_number("-1").is_err());
    assert_ne!(Map::new(0), Map::new(1 << 32));
}

#[test]
fn editable_stock_projects_have_compatible_equipment() {
    let kits = defaults();
    assert_eq!(kits.len(), 6);
    for k in PARTS {
        assert_eq!(serde_json::to_value(k).unwrap(), k.key());
    }
    for (b, hull) in kits
        .iter()
        .zip([Hull::XS, Hull::S, Hull::S, Hull::M, Hull::L, Hull::XS])
    {
        assert!(b.best);
        let items: Vec<_> = b
            .parts
            .iter()
            .enumerate()
            .map(|(i, k)| Item::new(*k, 10 + i as i64))
            .collect();
        let kit = measure(&items).unwrap();
        assert_eq!(kit.hull, hull);
        if b.id == "WALKER" {
            assert_eq!(kit.hull, Hull::XS);
            assert!(!kit.air);
            assert!(b.parts.contains(&Part::Tool));
        }
        let ids = items.iter().map(|p| p.id).rev().collect::<Vec<_>>();
        assert_eq!(claim(&items, &ids).unwrap(), items);
        assert_eq!(claim(&items, &[10, 10]), Err("RESERVED"));
    }
    let mut xs = kits[0].parts.clone();
    xs.push(Part::Cell);
    let list = xs.into_iter().map(|k| Item::new(k, 0)).collect::<Vec<_>>();
    assert_eq!(measures(&list).mass, 20200);
    assert_eq!(measures(&list).area, 7505);
    assert_eq!(Hull::XS.spec().cm2, 7560);
    assert_eq!(measures(&list).energy, 4400);
    assert!(measure(&list).is_ok());
}

#[test]
fn independent_l_size_bays_expand_within_the_original_five_space_reservation() {
    for s in 0..4 {
        let full = Workshop::new(s, 5);
        for n in 1..=5 {
            let site = Workshop::new(s, n);
            assert_eq!(site.lanes, full.lanes[..n]);
            let home = Home::new(s);
            assert_eq!(site.hall.w, 600 + 3200 * n as i64);
            assert_eq!(site.hall.at.y, home.at.y);
            assert_eq!(site.hall.d, 8000);
            assert_eq!(site.yard, full.yard);
            assert_eq!(site.receiving(), full.receiving());
            assert!(site.storage.at.y * site.sy > site.hall.at.y * site.sy);
            assert_eq!(site.outbound(), if home.sy < 0 { 9000 } else { 27000 });
            assert!(site.hall.at.x.abs() - site.hall.w > home.at.x.abs() + CENTER_RADIUS);
            for (i, bay) in site.lanes.iter().enumerate() {
                assert_eq!(
                    bay.gate,
                    home.at
                        .offset(home.sx * (12000 + 6400 * i as i64), -home.sy * 8000)
                );
                assert_eq!(bay.gate.x, bay.at.x);
                assert!(site.hall.contains(bay.at, 0));
                for hull in [Hull::XS, Hull::S, Hull::M, Hull::L] {
                    let exit = site.gate_for(i, hull);
                    assert_eq!(exit.x, bay.gate.x);
                    assert!(exit.y.abs() < bay.gate.y.abs());
                    assert!(site.apron().contains(exit, 0));
                    assert!(!site.hall.contains(exit, hull.spec().radius));
                    assert!(!site.yard.contains(exit, hull.spec().radius));
                    assert!(exit.dist(site.receiving()) > hull.spec().radius + Hull::L.spec().radius + 100);
                }
                if i > 0 {
                    assert!(bay.at.dist(site.lanes[i - 1].at) > 2 * Hull::L.spec().radius);
                }
            }
        }
    }
}

#[test]
fn legacy_blueprints_keep_their_track_count_but_all_new_parts_are_universal() {
    use Part::*;
    let belts = [
        ("light", TrackLight, 2),
        ("medium", TrackMedium, 2),
        ("large", TrackLarge, 4),
    ];
    assert_eq!(PARTS.iter().filter(|k| k.tracks()).count(), belts.len());
    for (size, kind, count) in belts {
        for side in ["left", "right"] {
            let raw = serde_json::json!({"id":"CUSTOM","name":"Свой","best":true,"parts":vec![format!("{side}-{size}");count]});
            let plan: Blueprint = serde_json::from_value(raw).unwrap();
            assert_eq!(plan.parts, vec![kind; count]);
            assert_eq!(
                serde_json::to_value(&plan).unwrap()["parts"],
                serde_json::json!(vec![format!("track-{size}"); count])
            );
        }
        let standard = defaults().into_iter().find(|b| b.parts.contains(&kind)).unwrap();
        assert_eq!(standard.parts.iter().filter(|&&k| k == kind).count(), count);
        assert!(inspect(&standard.parts).is_ok());
        let mut extra = standard.parts.clone();
        extra.push(kind);
        assert!(inspect(&extra).is_err());
        extra.pop();
        extra.remove(extra.iter().position(|&k| k == kind).unwrap());
        assert!(inspect(&extra).is_err());
    }
    assert!(inspect(STARTER).is_ok());
}

#[test]
fn the_only_way_to_issue_an_order_is_a_defined_intent() {
    let order = Order::new(Op::Move).one(5).at(pt(1000, 8000));
    assert!(order.check().is_ok());
    let mut value = serde_json::to_value(&order).unwrap();
    value["damage"] = 1000.into();
    assert!(serde_json::from_value::<Order>(value).is_err());
    assert!(Order::new(Op::Make).check().is_err());
    assert!(
        Order::new(Op::Formation)
            .group(vec![1, 1])
            .at(pt(0, 0))
            .check()
            .is_err()
    );
    assert!(Order::new(Op::Attack).one(1).target(2).check().is_ok());
}

#[test]
fn ammunition_capacity_changes_without_changing_full_and_empty_mass() {
    use Part::*;
    for (part, rounds, full, payload) in [
        (AmmoLight, 36, 1400, 960),
        (AmmoMedium, 30, 12000, 9000),
        (AmmoHeavy, 24, 56000, 44000),
        (AmmoAp, 21, 16000, 6300),
        (AmmoAa, 42, 1550, 1120),
        (AmmoArt, 6, 20000, 15000),
    ] {
        let mut m = Item::new(part, 1);
        assert_eq!(
            (m.rounds, m.grams, m.kind.payload_grams()),
            (rounds, full, payload)
        );
        let mut previous = (0, 0);
        for n in 0..=rounds {
            m.rounds = n;
            let current = salvage(&m);
            assert!(current.0 >= previous.0 && current.1 >= previous.1);
            let qty = ((full - payload) * rounds + payload * n) * 1000 / (full * rounds);
            assert_eq!(
                current,
                (
                    part.spec().metal * qty / 1000 * 75 / 100,
                    part.spec().electronics * qty / 1000 * 65 / 100
                )
            );
            previous = current;
        }
    }
}
