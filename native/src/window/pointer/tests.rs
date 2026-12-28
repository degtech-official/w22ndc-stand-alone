use super::*;
use std::cell::RefCell;
use winit::event::{DeviceId, MouseButton};

#[derive(Default)]
struct Screen {
    grab: RefCell<Vec<CursorGrabMode>>,
    restore: RefCell<Vec<Option<Point>>>,
    inactive: bool,
    density: Option<f64>,
    denied: bool,
}
impl Host for Screen {
    fn focused(&self) -> bool {
        !self.inactive
    }
    fn scale(&self) -> f64 {
        self.density.unwrap_or(1.)
    }
    fn grab(&self, mode: CursorGrabMode) -> bool {
        self.grab.borrow_mut().push(mode);
        !self.denied
    }
    fn show(&self, at: Option<Point>) {
        self.restore.borrow_mut().push(at)
    }
}
fn display(scale: f64) -> Region {
    Region {
        size: PhysicalSize::new((1280. * scale) as u32, (720. * scale) as u32),
        scale,
    }
}
fn cursor(mode: CursorGrabMode) -> Pointer {
    Pointer {
        mode,
        ..Pointer::default()
    }
}
fn click() -> WindowEvent {
    WindowEvent::MouseInput {
        device_id: DeviceId::dummy(),
        state: ElementState::Pressed,
        button: MouseButton::Left,
    }
}

#[test]
fn same_hotspot_for_press_drag_and_release_on_scaled_monitors() {
    use egui::{Context, CursorIcon, Event, Modifiers, PointerButton, RawInput, Rect, pos2, vec2};
    let bounds = Rect::from_min_size(egui::Pos2::ZERO, vec2(1280., 720.));
    for scale in [1., 1.5, 2.] {
        let ctx = Context::default();
        let mut mouse = MacMouse::new(bounds, scale);
        for (requested, button, icon) in [
            (pos2(644., 312.), Some(true), CursorIcon::PointingHand),
            (pos2(3000., 308.), None, CursorIcon::Grabbing),
            (pos2(1270., 308.), Some(false), CursorIcon::Crosshair),
            (pos2(1250., 300.), None, CursorIcon::Default),
        ] {
            let at = mouse.move_to(requested);
            let mut input = RawInput {
                screen_rect: Some(bounds),
                focused: true,
                ..Default::default()
            };
            input
                .viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(scale);
            input.events.push(Event::PointerMoved(at));
            if let Some(pressed) = button {
                input.events.push(Event::PointerButton {
                    pos: at,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                });
            }
            let mut frame = ctx.run_ui(input, |ui| {
                assert_eq!(ui.input(|i| i.pointer.latest_pos()), Some(at));
                assert_eq!(
                    ui.input(|i| i.pointer.primary_down()),
                    matches!(icon, CursorIcon::PointingHand | CursorIcon::Grabbing)
                );
                ui.ctx().set_cursor_icon(icon);
                mouse.paint(ui.ctx(), false);
            });
            frame.textures_delta.clear();
            assert_eq!(frame.platform_output.cursor_icon, CursorIcon::None);
            assert!(!frame.shapes.is_empty());
            assert!(bounds.contains(at));
            assert_eq!(at.x, requested.x.min(1280. - 1. / scale));
        }
    }
}

#[test]
fn platform_grab_filters_only_the_fixed_hardware_pointer() {
    let host = Screen::default();
    let mut p = Pointer::default();
    p.sync(&host, true, true, display(1.).size);
    let moved = WindowEvent::CursorMoved {
        device_id: DeviceId::dummy(),
        position: Point::new(320., 120.),
    };
    let left = WindowEvent::CursorLeft {
        device_id: DeviceId::dummy(),
    };
    assert!(p.input(&host, &moved));
    assert!(p.held);
    assert_eq!(p.relative(), cfg!(target_os = "macos"));
    assert_eq!(p.input(&host, &moved), !p.relative());
    assert_eq!(p.input(&host, &left), !p.relative());
    p.escape(&host);
    assert!(p.input(&host, &moved));
    assert!(p.input(&host, &left));
    assert!(!p.held);
}

#[test]
fn desktop_and_windowed_do_not_acquire_or_warp() {
    let host = Screen::default();
    let mut p = cursor(CursorGrabMode::Locked);
    p.configure(&host, None, true);
    p.moved(&host, Point::new(-8., 8.));
    p.input(&host, &click());
    p.configure(&host, Some(display(2.)), true);
    assert!(!p.held);
    assert!(p.motion((100., 100.)).is_none());
    p.moved(&host, Point::new(54., 60.));
    assert!(p.held);
    p.configure(&host, None, false);
    p.moved(&host, Point::new(3000., 2000.));
    p.input(&host, &click());
    assert_eq!(
        *host.grab.borrow(),
        [CursorGrabMode::Locked, CursorGrabMode::None]
    );
    assert_eq!(*host.restore.borrow(), [None]);
}

#[test]
fn retina_moves_in_points_with_clipped_edges_and_no_debt() {
    for scale in [1., 1.5, 2.] {
        let host = Screen::default();
        let mut p = cursor(CursorGrabMode::Locked);
        let area = display(scale);
        let from = Point::new(100., 300.);
        p.moved(&host, from);
        p.configure(&host, Some(area), true);
        assert!(p.held);
        let exact = Point::new(100. + 12.25 * scale, 300. - 23. * scale);
        assert_eq!(p.motion((12.25, -23.)), Some(exact));
        // The fixed physical pointer also generates native movement events.
        assert!(!p.moved(&host, from));
        assert_eq!(p.position, Some(exact));
        let end = Point::new(f64::from(area.size.width - 1), f64::from(area.size.height - 1));
        assert_eq!(p.motion((40_000., 40_000.)), Some(end));
        assert_eq!(p.motion((40_000., 40_000.)), None);
        assert_eq!(
            p.motion((-1., -1.)),
            Some(Point::new(end.x - scale, end.y - scale))
        );
        assert_eq!(p.motion((-40_000., -40_000.)), Some(Point::new(0., 0.)));
        assert_eq!(p.motion((1., 1.)), Some(Point::new(scale, scale)));
        assert_eq!(p.motion((f64::NAN, f64::INFINITY)), None);
        p.configure(&host, None, true);
        assert_eq!(*host.restore.borrow(), [Some(Point::new(scale, scale))]);
    }
}

#[test]
fn focus_changes_geometry_and_close_release_once_without_warping_other_apps() {
    for event in [
        WindowEvent::Focused(false),
        WindowEvent::Occluded(true),
        WindowEvent::Moved(Default::default()),
        WindowEvent::Resized(PhysicalSize::new(0, 0)),
        WindowEvent::CloseRequested,
        WindowEvent::Destroyed,
    ] {
        let host = Screen::default();
        let mut p = cursor(CursorGrabMode::Locked);
        p.moved(&host, Point::new(420., 33.));
        p.configure(&host, Some(display(1.)), true);
        assert!(p.input(&host, &event));
        assert!(!p.held);
        p.reset(&host);
        p.configure(&host, Some(display(1.)), true);
        assert!(!p.held);
        assert_eq!(
            *host.grab.borrow(),
            [CursorGrabMode::Locked, CursorGrabMode::None]
        );
        assert_eq!(*host.restore.borrow(), [None]);
    }
}

#[test]
fn escape_frees_mouse_even_when_ui_dismisses_only_a_popup() {
    let host = Screen::default();
    let mut p = cursor(CursorGrabMode::Locked);
    p.configure(&host, Some(display(1.)), true);
    p.moved(&host, Point::new(324., 120.));
    p.motion((24., 5.));
    p.escape(&host);
    p.configure(&host, Some(display(1.)), true);
    p.moved(&host, Point::new(20., 32.));
    assert!(!p.held);
    assert_eq!(*host.restore.borrow(), [Some(Point::new(348., 125.))]);
    p.input(&host, &click());
    assert!(p.held);
    p.escape(&host);
    p.configure(&host, None, true);
    p.configure(&host, Some(display(1.)), true);
    assert!(p.held);
}

#[test]
fn native_grab_uses_absolute_events_and_failed_grab_remains_usable() {
    for denied in [true, false] {
        let host = Screen {
            denied,
            ..Screen::default()
        };
        let mut p = cursor(CursorGrabMode::Confined);
        p.moved(&host, Point::new(20., 33.));
        for _ in 0..50 {
            p.configure(&host, Some(display(1.)), true);
            assert!(p.moved(&host, Point::new(410., 600.)));
            assert_eq!(p.motion((32., 1.)), None);
        }
        assert_eq!(p.held, !denied);
        assert_eq!(host.grab.borrow().len(), 1);
        p.reset(&host);
        assert!(host.restore.borrow().is_empty());
    }
}

/// Send movement through the Mac path during the off-screen GPU test.
pub(crate) struct MacMouse(Pointer);
impl MacMouse {
    pub(crate) fn new(view: egui::Rect, density: f32) -> Self {
        let host = Screen {
            density: Some(density.into()),
            ..Screen::default()
        };
        let mut p = cursor(CursorGrabMode::Locked);
        let pixels = view.size() * density;
        p.moved(
            &host,
            Point::new((pixels.x * 0.5).into(), (pixels.y * 0.5).into()),
        );
        p.sync(
            &host,
            true,
            true,
            PhysicalSize::new(pixels.x as u32, pixels.y as u32),
        );
        assert!(p.relative());
        Self(p)
    }
    pub(crate) fn move_to(&mut self, requested: egui::Pos2) -> egui::Pos2 {
        let p = &mut self.0;
        let scale = p.region.unwrap().scale;
        let from = p.position.unwrap();
        let delta = (
            f64::from(requested.x) - from.x / scale,
            f64::from(requested.y) - from.y / scale,
        );
        let to = p.motion(delta).unwrap_or(from);
        egui::pos2((to.x / scale) as f32, (to.y / scale) as f32)
    }
    pub(crate) fn paint(&mut self, ctx: &egui::Context, hostile: bool) {
        self.0.paint(ctx, hostile)
    }
}

#[test]
fn acquisition_requires_a_live_focused_fullscreen_view() {
    let size = display(1.).size;
    for mode in [CursorGrabMode::Locked, CursorGrabMode::Confined] {
        let mut p = cursor(mode);
        let mut host = Screen::default();
        p.moved(&host, Point::new(322., 45.));
        p.sync(&host, true, false, size);
        p.sync(&host, false, true, size);
        p.sync(&host, true, true, PhysicalSize::new(0, 0));
        host.inactive = true;
        p.sync(&host, true, true, size);
        assert!(host.grab.borrow().is_empty());
        host.inactive = false;
        p.sync(&host, true, true, size);
        assert!(p.held);
        p.sync(&host, false, true, size);
        assert!(!p.held);
        p.sync(&host, true, true, size);
        assert!(p.held);
        p.sync(&host, true, false, size);
        assert!(!p.held);
        assert_eq!(
            *host.grab.borrow(),
            [mode, CursorGrabMode::None, mode, CursorGrabMode::None]
        );
    }
}
