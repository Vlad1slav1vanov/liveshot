//! A single short-lived notification. Replacing a card cancels its preview,
//! invalidates pending clipboard work and leaves the saved file untouched.
mod actions;
mod decode;
#[cfg(test)]
mod tests;

use super::{App, Event};
use crate::{
    settings::Theme,
    window::result::{Action, Card, Kind, Outcome, Thumbnails},
};
use std::time::{Duration, Instant};
use winit::{
    event::WindowEvent,
    event_loop::{ActiveEventLoop, EventLoopProxy},
    window::WindowId,
};
pub(crate) type Frames = Vec<(tiny_skia::Pixmap, Duration)>;

#[derive(Default)]
pub(super) struct Results {
    generation: u64,
    copy: actions::CopyRequest,
    pending: Option<Outcome>,
    card: Option<Card>,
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

    pub(super) fn saved_png(&mut self, output: super::capture::export::Published) {
        self.results.publish(
            Outcome {
                path: Some(output.path),
                kind: Kind::Png,
                warning: None,
                images: Thumbnails {
                    size: Some(output.size),
                    frames: output
                        .preview
                        .into_iter()
                        .map(|p| (p, Duration::ZERO))
                        .collect(),
                    ..Default::default()
                },
            },
            self.settings.notifications,
        );
    }

    pub(super) fn saved_recording(&mut self, saved: crate::recording::Saved) {
        self.results
            .publish(Outcome::recording(saved), self.settings.notifications);
    }
}

impl Outcome {
    fn recording(saved: crate::recording::Saved) -> Self {
        use crate::recording::Format;
        Self {
            path: Some(saved.path),
            kind: match saved.format {
                Format::Gif => Kind::Gif,
                Format::Mp4 => Kind::Mp4,
            },
            warning: saved.interrupted,
            images: Thumbnails {
                size: Some(saved.size),
                duration: Some(saved.duration),
                frames: saved
                    .preview
                    .into_iter()
                    .map(|p| (p, Duration::ZERO))
                    .collect(),
            },
        }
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
        self.cancel_copy();
        self.pending = None;
        self.card.take().is_some()
    }

    pub(super) fn focus(&mut self) {
        if let Some(card) = self.card.as_mut() {
            card.ui.window.focus_window();
        }
    }

    pub(super) fn thumbnail(&mut self, id: u64, images: Frames) {
        if id == self.generation
            && let Some(card) = self.card.as_mut()
        {
            if images.len() > 1 {
                card.advance = Some(Instant::now() + images[0].1);
            }
            card.outcome.images.frames = images;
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
                    if card.outcome.kind == Kind::Gif
                        && let Some(path) = card.outcome.path.clone()
                    {
                        decode::spawn(
                            proxy.clone(),
                            self.generation,
                            path,
                            card.cancel.clone(),
                            crate::platform::accessibility::reduced_motion(),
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
            card.hover || card.focus || self.copy.pending,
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

    pub(super) fn input(
        &mut self,
        id: WindowId,
        event: &WindowEvent,
        theme: Theme,
        proxy: &EventLoopProxy<Event>,
    ) -> bool {
        let Some(card) = &mut self.card else {
            return false;
        };
        if card.ui.window.id() != id {
            return false;
        }
        card.ui.theme = theme;
        let request = card.input(event).and_then(|action| {
            let Some(action) = action else {
                return Ok(false);
            };
            if action == Action::Copy && self.copy.pending {
                return Ok(false);
            }
            let mut close = true;
            card.outcome
                .execute(action, crate::platform::open, |path| {
                    self.copy
                        .start(|id| actions::start_copy(proxy.clone(), id, path.to_owned()))?;
                    close = false;
                    Ok(())
                })?;
            Ok(close)
        });
        match request {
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
