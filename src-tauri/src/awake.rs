//! Keeping the computer awake while a reply runs (`cancel::Cancellations` says when): Windows
//! power request "system required" — the screen may still turn off, the system does not sleep.
//! Other systems: nothing.

/// The switch handed to `Cancellations::with_power`.
pub fn system() -> Box<dyn Fn(bool) + Send + Sync> {
    #[cfg(windows)]
    {
        windows_power()
    }
    #[cfg(not(windows))]
    {
        Box::new(|_| {})
    }
}

#[cfg(windows)]
fn windows_power() -> Box<dyn Fn(bool) + Send + Sync> {
    use windows::core::PWSTR;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::Power::{
        PowerClearRequest, PowerCreateRequest, PowerRequestSystemRequired, PowerSetRequest,
    };
    use windows::Win32::System::Threading::{POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT, REASON_CONTEXT_0};

    // Shown by `powercfg /requests`; the text lives as long as the app.
    let reason: &'static mut [u16] =
        Box::leak("lLLM: a model reply is running".encode_utf16().chain(std::iter::once(0)).collect());
    let context = REASON_CONTEXT {
        Version: windows::Win32::System::SystemServices::POWER_REQUEST_CONTEXT_VERSION,
        Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
        Reason: REASON_CONTEXT_0 { SimpleReasonString: PWSTR(reason.as_mut_ptr()) },
    };
    // SAFETY: `context` and its text are valid for the call; the handle is kept for the app's life.
    let request = match unsafe { PowerCreateRequest(&context) } {
        Ok(handle) => handle.0 as isize,
        Err(e) => {
            log::warn!("no power request: {e}");
            return Box::new(|_| {});
        }
    };
    Box::new(move |on| {
        let handle = HANDLE(request as *mut core::ffi::c_void);
        // SAFETY: a handle from PowerCreateRequest, never closed.
        let done = unsafe {
            if on {
                PowerSetRequest(handle, PowerRequestSystemRequired)
            } else {
                PowerClearRequest(handle, PowerRequestSystemRequired)
            }
        };
        if let Err(e) = done {
            log::warn!("power request ({on}): {e}");
        }
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_system_switch_can_be_turned_on_and_off() {
        let power = super::system();
        power(true);
        power(false);
    }
}
