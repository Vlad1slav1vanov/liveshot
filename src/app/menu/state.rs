use super::presentation::{self, Context};
use crate::{controls::tray::View, model::Command, settings::SHORTCUT_COUNT};
use anyhow::Result;

#[derive(Default)]
pub(crate) struct State {
    pub(in crate::app) profile_error: String,
    previous: Option<Context>,
    labels: [Option<String>; SHORTCUT_COUNT],
    notice: String,
    pub(super) view: View,
    pending: bool,
    #[cfg(test)]
    pub(super) builds: usize,
    #[cfg(test)]
    pub(super) force_build: bool,
}

impl State {
    pub(super) fn accepts(&self, revision: u64, command: Command) -> bool {
        revision == self.view.revision
            && self
                .view
                .rows
                .iter()
                .any(|r| r.enabled && r.action == Some(command))
    }

    #[cfg(target_os = "macos")]
    pub(super) fn invalidate(&mut self) {
        self.pending = true;
    }

    /// Keep the latest logical state even if the shell rejected the update.
    /// Old menu commands must not be accepted while a new session is running.
    pub(super) fn sync(
        &mut self,
        context: Context,
        labels: [Option<&str>; SHORTCUT_COUNT],
        notice: &str,
        publish: impl FnOnce(&View) -> Result<()>,
    ) -> Result<()> {
        let notice = if self.profile_error.is_empty() {
            notice
        } else {
            self.profile_error.as_str()
        };
        let changed_labels = self.labels.each_ref().map(Option::as_deref) != labels;
        let changed =
            self.previous.as_ref() != Some(&context) || self.notice != notice || changed_labels;
        #[cfg(test)]
        let changed = changed || self.force_build;
        if changed {
            #[cfg(test)]
            {
                self.builds += 1;
            }
            let mut next = presentation::build(&context, labels, notice);
            next.revision = self.view.revision;
            if self.actions_changed(&context, &next) {
                next.revision = next.revision.wrapping_add(1);
            }
            if self.view != next {
                self.pending = true;
                self.view = next;
            }
            self.previous = Some(context);
            self.notice.clear();
            self.notice.push_str(notice);
            if changed_labels {
                self.labels = labels.map(|label| label.map(str::to_owned));
            }
        }
        if self.pending {
            publish(&self.view)?;
            self.pending = false;
        }
        Ok(())
    }

    fn actions_changed(&self, next: &Context, view: &View) -> bool {
        let Some(old) = &self.previous else {
            return true;
        };
        let session = |ctx: &Context| ctx.gate.status.as_ref().map(|s| s.id);
        // A ticking clock does not invalidate an in-flight click.
        session(old) != session(next)
            || old.gate.result != next.gate.result
            || !self
                .view
                .rows
                .iter()
                .map(|r| (r.action, r.enabled, r.checked))
                .eq(view.rows.iter().map(|r| (r.action, r.enabled, r.checked)))
    }
}
