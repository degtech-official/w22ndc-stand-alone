//! Exercise the two themes, top bar and navigation with the real input path.
use super::*;

pub(super) fn exercise(s: &mut Session) {
    for (mode, light) in [("dark", false), ("light", true)] {
        if light {
            s.click("top-theme");
        }
        assert_eq!(s.app.profile.light, light);
        assert_eq!(Profile::load().light, light);
        for (width, height, density) in [
            (960, 600, 1.),
            (1024, 768, 1.),
            (1280, 720, 1.5),
            (1440, 900, 2.),
            (2560, 1080, 1.),
            (1600, 900, 1.),
        ] {
            s.density = density;
            s.area = Rect::from_min_size(Pos2::ZERO, vec2(width as f32, height as f32));
            // Apply the resize before polling. The last texture can still be
            // visible while the decoder switches to the other track.
            s.idle();
            s.wait("hangar", |c| {
                c.reel.as_ref().is_some_and(|r| r.name == "hero" && r.ready())
            });
            if matches!(width, 960 | 1024) {
                let expected = if width == 960 { [960, 540] } else { [1920, 1080] };
                let reel = s.app.reel.as_ref().unwrap();
                assert_eq!(reel.texture.as_ref().unwrap().resolution(), expected);
            }
            s.idle();
            let rect = |id| s.ctx.read_response(id).unwrap().interact_rect;
            let controls = (0..6usize).map(|i| egui::Id::unique(("row", i))).chain(
                [
                    "exit",
                    "patch",
                    "view-film",
                    "switch-film",
                    "play-film",
                    "top-options",
                    "top-theme",
                    "top-profile",
                ]
                .map(egui::Id::unique),
            );
            let mut placed = Vec::new();
            for id in controls {
                let r = rect(id);
                assert!(
                    r.is_positive() && s.area.contains_rect(r),
                    "{width} {id:?}: {r:?}"
                );
                assert!(
                    placed.iter().all(|other| !r.intersects(*other)),
                    "{width} {id:?}: {r:?}"
                );
                placed.push(r);
            }
            let surface = s.target.as_ref().unwrap();
            assert_eq!(surface.width(), (s.area.width() * density) as u32);
            assert_eq!(surface.height(), (s.area.height() * density) as u32);
            s.capture(&format!("{mode}-home-{width}"));
        }
        for (i, page, name) in [
            (0usize, Page::Create, "create"),
            (1, Page::Connect, "join"),
            (2, Page::Presets, "presets"),
            (3, Page::Assistant, "assistant"),
            (4, Page::Settings, "settings"),
            (5, Page::Replays, "replays"),
        ] {
            s.click(("row", i));
            s.page(page);
            if matches!(page, Page::Create | Page::Connect) {
                s.wait("scout", |c| {
                    c.reel.as_ref().is_some_and(|r| r.name == "orbit" && r.ready())
                });
            }
            if page == Page::Presets {
                s.wait("preview", |c| c.scene.as_ref().is_some_and(|r| !r.busy()));
            }
            s.frame(vec![Event::PointerGone]);
            review(s, &format!("{mode}-{name}"));
            if page == Page::Settings {
                for (title, tab, key) in [
                    ("Изображение", Page::Graphics, "video"),
                    ("Обновления", Page::Updates, "updates"),
                    ("Сеть", Page::Network, "network"),
                    ("Звук", Page::Sound, "sound"),
                ] {
                    s.click(("preferences", title));
                    s.page(tab);
                    if tab == Page::Graphics {
                        s.wait("graphics preview", |c| {
                            c.scene
                                .as_ref()
                                .is_some_and(|r| !r.preparing_preview() && !r.busy())
                        });
                    }
                    review(s, &format!("{mode}-{key}"));
                }
            }
            s.click("back");
            s.page(Page::Home);
        }
        s.click("top-profile");
        s.page(Page::Profile);
        review(s, &format!("{mode}-profile"));
        s.click("back");
        s.page(Page::Home);
        s.click("patch");
        s.page(Page::Updates);
        s.click("back");
        s.page(Page::Home);
    }
    keyboard(s);
    if s.app.assets.join("menu/night.mjpeg").is_file() {
        s.click("switch-film");
        s.wait("night", |c| {
            c.reel
                .as_ref()
                .is_some_and(|r| r.name == crate::film::NIGHT && r.ready())
        });
        s.capture("light-night");
        s.click("top-theme");
        s.capture("dark-night");
        s.click("play-film");
        assert!(s.app.cinema);
        s.key(Key::Escape, false);
        assert!(!s.app.cinema);
        s.click("switch-film");
        assert!(Profile::load().studio_day);
    }
    if s.app.profile.light {
        s.click("top-theme");
    }
    field(s);
}

pub(super) fn review(s: &mut Session, label: &str) {
    let area = s.area;
    let action = match s.app.page {
        Page::Create | Page::Connect => "connect",
        Page::Lobby => "start",
        Page::Battle => "game-menu",
        Page::Presets | Page::Workshop => "editor-close",
        Page::Pause => "resume",
        Page::Results => "main-after",
        p if p.preferences() => "preferences-save",
        _ => "back",
    };
    for small in [false, true] {
        let frame = if small {
            s.area = Rect::from_min_size(Pos2::ZERO, vec2(960., 600.));
            format!("{label}-960")
        } else {
            label.to_owned()
        };
        // Disabled controls can still report the preceding layout for one frame.
        s.idle();
        s.idle();
        if small && s.app.reel.is_some() {
            s.wait("compact track", |c| c.reel.as_ref().is_some_and(|r| r.ready()));
            let reel = s.app.reel.as_ref().unwrap();
            assert_eq!(reel.texture.as_ref().unwrap().resolution(), [960, 540]);
        }
        let r = s
            .ctx
            .read_response(egui::Id::unique(action))
            .unwrap_or_else(|| panic!("missing {action} on {frame}"))
            .interact_rect;
        assert!(
            r.is_positive() && s.area.contains_rect(r),
            "{action} on {frame}: {r:?}"
        );
        if label.ends_with("-workshop") {
            workshop_buttons(s, false);
        }
        s.capture(&frame);
    }
    s.area = area;
}

fn workshop_buttons(s: &Session, editing: bool) {
    let mut keys = vec!["library", "track-stock", "source-parts", "build-once"];
    if editing {
        keys.extend(["update-blueprint", "copy-blueprint"]);
    } else {
        keys.push("alter");
    }
    let mut placed = Vec::new();
    for key in keys {
        let r = s
            .ctx
            .read_response(egui::Id::unique(key))
            .unwrap_or_else(|| panic!("missing {key}"))
            .interact_rect;
        assert!(r.is_positive() && s.area.contains_rect(r), "{key} at {r:?}");
        for (prev, other) in &placed {
            assert!(
                !r.intersects(*other),
                "{key} at {r:?} overlaps {prev} at {other:?}"
            );
        }
        placed.push((key, r));
    }
}

pub(super) fn magnified(s: &mut Session) {
    s.area = Rect::from_min_size(Pos2::ZERO, vec2(960., 600.));
    s.click("top-options");
    s.page(Page::Settings);
    s.click(("preferences", "Изображение"));
    s.page(Page::Graphics);
    let slider = s
        .ctx
        .read_response(egui::Id::unique(("slider", "scale")))
        .unwrap()
        .rect;
    s.at(slider.right_center() - vec2(1., 0.), PointerButton::Primary);
    s.click("preferences-save");
    s.page(Page::Home);
    assert_eq!(Profile::load().scale, 130);
    s.capture("max-home");
    for (index, page, label) in [
        (4usize, Page::Settings, "max-controls"),
        (3usize, Page::Assistant, "max-assistant"),
        (1usize, Page::Connect, "max-join"),
    ] {
        s.click(("row", index));
        s.page(page);
        s.capture(label);
        s.click("back");
        s.page(Page::Home);
    }
    s.click(("row", 0usize));
    s.page(Page::Create);
    s.click(("match-type", 1usize));
    s.click("connect");
    s.page(Page::Lobby);
    s.capture("max-lobby");
    s.click("start");
    s.page(Page::Battle);
    s.wait("field", |c| c.scene.as_ref().is_some_and(|r| !r.busy()));
    s.capture("max-field");
    s.key(Key::B, false);
    s.page(Page::Workshop);
    s.click(("project", "SCOUT"));
    s.wait("bench", |c| c.scene.as_ref().is_some_and(|r| !r.busy()));
    workshop_buttons(s, false);
    s.capture("max-workshop");
    s.click("alter");
    for (w, h) in [(960., 600.), (1024., 768.), (1600., 900.)] {
        s.area = Rect::from_min_size(Pos2::ZERO, vec2(w, h));
        s.idle();
        s.idle();
        workshop_buttons(s, true);
        s.capture(&format!("max-alter-{w}"));
    }
}

fn keyboard(s: &mut Session) {
    // Use real key events in the isolated profile. Enabling shortcuts on
    // the field must not interfere with Tab navigation in the menu.
    let before = s.app.profile.name.clone();
    s.area = Rect::from_min_size(Pos2::ZERO, vec2(960., 600.));
    let name = "Ш".repeat(24);
    for value in [&name, &before] {
        let target = egui::Id::unique("top-profile");
        for _ in 0..15 {
            if s.ctx.memory(|m| m.has_focus(target)) {
                break;
            }
            s.key(Key::Tab, false);
        }
        assert!(s.ctx.memory(|m| m.has_focus(target)));
        if value == &before {
            s.capture("light-keyboard");
        }
        s.key(Key::Enter, false);
        s.page(Page::Profile);
        s.click(("text", "profile-name"));
        s.key(Key::A, true);
        s.frame(vec![Event::Text(value.clone())]);
        s.key(Key::Enter, false);
        s.page(Page::Home);
        assert_eq!(&Profile::load().name, value);
    }
    s.area = Rect::from_min_size(Pos2::ZERO, vec2(1600., 900.));
}

fn field(s: &mut Session) {
    s.click(("row", 0usize));
    s.page(Page::Create);
    s.click(("match-type", 1usize));
    s.click(("capacity", 2usize));
    s.click("connect");
    s.page(Page::Lobby);
    review(s, "dark-lobby");
    s.click("top-theme");
    review(s, "light-lobby");
    s.click("start");
    s.page(Page::Battle);
    s.wait("field", |c| c.scene.as_ref().is_some_and(|r| !r.busy()));
    for name in ["light", "dark"] {
        s.frame(vec![Event::PointerGone]);
        s.capture(&format!("{name}-field"));
        compact_field(s, name);
        s.click(("view", 3usize));
        s.frame(vec![Event::PointerGone]);
        review(s, &format!("{name}-map"));
        s.click(("view", 3usize));
        s.key(Key::B, false);
        s.page(Page::Workshop);
        // Reopening the bench preserves the last tab.
        s.click(("worktab", 0usize));
        s.click(("project", "SCOUT"));
        s.wait("workbench", |c| c.scene.as_ref().is_some_and(|r| !r.busy()));
        s.frame(vec![Event::PointerGone]);
        review(s, &format!("{name}-workshop"));
        for (i, key) in ["storage", "parts", "lines"].into_iter().enumerate() {
            s.click(("worktab", i + 1));
            review(s, &format!("{name}-{key}"));
        }
        s.click("editor-close");
        s.page(Page::Battle);
        s.click("game-menu");
        s.page(Page::Pause);
        review(s, &format!("{name}-pause"));
        if name == "light" {
            s.click("top-theme");
            s.click("resume");
            s.page(Page::Battle);
        }
    }
    s.click("pause-home");
    s.click("confirm-leave");
    s.page(Page::Home);
    s.click(("row", 5usize));
    s.wait("match in library", |c| {
        c.page == Page::Replays && !c.library.is_empty()
    });
    review(s, "dark-library");
    s.click("top-theme");
    review(s, "light-library");
}

// At 960 px the old sampler could miss all three strokes in the menu icon.
fn compact_field(s: &mut Session, theme: &str) {
    let area = s.area;
    s.area = Rect::from_min_size(Pos2::ZERO, vec2(960., 600.));
    s.idle();
    s.idle();
    s.capture(&format!("{theme}-field-960"));
    let button = s
        .ctx
        .read_response(egui::Id::unique("game-menu"))
        .unwrap()
        .interact_rect;
    let interior = button.shrink(2.);
    assert!(interior.is_positive() && s.area.contains_rect(button));
    let image = crate::scene::read_rgba(&s.app.graphics, s.target.as_ref().unwrap());
    let lines = (interior.top().ceil() as usize..interior.bottom() as usize)
        .filter(|&y| {
            (interior.left().ceil() as usize..interior.right() as usize)
                .filter(|&x| {
                    let intensity = image[4 * (y * 960 + x) + 1];
                    if s.app.profile.light {
                        intensity < 172
                    } else {
                        intensity > 110
                    }
                })
                .count()
                >= 3
        })
        .count();
    assert!(lines >= 3, "missing menu icon in {theme} at {button:?}");
    s.area = area;
}
