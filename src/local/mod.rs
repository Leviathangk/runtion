//! A private, account-free workspace. Local documents never enter the Notion worker.
#[cfg(target_os = "macos")]
mod apple;
mod cloud;
mod model;
mod store;
mod sync;
#[cfg(test)]
mod tests;

use crate::{App, Body, Comments, Job, Parent, Sync, Tx, notion};
pub(crate) use model::{FILE_PREFIX, LINK_PREFIX, attachment_id, new_id};
use model::{Heads, Page, Revision, Threads};
use std::cell::Cell;
use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use store::{Answer, Batch, Contents, Store};

pub(crate) const ID: &str = "runtion:local";
const FLUSH: Duration = Duration::from_secs(5);

pub(crate) struct Opening(Answer<(Store, Contents)>);

struct Saving {
    batch: Arc<Batch>,
    response: Answer<()>,
}

struct FileRead {
    url: String,
    save_as: Option<PathBuf>,
    response: Answer<Arc<[u8]>>,
}

pub(crate) struct Session {
    store: Store,
    device: String,
    pages: Heads,
    dirty: bool,
    drafts_dirty: Cell<bool>,
    waiting: BTreeMap<String, crate::paste::UploadBytes>,
    batch: Batch,
    saving: Option<Saving>,
    reads: Vec<FileRead>,
    exports: Vec<Answer<()>>,
    pub(crate) cloud: sync::Cloud,
}

fn path() -> Result<PathBuf, String> {
    #[cfg(test)]
    return Ok(std::env::temp_dir()
        .join(format!("runtion-local-{}", crate::tests::run_id()))
        .join("workspace.sqlite3"));
    #[cfg(not(test))]
    rune::dirs::AppDirs::new(crate::PREFS_ID)
        .map(|d| d.data().join("Local").join("workspace.sqlite3"))
        .ok_or_else(|| "The application data folder is unavailable.".to_string())
}

fn wake(s: &App) -> rune::Waker {
    s.waker.clone().unwrap_or_else(|| Arc::new(|| {}))
}

fn receive<T>(rx: &Answer<T>) -> Option<Result<T, String>> {
    match rx.try_recv() {
        Ok(v) => Some(v),
        Err(mpsc::TryRecvError::Empty) => None,
        Err(mpsc::TryRecvError::Disconnected) => Some(Err("The workspace service stopped.".into())),
    }
}

impl Session {
    fn new(store: Store, state: Contents) -> (Self, crate::session::Drafts) {
        (
            Self {
                store,
                device: state.device,
                pages: state.pages,
                dirty: false,
                drafts_dirty: Cell::new(false),
                waiting: BTreeMap::new(),
                batch: Batch::default(),
                saving: None,
                reads: Vec::new(),
                exports: Vec::new(),
                cloud: sync::Cloud::new(state.binding),
            },
            state.drafts,
        )
    }

    pub(crate) fn unsaved(&self) -> bool {
        self.dirty
            || self.drafts_dirty.get()
            || !self.waiting.is_empty()
            || self.saving.is_some()
            || !self.batch.is_empty()
    }

    pub(crate) fn changed(&mut self, job: Job) {
        self.dirty |= job.is_write();
        if let Job::Upload { temp, bytes, .. } = job {
            self.waiting.insert(temp, bytes);
        }
    }

    pub(crate) fn add_media(&mut self, id: String, bytes: Arc<[u8]>) {
        self.batch.files.insert(id, bytes);
        self.dirty = true;
    }

    pub(crate) fn drafts_changed(&self) {
        self.drafts_dirty.set(true);
    }

    // Match the edited document with the last revision. Only changed pages
    // enter SQLite, even when an action updates a page, parent and rows.
    fn stage(&mut self, s: &App) {
        if self.drafts_dirty.replace(false) {
            self.batch.drafts = Some(s.drafts.clone());
        }
        if !self.dirty || !s.reading_files.is_empty() {
            return;
        }
        self.dirty = false;
        for (id, bytes) in std::mem::take(&mut self.waiting) {
            if let Some(Ok(bytes)) = bytes.get() {
                self.batch.files.insert(id, bytes.clone());
            }
        }
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_micros() as i64;
        let mut changes = Heads::new();
        let mut visible = HashSet::new();
        for item in &s.items {
            let id = &item.id;
            visible.insert(id);
            let Some(doc) = s.docs.get(id) else { continue };
            let mut threads = Threads::new();
            if !s.comments.is_empty() {
                let mut collect = |key: &str| {
                    if let Some(Comments::Ready(comments)) = s.comments.get(key)
                        && !comments.is_empty()
                    {
                        threads.insert(key.into(), comments.clone());
                    }
                };
                collect(id);
                if let Body::Page { blocks, .. } = &doc.body {
                    model::visit(blocks, &mut |b| collect(&b.id));
                }
            }
            let old = self.pages.get(id).map(Arc::as_ref);
            let previous = old.and_then(|r| r.page.as_ref());
            let stored_url = previous.map_or(&doc.url, |p| &p.doc.url);
            let normalized;
            let source = if let Body::Database {
                columns,
                views,
                source,
                inline,
                ..
            } = &doc.body
            {
                // Rows are independent pages. Switching a view is a local UI
                // choice and must not create a conflict on the database.
                normalized = crate::Doc {
                    id: id.clone(),
                    title: doc.title.clone(),
                    icon: doc.icon.clone(),
                    url: stored_url.clone(),
                    cover: doc.cover.clone(),
                    title_prop: doc.title_prop.clone(),
                    schema: Vec::new(),
                    row_source: None,
                    edited: String::new(),
                    body: Body::Database {
                        columns: columns.clone(),
                        views: views.clone(),
                        source: source.clone(),
                        inline: *inline,
                        rows: Vec::new(),
                        next_cursor: None,
                        result_view: None,
                    },
                };
                &normalized
            } else if doc.url != *stored_url {
                normalized = crate::Doc {
                    url: stored_url.clone(),
                    ..doc.clone()
                };
                &normalized
            } else {
                doc
            };
            if previous.is_some_and(|p| {
                p.parent == item.parent && p.doc == *source && p.threads == threads
            }) {
                continue;
            }
            let page = Page {
                parent: item.parent.clone(),
                doc: source.clone(),
                threads,
            };
            changes.insert(
                id.clone(),
                Arc::new(Revision::edit(old, &self.device, id, Some(page), now)),
            );
        }
        for (id, old) in &self.pages {
            if old.page.is_some() && !visible.contains(id) {
                changes.insert(
                    id.clone(),
                    Arc::new(Revision::edit(Some(old), &self.device, id, None, now)),
                );
            }
        }
        self.pages.extend(changes.clone());
        self.batch.pages.extend(changes);
    }

    fn commit(&mut self) {
        if self.batch.is_empty() || self.saving.is_some() {
            return;
        }
        let batch = Arc::new(std::mem::take(&mut self.batch));
        self.saving = Some(Saving {
            response: self.store.save(batch.clone()),
            batch,
        });
    }

    fn acknowledge(&mut self, s: &mut App) -> bool {
        let Some(result) = self.saving.as_ref().and_then(|v| receive(&v.response)) else {
            return false;
        };
        let saved = self.saving.take().expect("pending local save").batch;
        if let Err(e) = result {
            // Keep the entire transaction for Retry, including attachment bytes.
            let mut pending = Arc::unwrap_or_clone(saved);
            pending.pages.append(&mut self.batch.pages);
            pending.files.append(&mut self.batch.files);
            if self.batch.drafts.is_some() {
                pending.drafts = self.batch.drafts.take();
            }
            if self.batch.binding.is_some() {
                pending.binding = self.batch.binding.take();
            }
            self.batch = pending;
            s.save_failed(format!("Couldn’t save the local workspace. {e}"));
        } else {
            if !saved.pages.is_empty() {
                self.cloud.changed(s.now);
            }
            if s.save_problem.is_some() && !self.unsaved() {
                s.save_finished();
            }
        }
        true
    }

    fn load(&mut self, url: &str, save_as: Option<PathBuf>) {
        if let Some(id) = attachment_id(url).filter(|id| model::valid_id(id)) {
            self.reads.push(FileRead {
                url: url.into(),
                save_as,
                response: self.store.file(id.into()),
            });
        }
    }

    fn finish_reads(&mut self, s: &mut App) -> bool {
        let mut changed = false;
        self.exports.retain(|reply| {
            let Some(answer) = receive(reply) else {
                return true;
            };
            changed = true;
            if let Err(e) = answer {
                s.say(format!("Couldn’t save this file. {e}"), s.now);
            }
            false
        });
        for read in std::mem::take(&mut self.reads) {
            let Some(result) = receive(&read.response) else {
                self.reads.push(read);
                continue;
            };
            changed = true;
            if let Some(path) = read.save_as {
                let (reply, rx) = mpsc::channel();
                let notify = wake(s);
                let db = self.store.path.clone();
                match std::thread::Builder::new()
                    .name("runtion-export".into())
                    .spawn(move || {
                        let answer =
                            result.and_then(|data| store::export(&db, &path, data.as_ref()));
                        let _ = reply.send(answer);
                        notify();
                    }) {
                    Ok(_) => self.exports.push(rx),
                    Err(e) => s.say(format!("Couldn’t save this file. {e}"), s.now),
                }
            } else if let Some(cache) = &s.image_cache {
                s.images
                    .insert(read.url, result.map(|data| cache.load(data)));
            }
        }
        changed
    }

    pub(crate) fn image(&mut self, url: &str) {
        self.load(url, None);
    }
}

impl App {
    pub(crate) fn show_database(&mut self, tx: &mut Tx) {
        if let Some(local) = &self.local
            && !crate::rendering()
            && let Err(e) = tx.reveal_path(&local.store.path)
        {
            self.say(format!("Couldn’t show the local database. {e}"), tx.clock());
        }
    }

    pub(crate) fn is_local(&self) -> bool {
        self.local.is_some()
    }

    pub(crate) fn open_local(&mut self) {
        #[cfg(any(test, debug_assertions, feature = "tooling"))]
        if crate::rendering() {
            self.preview_local();
            return;
        }
        match path() {
            Ok(path) => self.open_local_at(path),
            Err(error) => self.say(error, self.now),
        }
    }

    #[cfg(any(test, debug_assertions, feature = "tooling"))]
    pub(crate) fn preview_local(&mut self) {
        let (db, state) = Store::open(PathBuf::from(":memory:"), wake(self))
            .expect("start local fixture")
            .recv_timeout(FLUSH)
            .expect("local fixture ready")
            .expect("open local fixture");
        self.activate_local(db, state);
    }

    pub(crate) fn open_local_at(&mut self, path: PathBuf) {
        self.menu = None;
        if self.is_local()
            || self.opening_local.is_some()
            || self.connect.as_ref().is_some_and(|c| c.checking)
        {
            return;
        }
        if !self.can_change_workspace(self.now) {
            return;
        }
        match Store::open(path, wake(self)) {
            Ok(ready) => self.opening_local = Some(Opening(ready)),
            Err(e) => self.say(format!("Couldn’t open the local workspace. {e}"), self.now),
        }
    }

    fn activate_local(&mut self, db: Store, contents: Contents) {
        self.worker = None;
        self.token_source = None;
        self.legacy_token = None;
        self.sync = Sync::Ready;
        self.clear_session();
        self.set_workspace(Some(ID.to_owned()));
        self.first_name = Some("You".into());
        let (session, drafts) = Session::new(db, contents);
        self.drafts = drafts;
        self.local = Some(session);
        self.restore_local_pages();
    }

    fn restore_local_pages(&mut self) {
        let Some(session) = self.local.as_ref() else {
            return;
        };
        let mut revisions: Vec<_> = session.pages.values().collect();
        revisions.sort_by_key(|r| (r.created, &r.id));
        self.items.clear();
        self.docs.clear();
        self.comments.clear();
        for r in revisions {
            let Some(p) = &r.page else {
                continue;
            };
            let item = p.item();
            let mut doc = p.doc.clone();
            doc.url.clone_from(&item.url);
            self.items.push(item);
            self.docs.insert(doc.id.clone(), doc);
            for (id, comments) in &p.threads {
                self.comments
                    .insert(id.clone(), Comments::Ready(comments.clone()));
            }
        }
        // A parent was removed on another device, or two concurrent moves
        // formed a cycle. Keep the affected notes reachable at the top level.
        let parents: std::collections::HashMap<_, _> = self
            .items
            .iter()
            .map(|i| (i.id.clone(), i.parent.clone()))
            .collect();
        for item in &mut self.items {
            let mut seen = HashSet::new();
            let mut parent = &item.parent;
            while let Parent::Page(id) | Parent::Database(id) = parent {
                if !seen.insert(id) || !parents.contains_key(id) {
                    item.parent = Parent::Workspace;
                    break;
                }
                parent = &parents[id];
            }
        }
        model::rebuild_rows(&self.items, &mut self.docs);
        let databases: Vec<_> = self
            .items
            .iter()
            .filter(|i| i.kind == crate::Kind::Database)
            .map(|i| i.id.clone())
            .collect();
        for id in databases {
            self.reconcile_rows(&id);
        }
        self.open_first();
        if let Some(id) = self.current.clone() {
            self.want_images(&id);
        }
    }

    pub(crate) fn close_local(&mut self, now: f64) {
        self.menu = None;
        if !self.is_local() || !self.can_change_workspace(now) {
            return;
        }
        self.local = None;
        self.set_workspace(None);
        self.sync = Sync::SignedOut;
        self.clear_session();
    }

    pub(crate) fn poll_local(&mut self, tx: &mut Tx) -> bool {
        let mut changed = false;
        if let Some(result) = self.opening_local.as_ref().and_then(|o| receive(&o.0)) {
            self.opening_local = None;
            changed = true;
            match result {
                Ok((db, state)) if self.can_change_workspace(self.now) => {
                    self.activate_local(db, state)
                }
                Ok(_) => {}
                Err(e) => self.say(format!("Couldn’t open the local workspace. {e}"), self.now),
            }
        }
        let Some(mut session) = self.local.take() else {
            return changed;
        };
        changed |= session.finish_reads(self);
        changed |= session.acknowledge(self);
        if self.save_problem.is_none() {
            if session.saving.is_none() {
                session.stage(self);
                session.commit();
            }
            changed |= session.poll_cloud(self, tx);
        }
        self.local = Some(session);
        if self
            .local
            .as_mut()
            .is_some_and(|l| std::mem::take(&mut l.cloud.refresh))
        {
            self.restore_local_pages();
        }
        changed
    }

    // Only the local SQLite transaction and outstanding file reads are
    // barriers. The next launch can resume a disconnected Drive session.
    pub(crate) fn flush_local(&mut self) -> bool {
        let deadline = Instant::now() + FLUSH;
        while !self.reading_files.is_empty() && Instant::now() < deadline {
            self.finish_file_reads(self.now);
            if !self.reading_files.is_empty() {
                std::thread::sleep(Duration::from_millis(3));
            }
        }
        let Some(mut local) = self.local.take() else {
            return true;
        };
        local.dirty = true;
        loop {
            local.acknowledge(self);
            if self.save_problem.is_some() {
                break;
            }
            if local.saving.is_none() {
                local.stage(self);
                local.commit();
            }
            if !local.unsaved() {
                break;
            }
            if Instant::now() >= deadline {
                self.save_failed(
                    "The local workspace hasn’t finished writing to disk. Retry before leaving."
                        .into(),
                );
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        let ok = self.save_problem.is_none() && !local.unsaved();
        self.local = Some(local);
        ok
    }

    pub(crate) fn discard_local(&mut self) {
        let Some(local) = self.local.as_ref() else {
            return;
        };
        if local.saving.is_some() {
            self.say("The database is still busy. Try again shortly.", self.now);
            return;
        }
        match local.store.reload().recv_timeout(FLUSH) {
            Ok(Ok(contents)) => {
                let Some(old) = self.local.take() else {
                    return;
                };
                self.activate_local(old.store, contents);
            }
            _ => self.say(
                "Couldn’t reload the local database. Your edits are still here.",
                self.now,
            ),
        }
    }

    pub(crate) fn save_attachment(&mut self, url: &str, name: &str, tx: &mut Tx) {
        if !self.is_local() {
            return;
        }
        let id = url.to_owned();
        let filename = std::path::Path::new(name)
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .filter(|n| !n.is_empty())
            .unwrap_or("Attachment".into());
        tx.save_file(
            rune::FileDialogOptions {
                title: "Save attachment".into(),
                file_name: Some(filename),
                ..Default::default()
            },
            move |s: &mut App, result, tx| match result {
                Ok(Some(dest)) => {
                    if let Some(local) = &mut s.local {
                        local.load(&id, Some(dest));
                    }
                }
                Err(e) => s.say(format!("Couldn’t choose a destination. {e}"), tx.clock()),
                _ => {}
            },
        );
    }
}

impl App {
    pub(crate) fn new_local_page(&mut self, tx: &mut Tx) {
        if self.is_local() {
            self.new_page_in(Parent::Workspace, tx);
        }
    }

    pub(crate) fn new_local_database(&mut self, tx: &mut Tx) {
        if !self.is_local() || self.workspace_read_only() {
            return;
        }
        self.flush_document_inputs();
        let id = self.create_local_database();
        self.navigate(&id, true);
        self.start_title_edit(tx);
    }

    pub(crate) fn create_local_database(&mut self) -> String {
        let id = self.create_page(Parent::Workspace);
        if let Some(item) = self.items.iter_mut().find(|i| i.id == id) {
            item.kind = crate::Kind::Database;
        }
        if let Some(db) = self.docs.get_mut(&id) {
            db.title_prop = "Name".into();
            db.body = database(&id);
        }
        id
    }
}

fn database(id: &str) -> Body {
    use notion::{Column, Tint, View};
    let column = |name: &str, kind: &str| Column {
        id: new_id(),
        name: name.into(),
        kind: kind.into(),
        options: Vec::new(),
    };
    let mut status = column("Status", "select");
    status.options = vec![
        ("To do".into(), Some(Tint::Gray)),
        ("In progress".into(), Some(Tint::Blue)),
        ("Done".into(), Some(Tint::Green)),
    ];
    let date = column("Due date", "date");
    let views = [
        ("Table", "table"),
        ("Board", "board"),
        ("Calendar", "calendar"),
        ("Gallery", "gallery"),
        ("List", "list"),
    ]
    .into_iter()
    .map(|(name, layout)| View {
        id: new_id(),
        source: Some(id.to_owned()),
        name: name.into(),
        layout: layout.into(),
        filter: None,
        sorts: None,
        group: (layout == "board").then(|| status.id.clone()),
        date: (layout == "calendar").then(|| date.id.clone()),
        shown: vec![],
        hidden: vec![],
    })
    .collect();
    Body::Database {
        columns: vec![column("Name", "title"), status, date],
        rows: vec![],
        views,
        source: id.to_owned(),
        next_cursor: None,
        result_view: None,
        inline: false,
    }
}
