pub(crate) mod accessibility;
#[cfg(target_os = "linux")]
pub(crate) mod linux;
mod open;
#[cfg(any(windows, target_os = "macos"))]
pub(crate) mod startup;
pub(crate) use open::open;
