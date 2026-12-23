# NoStatic

A full-screen music visualiser for Windows, where the lyrics are the show.

Play music in any app and open NoStatic. It listens to what the PC is playing
and moves with it. Timed lyrics are the next step, then designed scenes.

**Status:** early development. There is a debug view that follows the sound,
and no lyrics yet.

## Build

You need Windows 10 or 11, Rust with the MSVC toolchain, and the Visual Studio
C++ Build Tools.

```
cargo run --release
```

## Privacy

Sound is analysed live in memory and thrown away. Nothing is recorded, saved or
uploaded.

## Licence

[MIT](LICENSE)
