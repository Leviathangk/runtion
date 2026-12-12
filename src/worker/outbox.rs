//! The local queue is separate from disposable, server-confirmed downloads.
//! Only the journal thread holds its lock or changes its files.
use super::{Done, Job};
use crate::notion::{Block, Comment, Item, Place};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, VecDeque};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

#[derive(Default, Serialize, Deserialize)]
pub(super) enum Phase {
    #[default]
    Ready,
    /// Set before a request whose success would be unsafe to repeat.
    Sending,
    Paused(String),
}

/// These receipts can arrive after the window's last frame. They restore
/// both ID dependencies and the user's local view when the app reopens.
#[derive(Clone, Serialize, Deserialize)]
pub(super) enum Receipt {
    Block {
        page: String,
        temp: String,
        block: Block,
    },
    Page {
        temp: String,
        item: Item,
    },
    Comment {
        page: String,
        temp: String,
        comment: Comment,
    },
    Missing {
        temp: String,
        at: Place,
    },
}

impl Receipt {
    pub(super) fn temp(&self) -> &str {
        match self {
            Self::Block { temp, .. }
            | Self::Page { temp, .. }
            | Self::Comment { temp, .. }
            | Self::Missing { temp, .. } => temp,
        }
    }

    pub(super) fn delivered(self) -> Option<Done> {
        Some(match self {
            Self::Block { page, temp, block } => Done::Placed { page, temp, block },
            Self::Page { temp, item } => Done::Created { temp, item },
            Self::Comment {
                page,
                temp,
                comment,
            } => Done::Commented {
                page,
                temp,
                comment: Ok(comment),
            },
            Self::Missing { .. } => return None,
        })
    }
}

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Batch {
    pub(super) pending: VecDeque<Job>,
    pub(super) phase: Phase,
    pub(super) receipts: Vec<Receipt>,
    // Digests are file names. Neither a source path nor credentials are serialized.
    files: HashMap<String, String>,
    snapshot: Option<String>,
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

#[cfg(test)]
fn root() -> io::Result<PathBuf> {
    // Use one shared directory for the independent launches of the restart test.
    let id = std::env::var("PRODUKTIVE_TEST_OUTBOX_ID")
        .ok()
        .and_then(|v| v.parse::<u128>().ok())
        .unwrap_or_else(crate::tests::run_id);
    Ok(std::env::temp_dir().join(format!("produktive-outbox-test-{id}")))
}

#[cfg(not(test))]
fn root() -> io::Result<PathBuf> {
    rune::dirs::AppDirs::new("dev.runtion")
        .map(|dirs| dirs.state().join("outbox"))
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "No local state directory"))
}

pub(super) fn folder(key: &str) -> io::Result<PathBuf> {
    Ok(root()?.join(digest(key.as_bytes())))
}

/// A session may initially know only its token, for example when migrating
/// a legacy credential. Preserve unfinished work across that first upgrade.
pub(super) fn pending(key: &str) -> bool {
    folder(key).is_ok_and(|dir| dir.join("pending").exists())
}

fn open_private(path: &Path) -> io::Result<File> {
    let mut opts = OpenOptions::new();
    opts.read(true).write(true).create(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    opts.open(path)
}

pub(super) struct Disk {
    dir: PathBuf,
    _lease: File,
}

impl Disk {
    pub(super) fn acquire(dir: PathBuf) -> io::Result<Self> {
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(&dir)?;
        let lease = open_private(&dir.join("lock"))?;
        lease.try_lock().map_err(|e| match e {
            fs::TryLockError::WouldBlock => io::Error::new(
                io::ErrorKind::WouldBlock,
                "This workspace is open in another Produktive window.",
            ),
            fs::TryLockError::Error(e) => e,
        })?;
        Ok(Self { dir, _lease: lease })
    }

    /// The manifest never references data that has not been flushed first.
    fn replace(&self, name: &str, data: &[u8]) -> io::Result<()> {
        let tmp = self.dir.join("next.tmp");
        let mut file = open_private(&tmp)?;
        file.set_len(0)?;
        file.write_all(data)?;
        file.sync_all()?;
        drop(file);
        fs::rename(tmp, self.dir.join(name))?;
        self.sync_directory()
    }

    fn sync_directory(&self) -> io::Result<()> {
        #[cfg(unix)]
        File::open(&self.dir)?.sync_all()?;
        Ok(())
    }

    fn put_blob(&self, contents: &[u8]) -> io::Result<String> {
        let hash = digest(contents);
        self.replace(&format!("data-{hash}"), contents)?;
        Ok(hash)
    }

    fn blob(&self, hash: &str) -> io::Result<Vec<u8>> {
        if hash.len() != 64 || !hash.bytes().all(|v| v.is_ascii_hexdigit()) {
            return Err(invalid("Invalid local data reference."));
        }
        let bytes = fs::read(self.dir.join(format!("data-{hash}")))?;
        if digest(&bytes) != hash {
            return Err(invalid("Damaged queued data."));
        }
        Ok(bytes)
    }

    fn manifest(&self) -> PathBuf {
        self.dir.join("pending")
    }

    /// Only after validating a replacement credential against the original
    /// workspace. Both directories stay locked until the atomic handoff.
    pub(super) fn rebind(&mut self, scope: &str, batch: &Batch) -> io::Result<()> {
        let target = Self::acquire(folder(scope)?)?;
        if target.manifest().try_exists()? {
            return Err(invalid("This connection already has pending changes."));
        }
        for hash in batch.snapshot.iter().chain(batch.files.values()) {
            let contents = self.blob(hash)?;
            target.put_blob(&contents)?;
        }
        if self.manifest().try_exists()? {
            fs::rename(self.manifest(), target.manifest())?;
        }
        let old = std::mem::replace(self, target);
        self.sync_directory()?;
        old.sync_directory()?;
        old.sweep(&Batch::default());
        Ok(())
    }

    pub(super) fn read(&self) -> io::Result<Batch> {
        let bytes = match fs::read(self.manifest()) {
            Ok(b) => b,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Batch::default()),
            Err(e) => return Err(e),
        };
        let Some((header, contents)) = bytes.split_at_checked(68) else {
            return Err(invalid("Incomplete local queue."));
        };
        if !header.starts_with(b"v1: ") || header[4..] != *digest(contents).as_bytes() {
            return Err(invalid("Damaged or incompatible local queue."));
        }
        let batch: Batch = serde_json::from_slice(contents)?;
        if batch.pending.is_empty() || batch.pending.iter().any(|j| !j.is_write()) {
            return Err(invalid("Invalid local queue."));
        }
        Ok(batch)
    }

    pub(super) fn restore(&self, batch: &Batch) -> io::Result<Option<crate::session::Recovery>> {
        batch
            .snapshot
            .as_ref()
            .map(|name| {
                let bytes = self.blob(name)?;
                Ok(serde_json::from_slice(&bytes)?)
            })
            .transpose()
    }

    pub(super) fn snapshot(
        &self,
        batch: &mut Batch,
        data: &crate::session::Recovery,
    ) -> io::Result<()> {
        if !batch.pending.is_empty() {
            batch.snapshot = Some(self.put_blob(&serde_json::to_vec(data)?)?);
        }
        Ok(())
    }

    /// The network only gets a job after this function has committed it.
    /// A large file is copied once, not once for every subsequent keystroke.
    pub(super) fn save(&self, batch: &mut Batch) -> io::Result<()> {
        if batch.pending.is_empty() {
            self.clear()?;
            batch.files.clear();
            batch.snapshot = None;
            batch.receipts.clear();
            return Ok(());
        }
        for job in &batch.pending {
            if let Job::Upload { temp, bytes, .. } = job
                && !batch.files.contains_key(temp)
            {
                let data = bytes
                    .get()
                    .and_then(|b| b.as_ref().ok())
                    .ok_or_else(|| invalid("The attachment is not available yet."))?;
                if data.len() as u64 > crate::paste::MAX_UPLOAD {
                    return Err(invalid("The attachment exceeds the upload limit."));
                }
                batch.files.insert(temp.clone(), self.put_blob(data)?);
            }
        }
        let contents = serde_json::to_vec(batch)?;
        let mut bytes = format!("v1: {}", digest(&contents)).into_bytes();
        bytes.extend(contents);
        self.replace("pending", &bytes)
    }

    pub(super) fn hydrate(&self, job: &Job, batch: &Batch) -> io::Result<()> {
        if let Job::Upload { temp, bytes, .. } = job
            && bytes.get().is_none()
        {
            let hash = batch
                .files
                .get(temp)
                .ok_or_else(|| invalid("Attachment is missing."))?;
            let payload = self.blob(hash)?;
            if payload.len() as u64 > crate::paste::MAX_UPLOAD {
                return Err(invalid("The attachment exceeds the upload limit."));
            }
            let _ = bytes.set(Ok(payload.into()));
        }
        Ok(())
    }

    /// Discard or acknowledge by removing the commit point first. A crash
    /// during cleanup can leave an orphaned blob but cannot repeat a write.
    pub(super) fn clear(&self) -> io::Result<()> {
        match fs::remove_file(self.manifest()) {
            Ok(()) => self.sync_directory()?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        self.sweep(&Batch::default());
        Ok(())
    }

    pub(super) fn sweep(&self, batch: &Batch) {
        if let Ok(files) = fs::read_dir(&self.dir) {
            for file in files.flatten() {
                let name = file.file_name();
                let Some(hash) = name.to_str().and_then(|n| n.strip_prefix("data-")) else {
                    continue;
                };
                if hash.len() == 64
                    && hash.bytes().all(|b| b.is_ascii_hexdigit())
                    && batch.snapshot.as_deref() != Some(hash)
                    && !batch.files.values().any(|v| v == hash)
                {
                    let _ = fs::remove_file(file.path());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notion::{Kind, NewBlock, Parent, PropValue, Text};
    use serde_json::json;
    use std::sync::{Arc, OnceLock};

    fn attachment() -> Job {
        Job::Upload {
            kind: "file",
            name: "details.txt".into(),
            mime: "text/plain".into(),
            page: "home".into(),
            parent: "home".into(),
            at: Place::End,
            temp: "local-4".into(),
            bytes: Arc::new(OnceLock::from(Ok(Arc::from(b"example bytes".as_slice())))),
        }
    }

    #[test]
    fn every_write_variant_has_a_round_trip_and_reads_cannot_be_queued() {
        let block = || NewBlock::paragraph("Future paragraph");
        let jobs = [
            Job::Check {
                block: "b".into(),
                checked: true,
            },
            Job::Edit {
                block: "b".into(),
                kind: "heading_2",
                text: Text::plain("Title"),
            },
            Job::Append {
                page: "p".into(),
                parent: "p".into(),
                at: Place::Start,
                new: block(),
                temp: "local-1".into(),
            },
            Job::Replace {
                page: "p".into(),
                parent: "p".into(),
                at: Place::After("local-1".into()),
                new: block(),
                temp: "local-2".into(),
                old: "b".into(),
            },
            Job::Delete { block: "b".into() },
            Job::MovePage {
                id: "p".into(),
                to: "next".into(),
            },
            Job::SetCover {
                id: "p".into(),
                kind: Kind::Database,
                url: Some("https://example.com/image.jpg".into()),
            },
            attachment(),
            Job::RestoreBlock { id: "b".into() },
            Job::CreatePage {
                source: Some("ds".into()),
                parent: Parent::Database("db".into()),
                title_prop: "Project".into(),
                title: "Example".into(),
                temp: "local-5".into(),
            },
            Job::Rename {
                id: "p".into(),
                kind: Kind::Page,
                title_prop: "title".into(),
                title: "Renamed".into(),
            },
            Job::Trash {
                id: "p".into(),
                kind: Kind::Page,
            },
            Job::Restore {
                id: "p".into(),
                kind: Kind::Page,
            },
            Job::SetProp {
                page: "p".into(),
                name: "Approval".into(),
                kind: "multi_select".into(),
                value: PropValue::Many(vec!["A".into(), "B".into()]),
            },
            Job::SetIcon {
                id: "p".into(),
                kind: Kind::Page,
                emoji: Some("🍎".into()),
            },
            Job::Patch {
                block: "c".into(),
                body: json!({"equation":{"expression":"x=2"}}),
            },
            Job::Schema {
                view: Some("v".into()),
                db: "db".into(),
                source: "ds".into(),
                props: json!({"prop":{"name":"Next"}}),
            },
            Job::RemoveCover {
                id: "p".into(),
                kind: Kind::Page,
            },
            Job::AddComment {
                page: "p".into(),
                text: "Reply".into(),
                temp: "local-6".into(),
                block: true,
            },
            Job::EditComment {
                id: "local-6".into(),
                text: Text::plain("Second version"),
            },
            Job::DeleteComment {
                id: "local-6".into(),
            },
        ];
        for job in &jobs {
            assert!(job.is_write())
        }
        let expected = serde_json::to_value(&jobs).unwrap();
        let disk = Disk::acquire(folder("all-mutations").unwrap()).unwrap();
        let mut batch = Batch {
            pending: VecDeque::from(jobs),
            ..Default::default()
        };
        disk.save(&mut batch).unwrap();
        let restored = disk.read().unwrap();
        assert_eq!(serde_json::to_value(&restored.pending).unwrap(), expected);
        for job in &restored.pending {
            disk.hydrate(job, &restored).unwrap();
            if let Job::Upload { bytes, .. } = job {
                assert_eq!(bytes.wait().as_ref().unwrap().as_ref(), b"example bytes");
            }
        }
        assert!(serde_json::to_value(Job::Sync).is_err());
        assert!(serde_json::from_str::<Job>(r#""People""#).is_err());
        assert!(
            serde_json::from_str::<Job>(
                r#"{"Edit":{"block":"b","kind":"unrecognized","text":[]}}"#
            )
            .is_err()
        );
        disk.clear().unwrap();
    }

    #[test]
    fn verified_credential_handoff_preserves_attachments_and_never_joins_two_queues() {
        let a = folder("first-user").unwrap();
        let b = folder("workspace:destination").unwrap();
        let mut disk = Disk::acquire(a.clone()).unwrap();
        let mut batch = Batch {
            pending: VecDeque::from([attachment()]),
            phase: Phase::Paused("reconnect".into()),
            ..Default::default()
        };
        disk.snapshot(&mut batch, &crate::App::demo().recovery())
            .unwrap();
        disk.save(&mut batch).unwrap();
        {
            let other = Disk::acquire(b.clone()).unwrap();
            let mut active = Batch {
                pending: VecDeque::from([Job::Delete {
                    block: "different".into(),
                }]),
                ..Default::default()
            };
            other.save(&mut active).unwrap();
            assert!(disk.rebind("workspace:destination", &batch).is_err());
        }
        assert!(disk.rebind("workspace:destination", &batch).is_err());
        assert!(a.join("pending").exists());
        {
            let other = Disk::acquire(b.clone()).unwrap();
            assert!(matches!(
                other.read().unwrap().pending.front(),
                Some(Job::Delete { .. })
            ));
            other.clear().unwrap();
        }
        disk.rebind("workspace:destination", &batch).unwrap();
        assert!(!a.join("pending").exists() && b.join("pending").exists());
        let restored = disk.read().unwrap();
        assert!(disk.restore(&restored).unwrap().is_some());
        assert!(matches!(restored.phase, Phase::Paused(_)));
        disk.hydrate(&restored.pending[0], &restored).unwrap();
        disk.clear().unwrap();
        assert_eq!(
            fs::read_dir(b).unwrap().count(),
            1,
            "only the lock file remains"
        );
    }

    #[test]
    fn a_torn_replacement_never_obscures_the_last_commit_and_corruption_is_detected() {
        let disk = Disk::acquire(folder("torn-write").unwrap()).unwrap();
        let mut batch = Batch {
            pending: VecDeque::from([attachment()]),
            ..Default::default()
        };
        disk.save(&mut batch).unwrap();
        fs::write(disk.dir.join("next.tmp"), b"incomplete replacement").unwrap();
        let restored = disk.read().unwrap();
        let blob = disk.dir.join(format!("data-{}", restored.files["local-4"]));
        fs::write(blob, b"wrong bytes").unwrap();
        assert!(disk.hydrate(&restored.pending[0], &restored).is_err());
        let mut manifest = fs::read(disk.manifest()).unwrap();
        let offset = manifest.len() - 2;
        manifest[offset] ^= 1;
        fs::write(disk.manifest(), manifest).unwrap();
        assert!(disk.read().is_err());
    }
}
