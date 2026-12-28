//! A last sighting is a local notification. Acknowledging one never
//! changes targeting, the contact list, a replay or another commander's map.
use super::{Focus, Id, View};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};
use w22_protocol::state::Contact;

#[derive(Default)]
pub(super) struct Sightings {
    read: BTreeMap<Id, i64>,
    preview: Option<(Id, Instant)>,
}
impl Sightings {
    pub fn retain(&mut self, view: &View) {
        self.read
            .retain(|id, seen| view.contact(*id).is_some_and(|c| !c.visible && c.seen == *seen));
    }

    pub fn show(&self, c: &Contact) -> bool {
        c.visible
            || c.body.is_center()
            || self.read.get(&c.body.id) != Some(&c.seen)
            || self
                .preview
                .is_some_and(|(id, until)| id == c.body.id && Instant::now() < until)
    }

    pub fn field(&mut self, v: &View, focus: Option<Focus>) {
        if let Some(Focus::Contact(id)) = focus
            && let Some(c) = v.contact(id)
            && !v.radar.iter().any(|r| r.unit == id)
            && !c.visible
            && !c.body.is_center()
        {
            if self.read.insert(id, c.seen) != Some(c.seen) {
                self.preview = Some((id, Instant::now() + Duration::from_millis(1150)));
            }
        } else {
            self.preview = None;
        }
    }

    pub fn map(&mut self, c: &Contact) {
        if !c.visible && !c.body.is_center() {
            self.read.insert(c.body.id, c.seen);
            self.preview = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use w22_protocol::{catalog::Hull, state::Body};
    #[test]
    fn only_the_acknowledged_sighting_disappears() {
        let mut c = Contact {
            body: Body::center(1),
            loading: None,
            modules: vec![],
            installed: vec![],
            secondary: vec![],
            wagons: vec![],
            visible: false,
            seen: 60,
        };
        let mut log = Sightings::default();
        log.map(&c);
        assert!(log.show(&c));
        c.body.hull = Some(Hull::S);
        log.map(&c);
        assert!(!log.show(&c));
        c.visible = true;
        assert!(log.show(&c));
        c.visible = false;
        c.seen += 1;
        assert!(log.show(&c));
    }
}
