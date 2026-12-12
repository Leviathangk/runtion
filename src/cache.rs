//! The last copy of the workspace on disk, so the app opens on your pages at once and still
//! shows them offline. Only worker threads read and write it.

use std::path::PathBuf;

use crate::notion::{Doc, Item};

#[cfg(not(test))]
fn dir() -> Option<PathBuf> {
    rune::dirs::AppDirs::new("dev.runtion").map(|d| d.cache().to_path_buf())
}

#[cfg(test)]
fn dir() -> Option<PathBuf> {
    Some(std::env::temp_dir().join(format!("produktive-cache-test-{}", crate::tests::run_id())))
}

/// A token's own folder, named by a hash of it, so two workspaces never mix.
fn workspace_dir(token: &str) -> Option<PathBuf> {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in token.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    Some(dir()?.join(format!("{h:016x}")))
}

fn write(path: PathBuf, bytes: Vec<u8>) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let tmp = path.with_extension("tmp");
    if std::fs::write(&tmp, bytes).is_ok() {
        let _ = std::fs::rename(&tmp, &path);
    }
}

pub fn load_items(token: &str) -> Option<(Vec<Item>, Option<String>)> {
    let bytes = std::fs::read(workspace_dir(token)?.join("workspace.json")).ok()?;
    serde_json::from_slice(&bytes).ok()
}

pub fn save_items(token: &str, items: &[Item], name: &Option<String>) {
    if let (Some(d), Ok(bytes)) = (workspace_dir(token), serde_json::to_vec(&(items, name))) {
        write(d.join("workspace.json"), bytes);
    }
}

fn doc_file(token: &str, id: &str) -> Option<PathBuf> {
    let safe: String = id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect();
    Some(
        workspace_dir(token)?
            .join("pages")
            .join(format!("{safe}.json")),
    )
}

pub fn load_doc(token: &str, id: &str) -> Option<Doc> {
    serde_json::from_slice(&std::fs::read(doc_file(token, id)?).ok()?).ok()
}

pub fn save_doc(token: &str, doc: &Doc) {
    if let (Some(p), Ok(bytes)) = (doc_file(token, &doc.id), serde_json::to_vec(doc)) {
        write(p, bytes);
    }
}

pub fn forget_doc(token: &str, id: &str) {
    if let Some(p) = doc_file(token, id) {
        let _ = std::fs::remove_file(p);
    }
}

/// Only discard rotating signing fields from known file hosts. External image
/// services frequently distinguish photos, dimensions or crops using the query.
fn image_path(token: &str, url: &str) -> Option<PathBuf> {
    use sha2::{Digest, Sha256};
    let mut stable = url.to_owned();
    if let Ok(mut parsed) = url::Url::parse(url)
        && let Some(host) = parsed.host_str()
        && (host == "files.notion"
            || [
                ".amazonaws.com",
                ".notion.so",
                ".notion-static.com",
                ".notionusercontent.com",
            ]
            .iter()
            .any(|suffix| host.ends_with(suffix)))
        && let Some(query) = parsed.query()
    {
        let keep = query
            .split('&')
            .filter(|pair| {
                let name = pair.split('=').next().unwrap_or_default();
                !name.to_ascii_lowercase().starts_with("x-amz-")
            })
            .collect::<Vec<_>>()
            .join("&");
        parsed.set_query((!keep.is_empty()).then_some(&keep));
        stable = parsed.to_string();
    }
    let hash = Sha256::digest(stable.as_bytes());
    let name: String = hash[..16].iter().map(|b| format!("{b:02x}")).collect();
    Some(workspace_dir(token)?.join("images").join(name))
}

/// The bytes of an image seen before, without asking the network.
pub fn load_image(token: &str, url: &str) -> Option<Vec<u8>> {
    std::fs::read(image_path(token, url)?).ok()
}

/// Keeps an image's bytes for next time; images over 16 MB aren't kept, and past 400 kept
/// images the 100 least recently written go.
pub fn save_image(token: &str, url: &str, bytes: &[u8]) {
    if bytes.len() > 16 * 1024 * 1024 {
        return;
    }
    let Some(path) = image_path(token, url) else {
        return;
    };
    if let Some(folder) = path.parent()
        && let Ok(list) = std::fs::read_dir(folder)
    {
        let mut kept: Vec<(std::time::SystemTime, PathBuf)> = list
            .flatten()
            .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
            .collect();
        if kept.len() >= 400 {
            kept.sort();
            for (_, old) in kept.into_iter().take(100) {
                let _ = std::fs::remove_file(old);
            }
        }
    }
    write(path, bytes.to_vec());
}

/// Remove only download caches owned by this connection. The drafts file is
/// deliberately outside the two disposable directories.
fn clear_downloads(folder: &std::path::Path) -> std::io::Result<()> {
    for name in ["images", "pages", "workspace.json", "identity.json"] {
        let path = folder.join(name);
        let result = if matches!(name, "images" | "pages") {
            std::fs::remove_dir_all(path)
        } else {
            std::fs::remove_file(path)
        };
        if let Err(e) = result
            && e.kind() != std::io::ErrorKind::NotFound
        {
            return Err(e);
        }
    }
    Ok(())
}

/// Commit only copies accepted by the UI. A single disk writer preserves the
/// order of a read, a subsequent save and a later delete of the same document.
pub(crate) enum Save {
    Document(Box<Doc>),
    Workspace(Vec<Item>, Option<String>),
    Drafts(crate::session::Drafts),
    Identity(String, String),
    Image(String, std::sync::Arc<[u8]>),
    Clear(std::sync::mpsc::Sender<std::io::Result<()>>),
    Remove(String),
    Flush(std::sync::mpsc::Sender<()>),
}

pub(crate) struct Store {
    tx: std::sync::mpsc::Sender<Save>,
}

impl Store {
    pub fn new(token: std::sync::Arc<str>) -> Option<Store> {
        let (tx, rx) = std::sync::mpsc::channel();
        let folder = workspace_dir(&token)?;
        std::thread::Builder::new()
            .name("produktive-cache".into())
            .spawn(move || {
                for op in rx {
                    match op {
                        Save::Document(doc) => save_doc(&token, &doc),
                        Save::Workspace(items, name) => save_items(&token, &items, &name),
                        Save::Drafts(drafts) => {
                            if let Ok(bytes) = serde_json::to_vec(&drafts) {
                                write(folder.join("drafts.json"), bytes);
                            }
                        }
                        Save::Identity(id, name) => {
                            if let Ok(bytes) = serde_json::to_vec(&(id, name)) {
                                write(folder.join("identity.json"), bytes);
                            }
                        }
                        Save::Image(url, bytes) => save_image(&token, &url, &bytes),
                        Save::Clear(reply) => {
                            let _ = reply.send(clear_downloads(&folder));
                        }
                        Save::Remove(id) => forget_doc(&token, &id),
                        Save::Flush(tx) => {
                            let _ = tx.send(());
                        }
                    }
                }
            })
            .ok()?;
        Some(Self { tx })
    }

    pub fn save(&self, op: Save) {
        let _ = self.tx.send(op);
    }

    pub fn clear_downloads(&self) -> Result<(), String> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.tx.send(Save::Clear(tx)).map_err(|e| e.to_string())?;
        rx.recv_timeout(std::time::Duration::from_secs(3))
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())
    }

    /// Wait only for local disk operations at session boundaries, never for HTTP.
    pub fn flush(&self) {
        let (tx, rx) = std::sync::mpsc::channel();
        if self.tx.send(Save::Flush(tx)).is_ok() {
            let _ = rx.recv_timeout(std::time::Duration::from_secs(2));
        }
    }
}

pub fn load_drafts(token: &str) -> Option<crate::session::Drafts> {
    serde_json::from_slice(&std::fs::read(workspace_dir(token)?.join("drafts.json")).ok()?).ok()
}

pub fn load_identity(token: &str) -> Option<(String, String)> {
    serde_json::from_slice(&std::fs::read(workspace_dir(token)?.join("identity.json")).ok()?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clearing_downloads_preserves_drafts_and_other_workspaces() {
        let store = Store::new("one".into()).unwrap();
        let other = Store::new("two".into()).unwrap();
        let page = crate::demo::doc("home").unwrap();
        store.save(Save::Document(Box::new(page.clone())));
        store.save(Save::Image(
            "https://cdn.example.test/photo".into(),
            vec![1, 2, 3].into(),
        ));
        let mut s = crate::App::demo();
        s.draft = rune::TextEdit::new("offline draft");
        s.remember_drafts();
        store.save(Save::Drafts(s.drafts.clone()));
        other.save(Save::Document(Box::new(page)));
        other.flush();
        store.clear_downloads().unwrap();
        assert!(load_doc("one", "home").is_none());
        assert!(load_image("one", "https://cdn.example.test/photo").is_none());
        assert!(load_doc("two", "home").is_some());
        let mut restored = crate::App::demo();
        restored.drafts = load_drafts("one").unwrap();
        restored.restore_drafts("home");
        assert_eq!(restored.draft.text, "offline draft");
        other.clear_downloads().unwrap();
    }

    #[test]
    fn external_variants_keep_their_own_cache_identity() {
        assert_ne!(
            image_path("t", "https://images.example.test/photo?id=1"),
            image_path("t", "https://images.example.test/photo?id=2")
        );
        assert_ne!(
            image_path("t", "https://files.notion/photo?id=1&X-Amz-Date=2"),
            image_path("t", "https://files.notion/photo?id=2&X-Amz-Date=2")
        );
    }

    #[test]
    fn an_image_keeps_its_place_when_notion_signs_it_again() {
        let a = image_path("t", "https://files.notion/a/photo.png?X-Amz-Date=1");
        let b = image_path("t", "https://files.notion/a/photo.png?X-Amz-Date=2");
        let c = image_path("t", "https://files.notion/b/photo.png?X-Amz-Date=1");
        assert_eq!(a, b);
        assert_ne!(a, c);
    }
}
