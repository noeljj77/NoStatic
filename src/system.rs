//! Small questions and requests for Windows.

use windows::Win32::System::Power::{ES_CONTINUOUS, ES_DISPLAY_REQUIRED, SetThreadExecutionState};
use windows::Win32::UI::WindowsAndMessaging::{
    SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
};

/// Whether Windows shows its own animations. People who switch them off want
/// less movement.
pub fn animations() -> bool {
    let mut on = windows::core::BOOL(1);
    let asked = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&raw mut on).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    asked.is_err() || on.as_bool()
}

/// Keeps the screen on while this is awake. Windows forgets it when the app ends.
#[derive(Default)]
pub struct Awake(bool);

impl Awake {
    pub fn set(&mut self, awake: bool) {
        if self.0 != awake {
            self.0 = awake;
            let state = match awake {
                true => ES_CONTINUOUS | ES_DISPLAY_REQUIRED,
                false => ES_CONTINUOUS,
            };
            unsafe { SetThreadExecutionState(state) };
        }
    }
}
