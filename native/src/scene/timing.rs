//! Sample scene passes without blocking the CPU. At most one asynchronous
//! readback (two timestamps) is outstanding. Unavailable timestamps are not
//! fabricated from the refresh rate.
use crossbeam_channel::{Receiver, Sender, bounded};
use wgpu::*;

pub(super) struct Timer {
    pub query: QuerySet,
    resolve: Buffer,
    read: Buffer,
    period: f32,
    ready: Receiver<bool>,
    send: Sender<bool>,
    busy: bool,
    frame: u64,
    pub last: Option<f32>,
}
impl Timer {
    pub fn new(device: &Device, queue: &Queue) -> Option<Self> {
        if !device.features().contains(Features::TIMESTAMP_QUERY) {
            return None;
        }
        let period = queue.get_timestamp_period() * 1e-6;
        if !period.is_finite() || period <= 0. {
            return None;
        }
        let query = device.create_query_set(&QuerySetDescriptor {
            label: Some("scene time"),
            ty: QueryType::Timestamp,
            count: 2,
        });
        let make = |usage| {
            device.create_buffer(&BufferDescriptor {
                label: Some("pass time"),
                usage,
                size: 16,
                mapped_at_creation: false,
            })
        };
        let resolve = make(BufferUsages::QUERY_RESOLVE | BufferUsages::COPY_SRC);
        let read = make(BufferUsages::MAP_READ | BufferUsages::COPY_DST);
        let (send, ready) = bounded(1);
        Some(Self {
            query,
            resolve,
            read,
            period,
            send,
            ready,
            busy: false,
            frame: 0,
            last: None,
        })
    }
    pub fn start(&mut self, device: &Device, enabled: bool) -> bool {
        self.frame += 1;
        if self.busy {
            // Poll only, never wait on a fence in the game loop.
            let _ = device.poll(PollType::Poll);
            if let Ok(ok) = self.ready.try_recv() {
                self.busy = false;
                if ok {
                    let Ok(bytes) = self.read.slice(..).get_mapped_range() else {
                        self.read.unmap();
                        return false;
                    };
                    let a = u64::from_ne_bytes(bytes[0..8].try_into().unwrap());
                    let b = u64::from_ne_bytes(bytes[8..16].try_into().unwrap());
                    drop(bytes);
                    self.read.unmap();
                    let ms = b.saturating_sub(a) as f32 * self.period;
                    if ms > 0. && ms.is_finite() && ms < 1000. {
                        self.last = Some(ms)
                    }
                }
            }
        }
        enabled && !self.busy && self.frame.is_multiple_of(5)
    }
    pub fn resolve(&mut self, encoder: &mut CommandEncoder) {
        encoder.resolve_query_set(&self.query, 0..2, &self.resolve, 0);
        encoder.copy_buffer_to_buffer(&self.resolve, 0, &self.read, 0, 16);
        let tx = self.send.clone();
        encoder.map_buffer_on_submit(&self.read, MapMode::Read, .., move |r| {
            let _ = tx.try_send(r.is_ok());
        });
        self.busy = true;
    }
}
