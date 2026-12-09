use crate::{app::Event, model::Command};
use anyhow::Result;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState, hotkey::HotKey};
use std::fmt;
use winit::event_loop::EventLoopProxy;

#[derive(Debug)]
pub(crate) struct BindingConflict;

impl fmt::Display for BindingConflict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Это сочетание уже назначено другой команде")
    }
}

impl std::error::Error for BindingConflict {}

pub struct NativeKeys {
    manager: GlobalHotKeyManager,
    keys: [Option<HotKey>; 2],
}

impl NativeKeys {
    pub fn new(proxy: EventLoopProxy<Event>) -> Result<Self> {
        let manager = GlobalHotKeyManager::new()?;

        GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
            if event.state == HotKeyState::Pressed {
                let _ = proxy.send_event(Event::Hotkey(event.id));
            }
        }));

        Ok(Self {
            manager,
            keys: [None, None],
        })
    }

    pub fn bind(&mut self, index: usize, value: &str) -> Result<()> {
        let Some(key) = replacement(&self.keys, index, value)? else {
            return Ok(());
        };

        self.manager.register(key)?;
        if let Some(old) = self.keys[index]
            && let Err(e) = self.manager.unregister(old)
        {
            let _ = self.manager.unregister(key);
            return Err(e.into());
        }

        self.keys[index] = Some(key);
        Ok(())
    }

    pub fn action(&self, id: u32) -> Option<Command> {
        self.keys
            .iter()
            .position(|k| k.is_some_and(|k| k.id() == id))
            .map(|i| [Command::Area, Command::Full][i])
    }

    pub fn label(&self, index: usize) -> String {
        self.keys[index]
            .map(|k| k.to_string())
            .unwrap_or_else(|| "Не назначено".into())
    }
}

fn replacement(keys: &[Option<HotKey>; 2], index: usize, value: &str) -> Result<Option<HotKey>> {
    let candidate = value.parse::<HotKey>()?;
    if keys[1 - index] == Some(candidate) {
        return Err(BindingConflict.into());
    }
    Ok((keys[index] != Some(candidate)).then_some(candidate))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;

    #[test]
    fn conflicting_shortcut_leaves_both_saved_assignments_available_after_reload() {
        let config = tempfile::tempdir().unwrap();
        let file = config.path().join("settings.json");
        let before = Settings {
            area: "Ctrl+Alt+F8".into(),
            full: "Ctrl+Alt+F9".into(),
            ..Settings::default()
        };
        before.write(&file).unwrap();
        let keys = before
            .hotkeys()
            .map(|value| Some(value.parse::<HotKey>().unwrap()));
        assert!(
            replacement(&keys, 0, "Control+Alt+F9")
                .unwrap_err()
                .is::<BindingConflict>()
        );
        assert_eq!(Settings::load(&file).unwrap().hotkeys(), before.hotkeys());
        assert_eq!(replacement(&keys, 0, &before.area).unwrap(), None);
    }
}
