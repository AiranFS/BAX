// 移植自 lastseen-rs/crates/overlay/src/lib.rs，来源与改动见扩展 NOTICE.md。
//! Read-only scene consumer. All Win32 and graphics objects stay on their owning thread.
mod coverage;
mod graphics;
mod paint;
mod window;

use crate::overlay::{
    graphics::Graphics,
    window::{View, Window},
};
use crate::tracker::{PipelineHandles, RenderSmoother};
use std::{
    collections::VecDeque,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize},
        UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext},
    },
    core::Result,
};

pub struct OverlayHandle {
    shutdown: Arc<AtomicBool>,
    worker: JoinHandle<()>,
}

impl OverlayHandle {
    pub fn stop(self) {
        self.shutdown.store(true, Ordering::Release);
        self.worker.thread().unpark();
        if self.worker.join().is_err() {
            tracing::error!("叠加层线程异常退出");
        }
    }
}

pub fn start_overlay_thread(handles: PipelineHandles) -> OverlayHandle {
    let shutdown = handles.shutdown.clone();
    let worker = thread::Builder::new()
        .name("lastseen-overlay".into())
        .spawn(move || {
            if let Err(err) = run(&handles) {
                tracing::error!(%err, "叠加层初始化失败");
            }
        })
        .expect("创建叠加层渲染线程失败");
    OverlayHandle { shutdown, worker }
}

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

struct Submissions<'a> {
    handles: &'a PipelineHandles,
    times: VecDeque<Instant>,
    count: u64,
    last_ms: f32,
}

impl Submissions<'_> {
    fn record(&mut self, ms: f32, dirty: Vec<[f32; 4]>) {
        let now = Instant::now();
        self.times.push_back(now);
        // Keep the sample just before the one-second boundary, even at 1 FPS.
        while self
            .times
            .get(1)
            .is_some_and(|t| now.duration_since(*t) >= Duration::from_secs(1))
        {
            self.times.pop_front();
        }
        let span = now.duration_since(self.times[0]).as_secs_f32();
        let fps = if span > 0.0 {
            (self.times.len() - 1) as f32 / span
        } else {
            0.0
        };
        self.count = self.count.saturating_add(1);
        self.last_ms = ms;
        self.handles.dirty.store(Arc::new(dirty));
        self.handles.render.store(Arc::new((ms, fps, self.count)));
    }

    fn clear(&mut self) {
        self.times.clear();
        self.handles.dirty.store(Arc::new(Vec::new()));
        self.handles
            .render
            .store(Arc::new((self.last_ms, 0.0, self.count)));
    }
}

impl Drop for Submissions<'_> {
    fn drop(&mut self) {
        self.clear();
    }
}

fn run(h: &PipelineHandles) -> Result<()> {
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let _com = Apartment;
    let (last_ms, _, count) = **h.render.load();
    let mut submissions = Submissions {
        handles: h,
        times: VecDeque::new(),
        count,
        last_ms,
    };
    submissions.clear();
    let mut window = Window::new()?;
    let mut graphics: Option<Graphics> = None;
    let mut smoother = RenderSmoother::new();
    let mut previous = None;
    let mut retry = Instant::now();
    let mut deadline = retry;
    while !h.shutdown.load(Ordering::Acquire) && window.pump() {
        let start = Instant::now();
        let cfg = h.config.load_full();
        let scene = h.scene.load_full();
        let geometry = h.geometry.load_full();
        let view = geometry
            .as_ref()
            .as_ref()
            .filter(|_| cfg.overlay.enabled && scene.overlay_enabled && start >= retry)
            .and_then(|g| View::current(g, &cfg.window));
        let Some(view) = view else {
            if previous.take().is_some() {
                window.hide();
                submissions.clear();
                smoother.clear();
            }
            thread::park_timeout(Duration::from_millis(25));
            deadline = Instant::now();
            continue;
        };
        let source = (view.target, scene.width, scene.height);
        if previous != Some(source) {
            smoother.clear();
            previous = Some(source);
        }
        let frame = (|| -> Result<bool> {
            if graphics.is_none() {
                graphics = Some(Graphics::new(window.hwnd, view)?);
            }
            let Some(gpu) = &mut graphics else {
                return Ok(false);
            };
            let now = h.epoch.elapsed().as_secs_f64();
            let scene = smoother.smooth_scene(
                &scene,
                now,
                cfg.tracker.render_smooth_alpha,
                cfg.tracker.render_max_extrap_sec,
            );
            let elapsed = (now - scene.timestamp_sec).max(0.0) as f32;
            let dirty = gpu.draw(&scene, view, elapsed)?;
            // A device rebuild or resize can span a focus change, so recheck before showing.
            if h.shutdown.load(Ordering::Acquire)
                || !h.config.load().overlay.enabled
                || !h.scene.load().overlay_enabled
                || h.geometry
                    .load()
                    .as_ref()
                    .as_ref()
                    .and_then(|g| View::current(g, &cfg.window))
                    != Some(view)
            {
                return Ok(false);
            }
            window.show(view)?;
            if let Some(ms) = gpu.present()?
                && window.visible()
            {
                submissions.record(ms, dirty);
                return Ok(true);
            }
            Ok(false)
        })();
        if !matches!(frame, Ok(true)) {
            window.hide();
            submissions.clear();
            previous = None;
            if let Err(err) = frame {
                tracing::warn!(%err, "叠加层绘制失败，将重建图形设备");
                graphics = None;
                retry = Instant::now() + Duration::from_millis(500);
            } else {
                retry = Instant::now() + Duration::from_millis(15);
            }
        }
        let period = Duration::from_secs_f64(1.0 / f64::from(cfg.overlay.target_fps.clamp(1, 360)));
        deadline += period;
        if deadline <= Instant::now() {
            deadline = Instant::now() + period;
        }
        // Pump and recheck visibility even when a very low render rate is configured.
        while !h.shutdown.load(Ordering::Acquire) && Instant::now() < deadline {
            thread::park_timeout(
                deadline
                    .saturating_duration_since(Instant::now())
                    .min(Duration::from_millis(16)),
            );
            if !window.pump() {
                return Ok(());
            }
            if h.geometry
                .load()
                .as_ref()
                .as_ref()
                .and_then(|g| View::current(g, &cfg.window))
                != Some(view)
                || !h.config.load().overlay.enabled
                || !h.scene.load().overlay_enabled
            {
                deadline = Instant::now();
                break;
            }
        }
    }
    window.hide();
    Ok(())
}
