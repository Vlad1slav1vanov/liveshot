mod labels;
mod registration;

use crate::{
    model::Command,
    settings::{SHORTCUT_COUNT, SHORTCUTS},
};
use anyhow::Result;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState, hotkey::HotKey};
#[cfg(any(windows, target_os = "macos"))]
use labels::shortcut_label;
pub(crate) use registration::BindingConflict;
use registration::change_registration;

pub struct NativeKeys {
    manager: GlobalHotKeyManager,
    keys: [Option<HotKey>; SHORTCUT_COUNT],
}

#[cfg(target_os = "macos")]
#[derive(Default)]
struct PressedKeys(std::collections::HashSet<u32>);

#[cfg(target_os = "macos")]
impl PressedKeys {
    fn pressed(&mut self, event: GlobalHotKeyEvent) -> bool {
        match event.state {
            HotKeyState::Pressed => self.0.insert(event.id),
            HotKeyState::Released => {
                self.0.remove(&event.id);
                false
            }
        }
    }
}

impl NativeKeys {
    pub fn new(on_press: impl Fn(u32) + Send + Sync + 'static) -> Result<Self> {
        let manager = GlobalHotKeyManager::new()?;

        #[cfg(target_os = "macos")]
        let held = std::sync::Mutex::new(PressedKeys::default());
        GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
            #[cfg(target_os = "macos")]
            let pressed = held.lock().is_ok_and(|mut held| held.pressed(event));
            // The Windows backend registers MOD_NOREPEAT with RegisterHotKey.
            #[cfg(not(target_os = "macos"))]
            let pressed = event.state == HotKeyState::Pressed;
            if pressed {
                on_press(event.id);
            }
        }));

        Ok(Self {
            manager,
            keys: [None; SHORTCUT_COUNT],
        })
    }

    pub fn bind(
        &mut self,
        index: usize,
        value: &str,
        persist: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        change_registration(
            &mut self.keys,
            index,
            value,
            |key| self.manager.register(key),
            |key| self.manager.unregister(key),
            persist,
        )
    }

    #[cfg(any(windows, target_os = "macos"))]
    pub(crate) fn unbind(&mut self, index: usize) -> Result<()> {
        registration::clear_registration(&mut self.keys[index], |key| self.manager.unregister(key))
    }

    pub fn action(&self, id: u32) -> Option<Command> {
        command_for_id(&self.keys, id)
    }

    pub fn is_bound(&self, index: usize) -> bool {
        self.keys[index].is_some()
    }

    #[cfg(any(windows, target_os = "macos"))]
    pub(crate) fn active_label(&self, command: Command) -> Option<String> {
        let index = SHORTCUTS
            .iter()
            .position(|shortcut| shortcut.command() == command)?;
        self.keys[index].map(shortcut_label)
    }

    pub(crate) fn owner(&self, binding: &str) -> Option<usize> {
        let key = binding.parse::<HotKey>().ok()?;
        self.keys.iter().position(|k| *k == Some(key))
    }
}

fn command_for_id(keys: &[Option<HotKey>; SHORTCUT_COUNT], id: u32) -> Option<Command> {
    keys.iter()
        .position(|k| k.is_some_and(|k| k.id() == id))
        .map(|i| SHORTCUTS[i].command())
}

#[cfg(test)]
mod tests;
