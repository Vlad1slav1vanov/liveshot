pub(crate) mod effects;
pub(crate) mod gif;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(any(windows, target_os = "macos"))]
pub(crate) mod mp4;
#[cfg(any(windows, target_os = "macos"))]
mod outcome;
mod paint;
mod stage;
#[cfg(any(windows, target_os = "macos"))]
mod worker;

#[cfg(any(windows, target_os = "macos"))]
pub(crate) use outcome::{Format, Saved};
pub(crate) use stage::Stage;
#[cfg(any(windows, target_os = "macos"))]
pub(crate) use stage::{Clock, Status};
#[cfg(any(windows, target_os = "macos"))]
pub(crate) use worker::{SessionId, Worker};
