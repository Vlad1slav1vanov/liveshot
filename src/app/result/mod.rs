//! A single short-lived notification. Files belong to the user. Replacing a
//! card only cancels its preview job and drops its non-activating window.
mod decode;
mod view;

use super::{App, Event};
use crate::{controls::clipboard, settings::Theme, window::WindowUi};
use anyhow::{Context, Result, ensure};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use tiny_skia::Pixmap;
use winit::{
    event::{ElementState, MouseButton, WindowEvent},
    event_loop::{ActiveEventLoop, EventLoopProxy},
    keyboard::{Key, NamedKey},
    window::{CursorIcon, WindowId},
};

#[derive(Debug)]
pub(crate) struct Preview {
    pub frame: Pixmap,
    pub size: (u32, u32),
    pub duration: Duration,
}

#[derive(Default)]
pub(crate) struct Thumbnails {
    frames: Vec<(Pixmap, Duration)>,
    duration: Option<Duration>,
    size: Option<(u32, u32)>,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum Kind {
    Png,
    Gif,
    Mp4,
    Clipboard,
}

struct Outcome {
    path: Option<PathBuf>,
    kind: Kind,
    warning: Option<String>,
    images: Thumbnails,
}

impl Outcome {
    fn title(&self) -> &'static str {
        match self.kind {
            _ if self.warning.is_some() => "Сохранён фрагмент",
            Kind::Png => "Снимок сохранён",
            Kind::Gif => "GIF сохранён",
            Kind::Mp4 => "Видео сохранено",
            Kind::Clipboard => "Снимок скопирован",
        }
    }

    fn details(&self) -> String {
        let mut text = match self.kind {
            Kind::Png => "PNG".to_string(),
            Kind::Gif => "GIF".to_string(),
            Kind::Mp4 => "MP4".to_string(),
            Kind::Clipboard => return "Изображение в буфере обмена".into(),
        };
        if let Some((w, h)) = self.images.size {
            text.push_str(&format!("   ·   {w} × {h}"));
        }
        if let Some(duration) = self.images.duration {
            let time = duration.as_secs();
            let hours = if time >= 3600 {
                format!("{:02}:", time / 3600)
            } else {
                String::new()
            };
            text.push_str(&format!(
                "   ·   {hours}{:02}:{:02}",
                time / 60 % 60,
                time % 60
            ));
        }
        text
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Open,
    Folder,
    Copy,
    Close,
}
impl Action {
    fn label(self) -> &'static str {
        match self {
            Self::Open => "Открыть",
            Self::Folder => "Открыть папку",
            Self::Copy => "Копировать",
            Self::Close => "Закрыть",
        }
    }
}

#[derive(Default)]
pub(super) struct Results {
    generation: u64,
    pending: Option<Outcome>,
    card: Option<Card>,
}

struct Card {
    outcome: Outcome,
    ui: WindowUi,
    cancel: Arc<AtomicBool>,
    hover: bool,
    focus: bool,
    backwards: bool,
    highlighted: Option<Action>,
    pressed: Option<Action>,
    selected: Action,
    idle: Option<Instant>,
    message: Option<String>,
    frame: usize,
    advance: Option<Instant>,
}

impl Drop for Card {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        self.ui.window.set_visible(false);
    }
}

impl App {
    pub(super) fn copied(&mut self) {
        self.close();
        self.results.publish(
            Outcome {
                path: None,
                kind: Kind::Clipboard,
                warning: None,
                images: Default::default(),
            },
            self.settings.notifications,
        );
    }

    pub(super) fn saved_png(&mut self, path: PathBuf, size: (u32, u32)) {
        self.results.publish(
            Outcome {
                path: Some(path),
                kind: Kind::Png,
                warning: None,
                images: Thumbnails {
                    size: Some(size),
                    ..Default::default()
                },
            },
            self.settings.notifications,
        );
    }

    pub(super) fn saved_recording(
        &mut self,
        path: PathBuf,
        is_gif: bool,
        warning: Option<String>,
        preview: Option<Preview>,
    ) {
        let images = preview
            .map(|p| Thumbnails {
                frames: vec![(p.frame, Duration::ZERO)],
                duration: Some(p.duration),
                size: Some(p.size),
            })
            .unwrap_or_default();
        self.results.publish(
            Outcome {
                path: Some(path),
                kind: if is_gif { Kind::Gif } else { Kind::Mp4 },
                warning,
                images,
            },
            self.settings.notifications,
        );
    }
}

impl Results {
    fn publish(&mut self, outcome: Outcome, notifications: bool) {
        self.dismiss();
        if notifications || outcome.warning.is_some() {
            self.pending = Some(outcome);
        }
    }

    pub(super) fn visible_id(&self) -> Option<u64> {
        self.card.as_ref().map(|_| self.generation)
    }

    pub(super) fn dismiss(&mut self) -> bool {
        self.generation = self.generation.wrapping_add(1);
        self.pending = None;
        self.card.take().is_some()
    }

    pub(super) fn focus(&mut self) {
        if let Some(card) = self.card.as_mut() {
            card.ui.window.focus_window();
        }
    }

    pub(super) fn thumbnail(&mut self, id: u64, images: Thumbnails) {
        if id == self.generation
            && let Some(card) = self.card.as_mut()
        {
            if images.frames.len() > 1 {
                card.advance = Some(Instant::now() + images.frames[0].1);
            }
            card.outcome.images = images;
            card.ui.window.request_redraw();
        }
    }

    pub(super) fn tick(
        &mut self,
        el: &ActiveEventLoop,
        proxy: &EventLoopProxy<Event>,
        theme: Theme,
    ) -> Option<Instant> {
        if let Some(outcome) = self.pending.take() {
            let warning = outcome.warning.clone();
            match Card::new(el, outcome, theme) {
                Ok(card) => {
                    if let Some(path) = card.outcome.path.clone()
                        && matches!(card.outcome.kind, Kind::Png | Kind::Gif)
                    {
                        decode::spawn(
                            proxy.clone(),
                            self.generation,
                            path,
                            card.outcome.kind,
                            card.cancel.clone(),
                            crate::instance::reduced_motion(),
                        );
                    }
                    self.card = Some(card);
                }
                Err(error) => {
                    eprintln!("Не удалось показать результат. {error:#}");
                    if let Some(warning) = warning {
                        rfd::MessageDialog::new()
                            .set_title("Сохранён фрагмент")
                            .set_description(warning)
                            .show();
                    }
                }
            }
        }
        let card = self.card.as_mut()?;
        let now = Instant::now();
        if card.ui.theme != theme {
            card.ui.theme = theme;
            card.ui.window.request_redraw();
        }
        let expires = deadline(
            card.idle,
            card.hover || card.focus,
            card.outcome.warning.is_some() || card.message.is_some(),
        );
        if expires.is_some_and(|time| time <= now) {
            self.dismiss();
            return None;
        }
        if card.advance.is_some_and(|at| at <= now) {
            let frames = &card.outcome.images.frames;
            card.frame = (card.frame + 1) % frames.len();
            card.advance = Some(now + frames[card.frame].1);
            card.ui.window.request_redraw();
        }
        [expires, card.advance].into_iter().flatten().min()
    }

    pub(super) fn input(&mut self, id: WindowId, event: &WindowEvent, theme: Theme) -> bool {
        let Some(card) = &mut self.card else {
            return false;
        };
        if card.ui.window.id() != id {
            return false;
        }
        card.ui.theme = theme;
        match card.input(event) {
            Ok(true) => {
                self.dismiss();
            }
            Err(error) if matches!(event, WindowEvent::RedrawRequested) => {
                // A failed surface cannot display its own error. Do not retry
                // forever on the event-loop thread.
                eprintln!("Не удалось обновить карточку. {error:#}");
                self.dismiss();
            }
            Err(error) => {
                card.message = Some(format!("{error:#}"));
                card.ui.window.request_redraw();
            }
            _ => {}
        }
        true
    }
}

fn deadline(idle: Option<Instant>, engaged: bool, persistent: bool) -> Option<Instant> {
    idle.filter(|_| !engaged && !persistent)
        .map(|start| start + Duration::from_secs(5))
}

impl Card {
    fn actions(kind: Kind) -> &'static [Action] {
        use Action::*;
        match kind {
            Kind::Clipboard => &[Close],
            Kind::Png => &[Copy, Open, Folder, Close],
            _ => &[Open, Folder, Close],
        }
    }

    fn input(&mut self, event: &WindowEvent) -> Result<bool> {
        let mut command = None;
        match event {
            WindowEvent::CloseRequested => return Ok(true),
            WindowEvent::RedrawRequested => {
                self.draw()?;
                return Ok(false);
            }
            WindowEvent::Focused(focus) => {
                self.focus = *focus;
                self.pressed = None;
                self.backwards = false;
            }
            WindowEvent::CursorLeft { .. } => {
                self.hover = false;
                self.highlighted = None;
                self.pressed = None;
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.hover = true;
                let point = position.to_logical::<f32>(self.ui.window.scale_factor());
                let next = self
                    .buttons()
                    .find(|(_, rect)| {
                        point.x >= rect.left()
                            && point.y >= rect.top()
                            && point.x < rect.right()
                            && point.y < rect.bottom()
                    })
                    .map(|(action, _)| action);
                if self.highlighted == next {
                    return Ok(false);
                }
                self.highlighted = next;
                self.ui.window.set_cursor(if next.is_some() {
                    CursorIcon::Pointer
                } else {
                    CursorIcon::Default
                });
            }
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state,
                ..
            } => {
                if *state == ElementState::Pressed {
                    self.pressed = self.highlighted;
                } else if self.pressed.take() == self.highlighted {
                    command = self.highlighted;
                }
            }
            WindowEvent::ModifiersChanged(mods) => self.backwards = mods.state().shift_key(),
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } if event.state.is_pressed() && !event.repeat => {
                let actions = Self::actions(self.outcome.kind);
                let current = actions
                    .iter()
                    .position(|a| *a == self.selected)
                    .unwrap_or_default();
                match event.logical_key {
                    Key::Named(NamedKey::Escape) => return Ok(true),
                    Key::Named(NamedKey::Tab | NamedKey::ArrowRight | NamedKey::ArrowLeft) => {
                        let backwards = event.logical_key == Key::Named(NamedKey::ArrowLeft)
                            || event.logical_key == Key::Named(NamedKey::Tab) && self.backwards;
                        self.selected = actions[(current
                            + if backwards { actions.len() - 1 } else { 1 })
                            % actions.len()];
                    }
                    Key::Named(NamedKey::Enter | NamedKey::Space) => command = Some(self.selected),
                    _ => {}
                }
            }
            WindowEvent::Resized(_)
            | WindowEvent::ThemeChanged(_)
            | WindowEvent::ScaleFactorChanged { .. } => {}
            _ => return Ok(false),
        }
        self.idle = Some(Instant::now());
        self.ui.window.request_redraw();
        if let Some(action) = command {
            self.execute(action)
        } else {
            Ok(false)
        }
    }

    fn execute(&mut self, action: Action) -> Result<bool> {
        self.outcome.execute(action, open, |image| {
            clipboard::copy(&self.ui.window, image)
        })?;
        Ok(true)
    }
}

impl Outcome {
    fn execute(
        &self,
        action: Action,
        open: impl FnOnce(&Path) -> Result<()>,
        copy: impl FnOnce(&Pixmap) -> Result<()>,
    ) -> Result<()> {
        if action == Action::Close {
            return Ok(());
        }
        let path = self.path.as_deref().context("Нет файла")?;
        match action {
            Action::Folder => open(path.parent().context("Нет папки")?),
            Action::Open | Action::Copy => {
                ensure!(path.is_file(), "Файл перемещён или удалён");
                if action == Action::Open {
                    return open(path);
                }
                ensure!(self.kind == Kind::Png, "Копирование доступно для PNG");
                let image = Pixmap::load_png(path).context("Не удалось прочитать PNG")?;
                copy(&image).context("Не удалось скопировать снимок")
            }
            Action::Close => Ok(()),
        }
    }
}

fn open(path: &Path) -> Result<()> {
    ensure!(path.exists(), "Файл или папка недоступны");
    #[cfg(windows)]
    {
        use windows::{
            Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
            core::{HSTRING, w},
        };
        let status = unsafe {
            ShellExecuteW(
                None,
                w!("open"),
                &HSTRING::from(path.as_os_str()),
                None,
                None,
                SW_SHOWNORMAL,
            )
        };
        ensure!(status.0 as usize > 32, "Не удалось открыть файл или папку");
    }
    #[cfg(target_os = "macos")]
    {
        let mut child = std::process::Command::new("/usr/bin/open")
            .arg(path.canonicalize()?)
            .spawn()?;
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn each_action_uses_the_published_file_and_close_is_non_destructive() {
        let directory = tempfile::tempdir().unwrap();
        let image = Pixmap::new(500, 200).unwrap();
        let path = directory.path().join("Файл-2.png");
        image.save_png(&path).unwrap();
        let output = Outcome {
            path: Some(path.clone()),
            kind: Kind::Png,
            warning: None,
            images: Default::default(),
        };
        for (command, destination) in [
            (Action::Folder, directory.path()),
            (Action::Open, path.as_path()),
        ] {
            let mut called = false;
            output
                .execute(
                    command,
                    |actual| {
                        assert_eq!(actual, destination);
                        called = true;
                        Ok(())
                    },
                    |_| unreachable!(),
                )
                .unwrap();
            assert!(called);
        }
        let mut copied = false;
        output
            .execute(
                Action::Copy,
                |_| unreachable!(),
                |actual| {
                    assert_eq!(actual.data(), image.data());
                    copied = true;
                    Ok(())
                },
            )
            .unwrap();
        assert!(copied);
        output
            .execute(Action::Close, |_| unreachable!(), |_| unreachable!())
            .unwrap();
        assert!(path.exists());
        std::fs::rename(&path, directory.path().join("Перенесён.png")).unwrap();
        for command in [Action::Copy, Action::Open] {
            let error = output
                .execute(command, |_| unreachable!(), |_| unreachable!())
                .unwrap_err();
            assert!(error.to_string().contains("перемещён"));
        }
        assert_eq!(Card::actions(Kind::Clipboard), &[Action::Close]);
    }

    #[test]
    fn only_ordinary_idle_results_expire() {
        let now = Instant::now();
        assert_eq!(
            deadline(Some(now), false, false),
            Some(now + Duration::from_secs(5))
        );
        assert_eq!(deadline(Some(now), true, false), None);
        assert_eq!(deadline(Some(now), false, true), None);
        let mut results = Results::default();
        let fragment = |warning| Outcome {
            path: Some("actual-2.mp4".into()),
            kind: Kind::Mp4,
            warning,
            images: Thumbnails {
                size: Some((602, 402)),
                duration: Some(Duration::from_secs(3665)),
                ..Default::default()
            },
        };
        results.publish(fragment(None), false);
        assert!(results.pending.is_none());
        results.publish(fragment(Some("Потерян дисплей".into())), false);
        let outcome = results.pending.as_ref().unwrap();
        assert_eq!(outcome.title(), "Сохранён фрагмент");
        assert!(outcome.details().contains("602 × 402   ·   01:01:05"));
        let previous = results.generation;
        results.dismiss();
        results.thumbnail(previous, Default::default());
        assert!(results.pending.is_none() && results.card.is_none());
    }
}
