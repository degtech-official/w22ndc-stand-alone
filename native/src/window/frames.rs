//! A hidden or temporarily unavailable surface can skip presentation. The
//! 3D pass has its own submission, so surface latency alone cannot bound the
//! number of old scenes and upload buffers waiting for the GPU.
use std::sync::{
    Arc,
    atomic::{AtomicU8, Ordering::Relaxed},
};

const LIMIT: u8 = 2;

pub(super) struct Frames {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pending: Pending,
}
impl Frames {
    pub(super) fn new(graphics: &egui_wgpu::RenderState) -> Self {
        Self {
            device: graphics.device.clone(),
            queue: graphics.queue.clone(),
            pending: Pending::default(),
        }
    }

    pub(super) fn ready(&self) -> bool {
        self.pending.available(|| {
            // Callbacks also run on submit. Poll only if we cannot submit yet.
            let _ = self.device.poll(wgpu::PollType::Poll);
        })
    }

    pub(super) fn submitted(&self) {
        self.queue.on_submitted_work_done(self.pending.completion());
    }
}

#[derive(Default)]
struct Pending(Arc<AtomicU8>);
impl Pending {
    fn available(&self, poll: impl FnOnce()) -> bool {
        if self.0.load(Relaxed) < LIMIT {
            return true;
        }
        poll();
        self.0.load(Relaxed) < LIMIT
    }

    // Only the window thread submits. A completion callback can only free
    // space. No other state is exchanged with that thread.
    fn completion(&self) -> impl FnOnce() + Send + 'static {
        let count = self.0.clone();
        let before = count.fetch_add(1, Relaxed);
        debug_assert!(before < LIMIT);
        move || {
            count.fetch_sub(1, Relaxed);
        }
    }
}

#[cfg(test)]
#[test]
fn presentation_skips_never_grow_the_render_queue() {
    let flights = Pending::default();
    let first = flights.completion();
    assert!(flights.available(|| panic!("no polling when there is room")));
    let second = flights.completion();
    for _ in 0..600 {
        assert!(!flights.available(|| {}));
    }
    assert!(flights.available(first));
    let third = flights.completion();
    assert!(!flights.available(|| {}));
    second();
    third();
    assert!(flights.available(|| panic!("the queue is empty")));
    assert_eq!(flights.0.load(Relaxed), 0);
}
