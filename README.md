# NoStatic

A full-screen music visualiser for Windows, where the lyrics are the show.

Play music in any app and open NoStatic. It sees which song is playing, finds
timed lyrics for it, and performs each line as it is sung.

**Status:** early development. The first scene is **Paper**: big type on a sheet
of paper that ripples with the beat. More scenes come next.

There are two lyric styles so far:

- **Glow:** words burn into the page as they are sung, then cool like embers.
- **Kinetic:** huge type, one phrase at a time, that follows the song's energy.

Most lyrics only have a time for each line, so the timing of single words is
usually an estimate. Real word times are used when a file has them.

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
| L | Next lyric style |
| H | Hide or show lyrics |
| `[` / `]` | Lyrics earlier or later, remembered for each song |
| Space | Start the lyrics, for players that don't report a position |
| D | Show what the sound analysis hears |

On a PC with two graphics cards it uses the integrated one. Add
`-- --gpu dedicated` to use the other, or `-- --help` to see every option.

## Lyrics

NoStatic looks in this order:

1. Your own `.lrc` files in `Music\NoStatic`, named `Artist - Title.lrc`. Use
   `--lyrics FOLDER` for a different folder.
2. Lyrics it has already found.
3. [LRCLIB](https://lrclib.net), a free lyrics database.

It only shows lyrics when the title, artist and length agree, because wrong
lyrics are worse than none.

## Flashing lights

Every picture passes through a limiter before it reaches the screen. It keeps
any part of the screen from flashing more than 3 times in a second, and is
stricter with red. This lowers the risk for people with photosensitive epilepsy,
but can't remove it. Stop if you feel unwell.

## Privacy

Sound is analysed live in memory and thrown away. Nothing is recorded, saved or
uploaded.

The only thing that leaves your PC is the title, artist, album and length of the
song, sent to LRCLIB to find its lyrics. Use `--offline` to switch that off.

## Licence

[MIT](LICENSE)
