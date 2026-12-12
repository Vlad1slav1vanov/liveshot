mod stream;
pub(super) use stream::DisplayStream;

use anyhow::Result;
use std::ffi::{CStr, c_char, c_void};

unsafe extern "C" {
    fn free(pointer: *mut c_void);
}

pub(super) fn check(error: *mut c_char) -> Result<()> {
    if !error.is_null() {
        // The native layer returns a strdup-owned UTF-8 message on failure.
        let message = unsafe { CStr::from_ptr(error) }
            .to_string_lossy()
            .into_owned();
        unsafe { free(error.cast()) };
        anyhow::bail!(message);
    }
    Ok(())
}
