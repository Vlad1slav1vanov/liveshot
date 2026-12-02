use crate::{app::Event, model::Command};
use anyhow::{Result, ensure};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState, hotkey::HotKey};
use winit::event_loop::EventLoopProxy;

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
        let key = value.parse::<HotKey>()?;
        ensure!(
            self.keys[1 - index] != Some(key),
            "Это сочетание уже назначено другой команде"
        );

        if self.keys[index] == Some(key) {
            return Ok(());
        }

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
