//! Small questions and requests for Windows.

use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
use windows::Win32::System::Power::{ES_CONTINUOUS, ES_DISPLAY_REQUIRED, SetThreadExecutionState};
use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
use windows::Win32::System::Threading::GetCurrentProcess;
use windows::Win32::UI::WindowsAndMessaging::{
    MB_ICONERROR, MB_OK, MessageBoxW, SPI_GETCLIENTAREAANIMATION,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
};
use windows::core::{HSTRING, w};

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

/// Lets messages show in the terminal the app was started from. False if there
/// is none, because it was opened with a click.
pub fn use_console() -> bool {
    unsafe { AttachConsole(ATTACH_PARENT_PROCESS) }.is_ok()
}

/// Shows why the app can't go on.
pub fn complain(problem: &str) {
    let text = HSTRING::from(format!("NoStatic has to stop.\n\n{problem}"));
    unsafe { MessageBoxW(None, &text, w!("NoStatic"), MB_ICONERROR | MB_OK) };
}

/// Megabytes of memory that belong to this app alone.
pub fn memory() -> f32 {
    let mut counters = PROCESS_MEMORY_COUNTERS_EX::default();
    let size = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
    let asked =
        unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut counters).cast(), size) };
    if asked.as_bool() {
        counters.PrivateUsage as f32 / 1024.0 / 1024.0
    } else {
        0.0
    }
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
