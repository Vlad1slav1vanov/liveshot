use super::*;
use winit::event::MouseScrollDelta;

impl SettingsView {
    fn scroll_by(&mut self, amount: f32) {
        self.scroll = (self.scroll + amount).clamp(0., self.limit);
        self.reveal = false;
    }

    pub(super) fn key(
        &mut self,
        state: &mut Interaction,
        key: NamedKey,
        backwards: bool,
        repeat: bool,
        height: f32,
    ) -> KeyOutcome {
        let selected = Action::Tab(self.page);
        let mut focus = state.focus;
        match key {
            NamedKey::Tab => {
                let stops =
                    std::iter::once(selected).chain(self.stops.iter().map(|(action, _)| *action));
                focus = step(stops, focus, backwards);
            }
            NamedKey::ArrowLeft | NamedKey::ArrowRight if focus == Some(selected) => {
                let next = step(
                    PAGES.iter().map(|(p, _)| Action::Tab(*p)),
                    focus,
                    key == NamedKey::ArrowLeft,
                );
                return KeyOutcome::activate(next.filter(|_| !repeat));
            }
            NamedKey::Enter | NamedKey::Space if focus.is_some() => {
                let active = focus
                    .filter(|a| *a == selected || self.stops.iter().any(|(action, _)| action == a));
                return KeyOutcome::activate(active.filter(|_| !repeat));
            }
            NamedKey::PageDown
            | NamedKey::PageUp
            | NamedKey::Home
            | NamedKey::End
            | NamedKey::ArrowDown
            | NamedKey::ArrowUp => {
                self.scroll_by(match key {
                    NamedKey::PageDown => height - HEADER - 32.,
                    NamedKey::PageUp => -(height - HEADER - 32.),
                    NamedKey::Home => -self.limit,
                    NamedKey::End => self.limit,
                    NamedKey::ArrowDown => 40.,
                    _ => -40.,
                });
                state.keyboard_focus(None);
                return KeyOutcome::Redraw;
            }
            _ => return KeyOutcome::Ignored,
        }
        state.keyboard_focus(focus);
        self.reveal = true;
        KeyOutcome::Redraw
    }

    pub(super) fn change_page(&mut self, page: SettingsPage, state: &mut Interaction) -> bool {
        if self.page == page {
            return false;
        }
        self.page = page;
        self.scroll = 0.;
        self.expanded = false;
        self.stops.clear();
        self.cache = None;
        state.focus = state.focus.map(|_| Action::Tab(page));
        state.cancel_press();
        true
    }
}

impl WindowUi {
    pub(crate) fn change_page(&mut self, page: SettingsPage) -> bool {
        if !self.settings_view.change_page(page, &mut self.interaction) {
            return false;
        }
        self.hits.retain(|t| t.group == Some(Group::Tabs));
        true
    }

    pub(crate) fn path_selected(&self) -> bool {
        self.settings_view.page == General && self.settings_view.expanded
    }
    pub(crate) fn select_path(&mut self) {
        self.settings_view.expanded = !self.settings_view.expanded;
        #[cfg(any(windows, target_os = "macos"))]
        {
            self.settings_view.path_copied = false;
        }
        self.focus_control(Action::Setting(Set::Path));
    }
    pub(crate) fn close_settings_popup(&mut self) -> bool {
        if self.path_selected() {
            self.select_path();
            true
        } else {
            false
        }
    }

    pub(crate) fn focus_control(&mut self, action: Action) {
        self.interaction.keyboard_focus(Some(action));
        self.settings_view.reveal = true;
    }

    pub(crate) fn scroll_settings(&mut self, delta: MouseScrollDelta) {
        let offset = match delta {
            MouseScrollDelta::LineDelta(_, y) => y * 44.,
            MouseScrollDelta::PixelDelta(p) => p.y as f32 / self.scale(),
        };
        self.interaction.cancel_press();
        self.settings_view.scroll_by(-offset);
    }

    pub(crate) fn jump_to_pointer(&mut self) {
        let Some(p) = self.pointer else { return };
        let s = self.scale();
        let track = self.canvas.height() as f32 / s - HEADER - 16.;
        let position = (p.y / s - HEADER - 8.) / track.max(1.);
        self.settings_view.scroll = self.settings_view.limit * position.clamp(0., 1.);
        self.settings_view.reveal = false;
    }

    pub(crate) fn settings_key(
        &mut self,
        key: NamedKey,
        backwards: bool,
        repeat: bool,
    ) -> KeyOutcome {
        let height = self.canvas.height() as f32 / self.scale();
        self.settings_view
            .key(&mut self.interaction, key, backwards, repeat, height)
    }
}
