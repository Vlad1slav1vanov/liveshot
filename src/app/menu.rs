//! Both native menus are projections of the same state. A menu action carries
//! the revision it was presented with, never a request to toggle an unknown session.
use super::App;
use crate::{
    capture::Monitor,
    model::Command,
    recording_stage::{Stage, Status},
    settings::{AudioInput, AudioSources, ShotAction},
};
use anyhow::Result;
use winit::event_loop::ActiveEventLoop;

pub(crate) struct Request {
    pub command: Command,
    pub revision: u64,
    pub display: Result<Monitor>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Row {
    pub label: String,
    pub action: Option<Command>,
    pub checked: Option<bool>,
    pub enabled: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct State {
    pub revision: u64,
    pub rows: Vec<Row>,
    pub title: String,
    pub recording: bool,
    pub active: bool,
    editor: Option<(Occupied, AudioSources)>,
    session: Option<u64>,
    result: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Occupied {
    Free,
    Waiting,
    Selecting,
    Editing,
    Saving,
    Binding,
    #[cfg(windows)]
    Picker,
}

impl Occupied {
    fn reason(self) -> &'static str {
        match self {
            Self::Free => "",
            Self::Waiting => "Подготовка снимка…",
            Self::Selecting => "Выберите область или нажмите Esc",
            Self::Editing => "Завершите работу с выделением",
            Self::Saving => "Сохраняем снимок…",
            Self::Binding => "Завершите ввод сочетания",
            #[cfg(windows)]
            Self::Picker => "Выберите цвет или нажмите Esc",
        }
    }
}

struct Context<'a> {
    busy: Occupied,
    status: Option<&'a Status>,
    automatic: bool,
    audio: AudioSources,
    result: Option<u64>,
    conflict: bool,
    safe_settings: bool,
}

impl State {
    fn build(ctx: Context<'_>, shortcut: impl Fn(Command) -> Option<String>) -> Self {
        use Command::*;
        let mut menu = Self {
            editor: (ctx.status.is_none()
                && matches!(ctx.busy, Occupied::Selecting | Occupied::Editing))
            .then_some((ctx.busy, ctx.audio)),
            active: ctx.status.is_some(),
            session: ctx.status.map(|s| s.id),
            result: ctx.result,
            ..Default::default()
        };
        let available = ctx.status.is_none() && ctx.busy == Occupied::Free;
        let item = |command, label: &str, enabled| {
            let key = match command {
                StopGif => Gif,
                StopVideo => Video,
                other => other,
            };
            let label = match shortcut(key) {
                Some(key) if enabled => format!(
                    "{label}{}{key}",
                    if cfg!(windows) { "\t" } else { "      " }
                ),
                _ => label.to_owned(),
            };
            Row {
                label,
                action: Some(command),
                enabled,
                checked: None,
            }
        };
        let header = |label: String| Row {
            label,
            ..Default::default()
        };
        if let Some(status) = ctx.status {
            let (format, command, stop) = if status.is_gif {
                ("GIF", StopGif, "Остановить GIF")
            } else {
                ("MP4", StopVideo, "Остановить видео")
            };
            menu.title = match status.stage {
                Stage::Countdown(n) => format!("{format} · Старт через {n}"),
                Stage::Starting => format!("Подготовка {format}…"),
                Stage::Capturing => {
                    menu.recording = true;
                    status
                        .timer
                        .as_ref()
                        .map_or_else(|| format!("Запись {format}"), |t| format!("{format} · {t}"))
                }
                Stage::Finishing { .. } => format!("Сохраняем {format}…"),
            };
            if !matches!(status.stage, Stage::Finishing { .. }) {
                let label = if matches!(status.stage, Stage::Countdown(_)) {
                    "Отменить отсчёт"
                } else {
                    stop
                };
                menu.rows.push(item(command, label, true));
            }
            menu.rows.push(header(menu.title.clone()));
            if let Some(audio) = status.audio {
                let on = |yes| if yes { "вкл." } else { "выкл." };
                menu.rows.push(header(format!(
                    "Сейчас · Микрофон {} · Система {}",
                    on(audio.microphone),
                    on(audio.system)
                )));
            }
            menu.rows.push(Row::default());
        } else if !available {
            menu.rows.push(header(ctx.busy.reason().into()));
            menu.rows.push(Row::default());
        }
        menu.rows.push(item(Area, "Снять область", available));
        if ctx.automatic {
            menu.rows
                .push(item(AreaEdit, "Снять и разметить область", available));
        }
        menu.rows.extend([
            item(Full, "Снять весь экран", available),
            Row::default(),
            item(Gif, "Записать GIF", available),
            item(VideoArea, "Записать область", available),
            item(Video, "Записать весь экран", available),
        ]);
        if available {
            let stop = shortcut(Video).map_or_else(
                || "Стоп через меню".to_owned(),
                |key| format!("Стоп · {key}"),
            );
            menu.rows
                .push(header(format!("Меню может попасть в кадр · {stop}")));
        }
        menu.rows.push(Row::default());
        menu.rows.push(header("Для следующего видео".into()));
        for (input, label) in [
            (AudioInput::Microphone, "Микрофон"),
            (AudioInput::System, "Системный звук"),
        ] {
            menu.rows.push(Row {
                checked: Some(ctx.audio.enabled(input)),
                ..item(ToggleAudio(input), label, ctx.busy != Occupied::Binding)
            });
        }
        menu.rows.push(Row::default());
        #[cfg(windows)]
        menu.rows
            .extend([item(PickColor, "Пипетка", available), Row::default()]);
        if ctx.result.is_some() {
            menu.rows.push(item(ShowResult, "Показать результат", true));
        }
        let settings = if ctx.safe_settings {
            "Настройки…  ·  на другом экране"
        } else if ctx.status.is_some() {
            "Настройки…  ·  окно попадёт в кадр"
        } else if ctx.conflict {
            "Настройки…  ·  проверьте сочетания"
        } else {
            "Настройки…"
        };
        menu.rows
            .push(item(Settings, settings, available || ctx.safe_settings));
        menu.rows.push(item(Quit, "Выход", true));
        menu
    }

    fn accepts(&self, revision: u64, command: Command) -> bool {
        revision == self.revision
            && self
                .rows
                .iter()
                .any(|r| r.enabled && r.action == Some(command))
    }

    fn update(&mut self, mut next: Self) -> bool {
        next.revision = self.revision;
        if *self == next {
            return false;
        }
        // A ticking clock must not invalidate an in-flight click.
        if self.session != next.session
            || self.result != next.result
            || !self
                .rows
                .iter()
                .map(|r| (r.action, r.enabled, r.checked))
                .eq(next.rows.iter().map(|r| (r.action, r.enabled, r.checked)))
        {
            next.revision = self.revision.wrapping_add(1);
        }
        *self = next;
        true
    }
}

impl App {
    pub(super) fn sync_menu(&mut self, el: &ActiveEventLoop) {
        let status = self.active_recording.status();
        let busy = if self.shortcut_edit.is_some() {
            Occupied::Binding
        } else if self.busy && self.editor.is_some() {
            Occupied::Saving
        } else if self.busy {
            Occupied::Waiting
        } else if let Some(editor) = &self.editor {
            if editor.rect.is_some() {
                Occupied::Editing
            } else {
                Occupied::Selecting
            }
        } else {
            Occupied::Free
        };
        #[cfg(windows)]
        let busy = if matches!(self.picker, super::picker::Picker::Idle) {
            busy
        } else {
            Occupied::Picker
        };
        // Mouse motion in an editor cannot change bindings or file actions.
        // Keep the frame loop allocation-free while painting the same selection.
        if status.is_none() && self.menu_state.editor == Some((busy, self.settings.audio)) {
            return;
        }
        let safe_settings = status.as_ref().is_some_and(|s| s.stage == Stage::Capturing)
            && self.settings_monitor(el).is_some();
        let mut state = State::build(
            Context {
                busy,
                status: status.as_ref(),
                automatic: self.settings.area_action != ShotAction::Edit,
                audio: self.settings.audio,
                result: self.results.visible_id(),
                safe_settings,
                conflict: self.binding_errors.iter().any(Option::is_some),
            },
            |command| {
                self.keys
                    .as_ref()
                    .and_then(|keys| keys.active_label(command))
            },
        );
        if status.is_some() && !self.notice.is_empty() {
            state.rows.insert(
                1,
                Row {
                    label: self.notice.clone(),
                    ..Default::default()
                },
            );
        }
        if self.menu_state.update(state)
            && let Some(tray) = &self.tray
        {
            tray.update(&self.menu_state);
        }
    }

    pub(super) fn menu_command(&mut self, el: &ActiveEventLoop, request: Request) {
        self.sync_menu(el);
        if self.menu_state.accepts(request.revision, request.command) {
            self.dispatch(el, request.command, true, Some(request.display));
            // AppKit optimistically checks a native menu item. Restore its saved
            // value too when a profile write failed and no state change followed.
            #[cfg(target_os = "macos")]
            if matches!(request.command, Command::ToggleAudio(_))
                && let Some(tray) = &self.tray
            {
                tray.update(&self.menu_state);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn build(busy: Occupied, status: Option<&Status>) -> State {
        State::build(
            Context {
                busy,
                status,
                automatic: true,
                audio: Default::default(),
                result: None,
                conflict: false,
                safe_settings: false,
            },
            |cmd| (cmd == Command::Gif).then(|| "F8".into()),
        )
    }
    #[test]
    fn unavailable_binding_keeps_gif_in_the_menu_without_advertising_a_key() {
        let menu = State::build(
            Context {
                busy: Occupied::Free,
                status: None,
                automatic: false,
                audio: Default::default(),
                result: Some(1),
                conflict: true,
                safe_settings: false,
            },
            |_| None,
        );
        assert!(menu.accepts(menu.revision, Command::Gif));
        assert!(menu.accepts(menu.revision, Command::VideoArea));
        assert!(menu.accepts(menu.revision, Command::ShowResult));
        assert!(!menu.accepts(menu.revision, Command::AreaEdit));
        assert!(menu.rows.iter().any(|r| r.label == "Записать GIF"));
        assert!(
            menu.rows
                .iter()
                .any(|r| r.label.contains("проверьте сочетания"))
        );
        assert_eq!(
            menu.rows.iter().filter(|r| r.label == "Пипетка").count(),
            usize::from(cfg!(windows))
        );
    }

    #[test]
    fn only_idle_starts_capture_and_only_current_session_can_stop() {
        use Command::*;
        let mut menu = State::default();
        for occupied in [
            Occupied::Free,
            Occupied::Waiting,
            Occupied::Editing,
            Occupied::Selecting,
            Occupied::Saving,
            Occupied::Binding,
            #[cfg(windows)]
            Occupied::Picker,
        ] {
            menu.update(build(occupied, None));
            for cmd in [
                Area,
                AreaEdit,
                Full,
                Gif,
                VideoArea,
                Video,
                #[cfg(windows)]
                PickColor,
            ] {
                assert_eq!(menu.accepts(menu.revision, cmd), occupied == Occupied::Free);
            }
            assert!(menu.accepts(menu.revision, Quit));
            assert!(!menu.accepts(menu.revision, StopGif));
        }
        for is_gif in [true, false] {
            for stage in [
                Stage::Countdown(3),
                Stage::Starting,
                Stage::Capturing,
                Stage::Finishing {
                    exit_requested: false,
                },
            ] {
                let mut status = Status {
                    id: 5,
                    is_gif,
                    stage,
                    timer: Some("01:05".into()),
                    audio: None,
                };
                menu.update(build(Occupied::Free, Some(&status)));
                let rev = menu.revision;
                let stop = if is_gif { StopGif } else { StopVideo };
                assert_eq!(
                    menu.accepts(rev, stop),
                    !matches!(stage, Stage::Finishing { .. })
                );
                assert!(!menu.accepts(rev, if is_gif { StopVideo } else { StopGif }));
                assert!(!menu.accepts(rev, Area) && !menu.accepts(rev, Video));
                if stage == Stage::Capturing {
                    assert!(menu.title.contains("01:05"));
                    assert_eq!(menu.rows[0].label.contains("F8"), is_gif);
                    status.timer = None;
                    menu.update(build(Occupied::Free, Some(&status)));
                    assert!(menu.accepts(rev, stop));
                    assert!(!menu.title.contains("01:05"));
                }
                status.id += 1;
                menu.update(build(Occupied::Free, Some(&status)));
                assert!(!menu.accepts(rev, stop));
            }
        }
    }
}
