//! Hold off Windows idle sleep while music plays (screen still turns off and locks).

use std::sync::Mutex;

use windows::core::{w, PWSTR};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Power::{
    PowerClearRequest, PowerCreateRequest, PowerRequestExecutionRequired,
    PowerRequestSystemRequired, PowerSetRequest, POWER_REQUEST_TYPE,
};
use windows::Win32::System::Threading::{
    POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT, REASON_CONTEXT_0,
};

const KINDS: [POWER_REQUEST_TYPE; 2] = [PowerRequestSystemRequired, PowerRequestExecutionRequired];

struct Request(HANDLE);
// SAFETY: A Windows power request is a kernel handle usable from any thread.
unsafe impl Send for Request {}

static STATE: Mutex<Option<(Request, bool)>> = Mutex::new(None);

pub fn set_playing(playing: bool) {
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if state.is_none() && playing {
        match create() {
            Ok(h) => *state = Some((Request(h), false)),
            Err(e) => tracing::warn!(error = %e, "could not hold off sleep"),
        }
    }
    let Some((req, held)) = state.as_mut() else { return };
    if *held == playing {
        return;
    }
    *held = playing;
    for kind in KINDS {
        // SAFETY: `req.0` is a live power request for the process lifetime.
        let done = unsafe {
            if playing {
                PowerSetRequest(req.0, kind)
            } else {
                PowerClearRequest(req.0, kind)
            }
        };
        if let Err(e) = done {
            tracing::warn!(error = %e, playing, kind = kind.0, "sleep power request failed");
        }
    }
}

fn create() -> windows::core::Result<HANDLE> {
    let reason = REASON_CONTEXT {
        Version: 0,
        Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
        Reason: REASON_CONTEXT_0 {
            SimpleReasonString: PWSTR(w!("Playing music").as_ptr().cast_mut()),
        },
    };
    // SAFETY: `reason` outlives the call and Windows copies the string.
    unsafe { PowerCreateRequest(&reason) }
}
