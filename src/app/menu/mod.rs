//! Both native menus are projections of the same state. A menu action carries
//! the revision it was presented with, never a request to toggle an unknown session.

mod availability;
#[cfg(any(windows, target_os = "macos"))]
mod presentation;
#[cfg(any(windows, target_os = "macos"))]
mod state;
#[cfg(all(test, any(windows, target_os = "macos")))]
mod tests;

use super::{App, Event};
#[cfg(any(windows, target_os = "macos"))]
use crate::controls::tray::Request;
use crate::controls::{self, TrayIcon, tray::TrayEvent};
#[cfg(target_os = "macos")]
use crate::model::Command;
#[cfg(any(windows, target_os = "macos"))]
use crate::settings::{SHORTCUT_COUNT, ShotAction};
use anyhow::Result;
#[cfg(any(windows, target_os = "macos"))]
pub(super) use state::State;
#[cfg(any(windows, target_os = "macos"))]
use winit::event_loop::ActiveEventLoop;

impl App {
    pub(super) fn create_tray(&self) -> Result<TrayIcon> {
        let proxy = self.proxy.clone();
        controls::tray(move |event| {
            let event = match event {
                #[cfg(any(windows, target_os = "macos"))]
                TrayEvent::Action(request) => Event::MenuAction(request),
                #[cfg(windows)]
                TrayEvent::DisplaysChanged => Event::DisplaysChanged,
                #[cfg(target_os = "linux")]
                TrayEvent::Menu(command) => Event::Menu(command),
            };
            let _ = proxy.send_event(event);
        })
    }

    #[cfg(any(windows, target_os = "macos"))]
    pub(super) fn sync_menu(&mut self, el: &ActiveEventLoop) {
        let Some(tray) = &self.tray else { return };
        let gate = self.availability(el);
        let notice = if gate.status.is_some() {
            &self.notice
        } else {
            ""
        };
        let context = presentation::Context {
            gate,
            automatic: self.settings.area_action != ShotAction::Edit,
            audio: self.settings.audio,
            show_cursor: self
                .active_recording
                .cursor()
                .unwrap_or(self.settings.show_cursor),
            highlight_cursor: self.settings.highlight_cursor,
            show_clicks: self.settings.show_clicks,
            clicks_unavailable: self.active_recording.clicks_unavailable(),
            conflict: self.binding_errors.iter().any(Option::is_some),
        };
        let labels: [Option<&str>; SHORTCUT_COUNT] = std::array::from_fn(|i| {
            self.keys
                .as_ref()
                .filter(|keys| keys.is_bound(i))
                .map(|_| self.labels[i].as_str())
        });
        if let Err(e) = self
            .menu_state
            .sync(context, labels, notice, |menu| tray.update(menu))
        {
            eprintln!("Не удалось обновить меню. {e:#}");
        }
    }

    #[cfg(any(windows, target_os = "macos"))]
    pub(super) fn menu_command(&mut self, el: &ActiveEventLoop, request: Request) {
        self.sync_menu(el);
        if self.menu_state.accepts(request.revision, request.command) {
            self.dispatch(el, request.command, true, Some(request.display));
        }
        // AppKit checks the native item before dispatch. Restore the saved
        // value even when the revision was stale or writing the profile failed.
        #[cfg(target_os = "macos")]
        if matches!(
            request.command,
            Command::ToggleAudio(_)
                | Command::ToggleCursor
                | Command::ToggleHighlight
                | Command::ToggleClicks
        ) {
            self.menu_state.invalidate();
            self.sync_menu(el);
        }
    }
}
