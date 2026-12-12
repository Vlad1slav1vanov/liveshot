use super::*;
use crate::settings::SHORTCUTS;
use Action::Setting;

pub(super) struct Layout {
    pub rows: Vec<Node>,
    pub header: Vec<Node>,
    pub height: f32,
}

#[derive(Clone, Copy)]
pub(super) enum Style {
    Tab(bool),
    Choice(bool),
    Toggle(bool),
    Button,
    Link,
    Shortcut(bool),
    Path(bool),
}

pub(super) struct Button {
    pub action: Action,
    pub style: Style,
    pub enabled: bool,
    pub label: String,
}

impl Button {
    fn new(action: Action, label: &str, style: Style) -> Self {
        Self {
            action,
            label: label.to_owned(),
            style,
            enabled: true,
        }
    }
    fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

#[derive(Clone, Copy)]
pub(super) enum Ink {
    Main,
    Muted,
    Error,
    Heading,
    Selected,
}

pub(super) enum Item {
    Card,
    Line,
    Brand,
    Text(String, Ink),
    Control(Button),
}
pub(super) struct Node {
    pub rect: Rect,
    pub item: Item,
}

impl Node {
    pub fn button(&self) -> Option<(Rect, &Button)> {
        if let Item::Control(b) = &self.item {
            Some((self.rect, b))
        } else {
            None
        }
    }

    pub fn screen(&self, scroll: f32, scale: f32) -> Rect {
        let r = self.rect;
        rect(
            r.left() * scale,
            (r.top() - scroll) * scale,
            r.width() * scale,
            r.height() * scale,
        )
    }
}

pub(super) fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_xywh(x, y, w.max(1.), h.max(1.)).expect("finite layout coordinates")
}

impl Layout {
    pub fn targets(&self, scroll: f32, width: f32, height: f32, scale: f32) -> Vec<Target> {
        let mut targets = Vec::new();
        for (nodes, offset, group, top, bottom) in [
            (&self.header, 0., Group::Tabs, 0., HEADER.min(height)),
            (&self.rows, scroll, Group::Settings, HEADER, height),
        ] {
            let Some(clip) = Rect::from_ltrb(0., top * scale, width * scale, bottom * scale) else {
                continue;
            };
            for node in nodes {
                if let Some((_, b)) = node.button()
                    && let Some(bounds) = node.screen(offset, scale).intersect(&clip)
                    && bounds.width() > 0.
                    && bounds.height() > 0.
                {
                    targets.push(Target::button(bounds, b.action, group, b.enabled));
                }
            }
        }
        targets
    }
}

struct Builder<'a> {
    nodes: Vec<Node>,
    x: f32,
    y: f32,
    w: f32,
    scale: f32,
    fonts: &'a mut Fonts,
    view: &'a SettingsView,
}

impl Builder<'_> {
    fn push(&mut self, r: Rect, item: Item) {
        self.nodes.push(Node { rect: r, item });
    }
    fn text(&mut self, x: f32, y: f32, w: f32, label: &str, ink: Ink) {
        self.push(rect(x, y, w, 20.), Item::Text(label.to_owned(), ink));
    }
    fn width(&mut self, label: &str, size: f32) -> f32 {
        (self.fonts.width(label, size * self.scale) / self.scale).ceil()
    }

    fn header(&mut self, width: f32) {
        let tabs: Vec<_> = PAGES
            .iter()
            .map(|(page, name)| (*page, *name, self.width(name, 14.)))
            .collect();
        let total: f32 = tabs.iter().map(|item| item.2).sum();
        let brand = width > total + PAGES.len() as f32 * 32. + 216.;
        if brand {
            self.push(rect(self.x - 16., 12., 44., 44.), Item::Brand);
        }
        let available = width - 2. * (self.x - 16.);
        let extra = ((available - total) / PAGES.len() as f32).clamp(2., 32.);
        let block = total + extra * PAGES.len() as f32;
        let mut x = if brand {
            self.x + self.w + 16. - block
        } else {
            (width - block) / 2.
        };
        for (page, name, w) in tabs {
            self.push(
                rect(x, 12., w + extra, 44.),
                Item::Control(Button::new(
                    Action::Tab(page),
                    name,
                    Style::Tab(self.view.page == page),
                )),
            );
            x += w + extra;
        }
    }

    fn card(&mut self, title: &str, build: impl FnOnce(&mut Self)) {
        self.text(self.x - 12., self.y, self.w, title, Ink::Heading);
        self.y += 28.;
        let top = self.y;
        let index = self.nodes.len();
        self.y += 4.;
        build(self);
        self.y += 4.;
        self.nodes.insert(
            index,
            Node {
                rect: rect(self.x - 16., top, self.w + 32., self.y - top),
                item: Item::Card,
            },
        );
        self.y += 20.;
    }
    fn line(&mut self) {
        self.push(rect(self.x, self.y, self.w, 1.), Item::Line);
        self.y += 1.;
    }

    fn paragraph(&mut self, label: &str, width: f32, ink: Ink) {
        for line in self.fonts.wrap(label, width * self.scale, 13. * self.scale) {
            self.text(self.x, self.y, width, line, ink);
            self.y += 18.;
        }
    }

    fn error_for(&mut self, start: usize) {
        let Some((a, message)) = &self.view.error else {
            return;
        };
        if self.nodes[start..]
            .iter()
            .any(|node| node.button().is_some_and(|(_, b)| b.action == *a))
        {
            self.paragraph(message, self.w, Ink::Error);
            self.y += 8.;
        }
    }

    fn row(&mut self, title: &str, hint: &str, controls: Vec<Button>) {
        let start = self.nodes.len();
        let button_widths: Vec<_> = controls
            .iter()
            .map(|button| {
                let w = self.width(&button.label, 14.);
                match button.style {
                    Style::Toggle(_) => 52.,
                    Style::Shortcut(_) => (w + 32.).max(200.).min(self.w),
                    Style::Link => (w + 16.).max(44.),
                    Style::Choice(_) => (w + 36.).max(72.),
                    _ => w + 24.,
                }
            })
            .collect();
        let total: f32 = button_widths.iter().sum::<f32>() + (controls.len() - 1) as f32 * 8.;
        let label = self.width(title, 14.);
        let inline = label + 24. + total <= self.w && (hint.is_empty() || self.w - total > 240.);
        let tw = if inline { self.w - total - 16. } else { self.w };
        self.y += 10.;
        let top = self.y;
        if !title.is_empty() {
            if inline && hint.is_empty() {
                self.y += 8.;
            }
            self.text(self.x, self.y, tw, title, Ink::Main);
            self.y += 20.;
            if !hint.is_empty() {
                self.y += 2.;
                self.paragraph(hint, tw, Ink::Muted);
            }
            if !inline {
                self.y += 8.;
            }
        }
        let mut y = if inline {
            top + ((self.y - top - 36.) / 2.).max(0.)
        } else {
            self.y
        };
        let mut x = if inline {
            self.x + self.w - total
        } else {
            self.x
        };
        let stack = total > self.w;
        for (button, width) in controls.into_iter().zip(button_widths) {
            let w = if stack { self.w } else { width };
            self.push(rect(x, y, w, 36.), Item::Control(button));
            self.y = self.y.max(y + 36.);
            if stack {
                y += 40.;
            } else {
                x += width + 8.;
            }
        }
        self.y += 10.;
        self.error_for(start);
    }

    fn folder(&mut self, data: &Content<'_>) {
        let start = self.nodes.len();
        let expanded = self.view.expanded;
        let open = Button::new(Setting(Set::Open), "Открыть", Style::Link);
        let change = Button::new(Action::Folder, "Изменить…", Style::Button);
        let fw = self.width("Открыть", 14.) + self.width("Изменить…", 14.) + 48.;
        let inline = self.w >= fw + 196.;
        let pw = if inline { self.w - fw - 20. } else { self.w };
        let path = abbreviate(
            self.fonts,
            data.path,
            (pw - 30.) * self.scale,
            13. * self.scale,
        );
        let top = self.y + 8.;
        self.text(self.x, top, pw, "Папка сохранения", Ink::Main);
        self.push(
            rect(self.x - 4., top + 20., pw, 32.),
            Item::Control(Button::new(
                Setting(Set::Path),
                &path,
                Style::Path(expanded),
            )),
        );
        if inline {
            self.y = top - 2.;
        } else {
            self.y = top + 48.;
        }
        self.row("", "", vec![change, open]);
        self.y = self.y.max(top + 58.);
        if expanded {
            self.paragraph(data.path, self.w, Ink::Selected);
            #[cfg(any(windows, target_os = "macos"))]
            self.row(
                "",
                "",
                vec![Button::new(
                    Setting(Set::CopyPath),
                    if self.view.path_copied {
                        "Путь скопирован"
                    } else {
                        "Копировать путь"
                    },
                    Style::Link,
                )],
            );
            self.y += 4.;
        }
        if self
            .view
            .error
            .as_ref()
            .is_some_and(|(a, _)| *a == Setting(Set::Path))
        {
            self.error_for(start);
        }
    }

    fn general(&mut self, data: &Content<'_>) {
        let s = data.profile;
        self.card("Сохранение", |b| {
            b.folder(data);
            #[cfg(any(windows, target_os = "macos"))]
            for (title, value, action) in [
                (
                    "После снимка области",
                    s.area_action,
                    Set::Area as fn(ShotAction) -> Set,
                ),
                ("После снимка экрана", s.full_action, Set::Full),
            ] {
                b.line();
                let choices = [
                    (ShotAction::Edit, "Открыть редактор"),
                    (ShotAction::Copy, "Копировать"),
                    (ShotAction::Save, "Сохранить"),
                ];
                b.row(
                    title,
                    "",
                    choices
                        .into_iter()
                        .map(|(choice, name)| {
                            Button::new(
                                Setting(action(choice)),
                                name,
                                Style::Choice(value == choice),
                            )
                        })
                        .collect(),
                );
            }
        });
        self.card("Приложение", |b| {
            #[cfg(any(windows, target_os = "macos"))]
            {
                let state = &b.view.login;
                let active = matches!(state, LoginState::On);
                let mut controls = vec![Button::new(
                    Setting(Set::Login(!active)),
                    "",
                    Style::Toggle(active),
                )];
                match state {
                    LoginState::Approval => {
                        controls = vec![
                            Button::new(Setting(Set::Login(false)), "Отключить", Style::Link),
                            Button::new(Setting(Set::ManageLogin), "В системе…", Style::Button),
                        ];
                    }
                    #[cfg(windows)]
                    LoginState::Moved => {
                        controls = vec![
                            Button::new(Setting(Set::Login(false)), "Отключить", Style::Link),
                            Button::new(Setting(Set::Login(true)), "Обновить", Style::Button),
                        ];
                    }
                    LoginState::Unavailable(_) => {
                        controls = vec![Button::new(
                            Setting(Set::ManageLogin),
                            "В системе…",
                            Style::Button,
                        )]
                    }
                    _ => {}
                }
                b.row("Автозапуск", state.hint(), controls);
                b.line();
            }
            b.row(
                "Уведомления",
                "Показывать результат после снимка или записи",
                vec![Button::new(
                    Setting(Set::Notifications),
                    "",
                    Style::Toggle(s.notifications),
                )],
            );
            b.line();
            b.row(
                "Оформление",
                "",
                [
                    (Theme::System, "Системное"),
                    (Theme::Light, "Светлое"),
                    (Theme::Dark, "Тёмное"),
                ]
                .into_iter()
                .map(|(choice, name)| {
                    Button::new(
                        Setting(Set::Theme(choice)),
                        name,
                        Style::Choice(s.theme == choice),
                    )
                })
                .collect(),
            );
        });
    }

    #[cfg(any(windows, target_os = "macos"))]
    fn recording(&mut self, s: &Settings) {
        use crate::settings::AudioInput;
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
                        Setting(Set::Audio(input)),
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
                            Setting(Set::Countdown(seconds)),
                            label,
                            Style::Choice(s.countdown == seconds),
                        )
                    })
                    .collect(),
            );
            for (action, title, hint, value) in [
                (
                    Set::Border,
                    "Граница области",
                    "Показывать рамку за пределами записи",
                    s.show_border,
                ),
                (
                    Set::Timer,
                    "Таймер",
                    "Показывать длительность записи",
                    s.show_timer,
                ),
                (
                    Set::Cursor,
                    "Записывать курсор",
                    "Включать указатель мыши в GIF и видео",
                    s.show_cursor,
                ),
            ] {
                b.line();
                b.row(
                    title,
                    hint,
                    vec![Button::new(Setting(action), "", Style::Toggle(value))],
                );
            }
        });
    }

    fn shortcuts(&mut self, data: &Content<'_>) {
        self.card("Глобальные сочетания", |b| {
            // The registration order gives old assignments priority. Display
            // actions in the same order as in the menu on both platforms.
            let mut rows: Vec<_> = data.keys.iter().enumerate().collect();
            rows.sort_by_key(|(i, _)| match SHORTCUTS[*i] {
                crate::settings::Shortcut::Area => 0,
                crate::settings::Shortcut::Full => 1,
                #[cfg(any(windows, target_os = "macos"))]
                crate::settings::Shortcut::Gif => 2,
                #[cfg(any(windows, target_os = "macos"))]
                crate::settings::Shortcut::Video => 3,
                #[cfg(windows)]
                crate::settings::Shortcut::Picker => 4,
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

fn abbreviate(fonts: &mut Fonts, path: &str, width: f32, size: f32) -> String {
    if fonts.width(path, size) <= width {
        return path.to_owned();
    }
    let starts: Vec<_> = path
        .char_indices()
        .map(|(i, _)| i)
        .chain([path.len()])
        .collect();
    let mut lo = 0;
    let mut hi = starts.len() - 1;
    let compact = |n: usize| {
        format!(
            "{}…{}",
            &path[..starts[n / 3]],
            &path[starts[starts.len() - 1 - (n - n / 3)]..]
        )
    };
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if fonts.width(&compact(mid), size) <= width {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    compact(lo)
}

pub(super) fn build(
    view: &SettingsView,
    fonts: &mut Fonts,
    width: f32,
    scale: f32,
    data: &Content<'_>,
) -> Layout {
    let edge = ((width - 820.) / 2.).max(if width < 560. { 16. } else { 24. });
    let mut b = Builder {
        nodes: vec![],
        x: edge + 16.,
        y: HEADER + 20.,
        w: (width - 2. * (edge + 16.)).max(64.),
        scale,
        fonts,
        view,
    };
    b.header(width);
    let header = std::mem::take(&mut b.nodes);
    if !data.notice.is_empty() {
        b.paragraph(data.notice, b.w, Ink::Error);
        b.y += 12.;
    }
    match view.page {
        General => b.general(data),
        #[cfg(any(windows, target_os = "macos"))]
        Recording => b.recording(data.profile),
        Shortcuts => b.shortcuts(data),
    }
    Layout {
        rows: b.nodes,
        header,
        height: b.y,
    }
}
