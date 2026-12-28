//! Drive a real delivery, installation, salvage, idle wait and one build.
//! The client has no test-only path to grant parts or bypass production.
use super::*;
use w22_protocol::catalog::{Item, RECYCLER, defaults, salvage};

fn on_shelf(s: &Session, k: Part) -> Item {
    *s.app
        .view
        .as_deref()
        .unwrap()
        .warehouse
        .iter()
        .find(|i| i.kind == k && i.acceptable())
        .unwrap()
}
fn scrap(s: &mut Session, item: Item) {
    s.app.order(Order {
        item: item.id,
        ..Order::new(Op::Scrap)
    });
}
fn mark(s: &mut Session, label: &str) {
    s.frame(vec![Event::PointerGone]);
    s.capture(label);
}
fn auto(c: &Client) -> Option<&fabrication::Plan> {
    c.battle.as_ref()?.fabrication.as_ref()
}

pub(super) fn exercise(s: &mut Session) {
    assert!(s.app.request(Request::Local {
        name: "Север".into(),
        seed: "482731".into(),
        count: 2
    }));
    s.page(Page::Lobby);
    s.click("start");
    s.page(Page::Battle);
    s.wait("field", |c| c.scene.as_ref().is_some_and(|r| !r.busy()));
    // A one-shot order can be stopped before materials arrive.
    s.key(Key::B, false);
    s.page(Page::Workshop);
    s.click(("project", "SCOUT"));
    s.click("auto-fabricate");
    assert!(auto(&s.app).is_some());
    s.click("stop-fabrication");
    assert!(auto(&s.app).is_none());
    s.click("editor-close");
    s.page(Page::Battle);
    s.key(Key::Escape, false);
    s.page(Page::Pause);
    s.wait("pause", |c| c.paused);
    s.click(("session-speed", 3usize));
    s.wait("speed", |c| c.rate == 8);
    s.click("resume");
    s.page(Page::Battle);
    s.wait("delivery with recycler kit", |c| {
        let v = c.view.as_deref().unwrap();
        let shelf = stock::Available::from(&v.warehouse);
        shelf.missing(RECYCLER).next().is_none()
            && v.reception.flights.is_empty()
            && v.reception.parked.is_empty()
    });
    let worker = s.app.battle.as_ref().unwrap().spawn[0].id;
    let enabled = |c: &Client| {
        c.battle
            .as_ref()
            .unwrap()
            .harvest
            .enabled(c.view.as_ref().unwrap().unit(worker).unwrap())
    };
    assert!(enabled(&s.app));
    s.key(Key::G, false);
    s.wait("manual collector", |c| !enabled(c));
    s.key(Key::B, false);
    s.page(Page::Workshop);
    s.click(("worktab", 3usize));
    s.click(("upgrade", 2usize));
    s.wait("recycler installed", |c| {
        c.view.as_ref().unwrap().recycler.is_some()
    });
    s.click(("worktab", 0usize));
    s.click(("project", "SCOUT"));
    // On this seed the first two scrap jobs can fund one of the parts.
    // The remaining part requires an additional delivery of raw materials.
    let first = on_shelf(s, Part::Locator);
    let second = on_shelf(s, Part::Jet);
    let extra = on_shelf(s, Part::AntiAir);
    let after = |items: &[Item]| {
        items
            .iter()
            .map(salvage)
            .fold((0, 0), |(m, e), (x, y)| (m + x, e + y))
    };
    let before = after(&[first, second]);
    let available = after(&[first, second, extra]);
    let bill = (
        first.kind.spec().metal + second.kind.spec().metal,
        first.kind.spec().electronics + second.kind.spec().electronics,
    );
    eprintln!("Salvage {before:?} then {available:?}, bill {bill:?}");
    assert!(before.0 < bill.0 && before.1 < bill.1 && available.0 >= bill.0 && available.1 >= bill.1);
    scrap(s, first);
    scrap(s, second);
    s.wait("partial raw materials", |c| {
        let v = c.view.as_deref().unwrap();
        (v.metal, v.electronics) == before && v.jobs().next().is_none()
    });
    // The preview uses the normal picker. A single pinned part can make
    // an otherwise valid design too heavy before there is a complete kit.
    {
        let v = s.app.view.as_deref().unwrap();
        let project = defaults().remove(0);
        let mut sample = v.clone();
        let hull = on_shelf(s, Part::HullXs);
        let pins = w22_orders::selection::Locks::from([(0, hull.id)]);
        let quote = fabrication::Quote::from(&project, &pins, &sample);
        let preview = fabrication::Plan::new(&project, &pins, quote);
        assert!(preview.forecast(&sample).is_ok());
        let index = sample.warehouse.iter().position(|k| k.id == hull.id).unwrap();
        sample.warehouse[index].grams += 1_000_000;
        assert_eq!(preview.forecast(&sample), Err("MASS"));
        sample.warehouse.remove(index);
        let q = fabrication::Quote::from(&project, &pins, &sample);
        assert!(q.blocked.is_some());
    }
    mark(s, "fabrication-cost");
    s.click("auto-fabricate");
    s.wait("first affordable part", |c| {
        c.view
            .as_ref()
            .unwrap()
            .jobs()
            .any(|j| j.op == Op::Make && j.kind == Some(Part::Locator))
    });
    {
        // A second commander would see the locator on the line. The estimate
        // must deduct this job, even while the part is not on the shelf.
        let v = s.app.view.as_deref().unwrap();
        let quote = fabrication::Quote::from(&defaults()[0], &Default::default(), v);
        assert_eq!(quote.waiting, 1);
        assert_eq!(quote.missing, [Part::Jet]);
    }
    s.click(("project", "LIGHT"));
    assert_eq!(auto(&s.app).unwrap().project, defaults().remove(0));
    s.click("editor-close");
    s.page(Page::Battle);
    s.wait("waiting for raw materials on the battlefield", |c| {
        let v = c.view.as_deref().unwrap();
        v.jobs().next().is_none() && v.warehouse.iter().any(|i| i.kind == Part::Locator)
    });
    let plan = auto(&s.app).unwrap();
    assert_eq!(plan.shortage, Some((bill.0 - before.0, bill.1 - before.1)));
    assert_eq!(plan.quote.missing, [Part::Jet]);
    assert_eq!(plan.progress(), "5/6");
    mark(s, "fabrication-wait");
    s.click("auto-build-hud");
    s.page(Page::Workshop);
    mark(s, "fabrication-ongoing");
    s.click("editor-close");
    s.page(Page::Battle);
    // Standard player action. The existing order must restart by itself.
    scrap(s, extra);
    s.wait("resumed production", |c| {
        c.view
            .as_ref()
            .unwrap()
            .jobs()
            .any(|j| j.op == Op::Make && j.kind == Some(Part::Jet))
    });
    s.wait("exactly one scout ordered", |c| {
        auto(c).is_none() && c.view.as_ref().unwrap().jobs().any(|j| j.op == Op::Build)
    });
    s.wait("scout left the gate", |c| {
        c.view.as_ref().unwrap().stats.built > 0
    });
    let v = s.app.view.as_deref().unwrap();
    let tick = v.tick;
    s.wait("stable after release", |c| {
        c.view.as_ref().unwrap().tick > tick + 180
    });
    let v = s.app.view.as_deref().unwrap();
    assert_eq!(v.stats.built, 1);
    assert_eq!(v.units.iter().filter(|u| u.name == "Разведчик XS").count(), 2);
    assert!(v.jobs().next().is_none() && auto(&s.app).is_none());
    assert_eq!(
        (v.metal, v.electronics),
        (available.0 - bill.0, available.1 - bill.1)
    );
    eprintln!(
        "One XS, materials left {:?}, no open orders",
        (v.metal, v.electronics)
    );
    mark(s, "fabrication-complete");
}
