use super::*;
use crate::model::AudioInput;

impl Builder<'_> {
    pub(super) fn recording(&mut self, s: &Settings) {
        self.card("Звук следующего видео", |b| {
            for (input, label, hint) in [
                (
                    AudioInput::Microphone,
                    "Микрофон",
                    "Записывать голос с устройства по умолчанию",
                ),
                (
                    AudioInput::System,
                    "Системный звук",
                    "Включать звук приложений и системы",
                ),
            ] {
                if input == AudioInput::System {
                    b.line();
                }
                b.row(
                    label,
                    hint,
                    vec![Button::new(
                        Setting(Set::Profile(ProfileChange::Audio(input))),
                        "",
                        Style::Toggle(s.audio.enabled(input)),
                    )],
                );
                let (volume_label, volume) = match input {
                    AudioInput::Microphone => ("Громкость микрофона", s.mic_volume),
                    AudioInput::System => ("Громкость системы", s.system_volume),
                };
                b.row(
                    &format!("{volume_label} · {volume} %"),
                    "",
                    vec![
                        Button::new(
                            Setting(Set::Profile(ProfileChange::Volume(input, false))),
                            "−",
                            Style::Button,
                        )
                        .enabled(volume > 10),
                        Button::new(
                            Setting(Set::Profile(ProfileChange::Volume(input, true))),
                            "+",
                            Style::Button,
                        )
                        .enabled(volume < 100),
                    ],
                );
                if input == AudioInput::Microphone {
                    b.row(
                        "Очистка микрофона",
                        "Ослабляет дыхание и фон в паузах",
                        vec![Button::new(
                            Setting(Set::Profile(ProfileChange::MicCleanup)),
                            "",
                            Style::Toggle(s.mic_cleanup),
                        )],
                    );
                }
            }
        });
        self.card("GIF и видео", |b| {
            b.row(
                "Обратный отсчёт",
                "До начала записи",
                [(0, "Выкл."), (3, "3 с"), (5, "5 с")]
                    .into_iter()
                    .map(|(seconds, label)| {
                        Button::new(
                            Setting(Set::Profile(ProfileChange::Countdown(seconds))),
                            label,
                            Style::Choice(s.countdown == seconds),
                        )
                    })
                    .collect(),
            );
            for (action, title, hint, value) in [
                (
                    ProfileChange::Border,
                    "Граница области",
                    "Показывать рамку за пределами записи",
                    s.show_border,
                ),
                (
                    ProfileChange::Timer,
                    "Таймер",
                    "Показывать длительность записи",
                    s.show_timer,
                ),
                (
                    ProfileChange::Cursor,
                    "Записывать курсор",
                    if b.view.recording_cursor.is_some() {
                        "Изменение действует со следующей записи"
                    } else {
                        "Включать указатель мыши в GIF и видео"
                    },
                    s.show_cursor,
                ),
                (
                    ProfileChange::HighlightCursor,
                    "Подсвечивать курсор",
                    "Жёлтый круг вокруг указателя в записи",
                    s.highlight_cursor,
                ),
                (
                    ProfileChange::ShowClicks,
                    "Показывать клики",
                    "Затухающее кольцо в месте нажатия",
                    s.show_clicks,
                ),
            ] {
                b.line();
                if action == ProfileChange::HighlightCursor {
                    let hint = match (b.view.recording_cursor, s.show_cursor) {
                        (Some(true), _) => {
                            Some("Эффекты действуют сразу и сохраняются для следующих записей")
                        }
                        (Some(false), _) | (None, false) => {
                            Some("Эффекты приостановлены до записи с курсором")
                        }
                        (None, true) => None,
                    };
                    if let Some(hint) = hint {
                        b.y += 10.;
                        b.paragraph(hint, b.w, Ink::Muted);
                    }
                }
                b.row(
                    title,
                    hint,
                    vec![Button::new(
                        Setting(Set::Profile(action)),
                        "",
                        Style::Toggle(value),
                    )],
                );
            }
        });
    }
}
