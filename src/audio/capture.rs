//! Live capture of whatever the PC is playing, through WASAPI loopback.
//!
//! Capture and analysis run on their own thread. Samples are analysed in memory
//! and dropped; only the resulting levels leave this module.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Media::Audio::{
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK,
    IAudioCaptureClient, IAudioClient, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator,
    WAVEFORMATEX, WAVEFORMATEXTENSIBLE, eConsole, eRender,
};
use windows::Win32::Media::KernelStreaming::WAVE_FORMAT_EXTENSIBLE;
use windows::Win32::Media::Multimedia::{KSDATAFORMAT_SUBTYPE_IEEE_FLOAT, WAVE_FORMAT_IEEE_FLOAT};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    CoUninitialize, STGM_READ,
};
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};

use super::AudioFrame;
use super::analysis::Analyser;

const POLL: Duration = Duration::from_millis(4);
const DEVICE_CHECK: Duration = Duration::from_millis(500);
/// Windows sends nothing at all while nothing plays. After this long without a
/// packet, silence is analysed instead so the visuals can settle.
const QUIET_AFTER: Duration = Duration::from_millis(60);
/// Half a second of updates. If the reader stalls, newer updates are dropped.
const QUEUE: usize = 40;

type Error = Box<dyn std::error::Error>;

/// An `AudioFrame`, and when the newest sound in it was played.
#[derive(Clone, Copy, Debug)]
pub struct TimedFrame {
    pub frame: AudioFrame,
    pub heard_at: Instant,
}

/// Runs capture in the background. Dropping it stops the thread.
pub struct Capture {
    frames: Receiver<TimedFrame>,
    active: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    device: Arc<Mutex<String>>,
    thread: Option<JoinHandle<()>>,
}

impl Capture {
    pub fn start() -> std::io::Result<Self> {
        let (sender, frames) = sync_channel(QUEUE);
        let active = Arc::new(AtomicBool::new(true));
        let stop = Arc::new(AtomicBool::new(false));
        let device = Arc::new(Mutex::new(String::new()));
        let control = Control {
            device: device.clone(),
            active: active.clone(),
            stop: stop.clone(),
        };
        let thread = thread::Builder::new()
            .name("audio".into())
            .spawn(move || run(&control, &sender))?;
        Ok(Self {
            frames,
            active,
            stop,
            device,
            thread: Some(thread),
        })
    }

    /// The next waiting update, if there is one. Never blocks.
    pub fn next(&self) -> Option<TimedFrame> {
        self.frames.try_recv().ok()
    }

    /// The name of the speakers or headphones that are playing.
    pub fn device(&self) -> String {
        let device = self.device.lock();
        device.unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Stops or restarts listening, for when the window is minimised.
    pub fn set_active(&self, active: bool) {
        self.active.store(active, Ordering::Relaxed);
        if let Some(thread) = &self.thread {
            thread.thread().unpark();
        }
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            let _ = thread.join();
        }
    }
}

struct Control {
    active: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    device: Arc<Mutex<String>>,
}

impl Control {
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    fn listening(&self) -> bool {
        self.active.load(Ordering::Relaxed) && !self.stopped()
    }
}

fn run(control: &Control, sender: &SyncSender<TimedFrame>) {
    let _com = match Com::start() {
        Ok(com) => com,
        Err(error) => return eprintln!("Sound capture can't start: {error}"),
    };
    let mut reported = String::new();
    while !control.stopped() {
        if !control.listening() {
            thread::park();
            continue;
        }
        // A changed or unplugged device ends this call, and the loop reopens
        // whatever the default device is now.
        if let Err(error) = listen(control, sender) {
            let error = error.to_string();
            if error != reported {
                eprintln!("Sound capture stopped, retrying: {error}");
                reported = error;
            }
            thread::park_timeout(DEVICE_CHECK);
        }
    }
}

/// Listens to the default device until it changes, fails, or listening ends.
fn listen(control: &Control, sender: &SyncSender<TimedFrame>) -> Result<(), Error> {
    let enumerator: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? };
    let device = default_device(&enumerator)?;
    let id = device_id(&device)?;
    let name = device_name(&device).unwrap_or_default();
    *control
        .device
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = name;
    let stream = Stream::open(&device)?;
    let clock = Clock::new()?;
    let mut analyser = Analyser::new(stream.rate);
    let mut mono = Vec::new();
    let mut checked = Instant::now();
    let mut fed_until = Instant::now();

    let mut send = |samples: &[f32], heard_at: Instant| {
        analyser.push(samples, |frame| {
            let _ = sender.try_send(TimedFrame { frame, heard_at });
        });
    };

    while control.listening() {
        while let Some(started_at) = stream.read(&mut mono, &clock)? {
            let length = Duration::from_secs_f64(mono.len() as f64 / stream.rate as f64);
            send(&mono, started_at + length);
            fed_until = Instant::now();
        }
        let quiet = fed_until.elapsed();
        if quiet > QUIET_AFTER {
            mono.clear();
            mono.resize((quiet.as_secs_f64() * stream.rate as f64) as usize, 0.0);
            fed_until = Instant::now();
            send(&mono, fed_until);
        }
        if checked.elapsed() > DEVICE_CHECK {
            checked = Instant::now();
            if device_id(&default_device(&enumerator)?)? != id {
                return Ok(());
            }
        }
        thread::sleep(POLL);
    }
    Ok(())
}

fn default_device(enumerator: &IMMDeviceEnumerator) -> Result<IMMDevice, Error> {
    Ok(unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole)? })
}

fn device_id(device: &IMMDevice) -> Result<String, Error> {
    unsafe {
        let id = device.GetId()?;
        let text = id.to_string();
        CoTaskMemFree(Some(id.0 as *const _));
        Ok(text?)
    }
}

/// The name Windows shows for it.
fn device_name(device: &IMMDevice) -> Result<String, Error> {
    unsafe {
        let store = device.OpenPropertyStore(STGM_READ)?;
        Ok(store.GetValue(&PKEY_Device_FriendlyName)?.to_string())
    }
}

/// An open loopback stream.
struct Stream {
    client: IAudioClient,
    capture: IAudioCaptureClient,
    rate: u32,
    channels: usize,
}

impl Stream {
    fn open(device: &IMMDevice) -> Result<Self, Error> {
        unsafe {
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            let format = client.GetMixFormat()?;
            let WAVEFORMATEX {
                nChannels,
                nSamplesPerSec,
                ..
            } = *format;
            let supported = is_float(format);
            // 200 ms of room, so a busy moment doesn't lose sound. This adds no
            // delay, because packets are read as soon as they arrive.
            let opened = client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_LOOPBACK,
                2_000_000,
                0,
                format,
                None,
            );
            CoTaskMemFree(Some(format as *const _));
            if !supported {
                return Err("this device's sound format isn't supported".into());
            }
            opened?;
            let capture = client.GetService()?;
            client.Start()?;
            Ok(Self {
                client,
                capture,
                rate: nSamplesPerSec,
                channels: nChannels as usize,
            })
        }
    }

    /// Reads one waiting packet as mono, and returns when its first sample
    /// passed through.
    fn read(&self, mono: &mut Vec<f32>, clock: &Clock) -> Result<Option<Instant>, Error> {
        unsafe {
            if self.capture.GetNextPacketSize()? == 0 {
                return Ok(None);
            }
            let mut data = std::ptr::null_mut();
            let (mut frames, mut flags, mut position) = (0, 0, 0);
            self.capture.GetBuffer(
                &mut data,
                &mut frames,
                &mut flags,
                None,
                Some(&mut position),
            )?;
            mono.clear();
            if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                mono.resize(frames as usize, 0.0);
            } else {
                let length = frames as usize * self.channels;
                let samples = std::slice::from_raw_parts(data as *const f32, length);
                let share = 1.0 / self.channels as f32;
                mono.extend(
                    samples
                        .chunks_exact(self.channels)
                        .map(|frame| frame.iter().sum::<f32>() * share),
                );
            }
            self.capture.ReleaseBuffer(frames)?;
            Ok(Some(clock.instant(position)))
        }
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        let _ = unsafe { self.client.Stop() };
    }
}

unsafe fn is_float(format: *const WAVEFORMATEX) -> bool {
    unsafe {
        let WAVEFORMATEX {
            wFormatTag,
            wBitsPerSample,
            ..
        } = *format;
        let float = match wFormatTag as u32 {
            WAVE_FORMAT_IEEE_FLOAT => true,
            WAVE_FORMAT_EXTENSIBLE => {
                let kind = (*(format as *const WAVEFORMATEXTENSIBLE)).SubFormat;
                kind == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT
            }
            _ => false,
        };
        float && wBitsPerSample == 32
    }
}

/// Converts the times Windows puts on packets into `Instant`s.
struct Clock {
    frequency: i64,
}

impl Clock {
    fn new() -> Result<Self, Error> {
        let mut frequency = 0;
        unsafe { QueryPerformanceFrequency(&mut frequency)? };
        Ok(Self { frequency })
    }

    /// `position` is in 100 ns units on the performance counter.
    fn instant(&self, position: u64) -> Instant {
        let now = Instant::now();
        let mut counter = 0;
        if unsafe { QueryPerformanceCounter(&mut counter) }.is_err() {
            return now;
        }
        let counter = counter as i128 * 10_000_000 / self.frequency as i128;
        let age = (counter - position as i128).clamp(0, 10_000_000) as u64;
        now.checked_sub(Duration::from_nanos(age * 100))
            .unwrap_or(now)
    }
}

/// Keeps COM running on this thread while it is alive.
struct Com;

impl Com {
    fn start() -> windows::core::Result<Self> {
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
        Ok(Self)
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}
