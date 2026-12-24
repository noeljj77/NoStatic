//! Reads the options and starts the app.

// No empty console window next to the visuals.
#![windows_subsystem = "windows"]

use std::path::PathBuf;
use std::time::Duration;

use nostatic::app::{self, Options};
use nostatic::bench;
use nostatic::demo;
use nostatic::render::gpu::{Error, Preference};
use nostatic::system;

const HELP: &str = "\
NoStatic, a full-screen music visualiser

  --gpu integrated|dedicated  Which graphics card to use
  --lyrics FOLDER             Where your .lrc files are (normally Music\\NoStatic)
  --offline                   Never look for lyrics online
  --windowed                  Open in a window instead of full screen
  --demo [FOLDER]             Save frames of a generated track, without a window
  --only NAME                 With --demo, only the runs with this in their name
  --bench [HEIGHT]            Measure how long each scene takes, without a window
  --endure MINUTES            Play many songs quickly and watch the memory
  --measure SECONDS           Run for a while, print timings, then quit
  --uncapped                  Draw as fast as possible, for measuring
";

fn main() {
    let typed = system::use_console();
    if let Err(error) = start() {
        eprintln!("{error}");
        if !typed {
            system::complain(&error.to_string());
        }
        std::process::exit(1);
    }
}

fn start() -> Result<(), Error> {
    let mut options = Options {
        gpu: Preference::Integrated,
        measure: None,
        uncapped: false,
        lyrics_folder: dirs::audio_dir().map(|music| music.join("NoStatic")),
        offline: false,
        windowed: false,
    };
    let mut demo_folder = None;
    let mut only = None;
    let mut measure_scenes = None;
    let mut endure = None;
    let mut args = std::env::args().skip(1).peekable();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--gpu" => {
                options.gpu = match args.next().as_deref() {
                    Some("integrated") => Preference::Integrated,
                    Some("dedicated") => Preference::Dedicated,
                    _ => return Err("--gpu needs integrated or dedicated".into()),
                }
            }
            "--demo" => {
                let folder = args.next_if(|next| !next.starts_with("--"));
                demo_folder = Some(PathBuf::from(folder.unwrap_or("demo-frames".into())));
            }
            "--only" => only = Some(args.next().ok_or("--only needs a name")?),
            "--bench" => {
                let height = args.next_if(|next| !next.starts_with("--"));
                let height = height.map_or(Ok(1080), |height| height.parse());
                measure_scenes = Some(height.map_err(|_| "--bench needs a height in pixels")?);
            }
            "--endure" => {
                let minutes = args.next().and_then(|minutes| minutes.parse().ok());
                endure = Some(minutes.ok_or("--endure needs a number of minutes")?);
            }
            "--measure" => {
                let seconds = args.next().and_then(|s| s.parse().ok());
                let seconds = seconds.ok_or("--measure needs a number of seconds")?;
                options.measure = Some(Duration::from_secs(seconds));
            }
            "--lyrics" => {
                let folder = args.next().ok_or("--lyrics needs a folder")?;
                options.lyrics_folder = Some(folder.into());
            }
            "--windowed" => options.windowed = true,
            "--offline" => options.offline = true,
            "--uncapped" => options.uncapped = true,
            "--help" | "-h" => {
                print!("{HELP}");
                return Ok(());
            }
            other => return Err(format!("unknown option {other}, try --help").into()),
        }
    }
    if let Some(height) = measure_scenes {
        return bench::run(options.gpu, height);
    }
    if let Some(minutes) = endure {
        return bench::endure(options.gpu, minutes);
    }
    match demo_folder {
        Some(folder) => demo::run(&folder, options.gpu, only.as_deref()),
        None => app::run(options),
    }
}
