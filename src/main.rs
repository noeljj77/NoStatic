use std::path::PathBuf;
use std::time::Duration;

use nostatic::app::{self, Options};
use nostatic::demo;
use nostatic::render::gpu::{Error, Preference};

const HELP: &str = "\
NoStatic, a full-screen music visualiser

  --gpu integrated|dedicated  Which graphics card to use
  --demo [FOLDER]             Save frames of a generated track, without a window
  --measure SECONDS           Run for a while, print timings, then quit
  --uncapped                  Draw as fast as possible, for measuring
";

fn main() -> Result<(), Error> {
    let mut options = Options {
        gpu: Preference::Integrated,
        measure: None,
        uncapped: false,
    };
    let mut demo_folder = None;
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
            "--measure" => {
                let seconds = args.next().and_then(|s| s.parse().ok());
                let seconds = seconds.ok_or("--measure needs a number of seconds")?;
                options.measure = Some(Duration::from_secs(seconds));
            }
            "--uncapped" => options.uncapped = true,
            "--help" | "-h" => {
                print!("{HELP}");
                return Ok(());
            }
            other => return Err(format!("unknown option {other}, try --help").into()),
        }
    }
    match demo_folder {
        Some(folder) => demo::run(&folder, options.gpu),
        None => app::run(options),
    }
}
