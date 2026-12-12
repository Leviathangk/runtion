//! The unit of sync is one page, including its block tree and discussions.
//! A database owns its schema. Each row is a page with its own revision.
use crate::{Block, BlockKind, Body, Comment, Doc, Item, Kind, Parent, notion};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

pub(super) type Heads = BTreeMap<String, Arc<Revision>>;
type Clock = BTreeMap<String, u64>;
pub(super) type Threads = BTreeMap<String, Vec<Comment>>;
pub(crate) const FILE_PREFIX: &str = "runtion://attachment/";
pub(crate) const LINK_PREFIX: &str = "runtion://page/";

pub(crate) fn attachment_id(url: &str) -> Option<&str> {
    url.strip_prefix(FILE_PREFIX)
        .or_else(|| url.strip_prefix("produktive://attachment/"))
}

pub(crate) fn new_id() -> String {
    // Stable tree keys for isolated visual fixtures. A normal local library
    // always uses independent UUIDs, including when it has no connection.
    #[cfg(any(debug_assertions, feature = "tooling"))]
    if crate::rendering() {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        return format!("{:032x}", NEXT.fetch_add(1, Ordering::Relaxed));
    }
    uuid::Uuid::new_v4().simple().to_string()
}

pub(super) fn valid_id(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|v| v.is_ascii_hexdigit() && !v.is_ascii_uppercase())
}

fn derived_id(key: &str, id: &str) -> String {
    format!("{:x}", Sha256::digest(format!("{key}/{id}")))[..32].to_owned()
}

pub(super) fn visit(blocks: &[Block], f: &mut impl FnMut(&Block)) {
    for block in blocks {
        f(block);
        visit(&block.children, f);
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Page {
    pub parent: Parent,
    pub doc: Doc,
    pub threads: Threads,
}

impl Page {
    pub fn item(&self) -> Item {
        Item {
            id: self.doc.id.clone(),
            parent: self.parent.clone(),
            title: self.doc.title.clone(),
            icon: self.doc.icon.clone(),
            kind: if matches!(self.doc.body, Body::Database { .. }) {
                Kind::Database
            } else {
                Kind::Page
            },
            url: format!("{LINK_PREFIX}{}", self.doc.id),
        }
    }

    fn media(&self, out: &mut BTreeSet<String>) {
        let mut add = |url: &str| {
            if let Some(id) = attachment_id(url) {
                out.insert(id.to_owned());
            }
        };
        if let Some(cover) = &self.doc.cover {
            add(cover);
        }
        if let Body::Page { blocks, .. } = &self.doc.body {
            visit(blocks, &mut |b| match &b.kind {
                BlockKind::Link { url, .. } | BlockKind::Image { url, .. } => add(url),
                _ => {}
            });
        }
    }

    // Make a second, editable document. Block and discussion IDs must not
    // collide with the original. Immutable attachment URLs can be shared.
    fn copy_as(&self, id: &str) -> Self {
        fn rekey(blocks: &mut [Block], id: &str) {
            for b in blocks {
                b.id = derived_id(id, &b.id);
                rekey(&mut b.children, id);
            }
        }
        let mut copy = self.clone();
        let doc = &mut copy.doc;
        doc.id = id.into();
        doc.url = format!("{LINK_PREFIX}{id}");
        doc.title = format!("{} (conflict copy)", self.item().title_or_untitled());
        match &mut doc.body {
            Body::Page { blocks, .. } => rekey(blocks, id),
            Body::Database { source, views, .. } => {
                *source = id.to_owned();
                for v in views {
                    v.source = Some(id.to_owned());
                }
            }
        }
        copy.threads = copy
            .threads
            .into_iter()
            .map(|(key, mut comments)| {
                for c in &mut comments {
                    c.id = derived_id(id, &c.id);
                }
                let key = if key == self.doc.id {
                    id.into()
                } else {
                    derived_id(id, &key)
                };
                (key, comments)
            })
            .collect();
        copy
    }
}

pub(super) fn media(heads: &Heads) -> BTreeSet<String> {
    let mut ids = BTreeSet::new();
    for page in heads.values().filter_map(|r| r.page.as_ref()) {
        page.media(&mut ids);
    }
    ids
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Revision {
    pub id: String,
    pub created: i64,
    modified: i64,
    device: String,
    clock: Clock,
    // A persisted deletion prevents an older device from resurrecting a page.
    pub page: Option<Page>,
}

impl Revision {
    pub fn edit(old: Option<&Self>, device: &str, id: &str, page: Option<Page>, now: i64) -> Self {
        let mut clock = old.map(|r| r.clock.clone()).unwrap_or_default();
        let seq = clock.entry(device.to_owned()).or_default();
        *seq = seq.saturating_add(1);
        Self {
            id: id.into(),
            created: old.map_or(now, |r| r.created),
            modified: now,
            device: device.into(),
            clock,
            page,
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        if !valid_id(&self.id)
            || !self.clock.contains_key(&self.device)
            || self
                .clock
                .iter()
                .any(|(id, n)| !valid_id(id) || *n == 0 || *n == u64::MAX)
        {
            return Err("Invalid local page version.".into());
        }
        let Some(p) = &self.page else {
            return Ok(());
        };
        if p.doc.id != self.id
            || !match &p.parent {
                Parent::Workspace => true,
                Parent::Page(id) | Parent::Database(id) => valid_id(id) && id != &self.id,
                Parent::Block(_) => false,
            }
        {
            return Err("Invalid local page identity.".into());
        }
        let mut keys = BTreeSet::from([self.id.clone()]);
        let mut ok = true;
        match &p.doc.body {
            Body::Page { blocks, .. } => visit(blocks, &mut |b| {
                ok &= valid_id(&b.id) && keys.insert(b.id.clone());
            }),
            Body::Database { columns, rows, .. } => {
                ok &= rows.is_empty() && columns.iter().any(|c| c.kind == "title");
            }
        }
        if !ok
            || p.threads.iter().any(|(id, comments)| {
                !keys.contains(id) || comments.iter().any(|c| !valid_id(&c.id))
            })
        {
            return Err("Invalid local page content.".into());
        }
        Ok(())
    }

    fn covers(&self, other: &Self) -> bool {
        other
            .clock
            .iter()
            .all(|(author, count)| self.clock.get(author).is_some_and(|n| n >= count))
    }
}

#[derive(Default)]
pub(super) struct Changes {
    pub pages: Heads,
    pub conflicts: usize,
}

/// Vector clocks distinguish an old snapshot from an independent edit. Use
/// timestamps only to choose which of two *concurrent* versions gets the
/// original title. Either merge order produces the same additional page ID.
pub(super) fn merge(
    local: &Heads,
    incoming: impl IntoIterator<Item = Arc<Revision>>,
) -> Result<Changes, String> {
    let mut result = Changes::default();
    for next in incoming {
        next.validate()?;
        let key = &next.id;
        let Some(previous) = result.pages.get(key).or_else(|| local.get(key)).cloned() else {
            result.pages.insert(key.clone(), next);
            continue;
        };
        if previous.covers(&next) {
            if previous.clock == next.clock && previous.page != next.page {
                return Err(
                    "Two different pages have the same version. Both copies were kept.".into(),
                );
            }
            continue;
        }
        if next.covers(&previous) {
            result.pages.insert(key.clone(), next);
            continue;
        }
        let rank = |r: &Revision| (r.page.is_some(), r.modified, r.device.clone());
        let (winner, other) = if rank(&next) > rank(&previous) {
            (&next, &previous)
        } else {
            (&previous, &next)
        };
        let mut joined = (**winner).clone();
        for (k, v) in &other.clock {
            let count = joined.clock.entry(k.clone()).or_default();
            *count = (*count).max(*v);
        }
        if other.page != winner.page
            && let Some(page) = &other.page
        {
            let copy_id = derived_id(
                key,
                &format!("{}/{}", other.device, other.clock[&other.device]),
            );
            if !local.contains_key(&copy_id) && !result.pages.contains_key(&copy_id) {
                let mut copy = (**other).clone();
                copy.id = copy_id.clone();
                copy.created = other.modified;
                copy.page = Some(page.copy_as(&copy_id));
                result.pages.insert(copy_id, Arc::new(copy));
                result.conflicts += 1;
            }
        }
        result.pages.insert(key.clone(), Arc::new(joined));
    }
    Ok(result)
}

/// Rebuild derived database rows after loading or merging independent row
/// pages. In particular, two devices can add rows to the same table offline.
pub(super) fn rebuild_rows(items: &[Item], docs: &mut HashMap<String, Doc>) {
    let mut tables = HashMap::<String, Vec<notion::Row>>::new();
    for item in items {
        let Parent::Database(id) = &item.parent else {
            continue;
        };
        let Some(Body::Database { columns, .. }) = docs.get(id).map(|d| &d.body) else {
            continue;
        };
        let Some(doc) = docs.get(&item.id) else {
            continue;
        };
        let Body::Page { props, .. } = &doc.body else {
            continue;
        };
        let cells = columns
            .iter()
            .map(|col| {
                if col.kind == "title" {
                    return notion::Cell::text(&item.title);
                }
                let before = doc
                    .schema
                    .iter()
                    .find(|c| !col.id.is_empty() && c.id == col.id);
                let name = before.map_or(&col.name, |c| &c.name);
                props
                    .iter()
                    .find(|(n, c)| n == name && c.kind == col.kind)
                    .map(|(_, c)| c.clone())
                    .unwrap_or_else(|| notion::Cell {
                        kind: col.kind.clone(),
                        check: (col.kind == "checkbox").then_some(false),
                        ..Default::default()
                    })
            })
            .collect();
        tables.entry(id.clone()).or_default().push(notion::Row {
            id: item.id.clone(),
            title: item.title.clone(),
            icon: item.icon.clone(),
            cells,
        });
    }
    for (id, doc) in docs {
        if let Body::Database { rows, .. } = &mut doc.body {
            *rows = tables.remove(id).unwrap_or_default();
        }
    }
}
