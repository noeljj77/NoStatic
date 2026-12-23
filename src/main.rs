use std::time::{Duration, Instant};

use nostatic::audio::capture::Capture;

fn main() -> std::io::Result<()> {
    let capture = Capture::start()?;
    println!("Listening for 10 seconds.");
    let started = Instant::now();
    let mut updates = 0;
    while started.elapsed() < Duration::from_secs(10) {
        while let Some(update) = capture.next() {
            updates += 1;
            let frame = update.frame;
            if frame.onset || updates % 40 == 0 {
                println!(
                    "bass {:.2}  mids {:.2}  highs {:.2}  loudness {:.2}  delay {:>3} ms{}",
                    frame.bass,
                    frame.mids,
                    frame.highs,
                    frame.loudness,
                    update.heard_at.elapsed().as_millis(),
                    if frame.onset { "  beat" } else { "" },
                );
            }
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    println!("{updates} updates");
    Ok(())
}
