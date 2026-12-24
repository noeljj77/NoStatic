//! The window and the frame loop.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{ElementState, Ime, KeyEvent, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::monitor::MonitorHandle;
use winit::platform::windows::IconExtWindows;
use winit::window::{Fullscreen, Icon, Window, WindowId};

use crate::audio::AudioFrame;
use crate::audio::capture::{Capture, TimedFrame};
use crate::audio::feel::Feel;
use crate::kept::Kept;
use crate::lyrics::finder::Places;
use crate::lyrics::lrclib::Lrclib;
use crate::lyrics::matching::Song;
use crate::lyrics::searcher::Searcher;
use crate::lyrics::source::{Record, Source};
use crate::lyrics::store::song_id;
use crate::player::{Event, Player};
use crate::render::fade::Fade;
use crate::render::gpu::{Canvas, Error, Preference};
use crate::render::quads::QuadRenderer;
use crate::render::quality::Quality;
use crate::render::screen::{Acquired, Screen};
use crate::render::text::{Sprite, TextRenderer};
use crate::scenes::auto::Auto;
use crate::scenes::debug::{self, DebugScene};
use crate::scenes::{SceneInput, Stage};
use crate::settings::{Level, Settings};
use crate::stats::Stats;
use crate::system::{self, Awake};
use crate::ui::menu::{self, Menu, Row};
use crate::ui::search::{Pick, Search, State};
use crate::ui::{self, Notice, Reason};

const HIDE_POINTER_AFTER: Duration = Duration::from_secs(2);
/// How long to wait before trying again when Windows has no frame to give.
const RETRY: Duration = Duration::from_millis(100);

/// Time to notice a song that is already playing, before saying there isn't one.
const SETTLE_SECONDS: f32 = 1.0;
/// Said while the pointer moves, for people who are new here.
const HINT: &str = "S  settings       ← →  scene       L  lyric style       Esc  leave";

/// The lines of the settings screen.
#[derive(Clone, Copy, PartialEq)]
enum Item {
    Scene,
    Style,
    Intensity,
    Text,
    Timing,
    Delay,
    Monitor,
    Calm,
    Search,
    Online,
}

const ITEMS: [Item; 10] = [
    Item::Scene,
    Item::Style,
    Item::Intensity,
    Item::Text,
    Item::Timing,
    Item::Delay,
    Item::Monitor,
    Item::Calm,
    Item::Search,
    Item::Online,
];

#[derive(Clone, Debug)]
pub struct Options {
    pub gpu: Preference,
    /// Run for this long, print measurements, then quit.
    pub measure: Option<Duration>,
    /// Where the user keeps `.lrc` files.
    pub lyrics_folder: Option<PathBuf>,
    /// Never look for lyrics online.
    pub offline: bool,
    pub windowed: bool,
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
                        text,
                        state: ElementState::Pressed,
                        repeat,
                        ..
                    },
                ..
            } => view.key(event_loop, &logical_key, text.as_deref(), repeat),
            // Languages that are typed with more than one key for a letter.
            WindowEvent::Ime(Ime::Commit(text)) => {
                if let Some(search) = &mut view.search {
                    search.write(&text);
                }
            }
            WindowEvent::ModifiersChanged(held) => {
                view.control = held.state().control_key() && !held.state().alt_key();
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => view.click(),
            WindowEvent::Moved(_) => view.moved(),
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
    settings: Settings,
    /// Where they are kept, and what is there.
    settings_file: Option<PathBuf>,
    saved: Settings,
    /// Whether Windows shows its own animations.
    animations: bool,
    offline: Arc<AtomicBool>,
    menu: Menu,
    search: Option<Search>,
    /// `None` never goes online.
    searcher: Option<Searcher>,
    quality: Quality,
    /// How long the monitor shows each picture, in seconds.
    refresh: f32,
    /// Held keys that turn letters into commands.
    control: bool,
    awake: Awake,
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
    /// Sound that is still on its way to the listener.
    coming: VecDeque<TimedFrame>,
    audio: AudioFrame,
    feel: Feel,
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
        let data = dirs::data_local_dir().map(|folder| folder.join("NoStatic"));
        let settings_file = data.as_ref().map(|data| data.join("settings.json"));
        let settings = settings_file
            .as_ref()
            .map_or_else(Settings::default, |path| Settings::load(path));
        let named = |monitor: &MonitorHandle| monitor.name() == settings.monitor;
        let monitor = event_loop.available_monitors().find(named);
        // Hidden until the first frame is ready, so it never opens as a white flash.
        let attributes = Window::default_attributes()
            .with_title("NoStatic")
            .with_window_icon(Icon::from_resource(1, None).ok())
            .with_visible(false)
            .with_inner_size(LogicalSize::new(1280, 720))
            .with_fullscreen((!options.windowed).then_some(Fullscreen::Borderless(monitor)));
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
        let mut stage = Stage::new(&screen.gpu.device, &screen.gpu.queue, screen.format());
        stage.restore(settings.scene.as_deref(), &settings.styles);
        let offline = Arc::new(AtomicBool::new(settings.offline));
        let online = (!options.offline).then(|| Box::new(Lrclib::default()) as Box<dyn Source>);
        let searcher = (!options.offline).then(|| Searcher::new(Box::new(Lrclib::default())));
        let places = Places {
            folder: options.lyrics_folder.clone(),
            cache: data.as_ref().map(|data| data.join("lyrics")),
            online,
            offline: offline.clone(),
        };
        let mut auto = Auto::new(Kept::load(
            data.as_ref().map(|data| data.join("songs.json")),
        ));
        auto.switch(settings.auto);
        let player = Player::start(places, data.map(|data| data.join("timing.json")))?;
        let mut view = Self {
            options,
            saved: settings.clone(),
            settings,
            settings_file,
            animations: system::animations(),
            offline,
            menu: Menu::default(),
            search: None,
            searcher,
            quality: Quality::default(),
            refresh: refresh(&window),
            control: false,
            awake: Awake::default(),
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
            coming: VecDeque::new(),
            audio: AudioFrame::default(),
            feel: Feel::default(),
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
            self.refresh = refresh(&self.window);
            self.fade.stop();
        }
        if minimised != matches!(self.pace, Pace::Minimised) {
            self.capture.set_active(!minimised);
            self.awake.set(false);
            self.stats.pause();
            self.pace = if minimised {
                Pace::Minimised
            } else {
                Pace::Running
            };
        }
    }

    /// Remembers which monitor it is on, for next time.
    fn moved(&mut self) {
        self.refresh = refresh(&self.window);
        if let Some(monitor) = self.window.current_monitor() {
            self.settings.monitor = monitor.name();
            self.remember();
        }
    }

    /// Saves the settings if they have changed.
    fn remember(&mut self) {
        self.settings.auto = self.auto.on;
        self.settings.styles = self.stage.styles();
        if !self.auto.on {
            self.settings.scene = Some(self.stage.scene().name().to_string());
        }
        if self.settings != self.saved {
            self.saved = self.settings.clone();
            if let Some(Err(error)) = self.settings_file.as_ref().map(|f| self.settings.save(f)) {
                eprintln!("Can't save the settings: {error}");
            }
        }
    }

    fn calm(&self) -> bool {
        self.settings.calm(self.animations)
    }

    fn click(&mut self) {
        let size = self.screen.size().map(|side| side as f32);
        if !self.settings.warned {
            self.settings.warned = true;
        } else if self.search.is_some() {
            // It is used with the keyboard, which is needed to type anyway.
        } else if self.menu.open
            && let Some(position) = self.pointer.position
        {
            match Menu::row_at(position.y as f32, size, ITEMS.len()) {
                Some(row) => {
                    self.menu.row = row;
                    self.change(ITEMS[row], true);
                }
                None => self.menu.open = false,
            }
        }
        self.remember();
    }

    /// What the settings screen says.
    fn rows(&mut self) -> Vec<Row> {
        let level = |level, [less, normal, more]: [&str; 3]| match level {
            Level::Less => less.to_string(),
            Level::Normal => normal.to_string(),
            Level::More => more.to_string(),
        };
        let device = self.capture.device();
        ITEMS
            .map(|item| {
                let (name, value) = match item {
                    Item::Scene if self.auto.on => ("Scene", "Auto, picked for each song".into()),
                    Item::Scene => ("Scene", self.stage.scene().name().into()),
                    Item::Style => ("Lyric style", self.stage.style().name().into()),
                    Item::Intensity => (
                        "Movement",
                        level(self.settings.intensity, ["Gentle", "Normal", "Strong"]),
                    ),
                    Item::Text => (
                        "Text size",
                        level(self.settings.text, ["Small", "Normal", "Large"]),
                    ),
                    Item::Timing => (
                        "Lyrics, this song",
                        match self.player.nudge_ms() {
                            0 => "Normal timing".into(),
                            ms if ms > 0 => format!("{ms} ms earlier"),
                            ms => format!("{} ms later", -ms),
                        },
                    ),
                    Item::Delay => (
                        "Sound delay",
                        match self.settings.delay(&device) {
                            ms if device.is_empty() => format!("{ms} ms"),
                            ms => format!("{ms} ms, {device}"),
                        },
                    ),
                    Item::Monitor => {
                        let monitors: Vec<_> = self.window.available_monitors().collect();
                        let here = self.window.current_monitor();
                        let number = monitors
                            .iter()
                            .position(|monitor| Some(monitor) == here.as_ref());
                        let number = number.unwrap_or(0) + 1;
                        ("Monitor", format!("{number} of {}", monitors.len().max(1)))
                    }
                    Item::Calm => (
                        "Calm mode",
                        match (self.settings.calm, self.calm()) {
                            (None, true) => "Same as Windows, on".into(),
                            (None, false) => "Same as Windows, off".into(),
                            (_, true) => "On".into(),
                            (_, false) => "Off".into(),
                        },
                    ),
                    Item::Search => ("Find lyrics", "Search for this song".into()),
                    Item::Online => (
                        "Look online",
                        match self.settings.offline || self.options.offline {
                            true => "No, only on this PC".into(),
                            false => "Yes".into(),
                        },
                    ),
                };
                Row { name, value }
            })
            .into()
    }

    fn change(&mut self, item: Item, forward: bool) {
        match item {
            // Auto comes before the first scene.
            Item::Scene if self.auto.on => {
                self.auto.switch(false);
                self.stage.go_to_end(!forward);
            }
            Item::Scene if self.stage.at_end(forward) => self.auto.switch(true),
            Item::Scene if forward => self.stage.next(),
            Item::Scene => self.stage.previous(),
            Item::Style if forward => self.stage.next_style(),
            Item::Style => self.stage.previous_style(),
            Item::Intensity => self.settings.step_intensity(forward),
            Item::Text => self.settings.step_text(forward),
            Item::Timing => {
                self.player.nudge(forward);
            }
            Item::Delay => {
                let device = self.capture.device();
                self.settings.step_delay(&device, forward);
            }
            Item::Monitor => {
                let monitors: Vec<_> = self.window.available_monitors().collect();
                let here = self.window.current_monitor();
                let number = monitors
                    .iter()
                    .position(|monitor| Some(monitor) == here.as_ref());
                if monitors.len() > 1 {
                    let step = if forward { 1 } else { monitors.len() - 1 };
                    let next = &monitors[(number.unwrap_or(0) + step) % monitors.len()];
                    self.settings.monitor = next.name();
                    let full = Fullscreen::Borderless(Some(next.clone()));
                    self.window.set_fullscreen(Some(full));
                }
            }
            Item::Calm => self.settings.step_calm(forward),
            Item::Search => self.open_search(),
            Item::Online => {
                self.settings.offline = !self.settings.offline;
                let offline = self.settings.offline;
                self.offline.store(offline, Ordering::Relaxed);
                self.player.try_again();
            }
        }
    }

    /// A key while the settings are open. False if it means something else.
    fn menu_key(&mut self, key: &Key) -> bool {
        let item = ITEMS[self.menu.row];
        match key.as_ref() {
            Key::Named(NamedKey::ArrowUp) => self.menu.move_by(false, ITEMS.len()),
            Key::Named(NamedKey::ArrowDown) => self.menu.move_by(true, ITEMS.len()),
            Key::Named(NamedKey::ArrowLeft) => self.change(item, false),
            Key::Named(NamedKey::ArrowRight | NamedKey::Enter | NamedKey::Space) => {
                self.change(item, true);
            }
            Key::Named(NamedKey::Escape) | Key::Character("s" | "S") => self.menu.open = false,
            _ => return false,
        }
        true
    }

    fn open_search(&mut self) {
        let Some(song) = self.player.song() else {
            self.menu.open = false;
            self.notice.show("Play a song first", self.time());
            return;
        };
        let words = format!("{} {}", song.title, song.artist);
        self.search = Some(Search::new(words, self.player.chosen()));
        self.menu.open = false;
        self.window.set_ime_allowed(true);
    }

    fn close_search(&mut self) {
        self.search = None;
        self.window.set_ime_allowed(false);
    }

    /// A key while the search is open. Every one of them belongs to it.
    fn search_key(&mut self, key: &Key, text: Option<&str>, repeat: bool) {
        let Some(search) = &mut self.search else {
            return;
        };
        match key {
            Key::Named(NamedKey::Escape) => self.close_search(),
            Key::Named(NamedKey::Backspace) => search.erase(self.control),
            Key::Named(NamedKey::ArrowUp) => search.move_by(false),
            Key::Named(NamedKey::ArrowDown) => search.move_by(true),
            Key::Named(NamedKey::Enter) if repeat => {}
            Key::Named(NamedKey::Enter) => match search.enter() {
                Some(Pick::Look) if self.settings.offline => search.state = State::Offline,
                Some(Pick::Look) => match &mut self.searcher {
                    Some(searcher) => {
                        let length = self.player.song().and_then(|song| song.duration);
                        searcher.search(search.text.trim(), length);
                        search.state = State::Looking;
                    }
                    None => search.state = State::Offline,
                },
                Some(Pick::Use(record)) => self.choose(Some(*record)),
                Some(Pick::Forget) => self.choose(None),
                None => {}
            },
            _ if self.control => {}
            _ => search.write(text.unwrap_or_default()),
        }
    }

    fn choose(&mut self, record: Option<Record>) {
        let text = match (record.is_some(), self.player.choose(record)) {
            (_, false) => "That couldn't be saved",
            (true, _) => "These lyrics are kept for this song",
            (false, _) => "Finding the lyrics automatically again",
        };
        self.close_search();
        self.notice.show(text, self.time());
    }

    fn key(&mut self, event_loop: &ActiveEventLoop, key: &Key, text: Option<&str>, repeat: bool) {
        if self.search.is_some() {
            self.search_key(key, text, repeat);
            return;
        }
        // Holding a key only makes sense in the settings.
        if repeat && !self.menu.open {
            return;
        }
        if !self.settings.warned {
            self.settings.warned = true;
            if matches!(key.as_ref(), Key::Character("c" | "C")) {
                self.settings.calm = Some(true);
            }
        } else if !(self.menu.open && self.menu_key(key)) && !repeat {
            self.shortcut(event_loop, key);
        }
        self.remember();
    }

    fn shortcut(&mut self, event_loop: &ActiveEventLoop, key: &Key) {
        let full_screen = self.window.fullscreen().is_some();
        match key.as_ref() {
            Key::Named(NamedKey::Escape) if full_screen => self.window.set_fullscreen(None),
            Key::Named(NamedKey::Escape) => event_loop.exit(),
            Key::Character("f" | "F") => self
                .window
                .set_fullscreen((!full_screen).then_some(Fullscreen::Borderless(None))),
            Key::Character("s" | "S") => {
                self.animations = system::animations();
                self.menu.open = true;
            }
            Key::Character("/") => self.open_search(),
            Key::Character("c" | "C") => {
                self.settings.calm = Some(!self.calm());
                let text = if self.calm() {
                    "Calm mode on"
                } else {
                    "Calm mode off"
                };
                self.notice.show(text, self.time());
            }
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
                    // A search was for the song before.
                    if self.search.take().is_some() {
                        self.window.set_ime_allowed(false);
                    }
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
        let late = self.settings.delay(&self.capture.device());
        let late = Duration::from_millis(late as u64);
        while let Some(update) = self.capture.next() {
            self.coming.push_back(update);
        }
        let ready = |update: &mut TimedFrame| update.heard_at + late <= working;
        while let Some(update) = self.coming.pop_front_if(ready) {
            self.audio = self.audio.then(update.frame);
            self.heard_at = Some(update.heard_at + late);
        }
        self.follow_player();
        if let Some(searcher) = &self.searcher
            && let Some(found) = searcher.next()
            && let Some(search) = &mut self.search
            && matches!(search.state, State::Looking)
        {
            search.state = found.map_or(State::Unreachable, State::Found);
        }

        let time = self.time();
        let size = self.screen.size().map(|side| side as f32);
        let song = self.player.song().map_or(0, song_id);
        let step = time - self.last;
        // With no monitor to keep up with, nothing is ever late.
        if !self.options.uncapped {
            self.quality.frame(step, self.refresh);
        }
        if let Some(lively) = self.auto.hear(step, &self.audio) {
            self.stage.suit(lively, song);
        }
        self.last = time;
        let rows = if self.menu.open {
            self.rows()
        } else {
            Vec::new()
        };
        let calm = self.calm();
        let strength = match self.settings.intensity {
            Level::Less => 0.55,
            Level::Normal => 1.0,
            Level::More => 1.4,
        };
        let heard = self.feel.apply(self.audio, step, strength, calm);
        self.awake.set(!self.audio.silent);
        let message = self.message(time, size);
        let moment = self.player.moment(late.as_secs_f64());
        let input = SceneInput {
            time,
            audio: heard,
            song,
            style: self.stage.style(),
            lyrics_hidden: self.lyrics_hidden,
            bigger: self.settings.bigger(),
            calm,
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
            detail: self.quality.detail(),
        };
        if self.show_debug {
            let mut notes = self.stats.notes();
            notes.push(gpu.name());
            notes.push(format!("DETAIL {:.0}%", canvas.detail * 100.0));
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
            let over = if !self.settings.warned {
                Some(menu::warning(size))
            } else if let Some(search) = &self.search {
                let length = self.player.song().and_then(|song| song.duration);
                Some(search.draw(length, size, &mut self.text.fonts))
            } else {
                self.menu
                    .open
                    .then(|| self.menu.draw(&rows, menu::NOTES, size))
            };
            match over {
                Some((quads, sprites)) => {
                    self.quads.draw(&canvas, None, &quads);
                    self.text.draw(&canvas, &sprites);
                }
                None => self.text.draw(&canvas, message.as_slice()),
            }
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
        if self.pointer.visible {
            return Some(ui::line(HINT, 0.8, size, colour));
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

/// How long the monitor shows each picture, in seconds.
fn refresh(window: &Window) -> f32 {
    let monitor = window.current_monitor();
    let rate = monitor.and_then(|monitor| monitor.refresh_rate_millihertz());
    1000.0 / rate.unwrap_or(60_000).max(1000) as f32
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
