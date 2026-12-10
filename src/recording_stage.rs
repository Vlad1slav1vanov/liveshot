#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Stage {
    #[default]
    Starting,
    Capturing,
    Finishing {
        exit_requested: bool,
    },
}

impl Stage {
    #[cfg(any(windows, target_os = "macos"))]
    pub fn menu_label(stage: Option<&Self>) -> &'static str {
        match stage {
            None => "Записать весь экран",
            Some(Self::Starting | Self::Capturing) => "Остановить запись",
            Some(Self::Finishing { .. }) => "Сохранение записи…",
        }
    }
    #[cfg(any(windows, target_os = "macos"))]
    pub fn tooltip(stage: Option<&Self>) -> &'static str {
        match stage {
            None => "Liveshot",
            Some(Self::Starting) => "Liveshot · Подготовка записи",
            Some(Self::Capturing) => "Liveshot · Запись экрана",
            Some(Self::Finishing { .. }) => "Liveshot · Сохранение записи",
        }
    }
    pub fn started(&mut self) {
        if *self == Self::Starting {
            *self = Self::Capturing;
        }
    }

    pub fn stop(&mut self, quit: bool) -> bool {
        if let Self::Finishing { exit_requested } = self {
            *exit_requested |= quit;
            return false;
        }
        *self = Self::Finishing {
            exit_requested: quit,
        };
        true
    }

    pub fn exit_requested(&self) -> bool {
        matches!(
            self,
            Self::Finishing {
                exit_requested: true
            }
        )
    }
}
