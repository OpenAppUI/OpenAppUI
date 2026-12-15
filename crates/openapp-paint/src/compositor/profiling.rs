//! Opt-in diagnostic timestamps. No GPU waits; at most 32 readbacks in flight.
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::{Receiver, TryRecvError},
    Arc,
};

/// GPU timestamp sample, excluding Skia work and drawable acquisition.
#[derive(Debug, Clone, Copy)]
pub struct GpuTiming {
    /// Per-window presentation sequence number.
    pub frame: u64,
    /// First compositor draw through final presentation pass, microseconds.
    pub microseconds: f64,
}
const MAX_PENDING: usize = 32;
pub(super) const FEATURES: wgpu::Features = wgpu::Features::TIMESTAMP_QUERY;

pub(super) struct Stamp {
    query: wgpu::QuerySet,
    resolve: wgpu::Buffer,
    readback: wgpu::Buffer,
    frame: u64,
}
impl Stamp {
    pub(super) fn query(&self) -> &wgpu::QuerySet {
        &self.query
    }
    pub(super) fn present_writes(&self, needs_start: bool) -> wgpu::RenderPassTimestampWrites<'_> {
        wgpu::RenderPassTimestampWrites {
            query_set: &self.query,
            beginning_of_pass_write_index: needs_start.then_some(0),
            end_of_pass_write_index: Some(1),
        }
    }
}
struct Pending {
    stamp: Stamp,
    ready: Arc<AtomicBool>,
    done: Option<Receiver<Result<(), wgpu::BufferAsyncError>>>,
    period: f32,
}
#[derive(Default)]
pub(super) struct Profiler {
    pub enabled: bool,
    pending: Vec<Pending>,
    samples: Vec<GpuTiming>,
    pub dropped: u64,
    pending_overflow: u64,
    peak_pending: usize,
    invalid_timestamp: u64,
    mapping_failures: u64,
}
impl Profiler {
    pub(super) fn begin(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        frame: u64,
    ) -> Option<Stamp> {
        self.collect(device, queue);
        if !self.enabled || !device.features().contains(FEATURES) {
            return None;
        }
        if self.pending.len() == MAX_PENDING {
            self.pending_overflow += 1;
            self.dropped += 1;
            return None;
        }
        let stamp = Stamp {
            query: device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("P6 GPU timestamps"),
                ty: wgpu::QueryType::Timestamp,
                count: 2,
            }),
            resolve: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("P6 timestamp resolve"),
                size: 256,
                usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            }),
            readback: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("P6 asynchronous timestamps"),
                size: 16,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            }),
            frame,
        };
        Some(stamp)
    }
    pub(super) fn submitted(&mut self, stamp: Stamp, queue: &wgpu::Queue) {
        let ready = Arc::new(AtomicBool::new(false));
        let signal = ready.clone();
        queue.on_submitted_work_done(move || signal.store(true, Ordering::Release));
        self.peak_pending = self.peak_pending.max(self.pending.len() + 1);
        self.pending.push(Pending {
            stamp,
            ready,
            done: None,
            period: queue.get_timestamp_period(),
        });
    }
    pub(super) fn collect(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        let mut i = 0;
        while i < self.pending.len() {
            if self.pending[i].done.is_none() {
                if !self.pending[i].ready.load(Ordering::Acquire) {
                    i += 1;
                    continue;
                }
                // Resolve only once the measured submission has completed. Metal
                // counter samples can otherwise still be zero at an immediate resolve.
                let p = &mut self.pending[i];
                let mut encoder = device.create_command_encoder(&Default::default());
                encoder.resolve_query_set(&p.stamp.query, 0..2, &p.stamp.resolve, 0);
                encoder.copy_buffer_to_buffer(&p.stamp.resolve, 0, &p.stamp.readback, 0, 16);
                queue.submit([encoder.finish()]);
                let (send, done) = std::sync::mpsc::channel();
                p.stamp
                    .readback
                    .slice(..)
                    .map_async(wgpu::MapMode::Read, move |result| {
                        let _ = send.send(result);
                    });
                p.done = Some(done);
            }
            match self.pending[i].done.as_ref().unwrap().try_recv() {
                Err(TryRecvError::Empty) => {
                    i += 1;
                }
                result => {
                    let p = self.pending.swap_remove(i);
                    if matches!(result, Ok(Ok(()))) {
                        let Ok(data) = p.stamp.readback.slice(..).get_mapped_range() else {
                            self.mapping_failures += 1;
                            self.dropped += 1;
                            continue;
                        };
                        let start = u64::from_ne_bytes(data[..8].try_into().unwrap());
                        let end = u64::from_ne_bytes(data[8..16].try_into().unwrap());
                        if start > 0 && end > start {
                            // Bound completed samples too; callers drain once per frame.
                            if self.samples.len() < 4096 {
                                self.samples.push(GpuTiming {
                                    frame: p.stamp.frame,
                                    microseconds: (end - start) as f64 * f64::from(p.period)
                                        / 1000.,
                                });
                            } else {
                                self.dropped += 1;
                            }
                        } else {
                            self.invalid_timestamp += 1;
                            eprintln!(
                                "[openapp] gpu profiling: invalid timestamp frame={} start={start} end={end}",
                                p.stamp.frame
                            );
                            self.dropped += 1;
                        }
                        drop(data);
                        p.stamp.readback.unmap();
                    } else {
                        self.mapping_failures += 1;
                        self.dropped += 1;
                    }
                }
            }
        }
    }
    #[cfg(any(test, feature = "__test-support"))]
    pub(super) fn diagnostics(&self) -> String {
        format!(
            "dropped={}, pending_overflow={}, invalid_timestamp={}, mapping_failures={}",
            self.dropped, self.pending_overflow, self.invalid_timestamp, self.mapping_failures
        )
    }
    pub(super) fn device_lost(&mut self) {
        self.dropped += self.pending.len() as u64;
        self.pending.clear();
    }
    #[cfg(any(test, feature = "__test-support"))]
    pub(super) fn take(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) -> Vec<GpuTiming> {
        self.collect(device, queue);
        std::mem::take(&mut self.samples)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn p6_gpu_timestamps_complete_asynchronously_and_bound_pending_readbacks() {
        let (_instance, adapter) = super::super::executor::test_adapter();
        assert!(
            adapter.features().contains(FEATURES),
            "P6 GPU timing requires native timestamp support"
        );
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_features: FEATURES,
            ..Default::default()
        }))
        .unwrap();
        let mut profiler = Profiler {
            enabled: true,
            ..Default::default()
        };
        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("P6 timing witness"),
            size: wgpu::Extent3d {
                width: 64,
                height: 64,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = target.create_view(&Default::default());
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("timestamp witness draw"),
            source: wgpu::ShaderSource::Wgsl(
                r#"
            @vertex fn vs(@builtin(vertex_index) i:u32)->@builtin(position) vec4f {
                let p=array(vec2f(-1,-1),vec2f(3,-1),vec2f(-1,3)); return vec4f(p[i],0,1);
            }
            @fragment fn fs()->@location(0) vec4f { return vec4f(1,0,0,1); }
            "#
                .into(),
            ),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: None,
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let mut submitted = 0;
        for frame in 1..=12 {
            let mut encoder = device.create_command_encoder(&Default::default());
            if let Some(stamp) = profiler.begin(&device, &queue, frame) {
                {
                    let attachments = [Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::RED),
                            store: wgpu::StoreOp::Store,
                        },
                    })];
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        color_attachments: &attachments,
                        timestamp_writes: Some(stamp.present_writes(true)),
                        ..Default::default()
                    });
                    pass.set_pipeline(&pipeline);
                    pass.draw(0..3, 0..1);
                }
                queue.submit([encoder.finish()]);
                profiler.submitted(stamp, &queue);
                submitted += 1;
            }
            assert!(profiler.pending.len() <= MAX_PENDING);
        }
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !profiler.pending.is_empty() {
            assert!(
                std::time::Instant::now() < deadline,
                "timestamp callbacks timed out"
            );
            device.poll(wgpu::PollType::Poll).unwrap();
            profiler.collect(&device, &queue);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let samples = profiler.take(&device, &queue);
        assert_eq!(samples.len(), submitted);
        assert_eq!(samples.len() as u64 + profiler.dropped, 12);
        assert!(samples
            .iter()
            .all(|s| s.frame > 0 && s.microseconds.is_finite() && s.microseconds > 0.));
        println!(
            "P6 timestamp readback: {} completed, {} intentionally bounded",
            samples.len(),
            profiler.dropped
        );
    }
}
