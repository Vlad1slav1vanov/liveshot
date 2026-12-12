#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub(crate) use windows::{Prepared, copy, copy_image, copy_text, prepare, publish_prepared};
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub(crate) use macos::{Prepared, copy, copy_image, copy_text, prepare, publish_prepared};
