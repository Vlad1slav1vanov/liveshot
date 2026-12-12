//! Preferences use the same measured rows for keyboard navigation, hit testing
//! and drawing. The tab strip stays fixed when the page scrolls.
mod layout;
mod paint;

use super::{
    Action, KeyOutcome, WindowUi,
    controls::{Group, Interaction, Target, step, target_at},
};
use crate::{
    fonts::Fonts,
    model::Point,
    settings::{SHORTCUT_COUNT, Settings, Theme},
};
#[cfg(any(windows, target_os = "macos"))]
use crate::{instance::LoginState, settings::ShotAction};
use anyhow::Result;
use std::time::Instant;
use tiny_skia::{Pixmap, Rect};
use winit::{event::MouseScrollDelta, keyboard::NamedKey, window::CursorIcon};

const HEADER: f32 = 68.;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum SettingsPage {
    #[default]
    General,
    #[cfg(any(windows, target_os = "macos"))]
    Recording,
    Shortcuts,
}

use SettingsPage::*;
const PAGES: &[(SettingsPage, &str)] = &[
    (General, "Общие"),
    #[cfg(any(windows, target_os = "macos"))]
    (Recording, "Запись"),
    (Shortcuts, "Сочетания клавиш"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SettingAction {
    Path,
    ScrollTrack,
    #[cfg(any(windows, target_os = "macos"))]
    CopyPath,
    Open,
    Notifications,
    Theme(Theme),
    #[cfg(any(windows, target_os = "macos"))]
    Login(bool),
    #[cfg(any(windows, target_os = "macos"))]
    ManageLogin,
    #[cfg(any(windows, target_os = "macos"))]
    Audio(crate::settings::AudioInput),
    #[cfg(any(windows, target_os = "macos"))]
    Area(ShotAction),
    #[cfg(any(windows, target_os = "macos"))]
    Full(ShotAction),
    #[cfg(any(windows, target_os = "macos"))]
    Countdown(u8),
    #[cfg(any(windows, target_os = "macos"))]
    Timer,
    #[cfg(any(windows, target_os = "macos"))]
    Border,
    #[cfg(any(windows, target_os = "macos"))]
    Cursor,
    Manual(usize),
    Reset(usize),
    Cancel,
}

use SettingAction as Set;
impl SettingAction {
    pub(crate) fn apply(self, profile: &mut Settings) {
        match self {
            Set::Notifications => profile.notifications = !profile.notifications,
            Set::Theme(theme) => profile.theme = theme,
            #[cfg(any(windows, target_os = "macos"))]
            Set::Area(action) => profile.area_action = action,
            #[cfg(any(windows, target_os = "macos"))]
            Set::Full(action) => profile.full_action = action,
            #[cfg(any(windows, target_os = "macos"))]
            Set::Countdown(seconds) => profile.countdown = seconds,
            #[cfg(any(windows, target_os = "macos"))]
            Set::Timer => profile.show_timer = !profile.show_timer,
            #[cfg(any(windows, target_os = "macos"))]
            Set::Border => profile.show_border = !profile.show_border,
            #[cfg(any(windows, target_os = "macos"))]
            Set::Cursor => profile.show_cursor = !profile.show_cursor,
            _ => unreachable!("only profile choices go through Settings::update"),
        }
    }
}

struct Content<'a> {
    profile: &'a Settings,
    path: &'a str,
    keys: &'a [String; SHORTCUT_COUNT],
    editing: Option<(usize, &'a str, bool)>,
    can_bind: bool,
    errors: &'a [Option<String>; SHORTCUT_COUNT],
    notice: &'a str,
}

#[derive(Default)]
pub(super) struct SettingsView {
    page: SettingsPage,
    scroll: f32,
    limit: f32,
    expanded: bool,
    #[cfg(any(windows, target_os = "macos"))]
    path_copied: bool,
    #[cfg(any(windows, target_os = "macos"))]
    login: LoginState,
    error: Option<(Action, String)>,
    stops: Vec<(Action, Rect)>,
    reveal: bool,
    logo: Option<Pixmap>,
}

impl SettingsView {
    fn scroll_by(&mut self, amount: f32) {
        self.scroll = (self.scroll + amount).clamp(0., self.limit);
        self.reveal = false;
    }

    fn key(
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

    #[allow(clippy::too_many_arguments)]
    fn draw(
        &mut self,
        canvas: &mut Pixmap,
        fonts: &mut Fonts,
        interaction: &mut Interaction,
        pointer: Option<Point>,
        scale: f32,
        dark: bool,
        data: Content<'_>,
    ) -> Vec<Target> {
        let width = canvas.width() as f32 / scale;
        let height = canvas.height() as f32 / scale;
        let layout = layout::build(self, fonts, width, scale, &data);
        self.limit = (layout.height - height).max(0.);
        self.scroll = self.scroll.min(self.limit);
        self.stops = layout
            .rows
            .iter()
            .filter_map(|row| row.button())
            .filter(|(_, b)| b.enabled)
            .map(|(r, b)| (b.action, r))
            .collect();
        if self.reveal {
            if let Some((_, bounds)) = self
                .stops
                .iter()
                .find(|(a, _)| Some(*a) == interaction.focus)
            {
                let top = bounds.top() - HEADER - 12.;
                let bottom = bounds.bottom() - height + 12.;
                self.scroll = self.scroll.max(bottom).min(top).clamp(0., self.limit);
            } else if interaction.focus == Some(Action::Tab(self.page)) {
                self.scroll = 0.;
            }
            self.reveal = false;
        }
        let mut targets = layout.targets(self.scroll, width, height, scale);
        if self.limit > 0. && height > HEADER + 48. {
            targets.push(Target::button(
                layout::rect(
                    (width - 14.) * scale,
                    HEADER * scale,
                    14. * scale,
                    (height - HEADER) * scale,
                ),
                Action::Setting(Set::ScrollTrack),
                Group::Settings,
                true,
            ));
        }
        interaction.reconcile(&targets);
        let now = Instant::now();
        interaction.sync_hover(pointer.and_then(|p| target_at(&targets, p)), now);
        let logo = self.logo.get_or_insert_with(|| {
            Pixmap::decode_png(include_bytes!("../../assets/icons/liveshot.png"))
                .expect("bundled application icon")
        });
        paint::render(
            canvas,
            fonts,
            interaction,
            &layout,
            self.scroll,
            self.limit,
            scale,
            dark,
            logo,
            now,
        );
        targets
    }
}

impl WindowUi {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn present_settings(
        &mut self,
        profile: &Settings,
        path: &str,
        keys: &[String; SHORTCUT_COUNT],
        editing: Option<(usize, &str, bool)>,
        can_bind: bool,
        errors: &[Option<String>; SHORTCUT_COUNT],
        notice: &str,
    ) -> Result<()> {
        self.prepare()?;
        let scale = self.scale();
        let dark = profile.theme.dark(self.window.theme());
        self.hits = self.settings_view.draw(
            &mut self.canvas,
            &mut self.fonts,
            &mut self.interaction,
            self.pointer,
            scale,
            dark,
            Content {
                profile,
                path,
                keys,
                editing,
                can_bind,
                errors,
                notice,
            },
        );
        self.control_update_at = self.interaction.next_update(Instant::now(), false);
        self.set_cursor(if self.pointer.and_then(|p| self.hit(p)).is_some() {
            CursorIcon::Pointer
        } else {
            CursorIcon::Default
        });
        self.present()
    }

    pub(crate) fn change_page(&mut self, page: SettingsPage) -> bool {
        if self.settings_view.page == page {
            return false;
        }
        self.settings_view.page = page;
        self.settings_view.scroll = 0.;
        self.settings_view.expanded = false;
        self.settings_view.stops.clear();
        self.interaction.focus = self.interaction.focus.map(|_| Action::Tab(page));
        self.interaction.cancel_press();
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

    pub(crate) fn refresh_preferences(&mut self) {
        #[cfg(any(windows, target_os = "macos"))]
        {
            self.settings_view.login = crate::instance::login_state();
        }
        self.interaction
            .set_reduced_motion(crate::instance::reduced_motion());
    }

    pub(crate) fn preference_result(&mut self, action: Action, result: Result<()>) {
        #[cfg(any(windows, target_os = "macos"))]
        {
            self.settings_view.path_copied =
                action == Action::Setting(Set::CopyPath) && result.is_ok();
        }
        self.settings_view.error = result.err().map(|e| (action, format!("{e:#}")));
        if self.settings_view.error.is_some() {
            self.focus_control(action);
        }
        #[cfg(any(windows, target_os = "macos"))]
        if let Action::Setting(Set::Login(_)) = action
            && self.interaction.focus == Some(action)
            && self.settings_view.error.is_none()
        {
            let next = match self.settings_view.login {
                LoginState::Off => Set::Login(true),
                LoginState::On => Set::Login(false),
                _ => Set::ManageLogin,
            };
            self.focus_control(Action::Setting(next));
        }
        if action == Action::Folder {
            self.settings_view.expanded = false;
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

#[cfg(test)]
mod tests;
