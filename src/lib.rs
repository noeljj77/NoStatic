//! NoStatic: a full-screen music visualiser where the lyrics are the show.

#[cfg(windows)]
pub mod app;
pub mod audio;
pub mod bench;
pub mod demo;
pub mod kept;
pub mod lyrics;
#[cfg(windows)]
pub mod player;
pub mod render;
pub mod scenes;
pub mod session;
pub mod settings;
pub mod stats;
pub mod styles;
#[cfg(windows)]
pub mod system;
pub mod ui;
