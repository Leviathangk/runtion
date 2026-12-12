//! Drafts belong to the page or thread that owns them. Keep those identities
//! intact across navigation and the local-to-Notion ID handoff.

use std::collections::HashMap;

use rune::TextEdit;
use serde::{Deserialize, Serialize};

use crate::{App, Block, BlockKind, Body, Comments, MenuAt, Parent, notion};

#[derive(Default, Clone, Serialize, Deserialize)]
pub(crate) struct Drafts {
    lines: HashMap<String, (String, Option<String>)>,
    comments: HashMap<String, String>,
    #[serde(default)]
    edits: HashMap<String, (String, notion::Text)>,
}

impl Drafts {
    /// Temporary IDs are reused on launch. Persist only drafts that can be
    /// matched to a real page or thread again.
    fn persistable(&self) -> Self {
        let mut saved = self.clone();
        saved.lines.retain(|page, (_, after)| {
            if after.as_ref().is_some_and(|id| id.starts_with("local-")) {
                *after = None;
            }
            !page.starts_with("local-")
        });
        saved.comments.retain(|id, _| !id.starts_with("local-"));
        saved.edits.retain(|thread, (comment, _)| {
            !thread.starts_with("local-") && !comment.starts_with("local-")
        });
        saved
    }
}

fn remap<T>(map: &mut HashMap<String, T>, old: &str, new: &str) {
    if let Some(value) = map.remove(old) {
        map.insert(new.to_owned(), value);
    }
}

pub(crate) fn replace_id(id: &mut String, old: &str, new: &str) {
    if id == old {
        new.clone_into(id);
    }
}

fn draft_edit(text: &str) -> TextEdit {
    let mut field = TextEdit::new(text);
    field.set_caret(text.len());
    field
}

impl App {
    /// On token rotation, newer drafts for this exact workspace take
    /// precedence over earlier copies under the replacement credential.
    pub(crate) fn load_drafts(&mut self, mut saved: Drafts) {
        let current = std::mem::take(&mut self.drafts);
        let migrated =
            !current.lines.is_empty() || !current.comments.is_empty() || !current.edits.is_empty();
        saved.lines.extend(current.lines);
        saved.comments.extend(current.comments);
        saved.edits.extend(current.edits);
        self.drafts = saved;
        if migrated {
            self.save_drafts();
        }
    }

    pub(crate) fn remember_drafts(&mut self) {
        if let Some(id) = self.current.clone() {
            if self.draft.text.is_empty() {
                self.drafts.lines.remove(&id);
            } else {
                self.keep_page(&id);
                self.drafts
                    .lines
                    .insert(id, (self.draft.text.clone(), self.draft_after.clone()));
            }
        }
        self.remember_comment();
    }

    pub(crate) fn has_draft(&self, page: &str) -> bool {
        self.drafts.lines.contains_key(page)
            || self.drafts.comments.contains_key(page)
            || self.drafts.edits.contains_key(page)
    }

    pub(crate) fn restore_drafts(&mut self, page: &str) {
        let (text, after) = self.drafts.lines.get(page).cloned().unwrap_or_default();
        self.draft = draft_edit(&text);
        self.draft_after = after;
        self.restore_comment();
    }

    pub(crate) fn remember_comment(&mut self) {
        let Some(id) = self.thread() else { return };
        if let Some((comment, edit)) = &self.comment_edit {
            self.drafts.edits.insert(
                id.clone(),
                (comment.clone(), crate::editor::from_edit(edit)),
            );
        } else {
            self.drafts.edits.remove(&id);
        }
        if self.comment_draft.text.is_empty() {
            self.drafts.comments.remove(&id);
        } else {
            self.keep_page(&id);
            self.drafts
                .comments
                .insert(id, self.comment_draft.text.clone());
        }
    }

    pub(crate) fn restore_comment(&mut self) {
        let thread = self.thread();
        self.comment_edit = thread
            .as_ref()
            .and_then(|id| self.drafts.edits.get(id))
            .map(|(comment, text)| {
                (
                    comment.clone(),
                    crate::editor::to_edit(text, self.dark.get()),
                )
            });
        let text = thread.and_then(|id| self.drafts.comments.get(&id));
        self.comment_draft = draft_edit(text.map_or("", String::as_str));
    }

    pub(crate) fn merge_comments(&mut self, id: String, mut incoming: Vec<notion::Comment>) {
        if let Some(Comments::Ready(old)) = self.comments.remove(&id) {
            incoming.extend(old.into_iter().filter(|c| c.id.starts_with("local-")));
        }
        self.comments.insert(id, Comments::Ready(incoming));
    }

    pub(crate) fn complete_comment(
        &mut self,
        page: String,
        temp: String,
        result: Result<notion::Comment, String>,
        now: f64,
    ) {
        let mut list = match self.comments.remove(&page) {
            Some(Comments::Ready(comments)) => comments,
            _ => Vec::new(),
        };
        let pending = list
            .iter()
            .position(|c| c.id == temp)
            .map(|i| (i, list.remove(i)));
        match result {
            Ok(mut c) => {
                if let Some((id, _)) = self.comment_edit.as_mut() {
                    replace_id(id, &temp, &c.id);
                }
                if let Some((id, _)) = self.drafts.edits.get_mut(&page) {
                    replace_id(id, &temp, &c.id);
                    self.save_drafts();
                }
                // A later edit or delete is already queued. Only merge server
                // metadata into the optimistic copy if it still exists.
                if let Some((index, local)) = pending {
                    c.text = local.text;
                    list.retain(|v| v.id != c.id);
                    list.insert(index.min(list.len()), c);
                }
            }
            Err(error) => {
                if let Some((_, comment)) = pending {
                    if self.thread().as_ref() == Some(&page) {
                        self.remember_comment();
                    }
                    let mut text = comment.text.to_plain();
                    if self
                        .drafts
                        .edits
                        .get(&page)
                        .is_some_and(|(id, _)| id == &temp)
                        && let Some((_, edited)) = self.drafts.edits.remove(&page)
                    {
                        text = edited.to_plain();
                        if self.thread().as_ref() == Some(&page) {
                            self.comment_edit = None;
                        }
                    }
                    // Do not overwrite text entered after Submit.
                    let draft = self.drafts.comments.entry(page.clone()).or_default();
                    if !draft.is_empty() {
                        draft.insert(0, '\n');
                    }
                    draft.insert_str(0, &text);
                    if self.thread().as_ref() == Some(&page) {
                        self.comment_draft = draft_edit(&self.drafts.comments[&page]);
                    }
                    self.save_drafts();
                }
                self.say(
                    format!("Couldn't post comment. Kept as a draft. {error}"),
                    now,
                );
            }
        }
        self.comments.insert(page, Comments::Ready(list));
    }

    fn migrate_thread(&mut self, old: &str, new: &str) {
        remap(&mut self.drafts.comments, old, new);
        remap(&mut self.drafts.edits, old, new);
        remap(&mut self.comments, old, new);
        if let Some(id) = &mut self.comment_on {
            replace_id(id, old, new);
        }
    }

    /// The initial response describes the block at insert time. Preserve newer local
    /// content (including code, checkbox state, tables, language and descendants).
    pub(crate) fn placed(&mut self, page: &str, temp: &str, block: Block) {
        let real = &block.id;
        self.history.placed(temp, real);
        if let Some(b) = self
            .docs
            .get_mut(page)
            .and_then(notion::Doc::blocks_mut)
            .and_then(|blocks| notion::find_block_mut(blocks, temp))
        {
            b.id.clone_from(real);
            if let (BlockKind::Image { url: local, .. }, BlockKind::Image { url, .. }) =
                (&b.kind, &block.kind)
                && local.starts_with("local:")
                && let Some(preview) = self.images.remove(local)
            {
                self.images.insert(url.clone(), preview);
            }
            if matches!(b.kind, BlockKind::Image { .. } | BlockKind::Link { .. }) {
                b.kind = block.kind;
            }
        }
        let had_draft = self.has_draft(temp);
        self.migrate_thread(temp, real);
        let swap = |id: &mut String| replace_id(id, temp, real);
        for id in [
            self.editing.as_mut().map(|e| &mut e.block),
            self.code_edit.as_mut().map(|e| &mut e.block),
            self.cell_edit.as_mut().map(|e| &mut e.row),
            self.draft_after.as_mut(),
            self.hover_block.as_mut(),
            self.copied.as_mut(),
            self.drag.as_mut().map(|d| &mut d.id),
            self.slash_closed.as_mut().map(|v| &mut v.0),
            self.mention_closed.as_mut().map(|v| &mut v.0),
        ]
        .into_iter()
        .flatten()
        {
            swap(id);
        }
        let anchor = self
            .drafts
            .lines
            .get_mut(page)
            .and_then(|(_, after)| after.as_mut());
        let moved = anchor.is_some_and(|id| {
            if id != temp {
                return false;
            }
            swap(id);
            true
        });
        if moved || had_draft {
            self.save_drafts();
        }
        if let Some((id, _)) = self.drag.as_mut().and_then(|d| d.over.as_mut()) {
            swap(id);
        }
        if let Some(MenuAt::Handle(id) | MenuAt::Block(id, _) | MenuAt::CodeLang(id)) =
            &mut self.menu
        {
            swap(id);
        }
        if self.open_toggles.remove(temp) {
            self.open_toggles.insert(real.clone());
        }
    }

    pub(crate) fn replace_temp(&mut self, temp: &str, real: &str) {
        let swap = |s: &mut String| replace_id(s, temp, real);
        self.tabs.replace_id(temp, real);
        self.history.page_assigned(temp, real);
        self.pending_cache.assigned(temp, real);
        for id in [
            self.current.as_mut(),
            self.peek.as_mut(),
            self.confirm_trash.as_mut(),
            self.prop_edit.as_mut().and_then(|e| e.page.as_mut()),
            self.palette.as_mut().and_then(|p| p.moving.as_mut()),
            self.card_drag.as_mut().map(|d| &mut d.row),
            self.trashed.as_mut().map(|t| &mut t.id),
        ]
        .into_iter()
        .flatten()
        {
            swap(id);
        }
        if let Some(MenuAt::Nav(id, _) | MenuAt::Cell(id, _)) = &mut self.menu {
            swap(id);
        }
        self.back
            .iter_mut()
            .chain(&mut self.forward)
            .chain(&mut self.recent)
            .chain(&mut self.favorites)
            .for_each(swap);
        if self.expanded.remove(temp) {
            self.expanded.insert(real.to_owned());
        }
        self.migrate_thread(temp, real);
        remap(&mut self.drafts.lines, temp, real);
        if self.has_draft(real) {
            self.save_drafts();
        }
        remap(&mut self.page_looks, temp, real);
        for item in self
            .items
            .iter_mut()
            .chain(self.trashed.iter_mut().flat_map(|t| &mut t.items))
        {
            swap(&mut item.id);
            if let Parent::Page(p) | Parent::Database(p) = &mut item.parent {
                swap(p);
            }
        }
        if let Some(trash) = &mut self.trashed {
            for entry in &mut trash.detached {
                match entry {
                    crate::Detached::Row { db, row, .. } => {
                        swap(db);
                        swap(&mut row.id);
                    }
                    crate::Detached::Link {
                        page,
                        parent,
                        block,
                        ..
                    } => {
                        swap(page);
                        if let Some(id) = parent {
                            swap(id);
                        }
                        swap(&mut block.id);
                    }
                }
            }
        }
        if let Some(mut d) = self.docs.remove(temp) {
            d.id = real.to_owned();
            // The first refresh must run even before we've seen a server timestamp.
            d.edited = "unversioned".to_owned();
            self.docs.insert(real.to_owned(), d);
        }
        for doc in self.docs.values_mut() {
            if let Body::Database { rows, .. } = &mut doc.body {
                rows.iter_mut().for_each(|r| swap(&mut r.id));
            }
        }
        let _ = self.prefs.set("favorites", &self.favorites);
        let _ = self.prefs.set("recent", &self.recent);
        let _ = self.prefs.set("page_looks", &self.page_looks);
        self.save_tabs();
    }
}

/// Documents waiting for the ordered writer to acknowledge the local change.
/// Failed writes must never replace a good offline copy.
#[derive(Clone, Default, Serialize, Deserialize)]
pub(crate) struct PendingCache {
    changed: std::collections::HashSet<String>,
    removed: std::collections::HashSet<String>,
    workspace: bool,
}

impl PendingCache {
    pub fn workspace_pending(&self) -> bool {
        self.workspace
    }

    pub fn workspace_changed(&mut self) {
        self.workspace = true;
    }

    fn touch_parents(&mut self, trash: &crate::Trashed) {
        self.changed
            .extend(trash.detached.iter().map(|entry| match entry {
                crate::Detached::Row { db, .. } => db.clone(),
                crate::Detached::Link { page, .. } => page.clone(),
            }));
    }

    pub fn restore(&mut self, trash: &crate::Trashed) {
        self.touch_parents(trash);
        for item in &trash.items {
            self.removed.remove(&item.id);
            self.changed.insert(item.id.clone());
        }
    }

    pub fn assigned(&mut self, temp: &str, real: &str) {
        if self.changed.remove(temp) {
            self.changed.insert(real.to_owned());
        }
        if self.removed.remove(temp) {
            self.removed.insert(real.to_owned());
        }
    }
}

impl App {
    pub(crate) fn track_write(&mut self, job: &crate::Job) {
        use crate::Job;
        let mut touch = self.current.clone();
        let mut related = None;
        match job {
            Job::Trash { id, .. } => {
                self.pending_cache.removed.insert(id.clone());
                if let Some(trash) = self.trashed.as_ref().filter(|t| t.id == *id) {
                    self.pending_cache.touch_parents(trash);
                    self.pending_cache
                        .removed
                        .extend(trash.items.iter().map(|i| i.id.clone()));
                }
                self.pending_cache.workspace_changed();
            }
            Job::Restore { id, .. } => {
                self.pending_cache.removed.remove(id);
                self.pending_cache.workspace_changed();
                touch = Some(id.clone());
            }
            Job::SetProp { page, .. } => {
                related = self.database_of(page).map(|d| d.id.clone());
                touch = Some(page.clone());
            }
            Job::Rename { id, .. } | Job::SetIcon { id, .. } | Job::MovePage { id, .. } => {
                related = self.database_of(id).map(|d| d.id.clone());
                touch = Some(id.clone());
                self.pending_cache.workspace_changed();
            }
            Job::SetCover { id, .. } | Job::RemoveCover { id, .. } => touch = Some(id.clone()),
            Job::CreatePage { temp, parent, .. } => {
                touch = Some(temp.clone());
                if let Parent::Database(db) = parent {
                    related = Some(db.clone());
                }
                self.pending_cache.workspace_changed();
            }
            Job::Append { page, .. } | Job::Replace { page, .. } | Job::Upload { page, .. } => {
                touch = Some(page.clone())
            }
            Job::Schema { db, .. } => {
                touch = Some(db.clone());
                self.pending_cache.changed.extend(
                    self.items
                        .iter()
                        .filter(|i| {
                            matches!(&i.parent,Parent::Database(owner) if owner==db)
                                && self.docs.contains_key(&i.id)
                        })
                        .map(|i| i.id.clone()),
                );
            }
            _ => {}
        }
        self.pending_cache.changed.extend(touch);
        self.pending_cache.changed.extend(related);
    }

    pub(crate) fn cache_doc(&self, id: &str) {
        if !id.starts_with("local-")
            && !self.pending_cache.changed.contains(id)
            && !self.pending_cache.removed.contains(id)
            && let Some(cache) = self.worker.as_ref().and_then(crate::Worker::cache)
            && let Some(doc) = self.docs.get(id)
        {
            cache.save(crate::cache::Save::Document(Box::new(doc.clone())));
        }
    }

    pub(crate) fn cache_workspace(&self) {
        if !self.pending_cache.workspace
            && let Some(cache) = self.worker.as_ref().and_then(crate::Worker::cache)
        {
            cache.save(crate::cache::Save::Workspace(
                self.items.clone(),
                self.first_name.clone(),
            ));
        }
    }

    pub(crate) fn cache_accepted_writes(&mut self) {
        let pending = std::mem::take(&mut self.pending_cache);
        if let Some(cache) = self.worker.as_ref().and_then(crate::Worker::cache) {
            for id in pending.changed.difference(&pending.removed) {
                self.cache_doc(id);
            }
            for id in pending.removed {
                cache.save(crate::cache::Save::Remove(id));
            }
            if pending.workspace {
                self.cache_workspace();
            }
        }
    }

    pub(crate) fn save_drafts(&self) {
        if let Some(local) = &self.local {
            local.drafts_changed();
        }
        if let Some(cache) = self.worker.as_ref().and_then(crate::Worker::cache) {
            cache.save(crate::cache::Save::Drafts(self.drafts.persistable()));
        }
    }

    pub(crate) fn flush_cache(&self) {
        if let Some(cache) = self.worker.as_ref().and_then(crate::Worker::cache) {
            cache.flush();
        }
    }

    /// Keep a present, newer document when an edit raced a refresh. Reads for a
    /// new document still need a result. Discarding them would strand a spinner.
    pub(crate) fn stale_read(&mut self, event: crate::Done, now: f64) {
        use crate::{Done, Load, Sync};
        match event {
            Done::Opened { seq, doc } if self.docs.contains_key(&doc.id) => {
                if seq == self.seq {
                    self.load = Load::Idle;
                }
                self.next_refresh = now + 1.0;
            }
            Done::Synced { .. } if !self.items.is_empty() || self.pending_cache.workspace => {
                self.quiet_sync = false;
                if !self.needs_reconnect() {
                    self.sync = Sync::Ready;
                }
                self.next_sync = now + 1.0;
            }
            Done::ViewRows { db, view, .. } | Done::ViewLoaded { db, view, .. } => {
                if self.selected_view(&db, &view) {
                    if self.worker.as_ref().is_some_and(crate::Worker::idle) {
                        self.query_view();
                    } else {
                        self.apply(
                            Done::ViewRows {
                                db,
                                view,
                                rows: Err("Save changes before switching views.".into()),
                            },
                            now,
                        );
                    }
                }
            }
            Done::BlockComments(_) => {}
            Done::Comments { page, .. }
                if matches!(self.comments.get(&page), Some(Comments::Ready(_))) => {}
            Done::Inline { ref doc } if self.docs.contains_key(&doc.id) => {}
            Done::Children { ref block, .. }
                if self.block(block).is_some_and(|b| !b.children.is_empty()) =>
            {
                self.loading_toggles.remove(block);
                self.next_refresh = now + 1.0;
            }
            other => self.apply(other, now),
        }
    }
}

/// A closing window's optimistic view. Saved separately from the last
/// server-confirmed copy, so Discard can still roll back local changes.
#[derive(Serialize, Deserialize)]
pub(crate) struct Recovery {
    items: Vec<crate::Item>,
    docs: HashMap<String, notion::Doc>,
    comments: HashMap<String, Vec<notion::Comment>>,
    drafts: Drafts,
    pending: PendingCache,
    current: Option<String>,
    tabs: crate::tabs::Tabs,
    temp: u64,
    first_name: Option<String>,
    expanded: std::collections::HashSet<String>,
    open_toggles: std::collections::HashSet<String>,
    favorites: Vec<String>,
    recent: Vec<String>,
    page_looks: HashMap<String, crate::style::PageLook>,
}

impl App {
    pub(crate) fn recovery(&self) -> Recovery {
        let docs = self
            .docs
            .iter()
            .filter(|(id, _)| {
                self.pending_cache.changed.contains(*id)
                    || self.current.as_ref() == Some(*id)
                    || self.peek.as_ref() == Some(*id)
            })
            .map(|(id, doc)| (id.clone(), doc.clone()))
            .collect();
        let comments = self
            .comments
            .iter()
            .filter_map(|(id, c)| {
                if let Comments::Ready(v) = c {
                    Some((id.clone(), v.clone()))
                } else {
                    None
                }
            })
            .collect();
        Recovery {
            items: self.items.clone(),
            docs,
            comments,
            drafts: self.drafts.clone(),
            pending: self.pending_cache.clone(),
            current: self.current.clone(),
            tabs: self.tabs.clone(),
            temp: self.temp,
            first_name: self.first_name.clone(),
            expanded: self.expanded.clone(),
            open_toggles: self.open_toggles.clone(),
            favorites: self
                .favorites
                .iter()
                .filter(|id| id.starts_with("local-"))
                .cloned()
                .collect(),
            recent: self
                .recent
                .iter()
                .filter(|id| id.starts_with("local-"))
                .cloned()
                .collect(),
            page_looks: self
                .page_looks
                .iter()
                .filter(|(id, _)| id.starts_with("local-"))
                .map(|(id, look)| (id.clone(), *look))
                .collect(),
        }
    }

    pub(crate) fn restore_recovery(&mut self, data: Recovery) {
        self.items = data.items;
        self.docs = data.docs;
        self.drafts = data.drafts;
        self.pending_cache = data.pending;
        self.temp = self.temp.max(data.temp);
        self.first_name = data.first_name;
        self.expanded = data.expanded;
        self.open_toggles = data.open_toggles;
        self.comments = data
            .comments
            .into_iter()
            .map(|(id, v)| (id, Comments::Ready(v)))
            .collect();
        self.page_looks.extend(data.page_looks);
        self.favorites.extend(data.favorites);
        self.recent.splice(..0, data.recent);
        self.current = data.current;
        self.tabs = data.tabs;
        if self.tabs.active >= self.tabs.list.len() {
            self.tabs = crate::tabs::Tabs::default();
        }
        if let Some(id) = self.current.clone() {
            self.restore_drafts(&id);
            if let Some(Body::Database { result_view, .. }) = self.docs.get(&id).map(|d| &d.body) {
                self.db.view.clone_from(result_view);
            }
        }
        self.sync = crate::Sync::Ready;
        self.load = crate::Load::Idle;
    }
}
