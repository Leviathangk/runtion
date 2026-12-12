//! Sync is optional and cannot hold a SQLite commit or the quit path open.
use super::{
    App, Session, Tx,
    cloud::{Binding, Event, Exchange, Location, Provider, Request, Transfer},
    model, receive, wake,
};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

const INTERVAL: f64 = 30.;

pub(crate) struct Cloud {
    binding: Option<Binding>,
    selected: Option<PathBuf>,
    transfer: Option<Transfer>,
    incoming: Option<Exchange>,
    next: f64,
    pub error: Option<String>,
    checked: Option<u64>,
    pub(super) provider: Provider,
    pub(super) refresh: bool,
}

impl Cloud {
    pub(super) fn new(binding: Option<Binding>) -> Self {
        Self {
            binding,
            selected: None,
            transfer: None,
            incoming: None,
            next: 0.,
            error: None,
            checked: None,
            provider: Provider::Native,
            refresh: false,
        }
    }
    pub fn enabled(&self) -> bool {
        self.binding.is_some() || self.selected.is_some()
    }
    pub fn busy(&self) -> bool {
        self.transfer.is_some() || self.incoming.is_some() || self.selected.is_some()
    }
    pub fn status(&self) -> String {
        if self.error.is_some() {
            return "Sync needs attention".into();
        }
        if self.selected.is_some() {
            return "Connecting…".into();
        }
        if self.incoming.is_some() {
            return "Waiting for editing to finish".into();
        }
        let Some(binding) = &self.binding else {
            return "Off".into();
        };
        let folder = binding
            .folder
            .file_name()
            .unwrap_or_default()
            .to_string_lossy();
        match self.checked {
            Some(stamp) => {
                let ago = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs()
                    .saturating_sub(stamp);
                if ago < 60 {
                    format!("{folder} · Checked just now")
                } else {
                    format!("{folder} · Checked {} min ago", ago / 60)
                }
            }
            None => format!("{folder} · Waiting to sync"),
        }
    }
    pub fn changed(&mut self, now: f64) {
        self.next = self.next.min(now + 1.);
    }
    pub fn request(&mut self) {
        self.next = 0.;
    }
    fn failed(&mut self, s: &mut App, error: String) {
        self.selected = None;
        self.next = s.now + INTERVAL;
        if self.error.as_deref() != Some(&error) {
            s.say(format!("Couldn’t sync the local workspace. {error}"), s.now);
        }
        self.error = Some(error);
    }
}

impl Session {
    pub(super) fn poll_cloud(&mut self, s: &mut App, tx: &mut Tx) -> bool {
        if !self.cloud.enabled() || crate::rendering() {
            return false;
        }
        let mut changed = false;
        while let Some(result) = self
            .cloud
            .transfer
            .as_ref()
            .and_then(|task| receive(&task.result))
        {
            changed = true;
            match result {
                Ok(Event::Connected(binding)) => {
                    self.cloud.selected = None;
                    self.cloud.binding = Some(binding.clone());
                    self.batch.binding = Some(Some(binding));
                    self.commit();
                    continue;
                }
                Err(e) => self.cloud.failed(s, e),
                Ok(Event::Complete(exchange)) => self.cloud.incoming = Some(exchange),
            }
            self.cloud.transfer = None;
        }
        if !self.unsaved()
            && self.cloud.incoming.as_ref().is_some_and(|r| {
                r.pages.is_empty()
                    || (!s.editing_document()
                        && s.comment_edit.is_none()
                        && s.drag.is_none()
                        && s.card_drag.is_none())
            })
            && let Some(incoming) = self.cloud.incoming.take()
        {
            changed = true;
            if let Err(e) = self.accept_exchange(s, incoming) {
                self.cloud.failed(s, e);
            }
        }
        if self.cloud.enabled() && self.cloud.transfer.is_none() && self.cloud.incoming.is_none() {
            if self.cloud.next > s.now {
                tx.wake_at(self.cloud.next);
            } else if !self.unsaved() {
                let location = if let Some(folder) = self.cloud.selected.clone() {
                    Location::Select(folder)
                } else if let Some(link) = self.cloud.binding.clone() {
                    Location::Bound(link)
                } else {
                    return changed;
                };
                let request = Request {
                    location,
                    provider: self.cloud.provider,
                    database: self.store.path.clone(),
                    device: self.device.clone(),
                    pages: self.pages.clone(),
                };
                self.cloud.next = s.now + INTERVAL;
                match request.spawn(wake(s)) {
                    Ok(task) => self.cloud.transfer = Some(task),
                    Err(e) => self.cloud.failed(s, e),
                }
                changed = true;
            }
        }
        changed
    }

    fn accept_exchange(&mut self, s: &mut App, exchange: Exchange) -> Result<(), String> {
        // The user can keep typing while iCloud downloads. Compare against
        // the latest committed edits, including those made during transfer.
        let merged = model::merge(&self.pages, exchange.pages.into_values())?;
        if self.cloud.binding.as_ref() != Some(&exchange.binding) {
            self.batch.binding = Some(Some(exchange.binding.clone()));
        }
        self.cloud.binding = Some(exchange.binding);
        self.cloud.selected = None;
        self.cloud.checked = Some(
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs(),
        );
        self.cloud.error = None;
        if !merged.pages.is_empty() {
            let changed: std::collections::HashSet<_> = merged.pages.keys().cloned().collect();
            let removed = merged
                .pages
                .values()
                .filter(|r| r.page.is_none())
                .map(|r| r.id.clone())
                .collect();
            if s.current.as_ref().is_some_and(|id| changed.contains(id)) {
                s.history.clear();
                s.menu = None;
                s.confirm_prop = None;
                s.confirm_trash = None;
                s.remember_drafts();
                self.drafts_changed();
            }
            s.tabs.remove_pages(&removed);
            s.back.retain(|p| !removed.contains(p));
            s.forward.retain(|p| !removed.contains(p));
            if s.peek.as_ref().is_some_and(|id| removed.contains(id)) {
                s.peek = None;
            }
            self.pages.extend(merged.pages.clone());
            self.batch.pages.extend(merged.pages);
            self.batch.files.extend(exchange.files);
            self.cloud.refresh = true;
            if merged.conflicts + exchange.conflicts > 0 {
                s.info(
                    "Two devices edited the same page. Both versions are in your workspace.",
                    s.now,
                );
            }
        }
        self.commit();
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn test_folder_provider(&mut self) {
        self.cloud.provider = Provider::Fixture;
    }

    pub(super) fn choose_folder(&mut self, path: PathBuf) {
        self.cloud.selected = Some(path);
        self.cloud.error = None;
        self.cloud.request();
    }
}

impl App {
    pub(crate) fn toggle_drive(&mut self, tx: &mut Tx) {
        if crate::rendering() {
            return;
        }
        let Some(local) = &mut self.local else {
            return;
        };
        if local.cloud.enabled() {
            let provider = local.cloud.provider;
            local.cloud = Cloud::new(None);
            local.cloud.provider = provider;
            local.batch.binding = Some(None);
            local.commit();
            return;
        }
        let device = local.device.clone();
        let title = if cfg!(target_os = "macos") {
            "Choose a private folder in iCloud Drive"
        } else {
            "Choose a private sync folder"
        };
        tx.open_folder(
            rune::FileDialogOptions {
                title: title.into(),
                ..Default::default()
            },
            move |s: &mut App, answer, tx| {
                let Some(local) = s.local.as_mut().filter(|l| l.device == device) else {
                    return;
                };
                match answer {
                    Ok(Some(folder)) => local.choose_folder(folder),
                    Ok(None) => {}
                    Err(e) => s.say(format!("Couldn’t choose a sync folder. {e}"), tx.clock()),
                }
            },
        );
    }
}
