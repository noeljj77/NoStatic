//! The window and the frame loop.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{ElementState, KeyEvent, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Fullscreen, Window, WindowId};

use crate::audio::AudioFrame;
use crate::audio::capture::Capture;
use crate::kept::Kept;
use crate::lyrics::finder::Places;
use crate::lyrics::lrclib::Lrclib;
use crate::lyrics::matching::Song;
use crate::lyrics::source::Source;
use crate::lyrics::store::song_id;
use crate::player::{Event, Player};
use crate::render::fade::Fade;
use crate::render::gpu::{Canvas, Error, Preference};
use crate::render::quads::QuadRenderer;
use crate::render::screen::{Acquired, Screen};
use crate::render::text::{Sprite, TextRenderer};
use crate::scenes::auto::Auto;
use crate::scenes::debug::{self, DebugScene};
use crate::scenes::{SceneInput, Stage};
use crate::stats::Stats;
use crate::ui::{self, Notice, Reason};

const HIDE_POINTER_AFTER: Duration = Duration::from_secs(2);
/// How long to wait before trying again when Windows has no frame to give.
const RETRY: Duration = Duration::from_millis(100);

/// Time to notice a song that is already playing, before saying there isn't one.
const SETTLE_SECONDS: f32 = 1.0;

#[derive(Clone, Debug)]
pub struct Options {
    pub gpu: Preference,
    /// Run for this long, print measurements, then quit.
    pub measure: Option<Duration>,
    /// Where the user keeps `.lrc` files.
    pub lyrics_folder: Option<PathBuf>,
    /// Never look for lyrics online.
    pub offline: bool,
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
        match View::open(event_loop, self.options.clone()) {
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
    quads: QuadRenderer,
    text: TextRenderer,
    stage: Stage,
    auto: Auto,
    fade: Fade,
    /// The scene in the last frame.
    shown: usize,
    lyrics_hidden: bool,
    debug: DebugScene,
    show_debug: bool,
    notice: Notice,
    reason: Reason,
    player: Player,
    capture: Capture,
    audio: AudioFrame,
    /// When the newest sound on screen was played.
    heard_at: Option<Instant>,
    pointer: Pointer,
    pace: Pace,
    started: Instant,
    /// When the last frame was drawn, in seconds.
    last: f32,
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
        let quads = QuadRenderer::new(&screen.gpu.device, screen.format());
        let text = TextRenderer::new(&screen.gpu.device, screen.format());
        let stage = Stage::new(&screen.gpu.device, &screen.gpu.queue, screen.format());
        let data = dirs::data_local_dir().map(|folder| folder.join("NoStatic"));
        let online = (!options.offline).then(|| Box::new(Lrclib::default()) as Box<dyn Source>);
        let places = Places {
            folder: options.lyrics_folder.clone(),
            cache: data.as_ref().map(|data| data.join("lyrics")),
            online,
        };
        let auto = Auto::new(Kept::load(
            data.as_ref().map(|data| data.join("songs.json")),
        ));
        let player = Player::start(places, data.map(|data| data.join("timing.json")))?;
        let mut view = Self {
            options,
            auto,
            fade: Fade::new(&screen.gpu.device, screen.format()),
            shown: stage.showing(),
            stage,
            lyrics_hidden: false,
            debug: DebugScene::default(),
            show_debug: false,
            notice: Notice::default(),
            reason: Reason::default(),
            player,
            capture: Capture::start()?,
            audio: AudioFrame::default(),
            heard_at: None,
            pointer: Pointer::new(),
            pace: Pace::Running,
            started: Instant::now(),
            last: 0.0,
            stats: Stats::default(),
            quads,
            text,
            screen,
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
            self.fade.stop();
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
            Key::Character("d" | "D") => self.show_debug = !self.show_debug,
            Key::Character("l" | "L") => {
                self.stage.next_style();
                self.notice.show(self.stage.style().name(), self.time());
            }
            Key::Named(NamedKey::ArrowRight) => {
                self.auto.switch(false);
                self.stage.next();
                self.notice.show(self.stage.scene().name(), self.time());
            }
            Key::Named(NamedKey::ArrowLeft) => {
                self.auto.switch(false);
                self.stage.previous();
                self.notice.show(self.stage.scene().name(), self.time());
            }
            Key::Character("a" | "A") => {
                self.auto.switch(!self.auto.on);
                let text = if self.auto.on {
                    "Auto\nThe scene follows each song"
                } else {
                    "Auto off"
                };
                self.notice.show(text, self.time());
            }
            Key::Character("h" | "H") => {
                self.lyrics_hidden = !self.lyrics_hidden;
                let hidden = self.lyrics_hidden;
                let text = if hidden {
                    "Lyrics hidden"
                } else {
                    "Lyrics shown"
                };
                self.notice.show(text, self.time());
            }
            Key::Character("[") => self.nudge(true),
            Key::Character("]") => self.nudge(false),
            Key::Named(NamedKey::Space) => self.player.tap(),
            _ => {}
        }
    }

    fn time(&self) -> f32 {
        self.started.elapsed().as_secs_f32()
    }

    fn nudge(&mut self, sooner: bool) {
        let text = match self.player.nudge(sooner) {
            None => return,
            Some(0) => "Lyrics back to normal timing".to_string(),
            Some(ms) if ms > 0 => format!("Lyrics {ms} ms earlier"),
            Some(ms) => format!("Lyrics {} ms later", -ms),
        };
        self.notice.show(text, self.time());
    }

    fn follow_player(&mut self) {
        for event in self.player.update() {
            let text = match event {
                Event::SongStarted(song) => {
                    // The length can still change, so leave it out.
                    let duration = None;
                    self.auto.song_started(song_id(&Song {
                        duration,
                        ..song.clone()
                    }));
                    format!("{}\n{}", song.title, song.artist)
                }
                // `ui::waiting` keeps these on screen for as long as they are true.
                Event::Lyrics(_) => continue,
            };
            self.notice.show(text, self.time());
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

        self.audio.onset = false;
        while let Some(update) = self.capture.next() {
            self.audio = self.audio.then(update.frame);
            self.heard_at = Some(update.heard_at);
        }
        self.follow_player();

        let time = self.time();
        let size = self.screen.size().map(|side| side as f32);
        let song = self.player.song().map_or(0, song_id);
        if let Some(lively) = self.auto.hear(time - self.last, &self.audio) {
            self.stage.suit(lively, song);
        }
        self.last = time;
        let message = self.message(time, size);
        let moment = self.player.moment();
        let input = SceneInput {
            time,
            audio: self.audio,
            song,
            style: self.stage.style(),
            lyrics_hidden: self.lyrics_hidden,
            position: moment.position,
            line: moment.line,
            next: moment.next,
        };
        let gpu = &self.screen.gpu;
        let view = self.screen.canvas();
        let canvas = Canvas {
            device: &gpu.device,
            queue: &gpu.queue,
            view: &view,
            size,
        };
        if self.show_debug {
            let mut notes = self.stats.notes();
            notes.push(gpu.name());
            if self.audio.silent {
                notes.insert(0, "SILENT".into());
            }
            if let Some(position) = self.player.position() {
                notes.insert(0, format!("POSITION {position:.1} S"));
            }
            let quads = self.debug.draw(&input, canvas.size, &notes);
            self.quads.draw(&canvas, debug::BACKGROUND, quads);
        } else {
            if self.shown != self.stage.showing() {
                self.shown = self.stage.showing();
                self.fade.start(&canvas, time);
            }
            self.stage.scene().draw(&input, &canvas, &mut self.text);
            self.fade.draw(&canvas, time);
            self.text.draw(&canvas, message.as_slice());
        }
        self.screen.present(frame);
        self.stats
            .frame(working.elapsed(), self.heard_at.map(|at| at.elapsed()));
        Ok(())
    }

    /// What to tell the user at the bottom of the screen, if anything.
    fn message(&mut self, time: f32, size: [f32; 2]) -> Option<Sprite> {
        let colour = self.stage.scene().ink(time);
        if let Some(notice) = self.notice.draw(time, size, colour) {
            return Some(notice);
        }
        if self.lyrics_hidden {
            return None;
        }
        if self.player.needs_tap() {
            let hint = "Press space when the first line starts";
            return Some(ui::line(hint, 1.0, size, colour));
        }
        let song = self.player.song().is_some();
        let reason = ui::waiting(song, self.audio.silent, self.player.status());
        let reason = reason.filter(|_| time > SETTLE_SECONDS);
        self.reason.draw(reason, song, time, size, colour)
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
