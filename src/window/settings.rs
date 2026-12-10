use super::{
    Action, KeyOutcome, WindowUi,
    controls::{Group, Target, step, target_at},
    widgets::{ACCENT, INK, outline, rgb},
};
use crate::{
    model::Command,
    settings::{SHORTCUT_COUNT, SHORTCUTS},
};
use anyhow::Result;
use std::time::Instant;
use tiny_skia::Rect;
use winit::keyboard::NamedKey;

const MARGIN: f32 = 24.;
const PATH_LINES: usize = 4;
const MUTED: [u8; 3] = [77, 89, 104];
const ERROR: [u8; 3] = [162, 46, 37];
const SHORTCUT_TOP: f32 = 143.;
const SHORTCUT_SPACING: f32 = if cfg!(windows) { 62. } else { 70. };

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum SettingsPage {
    #[default]
    Capture,
    Shortcuts,
}

impl SettingsPage {
    fn other(self) -> Self {
        match self {
            Self::Capture => Self::Shortcuts,
            Self::Shortcuts => Self::Capture,
        }
    }
}

#[derive(Default)]
pub(super) struct SettingsView {
    page: SettingsPage,
    first_path_line: usize,
    #[cfg(any(windows, target_os = "macos"))]
    audio: crate::settings::AudioSources,
}

#[derive(Clone, Copy)]
enum Style {
    Tab,
    Primary,
    Secondary,
    Plain,
}

struct Button<'a> {
    target: Target,
    label: &'a str,
    style: Style,
}

fn buttons<'a>(
    page: SettingsPage,
    scale: f32,
    height: f32,
    keys: &'a [String; SHORTCUT_COUNT],
    recording: Option<(usize, &'a str)>,
    can_bind: bool,
    path_offset: (usize, usize),
) -> Vec<Button<'a>> {
    let mut buttons = Vec::with_capacity(8);
    let mut add = |[x, y, w, h]: [f32; 4], label, action, style, enabled| {
        if let Some(bounds) = Rect::from_xywh(x * scale, y * scale, w * scale, h * scale) {
            let group = if matches!(style, Style::Tab) {
                Group::Tabs
            } else {
                Group::Settings
            };
            buttons.push(Button {
                target: Target::button(bounds, action, group, enabled),
                label,
                style,
            });
        }
    };
    add(
        [MARGIN, 61., 100., 40.],
        "Захват",
        Action::Tab(SettingsPage::Capture),
        Style::Tab,
        true,
    );
    add(
        [128., 61., 180., 40.],
        "Сочетания клавиш",
        Action::Tab(SettingsPage::Shortcuts),
        Style::Tab,
        true,
    );

    match page {
        SettingsPage::Capture => {
            add(
                [MARGIN, 245., 115., 30.],
                "Выбрать…",
                Action::Folder,
                Style::Secondary,
                true,
            );
            let (first, last) = path_offset;
            if last > 0 {
                add(
                    [151., 245., 30., 30.],
                    "↑",
                    Action::ScrollPath(false),
                    Style::Secondary,
                    first > 0,
                );
                add(
                    [185., 245., 30., 30.],
                    "↓",
                    Action::ScrollPath(true),
                    Style::Secondary,
                    first < last,
                );
            }
            add(
                [MARGIN, 287., 155., 38.],
                "Снять область",
                Action::Command(Command::Area),
                Style::Primary,
                true,
            );
            add(
                [189., 287., 165., 38.],
                "Снять весь экран",
                Action::Command(Command::Full),
                Style::Secondary,
                true,
            );
            #[cfg(any(windows, target_os = "macos"))]
            for (x, label, input) in [
                (MARGIN, "Микрофон", crate::settings::AudioInput::Microphone),
                (189., "Системный звук", crate::settings::AudioInput::System),
            ] {
                add(
                    [x, 339., 165., 34.],
                    label,
                    Action::Command(Command::ToggleAudio(input)),
                    Style::Secondary,
                    true,
                );
            }
        }
        SettingsPage::Shortcuts => {
            for (index, key) in keys.iter().enumerate() {
                let value = recording
                    .filter(|&(active, _)| index == active)
                    .map_or(key.as_str(), |(_, label)| label);
                add(
                    [
                        162.,
                        SHORTCUT_TOP + SHORTCUT_SPACING * index as f32,
                        326.,
                        34.,
                    ],
                    value,
                    Action::Key(index),
                    Style::Secondary,
                    can_bind,
                );
            }
        }
    }
    add(
        [MARGIN, height - 38., 80., 30.],
        "Выход",
        Action::Command(Command::Quit),
        Style::Plain,
        true,
    );
    buttons
}

impl WindowUi {
    #[cfg(any(windows, target_os = "macos"))]
    pub fn set_audio(&mut self, audio: crate::settings::AudioSources) {
        self.settings_view.audio = audio;
    }

    pub fn present_settings(
        &mut self,
        path: &str,
        keys: &[String; SHORTCUT_COUNT],
        recording: Option<(usize, &str)>,
        can_bind: bool,
        binding_errors: &[Option<String>; SHORTCUT_COUNT],
        notice: &str,
    ) -> Result<()> {
        self.prepare()?;
        let scale = self.scale();
        let width = self.canvas.width() as f32 / scale;
        let height = self.canvas.height() as f32 / scale;
        let page = self.settings_view.page;
        let path_lines = if page == SettingsPage::Capture {
            self.fonts
                .wrap(path, (width - 2. * MARGIN - 20.) * scale, 14. * scale)
        } else {
            Vec::new()
        };
        let last = path_lines.len().saturating_sub(PATH_LINES);
        let first = &mut self.settings_view.first_path_line;
        *first = (*first).min(last);
        let first = *first;
        let buttons = buttons(
            page,
            scale,
            height,
            keys,
            recording,
            can_bind,
            (first, last),
        );
        self.hits.extend(buttons.iter().map(|button| button.target));
        self.interaction.reconcile(&self.hits);
        let now = Instant::now();
        self.interaction.sync_hover(
            self.pointer.and_then(|point| target_at(&self.hits, point)),
            now,
        );
        self.control_update_at = self.interaction.next_update(now, false);

        self.canvas.fill(rgb([247, 249, 252]));
        self.label(MARGIN, 15., "Liveshot", 25., INK);
        self.fill(
            Rect::from_xywh(
                MARGIN * scale,
                100. * scale,
                (width - 2. * MARGIN) * scale,
                scale,
            ),
            rgb([210, 220, 232]),
        );
        match page {
            SettingsPage::Capture => {
                self.label(MARGIN, 124., "Папка снимков", 16., INK);
                self.fill(
                    Rect::from_xywh(
                        MARGIN * scale,
                        150. * scale,
                        (width - 2. * MARGIN) * scale,
                        84. * scale,
                    ),
                    rgb([234, 239, 246]),
                );
                for (line, text) in path_lines
                    .into_iter()
                    .skip(first)
                    .take(PATH_LINES)
                    .enumerate()
                {
                    self.label(MARGIN + 10., 156. + 18. * line as f32, text, 14., INK);
                }
            }
            SettingsPage::Shortcuts => {
                for (index, shortcut) in SHORTCUTS.iter().enumerate() {
                    let top = SHORTCUT_TOP + SHORTCUT_SPACING * index as f32;
                    self.label(MARGIN, top + 6., shortcut.label(), 15., INK);
                    if let Some(error) = &binding_errors[index] {
                        self.label(162., top + 37., error, 13., ERROR);
                    }
                }
                if let Some((_, label)) = recording {
                    let hint = if label == "Нажмите сочетание…" {
                        "Enter — ввести название. Esc — отменить."
                    } else {
                        "Введите, например, Ctrl+Alt+F8 и нажмите Enter."
                    };
                    let hint_top =
                        SHORTCUT_TOP + SHORTCUT_SPACING * (SHORTCUT_COUNT - 1) as f32 + 55.;
                    self.label(MARGIN, hint_top.max(286.), hint, 13., MUTED);
                }
            }
        }
        if !notice.is_empty() {
            let lines = self.fonts.wrap(notice, (width - 148.) * scale, 13. * scale);
            let rows = lines.len().min(notice_capacity(page, height));
            let top = height - 11. - 15. * rows.max(2) as f32;
            for (row, line) in lines.into_iter().take(rows).enumerate() {
                self.label(120., top + 15. * row as f32, line, 13., MUTED);
            }
        }

        for button in buttons {
            self.paint_setting_button(button, now);
        }
        self.set_cursor(if self.pointer.and_then(|p| self.hit(p)).is_some() {
            winit::window::CursorIcon::Pointer
        } else {
            winit::window::CursorIcon::Default
        });
        self.present()
    }

    fn paint_setting_button(&mut self, button: Button<'_>, now: Instant) {
        let Target {
            bounds,
            action,
            enabled,
            ..
        } = button.target;
        let visual = self.interaction.visual(button.target, now);
        let pressed = visual.pressed;
        let mix = |base: [u8; 3], highlight: [u8; 3]| {
            std::array::from_fn(|i| {
                let hover = u16::from(visual.hover);
                ((u16::from(base[i]) * (255 - hover) + u16::from(highlight[i]) * hover) / 255) as u8
            })
        };
        let scale = self.scale();
        let (bg, fg) = match button.style {
            Style::Primary => (
                if pressed {
                    [18, 68, 153]
                } else {
                    mix([34, 96, 201], [29, 86, 185])
                },
                [255; 3],
            ),
            Style::Secondary => {
                self.fill(Some(bounds), rgb([195, 207, 220]));
                (
                    if pressed {
                        [200, 215, 233]
                    } else {
                        mix([255; 3], [229, 237, 247])
                    },
                    if enabled { INK } else { [118, 127, 139] },
                )
            }
            Style::Tab | Style::Plain => (
                if pressed {
                    [208, 222, 241]
                } else {
                    mix([247, 249, 252], [226, 235, 248])
                },
                if action == Action::Tab(self.settings_view.page) {
                    ACCENT
                } else {
                    MUTED
                },
            ),
        };
        let interior = if matches!(button.style, Style::Secondary) {
            bounds.inset(scale, scale)
        } else {
            Some(bounds)
        };
        self.fill(interior, rgb(bg));
        if action == Action::Tab(self.settings_view.page) {
            self.fill(
                Rect::from_xywh(
                    bounds.left() + 8. * scale,
                    bounds.bottom() - 3. * scale,
                    bounds.width() - 16. * scale,
                    3. * scale,
                ),
                rgb(ACCENT),
            );
        }
        #[cfg(any(windows, target_os = "macos"))]
        if let Action::Command(Command::ToggleAudio(input)) = action
            && let Some(box_rect) = Rect::from_xywh(
                bounds.left() + 8. * scale,
                bounds.top() + 10. * scale,
                14. * scale,
                14. * scale,
            )
        {
            self.fill(Some(box_rect), rgb(MUTED));
            self.fill(box_rect.inset(scale, scale), rgb([255; 3]));
            if self.settings_view.audio.enabled(input) {
                self.fill(box_rect.inset(3. * scale, 3. * scale), rgb(ACCENT));
            }
        }
        let size = 14. * scale;
        let text_width = self.fonts.width(button.label, size);
        let x = if matches!(action, Action::Key(_)) {
            bounds.left() + 12. * scale
        } else {
            bounds.left() + ((bounds.width() - text_width) / 2.).max(4. * scale)
        };
        self.fonts.draw_clipped(
            &mut self.canvas.as_mut(),
            crate::model::Point::new(x, bounds.top() + (bounds.height() - size * 1.25) / 2.),
            button.label,
            size,
            fg,
            bounds.inset(3. * scale, 0.).and_then(|rect| rect.round()),
        );
        if enabled && self.interaction.focus == Some(action) {
            self.setting_focus_outline(bounds, scale);
        }
    }

    fn setting_focus_outline(&mut self, bounds: Rect, scale: f32) {
        let Some(r) = bounds.inset(3. * scale, 4. * scale) else {
            return;
        };
        let stroke = 2. * scale;
        let color = if matches!(self.interaction.focus, Some(Action::Command(Command::Area))) {
            rgb([255; 3])
        } else {
            rgb([24, 81, 170])
        };
        for edge in outline(r, stroke) {
            self.fill(edge, color);
        }
    }

    pub(crate) fn change_page(&mut self, page: SettingsPage) -> bool {
        if self.settings_view.page == page {
            return false;
        }
        self.settings_view.page = page;
        self.interaction.focus = self.interaction.focus.map(|_| Action::Tab(page));
        self.interaction.cancel_press();
        self.hits.retain(|target| target.group == Some(Group::Tabs));
        true
    }

    pub(crate) fn scroll_path(&mut self, down: bool) {
        let line = &mut self.settings_view.first_path_line;
        *line = if down {
            line.saturating_add(1)
        } else {
            line.saturating_sub(1)
        };
    }

    pub(crate) fn focus_control(&mut self, action: Action) {
        self.interaction.focus = Some(action);
    }

    pub(crate) fn settings_key(
        &mut self,
        key: NamedKey,
        backwards: bool,
        repeat: bool,
    ) -> KeyOutcome {
        settings_key(
            &self.hits,
            &mut self.interaction,
            self.settings_view.page,
            key,
            backwards,
            repeat,
        )
    }
}

fn settings_key(
    targets: &[Target],
    interaction: &mut super::controls::Interaction,
    page: SettingsPage,
    key: NamedKey,
    backwards: bool,
    repeat: bool,
) -> KeyOutcome {
    let selected = Action::Tab(page);
    match key {
        NamedKey::Tab => {
            let stops = targets
                .iter()
                .filter(|target| {
                    target.enabled
                        && (target.group == Some(Group::Settings) || target.action == selected)
                })
                .map(|target| target.action);
            interaction.keyboard_focus(step(stops, interaction.focus, backwards));
            KeyOutcome::Redraw
        }
        NamedKey::ArrowLeft | NamedKey::ArrowRight if interaction.focus == Some(selected) => {
            KeyOutcome::activate((!repeat).then(|| Action::Tab(page.other())))
        }
        NamedKey::Enter | NamedKey::Space if interaction.focus.is_some() => {
            let action = interaction.focus.filter(|&action| {
                targets
                    .iter()
                    .any(|target| target.action == action && target.enabled)
            });
            KeyOutcome::activate(action.filter(|_| !repeat))
        }
        _ => KeyOutcome::Ignored,
    }
}

fn notice_capacity(page: SettingsPage, height: f32) -> usize {
    let content_bottom = match page {
        SettingsPage::Capture => {
            if cfg!(any(windows, target_os = "macos")) {
                373.
            } else {
                325.
            }
        }
        SettingsPage::Shortcuts => {
            SHORTCUT_TOP + SHORTCUT_SPACING * (SHORTCUT_COUNT - 1) as f32 + 70.
        }
    };
    let rows = ((height - content_bottom - 11.) / 15.).max(0.) as usize;
    // One-line notices use the same top position as two-line notices.
    if rows >= 2 { rows } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fonts::Fonts;

    #[test]
    fn tab_switches_to_the_first_shortcut_and_back_to_the_selected_tab() {
        use super::super::controls::Interaction;
        let keys = std::array::from_fn(|i| format!("Ctrl+{}", i + 1));
        let page = SettingsPage::Capture;
        let targets: Vec<_> = buttons(page, 1., 400., &keys, None, true, (0, 0))
            .into_iter()
            .map(|button| button.target)
            .collect();
        let mut state = Interaction::default();
        settings_key(&targets, &mut state, page, NamedKey::Tab, false, false);
        assert_eq!(state.focus, Some(Action::Tab(page)));
        let selection = settings_key(
            &targets,
            &mut state,
            page,
            NamedKey::ArrowRight,
            false,
            false,
        );
        assert_eq!(
            selection,
            KeyOutcome::Action(Action::Tab(SettingsPage::Shortcuts))
        );

        let page = SettingsPage::Shortcuts;
        let targets: Vec<_> = buttons(page, 1., 400., &keys, None, true, (0, 0))
            .into_iter()
            .map(|button| button.target)
            .collect();
        state.keyboard_focus(Some(Action::Tab(page)));
        settings_key(&targets, &mut state, page, NamedKey::Tab, false, false);
        assert_eq!(state.focus, Some(Action::Key(0)));
        assert_eq!(
            settings_key(&targets, &mut state, page, NamedKey::Enter, false, false),
            KeyOutcome::Action(Action::Key(0))
        );
        assert_eq!(
            settings_key(&targets, &mut state, page, NamedKey::Enter, false, true),
            KeyOutcome::Consumed
        );
        settings_key(&targets, &mut state, page, NamedKey::Tab, true, false);
        assert_eq!(state.focus, Some(Action::Tab(page)));
    }

    #[cfg(windows)]
    #[test]
    fn tab_reaches_the_gif_shortcut_and_enter_selects_it() {
        use super::super::controls::Interaction;
        let keys = std::array::from_fn(|i| format!("Ctrl+{}", i + 1));
        let page = SettingsPage::Shortcuts;
        let targets: Vec<_> = buttons(page, 1., 380., &keys, None, true, (0, 0))
            .into_iter()
            .map(|button| button.target)
            .collect();
        let gif = SHORTCUTS
            .iter()
            .position(|shortcut| shortcut.command() == Command::Gif)
            .unwrap();
        assert_eq!(SHORTCUTS[gif].label(), "Запись GIF");
        let mut state = Interaction::default();
        state.keyboard_focus(Some(Action::Tab(page)));
        for _ in 0..=gif {
            settings_key(&targets, &mut state, page, NamedKey::Tab, false, false);
        }
        assert_eq!(
            settings_key(&targets, &mut state, page, NamedKey::Enter, false, false),
            KeyOutcome::Action(Action::Key(gif))
        );
    }

    #[cfg(windows)]
    #[test]
    fn picker_binding_and_hint_fit_at_minimum_settings_height() {
        use super::super::{MIN_SETTINGS_HEIGHT, controls::Interaction};
        let keys = std::array::from_fn(|i| format!("Ctrl+{}", i + 1));
        let page = SettingsPage::Shortcuts;
        let height = MIN_SETTINGS_HEIGHT as f32;
        let targets: Vec<_> = buttons(page, 1.5, height, &keys, None, true, (0, 0))
            .into_iter()
            .map(|button| button.target)
            .collect();
        let picker = SHORTCUTS
            .iter()
            .position(|shortcut| shortcut.command() == Command::PickColor)
            .unwrap();
        let exit = targets
            .iter()
            .find(|target| target.action == Action::Command(Command::Quit))
            .unwrap();
        let hint_bottom = SHORTCUT_TOP + SHORTCUT_SPACING * picker as f32 + 55. + 16.;
        assert!(hint_bottom * 1.5 < exit.bounds.top());
        let mut focus = Interaction::default();
        focus.keyboard_focus(Some(Action::Tab(page)));
        for _ in 0..=picker {
            settings_key(&targets, &mut focus, page, NamedKey::Tab, false, false);
        }
        assert_eq!(
            settings_key(&targets, &mut focus, page, NamedKey::Enter, false, false),
            KeyOutcome::Action(Action::Key(picker))
        );
    }

    #[test]
    fn long_cyrillic_path_wraps_without_losing_any_characters() {
        let path = format!("C:/{}", "Изображения/Снимки/".repeat(24));
        let mut fonts = Fonts::default();
        let width = 560. - 2. * MARGIN - 20.;
        let lines = fonts.wrap(&path, width, 14.);
        assert!(lines.len() > PATH_LINES);
        assert!(lines.iter().all(|line| fonts.width(line, 14.) <= width));
        assert_eq!(lines.concat(), path);
    }

    #[test]
    fn both_settings_text_areas_recover_after_a_narrow_surface() {
        let path = "Снимки/Проверка";
        let notice = "Ошибка\n\nПовторите";
        let mut fonts = Fonts::default();
        for scale in [1., 1.5, 2.] {
            assert!(
                fonts
                    .wrap(path, (1. - 2. * MARGIN - 20.) * scale, 14. * scale)
                    .is_empty()
            );
            assert!(
                fonts
                    .wrap(notice, (1. - 148.) * scale, 13. * scale)
                    .is_empty()
            );
            assert_eq!(
                fonts.wrap(path, (560. - 2. * MARGIN - 20.) * scale, 14. * scale),
                [path]
            );
            assert_eq!(
                fonts.wrap(notice, (560. - 148.) * scale, 13. * scale),
                ["Ошибка", "", "Повторите"]
            );
        }
        assert!(notice_capacity(SettingsPage::Capture, 500.) >= 3);
        assert_eq!(notice_capacity(SettingsPage::Capture, 1.), 0);
    }

    #[test]
    fn notice_capacity_respects_the_shared_footer_top_position() {
        let capture_bottom = if cfg!(any(windows, target_os = "macos")) {
            373.
        } else {
            325.
        };
        let shortcuts_bottom = SHORTCUT_TOP + SHORTCUT_SPACING * (SHORTCUT_COUNT - 1) as f32 + 70.;
        for (page, bottom) in [
            (SettingsPage::Capture, capture_bottom),
            (SettingsPage::Shortcuts, shortcuts_bottom),
        ] {
            assert_eq!(notice_capacity(page, bottom + 27.), 0);
            assert_eq!(notice_capacity(page, bottom + 40.), 0);
            assert_eq!(notice_capacity(page, bottom + 41.), 2);
            assert_eq!(notice_capacity(page, bottom + 56.), 3);
        }
    }

    #[test]
    fn only_the_current_settings_page_provides_controls() {
        let keys = std::array::from_fn(|i| format!("Ctrl+{}", i + 1));
        let capture = buttons(SettingsPage::Capture, 1., 400., &keys, None, true, (0, 0));
        let shortcuts = buttons(SettingsPage::Shortcuts, 1., 400., &keys, None, true, (0, 0));
        assert!(
            capture
                .iter()
                .any(|button| button.target.action == Action::Folder)
        );
        assert!(
            !shortcuts
                .iter()
                .any(|button| button.target.action == Action::Folder)
        );
        assert!(
            !capture
                .iter()
                .any(|button| matches!(button.target.action, Action::Key(_)))
        );
        assert_eq!(shortcuts[2].target.action, Action::Key(0));
    }
}
