//! Keep the pointer inside the actual fullscreen playing surface. The OS
//! still owns focus and app switching. No desktop-wide mouse hooks.
use winit::{
    dpi::{PhysicalPosition, PhysicalSize},
    event::{ElementState, WindowEvent},
    keyboard::{Key, NamedKey},
    window::{CursorGrabMode, Window},
};

mod icon;
#[cfg(test)]
pub(crate) mod tests;

type Point = PhysicalPosition<f64>;

pub(super) trait Host {
    fn focused(&self) -> bool;
    fn scale(&self) -> f64;
    fn grab(&self, mode: CursorGrabMode) -> bool;
    fn show(&self, at: Option<Point>);
}

impl Host for Window {
    fn focused(&self) -> bool {
        self.has_focus()
    }
    fn scale(&self) -> f64 {
        self.scale_factor()
    }
    fn grab(&self, mode: CursorGrabMode) -> bool {
        if self.set_cursor_grab(mode).is_err() {
            return false;
        }
        // Focus may return before egui sees a frame with a visible cursor.
        if mode == CursorGrabMode::Locked {
            self.set_cursor_visible(false);
        }
        true
    }
    fn show(&self, at: Option<Point>) {
        // Only hand the hotspot back inside our own foreground window.
        if let Some(at) = at
            && self.has_focus()
        {
            let _ = self.set_cursor_position(at);
        }
        self.set_cursor_visible(true);
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Region {
    size: PhysicalSize<u32>,
    scale: f64,
}

impl Region {
    fn contains(self, point: Point) -> bool {
        (0.0..self.size.width as f64).contains(&point.x) && (0.0..self.size.height as f64).contains(&point.y)
    }

    fn translated(self, from: Point, (dx, dy): (f64, f64)) -> Point {
        // NSEvent deltas are in points. Keep the fractional remainder inside
        // the display, but discard excess travel beyond an edge immediately.
        let axis = |p: f64, d: f64, size: u32| {
            if d.is_finite() {
                (p + d * self.scale).clamp(0., f64::from(size - 1))
            } else {
                p
            }
        };
        Point::new(
            axis(from.x, dx, self.size.width),
            axis(from.y, dy, self.size.height),
        )
    }
}

pub(super) struct Pointer {
    mode: CursorGrabMode,
    icons: icon::Icons,
    position: Option<Point>,
    region: Option<Region>,
    held: bool,
    until_click: bool,
}

impl Default for Pointer {
    fn default() -> Self {
        Self {
            // Confined is unsupported on AppKit. Lock the OS hotspot there
            // and feed one bounded pointer to the entire UI, including clicks.
            mode: if cfg!(target_os = "macos") {
                CursorGrabMode::Locked
            } else {
                CursorGrabMode::Confined
            },
            icons: Default::default(),
            position: None,
            region: None,
            held: false,
            until_click: false,
        }
    }
}

impl Pointer {
    pub(super) fn sync(&mut self, w: &impl Host, playing: bool, fullscreen: bool, size: PhysicalSize<u32>) {
        let focused = w.focused();
        let region =
            (playing && fullscreen && focused && size.width > 0 && size.height > 0).then(|| Region {
                size,
                scale: w.scale(),
            });
        self.configure(w, region, focused && fullscreen);
    }

    fn configure(&mut self, host: &impl Host, region: Option<Region>, restore: bool) {
        if self.region != region {
            self.release(host, restore && region.is_none());
            self.region = region;
            self.until_click = false;
        }
        self.arm(host)
    }

    fn arm(&mut self, host: &impl Host) {
        if !self.held
            && !self.until_click
            && let (Some(region), Some(at)) = (self.region, self.position)
            && region.contains(at)
        {
            self.held = host.grab(self.mode);
            // Do not retry every frame if the OS is declining the request.
            self.until_click = !self.held;
        }
    }

    fn release(&mut self, host: &impl Host, restore: bool) {
        if std::mem::take(&mut self.held) {
            host.grab(CursorGrabMode::None);
            if self.mode == CursorGrabMode::Locked {
                host.show(if restore { self.position } else { None });
            }
        }
    }

    pub(super) fn reset(&mut self, host: &impl Host) {
        self.release(host, false);
        self.region = None;
        self.position = None;
        self.until_click = false;
    }

    fn escape(&mut self, host: &impl Host) {
        if self.region.is_some() {
            self.release(host, true);
            // Escape may only dismiss an order or the journal. In that case
            // leave the pointer free until a new click inside the game.
            self.until_click = true;
        }
    }

    fn relative(&self) -> bool {
        self.held && self.mode == CursorGrabMode::Locked
    }

    fn moved(&mut self, host: &impl Host, at: Point) -> bool {
        if self.relative() {
            return false;
        }
        self.position = Some(at);
        self.arm(host);
        true
    }

    pub(super) fn input(&mut self, w: &impl Host, event: &WindowEvent) -> bool {
        match event {
            WindowEvent::CursorMoved { position, .. } => return self.moved(w, *position),
            WindowEvent::CursorLeft { .. } if self.relative() => return false,
            WindowEvent::CursorLeft { .. } => self.position = None,
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                ..
            } => {
                self.until_click = false;
                self.arm(w);
            }
            WindowEvent::KeyboardInput { event, .. }
                if event.state.is_pressed() && event.logical_key == Key::Named(NamedKey::Escape) =>
            {
                self.escape(w)
            }
            WindowEvent::Focused(false)
            | WindowEvent::Occluded(true)
            | WindowEvent::CloseRequested
            | WindowEvent::Destroyed
            | WindowEvent::Resized(_)
            | WindowEvent::Moved(_)
            | WindowEvent::ScaleFactorChanged { .. } => self.reset(w),
            _ => (),
        }
        true
    }

    pub(super) fn motion(&mut self, delta: (f64, f64)) -> Option<Point> {
        if !self.relative() {
            return None;
        }
        let from = self.position?;
        let to = self.region?.translated(from, delta);
        self.position = Some(to);
        (from != to).then_some(to)
    }

    pub(super) fn paint(&mut self, ctx: &egui::Context, hostile: bool) {
        self.icons.paint(ctx, self.relative(), hostile);
    }
}
