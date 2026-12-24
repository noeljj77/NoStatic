# NoStatic

A full-screen music visualiser for Windows, where the lyrics are the show.

Play music in any app and open NoStatic. It sees which song is playing, finds
timed lyrics for it, and performs each line as it is sung.

![Six pictures: heavy off-white words packed at right angles, a pixel street at night, writing on a rainy window, light words among stars, words drawn as outlines, and big type on green paper](docs/scenes.png)

**Status:** early, but it works. Problems and ideas are welcome in the issues.

There are five scenes:

- **Midnight:** near-black and off-white, with nothing else on screen. Two thin
  lines carry the beat while nobody sings.
- **Rainy Window:** a city at night behind fogged glass. The words are wiped into
  the fog, and beats send drops running down.
- **Deep Field:** drifting through dust and stars that have real depth.
- **Cassette:** a small pixel world at night, where someone walks along a street of
  tape in time with the music.
- **Paper:** big type on a sheet of paper that ripples with the beat.

And seven lyric styles, which work in every scene:

- **Angles:** heavy words packed into a block, some flat and some on their side.
- **Glow:** words light up as they are sung, then cool like embers.
- **Kinetic:** huge type, one phrase at a time, that follows the song's energy.
- **Drift:** light words that float in from far away and pass by.
- **Ink:** handwriting that soaks in and dries out.
- **Shatter:** a line breaks into pieces once it has been sung.
- **Trace:** a point of light draws each word, which fills in as it is sung.

Most lyrics only have a time for each line, so the timing of single words is
usually an estimate. Real word times are used when a file has them.

## Install

Download `NoStatic-Setup.exe` from the
[releases page](https://github.com/noeljj77/NoStatic/releases) and open it. It
needs Windows 10 or 11, and no administrator.

Windows may say it doesn't know the app, because it isn't signed. Choose **More
info**, then **Run anyway**, if you trust it.

Remove it like any other app, in the Windows settings. Lyrics and settings stay in
`%LOCALAPPDATA%\NoStatic` until you delete that folder.

## Build

You need Windows 10 or 11, Rust with the MSVC toolchain, and the Visual Studio
C++ Build Tools.

```
cargo run --release
```

| Key | Action |
|---|---|
| F | Full screen on or off |
| Esc | Leave full screen, then quit |
| Left / Right | Previous or next scene |
| A | Pick a scene for each song by itself, on or off |
| L | Next lyric style, remembered for each scene |
| H | Hide or show lyrics |
| S | Settings |
| / | Search for this song's lyrics |
| C | Calm mode on or off |
| `[` / `]` | Lyrics earlier or later, remembered for each song |
| Space | Start the lyrics, for players that don't report a position |
| D | Show what the sound analysis hears |

On a PC with two graphics cards it uses the integrated one. Add
`-- --gpu dedicated` to use the other, or `-- --help` to see every option.

## Settings

Press S for the scene, lyric style, movement, text size, timing, monitor and calm
mode. NoStatic remembers them.

**Sound delay** is for headphones that play late, as most Bluetooth ones do. It
holds the visuals back to match, and is remembered for each device.

**Calm mode** removes everything that jumps with the beat, along with fast zooms
and turns. It switches itself on if Windows has animation effects switched off.

## Lyrics

NoStatic looks in this order:

1. Your own `.lrc` files in `Music\NoStatic`, named `Artist - Title.lrc`. Use
   `--lyrics FOLDER` for a different folder.
2. Lyrics it has already found.
3. [LRCLIB](https://lrclib.net), a free lyrics database.

It only shows lyrics when the title, artist and length agree, because wrong
lyrics are worse than none. If it finds none, or the wrong ones, press / to search
for them yourself. NoStatic keeps your choice for that song.

## Flashing lights

Every picture passes through a limiter before it reaches the screen. It keeps
any part of the screen from flashing more than 3 times in a second, and is
stricter with red. This lowers the risk for people with photosensitive epilepsy,
but can't remove it. Stop if you feel unwell.

## Privacy

Sound is analysed live in memory and thrown away. Nothing is recorded, saved or
uploaded.

The only thing that leaves your PC is the title, artist, album and length of the
song, and anything you type in the search, sent to LRCLIB to find lyrics. Switch
that off with **Look online** in the settings, or with `--offline`.

## Speed

Milliseconds to draw a frame, on a laptop's integrated Intel UHD Graphics. At 60
frames a second there are 16.7. Every scene also needs the flash limiter.

| | 3840 x 2160, with words |
|---|---|
| Midnight | 4.0 |
| Rainy Window | 8.0 |
| Deep Field | 6.5 |
| Cassette | 1.6 |
| Paper | 8.7 |
| Flash limiter | 5.7 |

If frames start to come late, NoStatic draws the background of Paper and Deep
Field with less detail. The words always stay sharp.

Measure your own with `--bench`, or `--bench 2160` for a 4K screen.

## Licence

[MIT](LICENSE)
