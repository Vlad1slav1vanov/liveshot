//! Only the current page is retained. Hover, focus, scroll and colours are
//! paint inputs. The measured rows and their text remain in logical space.
use super::*;

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Metrics {
    pub width: f32,
    pub height: f32,
    pub scale: f32,
    pub font_generation: u64,
}

pub(super) struct Cache {
    pub layout: layout::Layout,
    metrics: Metrics,
    page: SettingsPage,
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
    profile: Settings,
    path: String,
    keys: [String; SHORTCUT_COUNT],
    editing: Option<(usize, String, bool)>,
    can_bind: bool,
    errors: [Option<String>; SHORTCUT_COUNT],
    notice: String,
}

impl Cache {
    pub(super) fn matches(
        &self,
        view: &SettingsView,
        data: &Content<'_>,
        metrics: Metrics,
    ) -> bool {
        #[cfg(windows)]
        if self.desktop_shortcut != view.desktop_shortcut {
            return false;
        }
        #[cfg(any(windows, target_os = "macos"))]
        if self.path_copied != view.path_copied
            || self.login != view.login
            || self.recording_cursor != view.recording_cursor
        {
            return false;
        }
        self.metrics == metrics
            && self.page == view.page
            && self.expanded == view.expanded
            && self.error == view.error
            && &self.profile == data.profile
            && self.path == data.path
            && &self.keys == data.keys
            && self
                .editing
                .as_ref()
                .map(|(i, value, manual)| (*i, value.as_str(), *manual))
                == data.editing
            && self.can_bind == data.can_bind
            && &self.errors == data.errors
            && self.notice == data.notice
    }

    pub(super) fn build(
        view: &SettingsView,
        fonts: &mut Fonts,
        data: &Content<'_>,
        metrics: Metrics,
    ) -> Self {
        Self {
            layout: layout::build(view, fonts, metrics.width, metrics.scale, data),
            metrics,
            page: view.page,
            expanded: view.expanded,
            #[cfg(any(windows, target_os = "macos"))]
            path_copied: view.path_copied,
            #[cfg(any(windows, target_os = "macos"))]
            login: view.login.clone(),
            #[cfg(windows)]
            desktop_shortcut: view.desktop_shortcut,
            #[cfg(any(windows, target_os = "macos"))]
            recording_cursor: view.recording_cursor,
            error: view.error.clone(),
            profile: data.profile.clone(),
            path: data.path.to_owned(),
            keys: data.keys.clone(),
            editing: data
                .editing
                .map(|(i, value, manual)| (i, value.to_owned(), manual)),
            can_bind: data.can_bind,
            errors: data.errors.clone(),
            notice: data.notice.to_owned(),
        }
    }
}
