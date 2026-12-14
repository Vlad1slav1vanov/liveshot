use super::availability::{Availability, Occupied};
use crate::{
    controls::tray::{Row, View},
    model::{AudioInput, Command},
    recording::Stage,
    settings::{AudioSources, SHORTCUT_COUNT, SHORTCUTS},
};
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Context {
    pub gate: Availability,
    pub automatic: bool,
    pub audio: AudioSources,
    pub show_cursor: bool,
    pub highlight_cursor: bool,
    pub show_clicks: bool,
    pub clicks_unavailable: bool,
    pub conflict: bool,
}

pub(super) fn build(ctx: &Context, labels: [Option<&str>; SHORTCUT_COUNT], notice: &str) -> View {
    use Command::*;
    let shortcut = |command| {
        SHORTCUTS
            .iter()
            .position(|key| key.command() == command)
            .and_then(|i| labels[i])
    };
    let mut menu = View {
        active: ctx.gate.status.is_some(),
        ..Default::default()
    };
    let available = ctx.gate.allows(Area, true);
    let item = |command, label: &str| {
        let enabled = ctx.gate.allows(command, true);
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
    let effects = |menu: &mut View, capturing: bool| {
        let label = if capturing && ctx.show_cursor {
            "Сейчас и для следующих записей"
        } else {
            "GIF и видео"
        };
        menu.rows.push(header(label.into()));
        if !capturing {
            menu.rows.push(Row {
                checked: Some(ctx.show_cursor),
                ..item(ToggleCursor, "Записывать курсор")
            });
        }
        if !ctx.show_cursor {
            menu.rows
                .push(header("Эффекты приостановлены до записи с курсором".into()));
        }
        for (command, label, checked) in [
            (ToggleHighlight, "Подсвечивать курсор", ctx.highlight_cursor),
            (ToggleClicks, "Показывать клики", ctx.show_clicks),
        ] {
            menu.rows.push(Row {
                checked: Some(checked),
                ..item(command, label)
            });
        }
        if capturing && ctx.clicks_unavailable {
            menu.rows.push(header(
                "Клики недоступны · нет доступа к событиям мыши".into(),
            ));
            menu.rows.push(item(RetryClicks, "Повторить подключение"));
        }
        menu.rows.push(Row::default());
    };
    if let Some(status) = &ctx.gate.status {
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
            menu.rows.push(item(command, label));
        }
        menu.rows.push(header(menu.title.clone()));
        if !notice.is_empty() {
            menu.rows.insert(1, header(notice.to_owned()));
        }
        if status.stage == Stage::Capturing {
            menu.rows.push(Row::default());
            effects(&mut menu, true);
        }
        if let Some(audio) = status.audio {
            let on = |yes| if yes { "вкл." } else { "выкл." };
            menu.rows.push(header(format!(
                "Сейчас · Микрофон {} · Система {}",
                on(audio.microphone),
                on(audio.system)
            )));
        }
        if status.audio.is_some() || status.stage != Stage::Capturing {
            menu.rows.push(Row::default());
        }
    } else if !available {
        menu.rows.push(header(ctx.gate.busy.reason().into()));
        menu.rows.push(Row::default());
    }
    menu.rows.push(item(Area, "Снять область"));
    if ctx.automatic {
        menu.rows.push(item(AreaEdit, "Снять и разметить область"));
    }
    menu.rows.extend([
        item(Full, "Снять весь экран"),
        Row::default(),
        item(Gif, "Записать GIF"),
        item(VideoArea, "Записать область"),
        item(Video, "Записать весь экран"),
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
    if ctx.gate.status.is_none() {
        if !notice.is_empty() {
            menu.rows.push(header(notice.to_owned()));
        }
        effects(&mut menu, false);
    }
    menu.rows.push(header("Для следующего видео".into()));
    for (input, label) in [
        (AudioInput::Microphone, "Микрофон"),
        (AudioInput::System, "Системный звук"),
    ] {
        menu.rows.push(Row {
            checked: Some(ctx.audio.enabled(input)),
            ..item(ToggleAudio(input), label)
        });
    }
    menu.rows.push(Row::default());
    #[cfg(windows)]
    menu.rows
        .extend([item(PickColor, "Пипетка"), Row::default()]);
    if ctx.gate.result.is_some() {
        menu.rows.push(item(ShowResult, "Показать результат"));
    }
    let settings = if ctx.gate.safe_settings {
        "Настройки…  ·  на другом экране"
    } else if ctx.gate.status.is_some() {
        "Настройки…  ·  окно попадёт в кадр"
    } else if ctx.conflict {
        "Настройки…  ·  проверьте сочетания"
    } else {
        "Настройки…"
    };
    menu.rows.push(item(Settings, settings));
    menu.rows.push(item(Quit, "Выход"));
    menu
}
