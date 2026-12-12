use super::ShortcutEdit;
use crate::{
    controls::{BindingConflict, NativeKeys},
    settings::SHORTCUTS,
};
pub(super) fn assignment_error(
    previous: Option<&str>,
    owner: Option<usize>,
    value: &str,
    error: &anyhow::Error,
) -> String {
    let reason = match (error.downcast_ref::<BindingConflict>(), owner) {
        (Some(BindingConflict::Command), Some(index)) => {
            format!("Занято командой «{}».", SHORTCUTS[index].label())
        }
        _ => format!("{error}."),
    };
    let candidate = NativeKeys::display_name(value)
        .map(|name| format!("{name} · "))
        .unwrap_or_default();
    let status = previous
        .map(|old| format!("Действует {old}."))
        .unwrap_or_else(|| "Не назначено. Команда доступна в меню.".into());
    format!("{candidate}{reason} {status}")
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum ShortcutRoute {
    Dispatch(crate::model::Command),
    Conflict(usize, String),
    Cancel,
}

pub(super) fn route_hotkey(
    edit: Option<&ShortcutEdit>,
    command: crate::model::Command,
    active: Option<&str>,
) -> ShortcutRoute {
    let Some(edit) = edit else {
        return ShortcutRoute::Dispatch(command);
    };
    let index = edit.index;
    let owner = SHORTCUTS
        .iter()
        .position(|shortcut| shortcut.command() == command);
    if owner == Some(index) {
        ShortcutRoute::Cancel
    } else {
        ShortcutRoute::Conflict(
            index,
            assignment_error(active, owner, "", &BindingConflict::Command.into()),
        )
    }
}

pub(super) fn leave_edit(
    edit: &mut Option<ShortcutEdit>,
    errors: &mut [Option<String>],
    bound: impl FnOnce(usize) -> bool,
) {
    if let Some(recording) = edit.take()
        && bound(recording.index)
    {
        errors[recording.index] = None;
    }
}
