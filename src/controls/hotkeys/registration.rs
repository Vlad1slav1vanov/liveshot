use anyhow::{Context, Result};
use global_hotkey::hotkey::HotKey;
use std::fmt;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum BindingConflict {
    Command,
    System,
}

impl fmt::Display for BindingConflict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Command => "Это сочетание уже назначено другой команде",
            Self::System => "Сочетание занято другой программой",
        })
    }
}

impl std::error::Error for BindingConflict {}

pub(super) fn replacement(
    keys: &[Option<HotKey>],
    index: usize,
    value: &str,
) -> Result<Option<HotKey>> {
    let candidate = value.parse::<HotKey>().context("Недопустимое сочетание")?;
    if keys
        .iter()
        .enumerate()
        .any(|(i, &key)| i != index && key == Some(candidate))
    {
        return Err(BindingConflict::Command.into());
    }
    Ok((keys[index] != Some(candidate)).then_some(candidate))
}

pub(super) fn change_registration(
    keys: &mut [Option<HotKey>],
    index: usize,
    value: &str,
    register: impl FnOnce(HotKey) -> global_hotkey::Result<()>,
    unregister: impl FnOnce(HotKey) -> global_hotkey::Result<()>,
    persist: impl FnOnce() -> Result<()>,
) -> Result<()> {
    let Some(candidate) = replacement(keys, index, value)? else {
        return persist();
    };

    match register(candidate) {
        Ok(()) => {}
        Err(global_hotkey::Error::AlreadyRegistered(_)) => {
            return Err(BindingConflict::System.into());
        }
        Err(error) => return Err(error).context("Не удалось назначить сочетание"),
    }

    // Keep the previous key registered until the new assignment reaches disk.
    if let Err(error) = persist() {
        if let Err(rollback) = unregister(candidate) {
            return Err(error.context(format!("Не удалось освободить новое сочетание: {rollback}")));
        }
        return Err(error);
    }

    if let Some(previous) = keys[index].replace(candidate) {
        unregister(previous).context("Не удалось освободить прежнее сочетание")?;
    }
    Ok(())
}

#[cfg(any(windows, target_os = "macos"))]
pub(super) fn clear_registration(
    slot: &mut Option<HotKey>,
    unregister: impl FnOnce(HotKey) -> global_hotkey::Result<()>,
) -> Result<()> {
    if let Some(key) = *slot {
        unregister(key).context("Не удалось освободить сочетание")?;
        *slot = None;
    }
    Ok(())
}
