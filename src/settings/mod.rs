mod profile;
mod shortcuts;
mod update;

#[cfg(any(windows, target_os = "macos", test))]
pub(crate) use profile::{AudioMix, AudioSources};
pub(crate) use profile::{Settings, ShotAction, Theme};
pub(crate) use shortcuts::{SHORTCUT_COUNT, SHORTCUTS, Shortcut};
pub(crate) use update::ProfileChange;

#[cfg(test)]
mod tests;
