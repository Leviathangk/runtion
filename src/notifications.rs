//! Window-level Notra feedback. Normal background writes never create a toast.
use crate::{App, Update, icons, saves::Exit, view::Look};
use notra_ui::{self as nu, ToastKind};
use rune::{El, Tx};

pub(crate) type Stack = nu::ToastStack<Message>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Topic {
    Message,
    Save,
    Update,
    Trash,
}

pub(crate) struct Message {
    topic: Topic,
    kind: ToastKind,
    pub text: String,
}

impl App {
    fn notify(
        &mut self,
        topic: Topic,
        kind: ToastKind,
        text: String,
        now: f64,
        seconds: Option<f64>,
    ) {
        let stack = self.notice.get_or_insert_with(Stack::default);
        let key = match topic {
            Topic::Save => "save-status",
            Topic::Update => "update-status",
            Topic::Trash => "undo-trash",
            Topic::Message => "message",
        };
        let _ = stack.step(nu::ToastEvent::Shown {
            key: key.to_owned(),
            options: Message { topic, kind, text },
            secs: seconds,
            now,
        });
        // Keep a save failure actionable even when another event arrives.
        if stack.entries().len() > 3
            && let Some(id) = stack
                .entries()
                .iter()
                .find(|e| e.options.topic == Topic::Message)
                .map(|e| e.id)
        {
            let _ = stack.step(nu::ToastEvent::Dismissed { id: Some(id), now });
        }
    }

    fn dismiss(&mut self, topic: Topic) {
        let Some(stack) = self.notice.as_mut() else {
            return;
        };
        if let Some(id) = stack
            .entries()
            .iter()
            .find(|e| e.options.topic == topic)
            .map(|e| e.id)
        {
            let _ = stack.step(nu::ToastEvent::Dismissed {
                id: Some(id),
                now: self.now,
            });
        }
        if stack.entries().is_empty() {
            self.notice = None;
        }
    }

    pub(crate) fn say(&mut self, message: impl Into<String>, now: f64) {
        self.notify(
            Topic::Message,
            ToastKind::Error,
            message.into(),
            now,
            Some(6.),
        );
    }

    pub(crate) fn info(&mut self, message: impl Into<String>, now: f64) {
        self.notify(
            Topic::Message,
            ToastKind::Default,
            message.into(),
            now,
            Some(4.),
        );
    }

    pub(crate) fn show_save_error(&mut self, message: String) {
        self.notify(Topic::Save, ToastKind::Error, message, self.now, None);
    }

    pub(crate) fn clear_save_error(&mut self) {
        self.dismiss(Topic::Save);
    }

    pub(crate) fn show_trash(&mut self, title: &str, now: f64) {
        self.notify(
            Topic::Trash,
            ToastKind::Default,
            format!("Moved “{title}” to the trash"),
            now,
            Some(8.),
        );
    }

    pub(crate) fn hide_trash(&mut self) {
        self.dismiss(Topic::Trash);
    }

    pub(crate) fn update_toast(&mut self, now: f64) {
        let (kind, message, seconds) = match &self.update {
            Update::Idle => return,
            Update::Checking if self.automatic_check => return,
            Update::Checking => (
                ToastKind::Loading,
                "Checking for updates…".to_string(),
                None,
            ),
            Update::Installing(v) => (
                ToastKind::Loading,
                format!("Installing Produktive {v}…"),
                None,
            ),
            Update::Available(r) => (
                ToastKind::Info,
                format!("Produktive {} is available", r.version),
                Some(12.),
            ),
            Update::Ready(v) => (
                ToastKind::Success,
                format!("Produktive {v} is ready"),
                Some(12.),
            ),
            Update::Failed(e) => (ToastKind::Error, format!("Update failed. {e}"), Some(10.)),
            Update::UpToDate if self.automatic_check => return,
            Update::UpToDate => (
                ToastKind::Success,
                "Produktive is up to date".into(),
                Some(4.),
            ),
        };
        self.notify(Topic::Update, kind, message, now, seconds);
    }

    pub(crate) fn tick_notices(&mut self, now: f64, tx: &mut Tx) -> bool {
        let Some(stack) = &mut self.notice else {
            return false;
        };
        let changed = nu::toast_tick(stack, now, tx);
        if changed
            && !stack
                .entries()
                .iter()
                .any(|e| e.options.topic == Topic::Trash)
        {
            self.trashed = None;
        }
        if let Some(at) = stack.next_due() {
            tx.wake_at(at);
        }
        if stack.entries().is_empty() {
            self.notice = None;
        }
        changed
    }
}

pub(crate) fn draw(s: &App, look: &Look, layer: &mut Vec<El>) {
    let Some(stack) = &s.notice else { return };
    let mut region = nu::ToastRegion::new()
        .offset(18.)
        .on_hover_change(|s: &mut App, over, tx| {
            if let Some(stack) = &mut s.notice {
                nu::toast_hover(stack, over, tx);
            }
        });
    for entry in stack.entries() {
        let m = &entry.options;
        let topic = m.topic;
        let key = match (&s.update, topic) {
            (Update::Available(_), Topic::Update) => "update-install",
            (Update::Ready(_), Topic::Update) => "update-restart",
            (Update::Installing(_), Topic::Update) => "update-installing",
            _ => entry.key.as_str(),
        };
        let message = if m.text.chars().count() > 240 {
            format!("{}…", m.text.chars().take(239).collect::<String>())
        } else {
            m.text.clone()
        };
        let wide = matches!(topic, Topic::Save | Topic::Update);
        let mut toast = nu::Toast::new(key, message)
            .kind(m.kind)
            .width(if wide { 460. } else { 368. })
            .stacked_in(stack, entry.id);
        toast = match m.kind {
            ToastKind::Error | ToastKind::Warning => toast.icon(&icons::ALERT_TRIANGLE),
            ToastKind::Success => toast.icon(&icons::CHECK),
            ToastKind::Info => toast.icon(&icons::DOWNLOAD),
            ToastKind::Loading => toast.icon(&icons::LOADER),
            ToastKind::Default => toast,
        };
        if topic != Topic::Save {
            toast = toast.on_close(move |s: &mut App, _| {
                s.dismiss(topic);
                if topic == Topic::Trash {
                    s.trashed = None;
                }
            });
        }
        toast = match topic {
            Topic::Save => {
                let retry = if s.needs_reconnect() {
                    "Reconnect"
                } else {
                    "Retry"
                };
                toast
                    .cancel("Discard…", |s: &mut App, _| {
                        s.confirm_exit = Some(Exit::Discard)
                    })
                    .action(retry, |s: &mut App, tx| {
                        if s.needs_reconnect() {
                            s.open_connect(tx);
                        } else {
                            s.retry_save();
                        }
                    })
            }
            Topic::Update => match s.update {
                Update::Available(_) => {
                    toast.action("Install", |s: &mut App, _| s.install_update())
                }
                Update::Ready(_) => toast.action("Restart", App::restart),
                Update::Failed(_) => toast.action("Try again", |s: &mut App, tx| {
                    s.check_for_updates(tx.clock())
                }),
                _ => toast,
            },
            Topic::Trash => toast.action("Undo", |s: &mut App, _| s.undo_trash()),
            Topic::Message => toast,
        };
        region = region.toast(toast.build(&look.t));
    }
    layer.push(region.build(&look.t));
}
