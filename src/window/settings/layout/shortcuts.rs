use super::*;
use crate::settings::{SHORTCUTS, Shortcut};

impl Builder<'_> {
    pub(super) fn shortcuts(&mut self, data: &Content<'_>) {
        self.card("Глобальные сочетания", |b| {
            // The registration order gives old assignments priority. Display
            // actions in the same order as in the menu on both platforms.
            let mut rows: Vec<_> = data.keys.iter().enumerate().collect();
            rows.sort_by_key(|(i, _)| match SHORTCUTS[*i] {
                Shortcut::Area => 0,
                Shortcut::Full => 1,
                #[cfg(any(windows, target_os = "macos"))]
                Shortcut::Gif => 2,
                #[cfg(any(windows, target_os = "macos"))]
                Shortcut::VideoArea => 3,
                #[cfg(any(windows, target_os = "macos"))]
                Shortcut::Video => 4,
                #[cfg(windows)]
                Shortcut::Picker => 5,
            });
            for (row, (i, key)) in rows.into_iter().enumerate() {
                if row > 0 {
                    b.line();
                }
                let edit = data.editing.filter(|&(index, _, _)| i == index);
                let label = match edit {
                    Some((_, typed, true)) => format!("{typed}│"),
                    Some((_, preview, false)) => preview.into(),
                    None => key.clone(),
                };
                let label = legible(b.fonts, &label);
                let mut controls = vec![
                    Button::new(Action::Key(i), &label, Style::Shortcut(edit.is_some()))
                        .enabled(data.can_bind),
                ];
                #[cfg(target_os = "linux")]
                let native = !crate::capture::is_wayland();
                #[cfg(not(target_os = "linux"))]
                let native = true;
                if native {
                    let secondary = if edit.is_some() {
                        Button::new(Setting(Set::Cancel), "Отмена", Style::Link)
                    } else {
                        Button::new(Setting(Set::Reset(i)), "Сбросить", Style::Link)
                    };
                    controls.push(secondary.enabled(data.can_bind));
                }
                b.row(SHORTCUTS[i].label(), "", controls);
                if let Some((_, _, manual)) = edit {
                    if manual {
                        let example = if cfg!(target_os = "macos") {
                            "Cmd+Shift+F8"
                        } else {
                            "Ctrl+Alt+F8"
                        };
                        b.paragraph(
                            &format!("Например, {example}. Enter — применить, Esc — отменить."),
                            b.w,
                            Ink::Muted,
                        );
                    } else {
                        b.row(
                            "Esc — отменить",
                            "",
                            vec![Button::new(
                                Setting(Set::Manual(i)),
                                "Ввести вручную · Tab",
                                Style::Button,
                            )],
                        );
                    }
                    b.y += 8.;
                }
                if let Some(error) = &data.errors[i] {
                    let message = legible(b.fonts, error);
                    b.paragraph(&message, b.w, Ink::Error);
                    b.y += 8.;
                }
            }
        });
        self.card("В редакторе", |b| {
            for (title, keys) in [
                (
                    "Сохранить снимок",
                    if cfg!(target_os = "macos") {
                        "⌘S"
                    } else {
                        "Ctrl + S"
                    },
                ),
                (
                    "Отменить правку",
                    if cfg!(target_os = "macos") {
                        "⌘Z"
                    } else {
                        "Ctrl + Z"
                    },
                ),
                ("Перейти между панелями", "Tab  /  Shift + Tab"),
                ("Закрыть или отменить", "Esc"),
            ] {
                let label = legible(b.fonts, keys);
                let tw = b.width(&label, 14.);
                b.y += 8.;
                b.text(b.x, b.y, b.w - tw - 12., title, Ink::Main);
                b.text(b.x + b.w - tw, b.y, tw + 2., &label, Ink::Muted);
                b.y += 28.;
            }
        });
    }
}

fn legible(fonts: &mut Fonts, label: &str) -> String {
    if label.is_ascii() || fonts.supports(label) {
        return label.to_owned();
    }
    label
        .replace('⇧', "Shift + ")
        .replace('⌘', "Cmd + ")
        .replace('⌃', "Ctrl + ")
        .replace('⌥', "Option + ")
        .replace('←', "Влево")
        .replace('→', "Вправо")
        .replace('↑', "Вверх")
        .replace('↓', "Вниз")
}
