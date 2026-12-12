//! Each computer replaces only its own document in a user-selected sync
//! folder. Every document contains page revisions, never a live database,
//! credentials, UI preferences or unfinished drafts. Media is immutable.
use super::model::{self, Heads, Revision, valid_id};
use super::store::{self, Answer, Files, Result};
use futures_lite::future::block_on;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};

const MARKER: &str = "Runtion.library";
const LEGACY_MARKER: &str = "Produktive.library";
const FORMAT: u32 = 1;
const DOC_LIMIT: u64 = 128 * 1024 * 1024;
const HEADER: usize = 32;

fn legacy_library(folder: &Path) -> bool {
    folder.join(LEGACY_MARKER).is_file()
        || folder.join(format!(".{LEGACY_MARKER}.icloud")).is_file()
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Binding {
    pub folder: PathBuf,
    pub library: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Provider {
    #[default]
    Native,
    #[cfg(test)]
    Fixture,
}

impl Provider {
    fn validate(self, path: &Path) -> Result<()> {
        if !path.is_absolute() || !path.is_dir() || path.is_symlink() {
            return Err("The selected sync folder is unavailable.".into());
        }
        #[cfg(target_os = "macos")]
        if self == Self::Native {
            super::apple::check(path)?;
        }
        Ok(())
    }

    fn access<T>(self, path: &Path, write: bool, op: impl Fn(&Path) -> Result<T>) -> Result<T> {
        if path.is_symlink() {
            return Err("A link cannot be used as a sync file.".into());
        }
        #[cfg(target_os = "macos")]
        {
            // Exercise the same native coordination for temporary test folders.
            super::apple::access(path, write, op)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = write;
            op(path)
        }
    }

    fn read(self, path: &Path, limit: u64) -> Result<Vec<u8>> {
        self.access(path, false, |path| {
            let f = fs::File::open(path).map_err(message)?;
            if !f.metadata().map_err(message)?.is_file() {
                return Err("A sync document is not a file.".into());
            }
            let mut raw = Vec::new();
            f.take(limit + HEADER as u64 + 1)
                .read_to_end(&mut raw)
                .map_err(message)?;
            if raw.len() as u64 > limit + HEADER as u64 {
                return Err("A sync document exceeds the size limit.".into());
            }
            if raw.len() < HEADER || Sha256::digest(&raw[HEADER..])[..] != raw[..HEADER] {
                return Err(
                    "A sync document is incomplete or damaged. The local copy is safe.".into(),
                );
            }
            raw.drain(..HEADER);
            Ok(raw)
        })
    }

    fn write(self, path: &Path, data: &[u8], cancel: &AtomicBool) -> Result<()> {
        self.access(path, true, |path| {
            active(cancel)?;
            let tmp = path.with_file_name(format!(".{}.tmp", model::new_id()));
            let mut options = fs::OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            let mut file = options.open(&tmp).map_err(message)?;
            let result = (|| {
                file.write_all(&Sha256::digest(data)).map_err(message)?;
                file.write_all(data).map_err(message)?;
                file.sync_all().map_err(message)?;
                drop(file);
                active(cancel)?;
                fs::rename(&tmp, path).map_err(message)
            })();
            if result.is_err() {
                let _ = fs::remove_file(&tmp);
            }
            result
        })
    }

    fn connect(self, location: &Location, cancel: &AtomicBool) -> Result<(Binding, &'static str)> {
        let selected = match location {
            Location::Select(folder) => folder,
            Location::Bound(link) => &link.folder,
        };
        self.validate(selected)?;
        let folder = if matches!(location, Location::Bound(_))
            || selected.join(MARKER).is_file()
            || legacy_library(selected)
            || selected.file_name().is_some_and(|s| s == "Runtion")
        {
            selected.clone()
        } else if !selected.join("Runtion").try_exists().map_err(message)?
            && legacy_library(&selected.join("Produktive"))
        {
            selected.join("Produktive")
        } else {
            let folder = selected.join("Runtion");
            active(cancel)?;
            match fs::create_dir(&folder) {
                Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => return Err(message(e)),
                _ => {}
            }
            folder
        };
        if !folder.is_dir() || folder.is_symlink() {
            return Err("Choose a private folder for Runtion.".into());
        }
        let (marker, suffix) = if legacy_library(&folder) && !folder.join(MARKER).is_file() {
            (folder.join(LEGACY_MARKER), ".produktive")
        } else {
            (folder.join(MARKER), ".runtion")
        };
        if !marker.try_exists().map_err(message)? {
            if matches!(location, Location::Bound(_))
                || fs::read_dir(&folder).map_err(message)?.next().is_some()
            {
                self.hydrate(&marker);
                return Err("The Runtion folder is missing its library ID. Wait for it to download or choose an empty folder.".into());
            }
            self.write(&marker, model::new_id().as_bytes(), cancel)?;
        }
        let library = String::from_utf8(self.read(&marker, 32)?).map_err(message)?;
        if !valid_id(&library) || matches!(location,Location::Bound(link) if link.library!=library)
        {
            return Err("This is a different sync folder. Choose it again to connect.".into());
        }
        Ok((Binding { folder, library }, suffix))
    }

    fn hydrate(self, path: &Path) {
        #[cfg(target_os = "macos")]
        if self == Self::Native {
            super::apple::download(path);
        }
        let _ = path;
    }
}

fn message(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn active(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Acquire) {
        Err("Sync was turned off.".into())
    } else {
        Ok(())
    }
}

#[derive(Serialize, Deserialize)]
struct Packet {
    format: u32,
    library: String,
    device: String,
    pages: Vec<Revision>,
}

pub(super) enum Location {
    Select(PathBuf),
    Bound(Binding),
}

pub(super) struct Request {
    pub location: Location,
    pub provider: Provider,
    pub database: PathBuf,
    pub device: String,
    pub pages: Heads,
}

pub(super) struct Exchange {
    pub binding: Binding,
    pub pages: Heads,
    pub files: Files,
    pub conflicts: usize,
}

pub(super) enum Event {
    Connected(Binding),
    Complete(Exchange),
}

pub(super) struct Transfer {
    pub result: Answer<Event>,
    stop: Arc<AtomicBool>,
}

impl Drop for Transfer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

impl Request {
    pub fn spawn(self, wake: rune::Waker) -> Result<Transfer> {
        let stop = Arc::new(AtomicBool::new(false));
        let cancel = stop.clone();
        let (tx, result) = mpsc::channel();
        std::thread::Builder::new()
            .name("runtion-cloud".into())
            .spawn(move || {
                let answer = self.exchange(&cancel, |link| {
                    let _ = tx.send(Ok(Event::Connected(link)));
                    wake();
                });
                let _ = tx.send(answer.map(Event::Complete));
                wake();
            })
            .map_err(message)?;
        Ok(Transfer { stop, result })
    }

    pub fn exchange(
        &self,
        cancel: &AtomicBool,
        connected: impl FnOnce(Binding),
    ) -> Result<Exchange> {
        active(cancel)?;
        let disk = self.provider;
        let (binding, suffix) = disk.connect(&self.location, cancel)?;
        // The user approved this folder and its library marker is valid.
        // Retain that choice even if Drive is still fetching a document.
        if matches!(self.location, Location::Select(_)) {
            connected(binding.clone());
        }
        let folder = &binding.folder;
        let target = folder.join(format!("{}{suffix}", self.device));
        let mut incoming = Vec::new();
        let mut previous = None;
        let mut names = fs::read_dir(folder)
            .map_err(message)?
            .collect::<std::io::Result<Vec<_>>>()
            .map_err(message)?;
        names.sort_by_key(|file| file.file_name());
        for entry in names {
            active(cancel)?;
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if let Some(item) = name
                .strip_prefix('.')
                .and_then(|n| n.strip_suffix(".icloud"))
                && item.ends_with(suffix)
            {
                disk.hydrate(&folder.join(item));
                return Err("A Runtion document is still downloading. Sync will retry.".into());
            }
            if !name.ends_with(suffix) {
                continue;
            }
            let bytes = disk.read(&path, DOC_LIMIT)?;
            let packet: Packet = serde_json::from_slice(&bytes).map_err(message)?;
            if packet.format != FORMAT
                || packet.library != binding.library
                || !valid_id(&packet.device)
            {
                return Err(
                    "An incompatible Runtion document was found. The local copy is safe.".into(),
                );
            }
            if path == target {
                if packet.device != self.device {
                    return Err("Unexpected device ID in the sync folder.".into());
                }
                previous = Some(bytes);
            }
            incoming.extend(packet.pages.into_iter().map(Arc::new));
        }
        let changes = model::merge(&self.pages, incoming)?;
        let mut final_pages = self.pages.clone();
        final_pages.extend(changes.pages.clone());
        let refs = model::media(&final_pages);
        let mut files = Files::new();
        if !refs.is_empty() {
            let mut db = block_on(store::reader(&self.database)).map_err(message)?;
            for id in refs {
                active(cancel)?;
                if !valid_id(&id) {
                    return Err("Invalid attachment reference in a sync document.".into());
                }
                let path = folder.join(format!("{id}{suffix}media"));
                let local: bool = block_on(
                    sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM attachments WHERE id=?)")
                        .bind(&id)
                        .fetch_one(&mut db),
                )
                .map_err(message)?;
                let remote = path.try_exists().map_err(message)?;
                if !local && !remote {
                    disk.hydrate(&path);
                    return Err(
                        "A synced attachment hasn’t downloaded yet. Sync will retry.".into(),
                    );
                }
                if !local {
                    files.insert(id, disk.read(&path, crate::paste::MAX_UPLOAD)?.into());
                } else if !remote {
                    let bytes = block_on(store::attachment(&mut db, &id)).map_err(message)?;
                    disk.write(&path, &bytes, cancel)?;
                }
            }
        }
        let packet = Packet {
            format: FORMAT,
            library: binding.library.clone(),
            device: self.device.clone(),
            pages: final_pages
                .into_values()
                .map(Arc::unwrap_or_clone)
                .collect(),
        };
        let data = serde_json::to_vec(&packet).map_err(message)?;
        if data.len() as u64 > DOC_LIMIT {
            return Err("The workspace is too large to sync as a single document.".into());
        }
        if previous.as_deref() != Some(&data) {
            disk.write(&target, &data, cancel)?;
        }
        Ok(Exchange {
            binding,
            pages: changes.pages,
            conflicts: changes.conflicts,
            files,
        })
    }
}
