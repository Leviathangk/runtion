//! Unconfirmed writes may be left in the local queue. A storage failure
//! still needs an explicit decision before the window can close.
use crate::{App, Sync, Worker, view::Look, worker::Job};
use notra_ui as nu;
use rune::{CloseResponse, El, QuitResponse, Tx};

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Exit {
    Close,
    Quit,
    Restart,
    Discard,
}

impl App {
    pub(crate) fn needs_reconnect(&self) -> bool {
        matches!(&self.sync, Sync::Failed(e) if e == crate::notion::AUTH_ERROR)
    }

    pub(crate) fn reject_credential(&mut self) {
        // Commit editors while the page is still writable. A failed authentication
        // pauses the writer, keeping those edits behind it for a same-workspace retry.
        if !self.needs_reconnect() {
            self.flush_document_inputs();
        }
        self.quiet_sync = false;
        self.offline = false;
        self.sync = Sync::Failed(crate::notion::AUTH_ERROR.into());
    }

    pub(crate) fn save_failed(&mut self, message: String) {
        if message.contains(crate::notion::AUTH_ERROR) {
            self.reject_credential();
        }
        self.show_save_error(message.clone());
        self.save_problem = Some(message);
    }

    pub(crate) fn save_finished(&mut self) {
        self.clear_save_error();
        self.save_problem = None;
    }

    pub(crate) fn retry_save(&mut self) {
        if self.is_local() {
            self.save_finished();
            self.flush_local();
            return;
        }
        if self.worker.as_ref().is_some_and(Worker::retry) {
            self.save_finished();
        }
    }

    pub(crate) fn unsaved(&self) -> bool {
        self.save_problem.is_some()
            || self.local.as_ref().is_some_and(|l| l.unsaved())
            || self.worker.as_ref().is_some_and(|w| !w.idle())
    }

    /// Deliver receipts that arrived between the last frame and this request.
    /// No network calls are awaited during a session change or quit.
    pub(crate) fn prepare_to_leave(&mut self, now: f64) -> bool {
        self.flush_document_inputs();
        if self.is_local() {
            return self.flush_local();
        }
        self.collect_receipts(now);
        self.flush_cache();
        !self.unsaved()
    }

    fn collect_receipts(&mut self, now: f64) {
        for done in self
            .worker
            .as_ref()
            .map(Worker::take_writes)
            .unwrap_or_default()
        {
            self.apply(done, now);
        }
        // A final result may have arrived after the first drain. The writer
        // publishes it under the same lock as its transition to idle.
        if let Some(worker) = &self.worker
            && worker.idle()
        {
            for done in worker.take_writes() {
                self.apply(done, now);
            }
        }
    }

    /// Freeze dispatch before committing the last editor. A successful
    /// checkpoint is enough to close, even without a network connection.
    pub(crate) fn prepare_exit(&mut self) -> bool {
        if self.worker.as_ref().is_some_and(|w| w.set_closing(true)) {
            // The first hook already flushed the editors and committed the
            // queue. Only receipts from an in-flight request can be new.
            self.collect_receipts(self.now);
            self.flush_cache();
            return true;
        }
        if self.prepare_to_leave(self.now) {
            return true;
        }
        if let Some(w) = &self.worker
            && !w.idle()
        {
            match w.checkpoint(self.recovery()) {
                Ok(()) => {
                    self.collect_receipts(self.now);
                    self.flush_cache();
                    return true;
                }
                Err(error) => self.save_failed(format!(
                    "Couldn’t keep pending changes on this computer. {error}"
                )),
            }
        } else if self.worker.is_some() && self.save_problem.is_none() {
            self.collect_receipts(self.now);
            self.flush_cache();
            return true;
        }
        if let Some(w) = &self.worker {
            w.set_closing(false);
        }
        false
    }

    fn may_leave(&mut self, action: Exit) -> bool {
        if !self.prepare_exit() {
            self.confirm_exit = Some(action);
            return false;
        }
        true
    }

    pub(crate) fn request_close(&mut self, _: &mut Tx) -> CloseResponse {
        if self.may_leave(Exit::Close) {
            CloseResponse::Close
        } else {
            CloseResponse::Defer
        }
    }

    pub(crate) fn request_quit(&mut self, _: &mut Tx) -> QuitResponse {
        if self.may_leave(Exit::Quit) {
            QuitResponse::Quit
        } else {
            QuitResponse::Defer
        }
    }

    pub(crate) fn restart(&mut self, tx: &mut Tx) {
        if self.may_leave(Exit::Restart) {
            tx.relaunch();
        }
    }

    fn leave(&mut self, tx: &mut Tx) {
        let Some(action) = self.confirm_exit.take() else {
            return;
        };
        match action {
            Exit::Close => tx.close_window(),
            Exit::Quit => tx.quit(),
            Exit::Restart => tx.relaunch(),
            Exit::Discard => {
                if self.is_local() {
                    self.discard_local();
                    return;
                }
                if let Some(worker) = &self.worker {
                    if let Err(error) = worker.discard() {
                        self.save_failed(format!("Couldn’t discard local changes. {error}"));
                        return;
                    }
                    self.worker = Some(worker.fresh());
                    self.save_finished();
                    self.clear_session();
                    self.sync = Sync::Loading;
                    self.send(Job::Sync);
                    self.send(Job::People);
                }
            }
        }
    }
}

pub(crate) fn dialog(s: &App, look: &Look, layer: &mut Vec<El>) {
    let Some(action) = s.confirm_exit else { return };
    let label = match action {
        Exit::Close => "Close anyway",
        Exit::Quit => "Quit anyway",
        Exit::Restart => "Restart anyway",
        Exit::Discard => "Discard all",
    };
    let description = if action == Exit::Discard && s.is_local() {
        "Discard unsaved edits and reload the last local copy from this computer?"
    } else if action == Exit::Discard {
        "Discard all unsent changes in this workspace and reload from Notion? Changes that already reached Notion will stay there."
    } else {
        "Produktive couldn’t keep a local copy. Leaving now may lose changes. Keep working and retry to protect them."
    };
    let stay = nu::Button::new("Keep working")
        .variant(nu::ButtonVariant::Outline)
        .on_press(|s: &mut App| s.confirm_exit = None)
        .build(&look.t)
        .key("save-stay");
    let leave = nu::Button::new(label)
        .variant(nu::ButtonVariant::Destructive)
        .on_press_tx(App::leave)
        .build(&look.t)
        .key("save-leave");
    nu::Dialog::new("unsaved-changes")
        .title(if action == Exit::Discard {
            "Discard pending changes?"
        } else {
            "Local save failed"
        })
        .description(description)
        .open(true)
        .width(440.0)
        .on_close(|s: &mut App| s.confirm_exit = None)
        .action(stay)
        .action(leave)
        .build(&look.t, layer);
}
