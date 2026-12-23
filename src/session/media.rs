//! Asks Windows what is playing. Works with any app that tells it.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::core::Result;

use super::position::Report;
use crate::lyrics::matching::Song;

const POLL: Duration = Duration::from_millis(200);
/// Windows counts from 1601, in units of 100 ns.
const EPOCH_1601: f64 = 11_644_473_600.0;
const TICKS: f64 = 1e7;

/// What a player says right now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NowPlaying {
    /// `None` when nothing that looks like a song is open.
    pub song: Option<Song>,
    pub playing: bool,
    /// Times are seconds since the `epoch` given to `Media::start`.
    pub report: Option<Report>,
}

/// Watches the players in the background. Dropping it stops the thread.
pub struct Media {
    changes: Receiver<NowPlaying>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Media {
    pub fn start(epoch: Instant) -> std::io::Result<Self> {
        let (sender, changes) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let thread = thread::Builder::new().name("media".into()).spawn(move || {
            let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            if let Err(error) = watch(epoch, &stopped, &sender) {
                eprintln!("Can't see what is playing: {error}");
            }
            if com.is_ok() {
                unsafe { CoUninitialize() };
            }
        })?;
        Ok(Self {
            changes,
            stop,
            thread: Some(thread),
        })
    }

    /// The next waiting change, if there is one. Never blocks.
    pub fn next(&self) -> Option<NowPlaying> {
        self.changes.try_recv().ok()
    }
}

impl Drop for Media {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            let _ = thread.join();
        }
    }
}

fn watch(epoch: Instant, stop: &AtomicBool, changes: &Sender<NowPlaying>) -> Result<()> {
    let epoch = unix_time(epoch);
    let manager = Manager::RequestAsync()?.join()?;
    let mut last = NowPlaying::default();
    let mut app = String::new();
    while !stop.load(Ordering::Relaxed) {
        // A player can close halfway through being asked. The next look sorts it out.
        if let Ok(now) = look(&manager, &mut app, epoch)
            && now != last
        {
            last = now.clone();
            if changes.send(now).is_err() {
                break;
            }
        }
        thread::park_timeout(POLL);
    }
    Ok(())
}

/// Picks the player to follow: one that is playing, and if there are several,
/// the one already being followed, then the one Windows puts first.
fn look(manager: &Manager, app: &mut String, epoch: f64) -> Result<NowPlaying> {
    let mut best: Option<(u8, String, NowPlaying)> = None;
    let current = manager.GetCurrentSession().and_then(|s| id(&s)).ok();
    for session in manager.GetSessions()? {
        let (Ok(name), Ok(now)) = (id(&session), read(&session, epoch)) else {
            continue;
        };
        if now.song.is_none() {
            continue;
        }
        let score = 4 * u8::from(now.playing)
            + 2 * u8::from(name == *app)
            + u8::from(current.as_ref() == Some(&name));
        if best.as_ref().is_none_or(|(top, ..)| score > *top) {
            best = Some((score, name, now));
        }
    }
    let Some((_, name, now)) = best else {
        return Ok(NowPlaying::default());
    };
    *app = name;
    Ok(now)
}

fn id(session: &Session) -> Result<String> {
    Ok(session.SourceAppUserModelId()?.to_string())
}

fn read(session: &Session, epoch: f64) -> Result<NowPlaying> {
    let playing = session.GetPlaybackInfo()?.PlaybackStatus()? == Status::Playing;
    let details = session.TryGetMediaPropertiesAsync()?.join()?;
    let mut artist = details.Artist()?.to_string();
    if artist.trim().is_empty() {
        artist = details.AlbumArtist()?.to_string();
    }
    let title = details.Title()?.to_string();

    let timeline = session.GetTimelineProperties()?;
    let seconds = |span: windows::Foundation::TimeSpan| span.Duration as f64 / TICKS;
    let start = seconds(timeline.StartTime()?);
    let duration = seconds(timeline.EndTime()?) - start;
    let position = seconds(timeline.Position()?) - start;
    let updated = timeline.LastUpdatedTime()?.UniversalTime as f64 / TICKS - EPOCH_1601;
    // With no length and no position there is nothing to go on.
    let reports = updated > 0.0 && (duration > 0.0 || position > 0.0);
    let report = reports.then_some(Report {
        position,
        at: updated - epoch,
    });

    // Video apps often look like music here, but they don't name an artist.
    let is_song = !title.trim().is_empty() && !artist.trim().is_empty();
    Ok(NowPlaying {
        song: is_song.then(|| Song {
            title: title.trim().to_string(),
            artist: artist.trim().to_string(),
            album: details.AlbumTitle().unwrap_or_default().to_string(),
            duration: (duration > 0.0).then_some(duration),
        }),
        playing,
        report,
    })
}

/// The time of day at `epoch`, in Unix seconds. Worked out once, so that reading
/// the same report twice always gives the same time.
fn unix_time(epoch: Instant) -> f64 {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    now.as_secs_f64() - epoch.elapsed().as_secs_f64()
}
