//! Labs › Edge glow (Linux): while Hex records, light in the desktop theme's
//! border color lines the inside of the focused window's bottom edge. Its
//! top is a soft wave that drifts sideways, swelling and rippling out with the
//! voice, and from each bottom corner a tapering wedge climbs the side. Once
//! the recording ends a bright crest sweeps across until the dictation is
//! pasted, then the glow fades.
//!
//! One click-through, full-screen overlay on the window's display draws it
//! (`edge_glow.wgsl`), so following the window is a uniform change, never a
//! surface resize. On Hyprland (`hyprland`) the glow snaps to the focused
//! window every frame, fades out and back in when focus moves rather than
//! sliding across the screen, draws only while its overlay is on the
//! window's own display (reopening there when it isn't), and draws nothing
//! with no window focused. Elsewhere it lines the bottom of the display. It
//! runs beside the HUD, whatever the HUD's position, and only while the lab
//! is on.

mod hyprland;
mod theme;

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use rune::compose::{Compositor, DeviceKey, Frame};
use rune::{
    Cx, El, OverlayHandle, OverlayInput, OverlayOptions, OverlayPlacement, OverlaySpec, el,
};

static GLOW: OnceLock<OverlayHandle<Glow>> = OnceLock::new();
/// The newest listener's generation: an older listener's reports stop counting.
static GENERATION: AtomicU64 = AtomicU64::new(0);

/// How often the glow asks Hyprland where the focused window is: each frame
/// at 60 Hz, so a dragged window carries its glow with it.
const TRACK_EVERY: Duration = Duration::from_millis(16);
const FADE_IN: f32 = 0.18;
/// The fade when a recording ends, and the quicker one before a jump.
const FADE_OUT: f32 = 0.35;
const FADE_JUMP: f32 = 0.06;
/// How long the glow stays out after focus moves or a window jumps, while
/// Hyprland animates the window to where it already reports it.
const SETTLE: f32 = 0.22;
/// A move larger than this between two looks is a jump, not a drag (points).
const JUMP: f32 = 48.0;
/// How long after the glow goes idle its overlay is hidden: the fade-out.
const HIDE_AFTER: Duration = Duration::from_millis(420);
/// Between reopenings on another display, and before showing again.
const REOPEN_EVERY: f32 = 0.5;
const REOPEN_AFTER: Duration = Duration::from_millis(40);
/// The quietest and loudest speech, dBFS, mapped to a level of 0 and 1.
const QUIET_DB: f32 = -55.0;
const LOUD_DB: f32 = -15.0;
/// How often the newest level moves one step out from the center.
const RIPPLE_STEP: f32 = 0.07;
/// The glow's strongest opacity at the edge.
const MAX_ALPHA: f32 = 0.82;

/// A new listener's generation, for its reports.
pub(crate) fn generation() -> u64 {
    GENERATION.fetch_add(1, Ordering::AcqRel) + 1
}

/// A listener's state: whether it records, and whether dictations it
/// submitted are still being transcribed or pasted.
pub(crate) fn report(generation: u64, recording: bool, processing: bool) {
    if generation != GENERATION.load(Ordering::Acquire) {
        return;
    }
    let Some(glow) = GLOW.get() else { return };
    let phase = if !crate::labs::edge_glow() {
        Phase::Idle
    } else if recording {
        Phase::Recording
    } else if processing {
        Phase::Processing
    } else {
        Phase::Idle
    };
    glow.update(move |glow, _| glow.set_phase(phase));
}

/// Captured audio while recording, for the glow's swell.
pub(crate) fn meter(generation: u64, samples: &[f32]) {
    if generation != GENERATION.load(Ordering::Acquire) || samples.is_empty() {
        return;
    }
    let Some(glow) = GLOW.get() else { return };
    let level = level(samples);
    glow.update_if(move |glow, _| {
        glow.heard = level;
        false
    });
}

/// The samples' loudness as 0..1: their RMS around the mean, in dBFS,
/// mapped from `QUIET_DB` to `LOUD_DB`.
fn level(samples: &[f32]) -> f32 {
    let count = samples.len() as f32;
    let mean = samples.iter().sum::<f32>() / count;
    let power = samples.iter().map(|s| (s - mean) * (s - mean)).sum::<f32>() / count;
    let db = 10.0 * power.max(1e-12).log10();
    ((db - QUIET_DB) / (LOUD_DB - QUIET_DB)).clamp(0.0, 1.0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Idle,
    Recording,
    Processing,
}

/// A rect in logical points from the overlay's display's top-left.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Rect {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

impl Rect {
    fn jumped_from(&self, other: &Rect) -> bool {
        (self.x - other.x).abs() > JUMP
            || (self.y - other.y).abs() > JUMP
            || (self.width - other.width).abs() > JUMP
            || (self.height - other.height).abs() > JUMP
    }
}

/// Where the glow draws.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Spot {
    /// Nowhere: not known yet, no window focused, or the overlay is on
    /// another display than the window.
    Nowhere,
    /// The focused window; square corners when it fills the display.
    Window { rect: Rect, square: bool },
    /// No way to find the window (not Hyprland): the display's own edge.
    Display,
}

pub(crate) struct Glow {
    phase: Phase,
    this: Option<OverlayHandle<Glow>>,
    shown: bool,
    /// Where the glow should be, and where it draws: they differ only while
    /// a jump's fade-out finishes in the old place.
    target: Spot,
    drawn: Spot,
    /// The focused window's address at the last look.
    window: Option<String>,
    /// The glow stays out until `time` passes this, after a jump.
    settle_until: f32,
    /// When the overlay was last reopened on another display.
    reopened: Option<f32>,
    radius: f32,
    colors: theme::Colors,
    /// The newest meter's level, and its smoothed follower.
    heard: f32,
    level: f32,
    processing: f32,
    opacity: f32,
    time: f32,
    /// The last eight smoothed levels, newest first, and the time since the
    /// newest moved out one step.
    ripples: [f32; 8],
    ripple_clock: f32,
    /// The tracker thread keeps asking while this is true.
    tracking: Arc<AtomicBool>,
    animating: Arc<AtomicBool>,
}

impl Glow {
    fn set_phase(&mut self, phase: Phase) {
        if self.phase == phase {
            return;
        }
        self.phase = phase;
        match phase {
            Phase::Idle => self.schedule_hide(),
            Phase::Recording | Phase::Processing if !self.shown => self.begin(),
            _ => {}
        }
    }

    /// Opens the overlay (layer-shell puts it on the focused display, where
    /// Hyprland's focused window is) and starts following the window.
    fn begin(&mut self) {
        let Some(this) = self.this.clone() else {
            return;
        };
        self.colors = theme::current();
        self.target = Spot::Nowhere;
        self.drawn = Spot::Nowhere;
        self.window = None;
        self.settle_until = 0.0;
        self.reopened = None;
        self.opacity = 0.0;
        self.heard = 0.0;
        self.level = 0.0;
        self.ripples = [0.0; 8];
        self.shown = true;
        self.animating.store(true, Ordering::Release);
        this.show();
        let tracking = Arc::new(AtomicBool::new(true));
        self.tracking.store(false, Ordering::Release);
        self.tracking = tracking.clone();
        let _ = std::thread::Builder::new()
            .name("edge-glow".into())
            .spawn(move || track(this, tracking));
    }

    /// Hides the overlay once its fade-out has had time to draw, unless a
    /// new recording took it over meanwhile.
    fn schedule_hide(&self) {
        let Some(this) = self.this.clone() else {
            return;
        };
        let _ = std::thread::Builder::new()
            .name("edge-glow-hide".into())
            .spawn(move || {
                std::thread::sleep(HIDE_AFTER);
                let handle = this.clone();
                this.update(move |glow, _| {
                    if glow.phase == Phase::Idle && glow.shown {
                        glow.shown = false;
                        glow.tracking.store(false, Ordering::Release);
                        glow.animating.store(false, Ordering::Release);
                        handle.hide();
                    }
                });
            });
    }

    /// Hides the overlay and shows it again a moment later, so layer-shell
    /// opens it anew on the focused display.
    fn reopen(&mut self) {
        if self
            .reopened
            .is_some_and(|at| self.time - at < REOPEN_EVERY)
        {
            return;
        }
        let Some(this) = self.this.clone() else {
            return;
        };
        self.reopened = Some(self.time);
        this.hide();
        let _ = std::thread::Builder::new()
            .name("edge-glow-reopen".into())
            .spawn(move || {
                std::thread::sleep(REOPEN_AFTER);
                let handle = this.clone();
                this.update(move |glow, _| {
                    if glow.shown {
                        handle.show();
                    }
                });
            });
    }

    /// What the tracker saw: Hyprland's focused window and the overlay's
    /// display, or `None` where Hyprland can't be asked.
    fn located(&mut self, sight: Option<hyprland::Sight>, radius: Option<f32>) {
        if let Some(radius) = radius {
            self.radius = radius;
        }
        let Some(sight) = sight else {
            self.target = Spot::Display;
            return;
        };
        let Some(focused) = sight.focused else {
            self.window = None;
            self.target = Spot::Nowhere;
            return;
        };
        match sight.overlay {
            Some(overlay) if overlay == focused.monitor => {}
            Some(_) => {
                // On another display than the window: draw nothing there,
                // and reopen where focus is now.
                self.target = Spot::Nowhere;
                self.reopen();
                return;
            }
            None => {
                // Not mapped yet (just shown or reopening).
                self.target = Spot::Nowhere;
                return;
            }
        }
        let rect = Rect {
            x: focused.x,
            y: focused.y,
            width: focused.width,
            height: focused.height,
        };
        // A tiled window that jumps is being slid there by the layout,
        // which reports where it will end; a floating one is dragged, and
        // is where it says.
        let moved = match self.target {
            Spot::Window { rect: last, .. } => !focused.floating && rect.jumped_from(&last),
            _ => false,
        };
        let refocused = self.window.as_deref() != Some(focused.address.as_str());
        if (refocused || moved) && self.window.is_some() {
            self.settle_until = self.time + SETTLE;
        }
        self.window = Some(focused.address);
        self.target = Spot::Window {
            rect,
            square: focused.fullscreen,
        };
    }

    /// Moves the glow on by `dt` seconds.
    fn step(&mut self, dt: f32) {
        self.time += dt;
        let heard = if self.phase == Phase::Recording {
            self.heard
        } else {
            0.0
        };
        let rate = if heard > self.level { 0.06 } else { 0.25 };
        self.level += (heard - self.level) * (1.0 - (-dt / rate).exp());
        let processing = if self.phase == Phase::Processing {
            1.0
        } else {
            0.0
        };
        self.processing += (processing - self.processing) * (1.0 - (-dt / 0.2).exp());
        self.ripple_clock += dt;
        while self.ripple_clock >= RIPPLE_STEP {
            self.ripple_clock -= RIPPLE_STEP;
            self.ripples.rotate_right(1);
            self.ripples[0] = self.level;
        }

        let settling = self.time < self.settle_until;
        let visible = self.phase != Phase::Idle && self.target != Spot::Nowhere && !settling;
        self.opacity = if visible {
            (self.opacity + dt / FADE_IN).min(1.0)
        } else {
            let fade = if self.phase == Phase::Idle {
                FADE_OUT
            } else {
                FADE_JUMP
            };
            (self.opacity - dt / fade).max(0.0)
        };
        // A jump fades out where the glow was, then the glow takes the new
        // place unseen; anything else draws where the window is now.
        if !settling || self.opacity <= 0.0 {
            self.drawn = self.target;
        }
    }

    fn uniforms(&self, size: (u32, u32), scale: f32) -> Uniforms {
        let (rect, radius) = match self.drawn {
            Spot::Nowhere => ([0.0; 4], 0.0),
            Spot::Display => ([0.0, 0.0, size.0 as f32, size.1 as f32], 0.0),
            Spot::Window { rect, square } => (
                [
                    rect.x * scale,
                    rect.y * scale,
                    rect.width * scale,
                    rect.height * scale,
                ],
                if square { 0.0 } else { self.radius * scale },
            ),
        };
        let opacity = if self.drawn == Spot::Nowhere {
            0.0
        } else {
            self.opacity
        };
        let [r, g, b] = self.colors.border;
        let [hr, hg, hb] = self.colors.highlight;
        Uniforms {
            rect,
            misc: [radius, self.time % 3600.0, opacity, scale],
            voice: [self.level, self.processing, 0.0, 0.0],
            border: [r, g, b, MAX_ALPHA],
            highlight: [hr, hg, hb, 1.0],
            ripples: [
                [
                    self.ripples[0],
                    self.ripples[1],
                    self.ripples[2],
                    self.ripples[3],
                ],
                [
                    self.ripples[4],
                    self.ripples[5],
                    self.ripples[6],
                    self.ripples[7],
                ],
            ],
        }
    }
}

/// Asks Hyprland where the focused window is, each frame, until the glow
/// stops showing; elsewhere reports once that it can't be asked.
fn track(glow: OverlayHandle<Glow>, tracking: Arc<AtomicBool>) {
    if !hyprland::available() {
        glow.update_if(|glow, _| {
            glow.located(None, None);
            false
        });
        return;
    }
    let mut radius = hyprland::rounding();
    let mut last: Option<hyprland::Sight> = None;
    while tracking.load(Ordering::Acquire) {
        if let Some(sight) = hyprland::look()
            && last.as_ref() != Some(&sight)
        {
            last = Some(sight.clone());
            let radius = radius.take();
            glow.update_if(move |glow, _| {
                glow.located(Some(sight), radius);
                false
            });
        }
        std::thread::sleep(TRACK_EVERY);
    }
}

/// `GlowUniforms` in `edge_glow.wgsl`.
#[repr(C)]
#[derive(Clone, Copy)]
struct Uniforms {
    rect: [f32; 4],
    misc: [f32; 4],
    voice: [f32; 4],
    border: [f32; 4],
    highlight: [f32; 4],
    ripples: [[f32; 4]; 2],
}

const UNIFORM_BYTES: u64 = std::mem::size_of::<Uniforms>() as u64;

impl Uniforms {
    fn bytes(&self) -> Vec<u8> {
        [
            self.rect,
            self.misc,
            self.voice,
            self.border,
            self.highlight,
            self.ripples[0],
            self.ripples[1],
        ]
        .iter()
        .flatten()
        .flat_map(|value| value.to_ne_bytes())
        .collect()
    }
}

/// The glow's pipeline, made for one device and target format.
struct Painter {
    device: DeviceKey,
    format: wgpu::TextureFormat,
    uniforms: wgpu::Buffer,
    bind: wgpu::BindGroup,
    pipeline: wgpu::RenderPipeline,
}

impl Painter {
    fn new(device: &wgpu::Device, key: DeviceKey, format: wgpu::TextureFormat) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("hex edge glow"),
            source: wgpu::ShaderSource::Wgsl(include_str!("edge_glow.wgsl").into()),
        });
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("hex edge glow uniforms"),
            size: UNIFORM_BYTES,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("hex edge glow"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("hex edge glow"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniforms.as_entire_binding(),
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("hex edge glow"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let constants = [("linear_target", f64::from(format.is_srgb()))];
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("hex edge glow"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("glow_vertex"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("glow_fragment"),
                compilation_options: wgpu::PipelineCompilationOptions {
                    constants: &constants,
                    ..Default::default()
                },
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        Self {
            device: key,
            format,
            uniforms,
            bind,
            pipeline,
        }
    }
}

struct GlowCompositor {
    painter: Option<Painter>,
    animating: Arc<AtomicBool>,
}

impl Compositor<Glow> for GlowCompositor {
    fn animating(&self) -> bool {
        self.animating.load(Ordering::Acquire)
    }

    fn release_gpu(&mut self) {
        self.painter = None;
    }

    fn render(&mut self, f: &mut Frame<'_, Glow>) {
        let dt = (f.dt as f32).clamp(0.0, 0.1);
        let scale = f.rt.env.scale;
        let size = f.size;
        let glow = &mut f.rt.state;
        glow.step(dt);
        let uniforms = glow.uniforms(size, scale);
        let key = f.device_key();
        if self
            .painter
            .as_ref()
            .is_none_or(|painter| painter.device != key || painter.format != f.format)
        {
            self.painter = Some(Painter::new(f.device, key, f.format));
        }
        let Some(painter) = &self.painter else { return };
        f.write_buffer(&painter.uniforms, 0, &uniforms.bytes());
        let mut pass = f.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("hex edge glow"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: f.target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        if uniforms.misc[2] > 0.0 {
            pass.set_pipeline(&painter.pipeline);
            pass.set_bind_group(0, &painter.bind, &[]);
            pass.draw(0..3, 0..1);
        }
    }
}

fn view(_: &Glow, _: &mut Cx<Glow>) -> El {
    el().key("edge-glow").w_full().h_full()
}

/// Adds the glow's overlay to the window's app.
pub(crate) fn install<S: 'static>(app: &mut rune::App<S>) {
    let animating = Arc::new(AtomicBool::new(false));
    let configured = OverlaySpec {
        name: hyprland::NAMESPACE,
        size: (1.0, 1.0),
        edge: rune::ScreenEdge::Bottom,
        margin: 0.0,
        align: rune::Align::Center,
        inset: 0.0,
        interactive: false,
        view,
    }
    .options(OverlayOptions {
        placement: Some(OverlayPlacement::FullScreen),
        // On layer-shell this pins no output, so the compositor opens the
        // glow on the focused display (see `rune_hud::display`).
        display: crate::rune_hud::display(),
        input: OverlayInput::None,
        ..OverlayOptions::default()
    })
    // The shader writes display values.
    .srgb_blend(true)
    .release_gpu_after(Duration::from_secs(30));
    let overlay = app.overlay(
        configured.compositor(GlowCompositor {
            painter: None,
            animating: animating.clone(),
        }),
        Glow {
            phase: Phase::Idle,
            this: None,
            shown: false,
            target: Spot::Nowhere,
            drawn: Spot::Nowhere,
            window: None,
            settle_until: 0.0,
            reopened: None,
            radius: 0.0,
            colors: theme::Colors::default(),
            heard: 0.0,
            level: 0.0,
            processing: 0.0,
            opacity: 0.0,
            time: 0.0,
            ripples: [0.0; 8],
            ripple_clock: 0.0,
            tracking: Arc::new(AtomicBool::new(false)),
            animating,
        },
    );
    let this = overlay.clone();
    overlay.update(move |glow, _| glow.this = Some(this));
    let _ = GLOW.set(overlay);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speech_maps_to_a_level_between_quiet_and_loud() {
        assert_eq!(level(&[0.0; 64]), 0.0);
        let loud: Vec<f32> = (0..64)
            .map(|i| if i % 2 == 0 { 0.5 } else { -0.5 })
            .collect();
        assert_eq!(level(&loud), 1.0);
        let soft: Vec<f32> = (0..64)
            .map(|i| if i % 2 == 0 { 0.01 } else { -0.01 })
            .collect();
        let soft = level(&soft);
        assert!(soft > 0.2 && soft < 0.6, "{soft}");
    }

    fn glow() -> Glow {
        Glow {
            phase: Phase::Recording,
            this: None,
            shown: true,
            target: Spot::Nowhere,
            drawn: Spot::Nowhere,
            window: None,
            settle_until: 0.0,
            reopened: None,
            radius: 8.0,
            colors: theme::Colors::default(),
            heard: 0.0,
            level: 0.0,
            processing: 0.0,
            opacity: 0.0,
            time: 1.0,
            ripples: [0.0; 8],
            ripple_clock: 0.0,
            tracking: Arc::new(AtomicBool::new(false)),
            animating: Arc::new(AtomicBool::new(true)),
        }
    }

    fn sight(address: &str, monitor: &str, overlay: Option<&str>, x: f32) -> hyprland::Sight {
        sight_of(address, monitor, overlay, x, false)
    }

    fn sight_of(
        address: &str,
        monitor: &str,
        overlay: Option<&str>,
        x: f32,
        floating: bool,
    ) -> hyprland::Sight {
        hyprland::Sight {
            focused: Some(hyprland::Focused {
                address: address.into(),
                monitor: monitor.into(),
                x,
                y: 20.0,
                width: 800.0,
                height: 600.0,
                fullscreen: false,
                floating,
            }),
            overlay: overlay.map(Into::into),
        }
    }

    fn run(glow: &mut Glow, seconds: f32) {
        for _ in 0..(seconds * 60.0) as usize {
            glow.step(1.0 / 60.0);
        }
    }

    fn drawn_x(glow: &Glow) -> Option<f32> {
        match glow.drawn {
            Spot::Window { rect, .. } => Some(rect.x),
            _ => None,
        }
    }

    #[test]
    fn follows_a_dragged_window_without_fading() {
        let mut glow = glow();
        glow.located(Some(sight("0x1", "eDP-1", Some("eDP-1"), 100.0)), None);
        run(&mut glow, 0.3);
        assert_eq!(glow.opacity, 1.0);
        glow.located(Some(sight("0x1", "eDP-1", Some("eDP-1"), 120.0)), None);
        glow.step(1.0 / 60.0);
        assert_eq!(drawn_x(&glow), Some(120.0));
        assert_eq!(glow.opacity, 1.0);
    }

    #[test]
    fn a_focus_change_fades_out_in_place_then_appears_on_the_new_window() {
        let mut glow = glow();
        glow.located(Some(sight("0x1", "eDP-1", Some("eDP-1"), 100.0)), None);
        run(&mut glow, 0.3);
        glow.located(Some(sight("0x2", "eDP-1", Some("eDP-1"), 900.0)), None);
        glow.step(1.0 / 60.0);
        assert_eq!(drawn_x(&glow), Some(100.0), "fades where it was");
        assert!(glow.opacity < 1.0);
        run(&mut glow, SETTLE);
        assert_eq!(drawn_x(&glow), Some(900.0));
        run(&mut glow, FADE_IN + 0.05);
        assert_eq!(glow.opacity, 1.0);
    }

    #[test]
    fn nothing_draws_on_another_display_or_with_no_window() {
        let mut glow = glow();
        glow.located(Some(sight("0x1", "HDMI-A-1", Some("eDP-1"), 100.0)), None);
        run(&mut glow, 0.3);
        assert_eq!(glow.drawn, Spot::Nowhere);
        assert_eq!(glow.uniforms((1920, 1080), 1.0).misc[2], 0.0);
        glow.located(
            Some(hyprland::Sight {
                focused: None,
                overlay: Some("eDP-1".into()),
            }),
            None,
        );
        run(&mut glow, 0.3);
        assert_eq!(glow.drawn, Spot::Nowhere);
    }

    #[test]
    fn without_hyprland_the_glow_lines_the_display() {
        let mut glow = glow();
        glow.located(None, None);
        run(&mut glow, 0.3);
        assert_eq!(glow.drawn, Spot::Display);
        assert_eq!(
            glow.uniforms((1920, 1080), 1.0).rect,
            [0.0, 0.0, 1920.0, 1080.0]
        );
    }

    #[test]
    fn a_tiled_window_that_jumps_fades_but_a_dragged_floating_one_follows() {
        let mut glow = glow();
        glow.located(Some(sight("0x1", "eDP-1", Some("eDP-1"), 100.0)), None);
        run(&mut glow, 0.3);
        glow.located(Some(sight("0x1", "eDP-1", Some("eDP-1"), 600.0)), None);
        glow.step(1.0 / 60.0);
        assert_eq!(drawn_x(&glow), Some(100.0), "a tiled jump fades in place");
        run(&mut glow, SETTLE + FADE_IN + 0.05);
        glow.located(
            Some(sight_of("0x1", "eDP-1", Some("eDP-1"), 900.0, true)),
            None,
        );
        glow.step(1.0 / 60.0);
        assert_eq!(drawn_x(&glow), Some(900.0));
        assert_eq!(glow.opacity, 1.0);
    }

    #[test]
    fn uniforms_match_the_shader_layout() {
        assert_eq!(UNIFORM_BYTES, 112);
    }
}
