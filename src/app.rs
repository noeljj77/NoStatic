//! The window and the frame loop.

use std::sync::Arc;
use std::time::{Duration, Instant};

use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{ElementState, KeyEvent, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Fullscreen, Window, WindowId};

use crate::audio::capture::Capture;
use crate::render::gpu::{Error, Preference};
use crate::render::quads::QuadRenderer;
use crate::render::screen::{Acquired, Screen};
use crate::scenes::SceneInput;
use crate::scenes::debug::{self, DebugScene};
use crate::stats::Stats;

const HIDE_POINTER_AFTER: Duration = Duration::from_secs(2);
/// How long to wait before trying again when Windows has no frame to give.
const RETRY: Duration = Duration::from_millis(100);

#[derive(Clone, Copy, Debug)]
pub struct Options {
    pub gpu: Preference,
    /// Run for this long, print measurements, then quit.
    pub measure: Option<Duration>,
    /// Draw as fast as possible instead of matching the monitor.
    pub uncapped: bool,
}

pub fn run(options: Options) -> Result<(), Error> {
    let event_loop = EventLoop::new()?;
    let mut app = App {
        options,
        view: None,
        failure: None,
    };
    event_loop.run_app(&mut app)?;
    match app.failure {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

struct App {
    options: Options,
    view: Option<View>,
    failure: Option<Error>,
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.view.is_some() {
            return;
        }
        match View::open(event_loop, self.options) {
            Ok(view) => self.view = Some(view),
            Err(error) => {
                self.failure = Some(error);
                event_loop.exit();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(view) = &mut self.view else { return };
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => view.resized(size.width, size.height),
            WindowEvent::CursorMoved { position, .. } => view.pointer.moved(&view.window, position),
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        logical_key,
                        state: ElementState::Pressed,
                        repeat: false,
                        ..
                    },
                ..
            } => view.key(event_loop, &logical_key),
            WindowEvent::RedrawRequested => {
                if let Err(error) = view.draw() {
                    self.failure = Some(error);
                    event_loop.exit();
                } else if view.finished() {
                    println!("{}", view.stats.report(&view.screen.gpu.name()));
                    event_loop.exit();
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let Some(view) = &self.view else { return };
        event_loop.set_control_flow(match view.pace {
            Pace::Minimised => ControlFlow::Wait,
            Pace::Retry(at) if Instant::now() < at => ControlFlow::WaitUntil(at),
            Pace::Retry(_) | Pace::Running => {
                view.window.request_redraw();
                ControlFlow::Wait
            }
        });
    }
}

enum Pace {
    Running,
    /// Nothing is drawn or captured.
    Minimised,
    Retry(Instant),
}

struct View {
    options: Options,
    window: Arc<Window>,
    screen: Screen,
    renderer: QuadRenderer,
    scene: DebugScene,
    capture: Capture,
    input: SceneInput,
    /// When the newest sound on screen was played.
    heard_at: Option<Instant>,
    pointer: Pointer,
    pace: Pace,
    started: Instant,
    stats: Stats,
}

impl View {
    fn open(event_loop: &ActiveEventLoop, options: Options) -> Result<Self, Error> {
        // Hidden until the first frame is ready, so it never opens as a white flash.
        let attributes = Window::default_attributes()
            .with_title("NoStatic")
            .with_visible(false)
            .with_inner_size(LogicalSize::new(1280, 720))
            .with_fullscreen(Some(Fullscreen::Borderless(None)));
        let window = Arc::new(event_loop.create_window(attributes)?);
        let size = window.inner_size();
        let screen = Screen::new(
            window.clone(),
            [size.width, size.height],
            options.gpu,
            options.uncapped,
        )?;
        let renderer = QuadRenderer::new(&screen.gpu.device, screen.format());
        let mut view = Self {
            options,
            screen,
            renderer,
            scene: DebugScene::default(),
            capture: Capture::start()?,
            input: SceneInput::default(),
            heard_at: None,
            pointer: Pointer::new(),
            pace: Pace::Running,
            started: Instant::now(),
            stats: Stats::default(),
            window,
        };
        view.draw()?;
        view.window.set_visible(true);
        view.window.focus_window();
        Ok(view)
    }

    fn resized(&mut self, width: u32, height: u32) {
        let minimised = width == 0 || height == 0;
        if !minimised {
            self.screen.resize([width, height]);
        }
        if minimised != matches!(self.pace, Pace::Minimised) {
            self.capture.set_active(!minimised);
            self.stats.pause();
            self.pace = if minimised {
                Pace::Minimised
            } else {
                Pace::Running
            };
        }
    }

    fn key(&mut self, event_loop: &ActiveEventLoop, key: &Key) {
        let full_screen = self.window.fullscreen().is_some();
        match key.as_ref() {
            Key::Named(NamedKey::Escape) if full_screen => self.window.set_fullscreen(None),
            Key::Named(NamedKey::Escape) => event_loop.exit(),
            Key::Character("f" | "F") => self
                .window
                .set_fullscreen((!full_screen).then_some(Fullscreen::Borderless(None))),
            _ => {}
        }
    }

    fn draw(&mut self) -> Result<(), Error> {
        if matches!(self.pace, Pace::Minimised) {
            return Ok(());
        }
        // Waiting for the monitor happens here, so the newest sound is read
        // afterwards and is as fresh as possible.
        let frame = match self.screen.acquire()? {
            Acquired::Frame(frame) => frame,
            Acquired::TryLater => {
                self.pace = Pace::Retry(Instant::now() + RETRY);
                self.stats.pause();
                return Ok(());
            }
        };
        self.pace = Pace::Running;
        let working = Instant::now();
        self.pointer.update(&self.window);

        self.input.audio.onset = false;
        while let Some(update) = self.capture.next() {
            self.input.audio = self.input.audio.then(update.frame);
            self.heard_at = Some(update.heard_at);
        }
        self.input.time = self.started.elapsed().as_secs_f32();

        let size = self.screen.size().map(|side| side as f32);
        let mut notes = self.stats.notes();
        notes.push(self.screen.gpu.name());
        if self.input.audio.silent {
            notes.insert(0, "SILENT".into());
        }
        let quads = self.scene.draw(&self.input, size, &notes);
        let gpu = &self.screen.gpu;
        let target = frame.texture.create_view(&Default::default());
        self.renderer.draw(
            &gpu.device,
            &gpu.queue,
            &target,
            size,
            debug::BACKGROUND,
            quads,
        );
        let work = working.elapsed();
        gpu.queue.present(frame);
        self.stats.frame(work, self.heard_at.map(|at| at.elapsed()));
        Ok(())
    }

    fn finished(&self) -> bool {
        self.options
            .measure
            .is_some_and(|length| self.started.elapsed() >= length)
    }
}

/// Hides the pointer when it hasn't moved for a while.
struct Pointer {
    position: Option<PhysicalPosition<f64>>,
    moved_at: Instant,
    visible: bool,
}

impl Pointer {
    fn new() -> Self {
        Self {
            position: None,
            moved_at: Instant::now(),
            visible: true,
        }
    }

    fn moved(&mut self, window: &Window, position: PhysicalPosition<f64>) {
        // Windows also reports moves when the pointer hasn't gone anywhere.
        if self.position.replace(position) == Some(position) {
            return;
        }
        self.moved_at = Instant::now();
        if !self.visible {
            self.visible = true;
            window.set_cursor_visible(true);
        }
    }

    fn update(&mut self, window: &Window) {
        if self.visible && self.moved_at.elapsed() > HIDE_POINTER_AFTER {
            self.visible = false;
            window.set_cursor_visible(false);
        }
    }
}
