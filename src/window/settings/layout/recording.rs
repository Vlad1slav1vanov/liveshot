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
                    "Включать указатель мыши в GIF и видео",
                    s.show_cursor,
                ),
            ] {
                b.line();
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
