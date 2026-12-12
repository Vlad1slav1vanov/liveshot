use super::{Action, Event, EventLoopProxy, Kind, Outcome, Results};
use crate::controls::clipboard;
use anyhow::{Context, Result, ensure};
use std::path::{Path, PathBuf};

// A newer clipboard action can supersede a copy without replacing the card.
#[derive(Default)]
pub(super) struct CopyRequest {
    serial: u64,
    pub(super) pending: bool,
}

impl CopyRequest {
    pub(super) fn start(&mut self, spawn: impl FnOnce(u64) -> Result<()>) -> Result<()> {
        self.serial = self.serial.wrapping_add(1);
        spawn(self.serial)?;
        self.pending = true;
        Ok(())
    }
}

pub(super) fn start_copy(proxy: EventLoopProxy<Event>, id: u64, path: PathBuf) -> Result<()> {
    std::thread::Builder::new()
        .name("liveshot-copy".into())
        .spawn(move || {
            let image = prepare(&path);
            let _ = proxy.send_event(Event::CopyPrepared(id, image));
        })?;
    Ok(())
}

pub(super) fn prepare(path: &Path) -> Result<clipboard::Prepared> {
    ensure!(path.is_file(), "Файл перемещён или удалён");
    clipboard::prepare(path).context("Не удалось прочитать PNG")
}

impl Results {
    pub(in crate::app) fn cancel_copy(&mut self) {
        self.copy.pending = false;
    }

    pub(in crate::app) fn finish_copy(&mut self, id: u64, image: Result<clipboard::Prepared>) {
        if id != self.copy.serial || !self.copy.pending {
            return;
        }
        self.cancel_copy();
        let Some(card) = self.card.as_mut() else {
            return;
        };
        match image.and_then(|image| clipboard::publish_prepared(&card.ui.window, image)) {
            Ok(()) => {
                self.dismiss();
            }
            Err(error) => {
                card.message = Some(format!("Не удалось скопировать снимок. {error:#}"));
                card.ui.window.request_redraw();
            }
        }
    }
}

impl Outcome {
    pub(super) fn execute(
        &self,
        action: Action,
        open: impl FnOnce(&Path) -> Result<()>,
        copy: impl FnOnce(&Path) -> Result<()>,
    ) -> Result<()> {
        if action == Action::Close {
            return Ok(());
        }
        let path = self.path.as_deref().context("Нет файла")?;
        match action {
            Action::Folder => open(path.parent().context("Нет папки")?),
            Action::Open => {
                ensure!(path.is_file(), "Файл перемещён или удалён");
                open(path)
            }
            Action::Copy => {
                ensure!(self.kind == Kind::Png, "Копирование доступно для PNG");
                copy(path).context("Не удалось скопировать снимок")
            }
            Action::Close => Ok(()),
        }
    }
}
