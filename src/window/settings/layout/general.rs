use super::*;

impl Builder<'_> {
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

    pub(super) fn general(&mut self, data: &Content<'_>) {
        let s = data.profile;
        self.card("Сохранение", |b| {
            b.folder(data);
            #[cfg(any(windows, target_os = "macos"))]
            for (title, value, action) in [
                (
                    "После снимка области",
                    s.area_action,
                    ProfileChange::Area as fn(ShotAction) -> ProfileChange,
                ),
                ("После снимка экрана", s.full_action, ProfileChange::Full),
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
                                Setting(Set::Profile(action(choice))),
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
            #[cfg(windows)]
            {
                let start = b.nodes.len();
                let top = b.y;
                let hint = match b.view.desktop_shortcut {
                    Some(DesktopShortcut::Created) => "Ярлык создан",
                    Some(DesktopShortcut::AlreadyExists) => "Ярлык уже существует",
                    None => "Открывать эту копию Liveshot",
                };
                b.row(
                    "Быстрый запуск",
                    hint,
                    vec![Button::new(
                        Setting(Set::CreateDesktopShortcut),
                        "Создать ярлык на рабочем столе",
                        Style::Button,
                    )],
                );
                // Include the feedback in keyboard scrolling, but keep the hit area on the button.
                for node in &mut b.nodes[start..] {
                    if let Item::Control(button) = &mut node.item {
                        button.reveal = Some(rect(b.x, top, b.w, b.y - top));
                    }
                }
                b.line();
            }
            b.row(
                "Уведомления",
                "Показывать результат после снимка или записи",
                vec![Button::new(
                    Setting(Set::Profile(ProfileChange::Notifications)),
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
                        Setting(Set::Profile(ProfileChange::Theme(choice))),
                        name,
                        Style::Choice(s.theme == choice),
                    )
                })
                .collect(),
            );
        });
    }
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
