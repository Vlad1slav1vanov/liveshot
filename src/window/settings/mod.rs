//! Preferences use the same measured rows for keyboard navigation, hit testing
//! and drawing. The tab strip stays fixed when the page scrolls.
mod cache;
mod input;
mod layout;
mod paint;

use super::{
    Action, KeyOutcome, WindowUi,
    controls::{Group, Interaction, Target, step, target_at},
};
#[cfg(windows)]
use crate::platform::startup::DesktopShortcut;
use crate::{
    graphics::fonts::Fonts,
    model::Point,
    settings::{ProfileChange, SHORTCUT_COUNT, Settings, Theme},
};
#[cfg(any(windows, target_os = "macos"))]
use crate::{platform::startup::LoginState, settings::ShotAction};
use anyhow::Result;
use std::time::Instant;
use tiny_skia::{Pixmap, Rect};
use winit::{keyboard::NamedKey, window::CursorIcon};

const HEADER: f32 = 68.;
const TAB_FONT_SIZE: f32 = 14.;

impl Theme {
    pub(super) fn dark(self, system: Option<winit::window::Theme>) -> bool {
        self == Self::Dark || self == Self::System && system == Some(winit::window::Theme::Dark)
    }
}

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
    Profile(ProfileChange),
    #[cfg(any(windows, target_os = "macos"))]
    Login(bool),
    #[cfg(any(windows, target_os = "macos"))]
    ManageLogin,
    #[cfg(windows)]
    CreateDesktopShortcut,
    Manual(usize),
    Reset(usize),
    Cancel,
}

use SettingAction as Set;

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
    #[cfg(windows)]
    desktop_shortcut: Option<DesktopShortcut>,
    #[cfg(any(windows, target_os = "macos"))]
    recording_cursor: Option<bool>,
    error: Option<(Action, String)>,
    stops: Vec<(Action, Rect)>,
    reveal: bool,
    logo: Option<Pixmap>,
    cache: Option<Box<cache::Cache>>,
    #[cfg(test)]
    builds: usize,
}

impl SettingsView {
    #[cfg(windows)]
    fn desktop_shortcut_result(
        &mut self,
        state: &mut Interaction,
        result: Result<DesktopShortcut>,
    ) {
        let action = Action::Setting(Set::CreateDesktopShortcut);
        self.desktop_shortcut = result.as_ref().ok().copied();
        self.error = result.err().map(|error| (action, format!("{error:#}")));
        state.keyboard_focus(Some(action));
        self.reveal = true;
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
        let metrics = cache::Metrics {
            width,
            height,
            scale,
            font_generation: fonts.generation(),
        };
        if !self
            .cache
            .as_ref()
            .is_some_and(|cache| cache.matches(self, &data, metrics))
        {
            #[cfg(test)]
            {
                self.builds += 1;
            }
            let cache = cache::Cache::build(self, fonts, &data, metrics);
            self.limit = (cache.layout.height - height).max(0.);
            self.scroll = self.scroll.min(self.limit);
            self.stops.clear();
            self.stops.extend(
                cache
                    .layout
                    .rows
                    .iter()
                    .filter_map(|row| row.button())
                    .filter(|(_, b)| b.enabled)
                    .map(|(r, b)| (b.action, b.reveal.unwrap_or(r))),
            );
            self.cache = Some(Box::new(cache));
        }
        let layout = &self.cache.as_ref().expect("current layout").layout;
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
            Pixmap::decode_png(include_bytes!("../../../assets/icons/liveshot.png"))
                .expect("bundled application icon")
        });
        paint::render(
            canvas,
            fonts,
            interaction,
            layout,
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
    #[cfg(windows)]
    pub(crate) fn desktop_shortcut_result(&mut self, result: Result<DesktopShortcut>) {
        self.settings_view
            .desktop_shortcut_result(&mut self.interaction, result);
    }

    #[cfg(any(windows, target_os = "macos"))]
    pub(crate) fn set_recording_cursor(&mut self, cursor: Option<bool>) {
        self.settings_view.recording_cursor = cursor;
    }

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

    pub(crate) fn refresh_preferences(&mut self) {
        #[cfg(any(windows, target_os = "macos"))]
        {
            self.settings_view.login = crate::platform::startup::login_state();
        }
        self.interaction
            .set_reduced_motion(crate::platform::accessibility::reduced_motion());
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
}

#[cfg(test)]
mod tests;
