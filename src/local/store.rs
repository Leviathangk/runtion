//! One SQLx connection owned by a background writer. The UI can wait for
//! local commits on quit without waiting for a file provider or the network.
use super::cloud::Binding;
use super::model::{Heads, Revision, new_id, valid_id};
use crate::session::Drafts;
use futures_lite::future::block_on;
use sha2::{Digest, Sha256};
use sqlx::sqlite::{SqliteConnectOptions, SqliteConnection, SqliteJournalMode, SqliteSynchronous};
use sqlx::{Connection, Row};
use std::collections::BTreeMap;
use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::Duration;

pub(super) type Files = BTreeMap<String, Arc<[u8]>>;
pub(super) type Result<T> = std::result::Result<T, String>;
pub(super) type Answer<T> = mpsc::Receiver<Result<T>>;
type Reply<T> = mpsc::Sender<Result<T>>;
type DbResult<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

pub(super) struct Contents {
    pub device: String,
    pub pages: Heads,
    pub drafts: Drafts,
    pub binding: Option<Binding>,
}

#[derive(Default, Clone)]
pub(super) struct Batch {
    pub pages: Heads,
    pub files: Files,
    pub drafts: Option<Drafts>,
    pub binding: Option<Option<Binding>>,
}

impl Batch {
    pub fn is_empty(&self) -> bool {
        self.pages.is_empty()
            && self.files.is_empty()
            && self.drafts.is_none()
            && self.binding.is_none()
    }
}

enum Task {
    Commit(Arc<Batch>, Reply<()>),
    Read(String, Reply<Arc<[u8]>>),
    Reload(Reply<Contents>),
    Stop,
}
pub(super) struct Store {
    tx: mpsc::Sender<Task>,
    closed: mpsc::Receiver<()>,
    pub path: PathBuf,
}

impl Drop for Store {
    fn drop(&mut self) {
        if self.tx.send(Task::Stop).is_ok() {
            let _ = self.closed.recv_timeout(Duration::from_secs(3));
        }
    }
}

fn display(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn secure_file(path: &Path) -> DbResult<File> {
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    Ok(options.open(path)?)
}

fn lease(path: &Path) -> DbResult<File> {
    let mut dir = std::fs::DirBuilder::new();
    dir.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        dir.mode(0o700);
    }
    dir.create(path.parent().ok_or("Missing local workspace folder.")?)?;
    let lease = secure_file(&path.with_extension("lock"))?;
    lease.try_lock().map_err(|e| match e {
        std::fs::TryLockError::WouldBlock => {
            "This local workspace is already open in another Produktive window.".to_owned()
        }
        std::fs::TryLockError::Error(e) => display(e),
    })?;
    drop(secure_file(path)?);
    Ok(lease)
}

async fn connect(path: &Path) -> DbResult<(Option<File>, SqliteConnection, Contents)> {
    let (lease, options) = if cfg!(any(test, debug_assertions, feature = "tooling"))
        && path == Path::new(":memory:")
    {
        (None, SqliteConnectOptions::new().in_memory(true))
    } else {
        (
            Some(lease(path)?),
            SqliteConnectOptions::new().filename(path),
        )
    };
    let mut db = SqliteConnection::connect_with(
        &options
            .busy_timeout(Duration::from_secs(2))
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Full)
            .foreign_keys(true),
    )
    .await?;
    let version: i64 = sqlx::query_scalar("PRAGMA user_version")
        .fetch_one(&mut db)
        .await?;
    match version {
        0 => {
            let mut tx = db.begin().await?;
            sqlx::query(
                "CREATE TABLE metadata (name TEXT PRIMARY KEY NOT NULL, value TEXT NOT NULL)",
            )
            .execute(&mut *tx)
            .await?;
            sqlx::query(
                "CREATE TABLE pages (
                id TEXT PRIMARY KEY NOT NULL, title TEXT NOT NULL,
                created INTEGER NOT NULL, deleted INTEGER NOT NULL CHECK(deleted IN (0,1)),
                revision TEXT NOT NULL CHECK(json_valid(revision))
            )",
            )
            .execute(&mut *tx)
            .await?;
            sqlx::query(
                "CREATE TABLE attachments (
                id TEXT PRIMARY KEY NOT NULL, digest BLOB NOT NULL, bytes BLOB NOT NULL
            )",
            )
            .execute(&mut *tx)
            .await?;
            sqlx::query("INSERT INTO metadata (name, value) VALUES ('device', ?)")
                .bind(new_id())
                .execute(&mut *tx)
                .await?;
            sqlx::query("PRAGMA user_version = 1")
                .execute(&mut *tx)
                .await?;
            tx.commit().await?;
        }
        1 => {}
        _ => return Err("This workspace needs a newer version of Produktive.".into()),
    }
    let contents = read(&mut db).await?;
    Ok((lease, db, contents))
}

async fn read(db: &mut SqliteConnection) -> DbResult<Contents> {
    let device: String = sqlx::query_scalar("SELECT value FROM metadata WHERE name='device'")
        .fetch_one(&mut *db)
        .await?;
    if !valid_id(&device) {
        return Err("Invalid local device ID.".into());
    }
    let mut pages = Heads::new();
    let mut stream = sqlx::query("SELECT id, revision FROM pages").fetch(&mut *db);
    use futures_lite::StreamExt;
    while let Some(row) = stream.next().await {
        let row = row?;
        let r: Revision = serde_json::from_str(row.try_get("revision")?)?;
        r.validate()?;
        if row.try_get::<&str, _>("id")? != r.id {
            return Err("Mismatched local page ID.".into());
        }
        pages.insert(r.id.clone(), Arc::new(r));
    }
    drop(stream);
    let drafts: Option<String> =
        sqlx::query_scalar("SELECT value FROM metadata WHERE name = 'drafts'")
            .fetch_optional(&mut *db)
            .await?;
    let binding: Option<String> =
        sqlx::query_scalar("SELECT value FROM metadata WHERE name = 'icloud'")
            .fetch_optional(&mut *db)
            .await?;
    Ok(Contents {
        device,
        pages,
        drafts: drafts
            .as_deref()
            .map(serde_json::from_str)
            .transpose()?
            .unwrap_or_default(),
        binding: binding.as_deref().map(serde_json::from_str).transpose()?,
    })
}

async fn commit(db: &mut SqliteConnection, batch: &Batch) -> DbResult<()> {
    let mut tx = db.begin().await?;
    for (id, bytes) in &batch.files {
        if !valid_id(id) || bytes.len() as u64 > crate::paste::MAX_UPLOAD {
            return Err("Invalid local attachment.".into());
        }
        let digest = Sha256::digest(bytes.as_ref()).to_vec();
        let changed = sqlx::query(
            "INSERT INTO attachments(id,digest,bytes) VALUES (?,?,?)
            ON CONFLICT(id) DO UPDATE SET bytes=excluded.bytes WHERE digest=excluded.digest",
        )
        .bind(id)
        .bind(digest)
        .bind(bytes.as_ref())
        .execute(&mut *tx)
        .await?;
        if changed.rows_affected() != 1 {
            return Err("Conflicting local attachment. The original was kept.".into());
        }
    }
    for (id, rev) in &batch.pages {
        rev.validate()?;
        if rev.id != *id {
            return Err("Mismatched page key.".into());
        }
        let title = rev.page.as_ref().map_or("", |p| p.doc.title.as_str());
        sqlx::query("INSERT INTO pages(id,title,created,deleted,revision) VALUES(?,?,?,?,?)
            ON CONFLICT(id) DO UPDATE SET title=excluded.title,deleted=excluded.deleted,revision=excluded.revision")
            .bind(id).bind(title).bind(rev.created).bind(rev.page.is_none()).bind(serde_json::to_string(&**rev)?)
            .execute(&mut *tx).await?;
    }
    if let Some(drafts) = &batch.drafts {
        sqlx::query("INSERT OR REPLACE INTO metadata(name,value) VALUES ('drafts',?)")
            .bind(serde_json::to_string(drafts)?)
            .execute(&mut *tx)
            .await?;
    }
    if let Some(link) = &batch.binding {
        if let Some(link) = link {
            sqlx::query("INSERT OR REPLACE INTO metadata(name,value) VALUES ('icloud',?)")
                .bind(serde_json::to_string(link)?)
                .execute(&mut *tx)
                .await?;
        } else {
            sqlx::query("DELETE FROM metadata WHERE name='icloud'")
                .execute(&mut *tx)
                .await?;
        }
    }
    tx.commit().await?;
    Ok(())
}

pub(super) async fn attachment(db: &mut SqliteConnection, id: &str) -> DbResult<Arc<[u8]>> {
    let row = sqlx::query("SELECT digest, bytes FROM attachments WHERE id=?")
        .bind(id)
        .fetch_one(db)
        .await?;
    let bytes: &[u8] = row.try_get("bytes")?;
    let hash: &[u8] = row.try_get("digest")?;
    if hash != &Sha256::digest(bytes)[..] {
        return Err("This attachment is damaged.".into());
    }
    Ok(bytes.into())
}

pub(super) async fn reader(path: &Path) -> DbResult<SqliteConnection> {
    Ok(
        SqliteConnection::connect_with(&SqliteConnectOptions::new().filename(path).read_only(true))
            .await?,
    )
}

impl Store {
    pub fn open(path: PathBuf, wake: rune::Waker) -> Result<Answer<(Store, Contents)>> {
        let (ready, rx) = mpsc::channel();
        let (tx, tasks) = mpsc::channel();
        let (close, closed) = mpsc::channel();
        std::thread::Builder::new()
            .name("produktive-sqlite".into())
            .spawn(move || {
                let (lease, mut db, contents) = match block_on(connect(&path)) {
                    Ok(open) => open,
                    Err(e) => {
                        let _ = ready.send(Err(display(e)));
                        wake();
                        return;
                    }
                };
                let store = Store { tx, closed, path };
                if let Err(mpsc::SendError(Ok((store, _)))) = ready.send(Ok((store, contents))) {
                    // The opening window was closed before activation.
                    drop(close);
                    drop(store);
                    return;
                }
                wake();
                for task in tasks {
                    match task {
                        Task::Stop => break,
                        Task::Read(id, reply) => {
                            let _ = reply.send(block_on(attachment(&mut db, &id)).map_err(display));
                        }
                        Task::Commit(batch, reply) => {
                            let _ = reply.send(block_on(commit(&mut db, &batch)).map_err(display));
                        }
                        Task::Reload(reply) => {
                            let _ = reply.send(block_on(read(&mut db)).map_err(display));
                        }
                    }
                    wake();
                }
                let _ = block_on(db.close());
                drop(lease);
                let _ = close.send(());
            })
            .map_err(display)?;
        Ok(rx)
    }

    fn send<T>(&self, make: impl FnOnce(Reply<T>) -> Task) -> Answer<T> {
        let (tx, rx) = mpsc::channel();
        let _ = self.tx.send(make(tx));
        rx
    }
    pub fn save(&self, batch: Arc<Batch>) -> Answer<()> {
        self.send(|reply| Task::Commit(batch, reply))
    }
    pub fn reload(&self) -> Answer<Contents> {
        self.send(Task::Reload)
    }
    pub fn file(&self, id: String) -> Answer<Arc<[u8]>> {
        self.send(|reply| Task::Read(id, reply))
    }
}

/// A Save dialog can point at the library itself. Protect SQLite and its
/// live companion files, and replace the destination only after a full write.
pub(super) fn export(database: &Path, destination: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    let folder = destination.parent().ok_or("Choose a destination folder.")?;
    let name = destination.file_name().ok_or("Choose a file name.")?;
    let database_dir = database.parent().ok_or("Invalid database location.")?;
    if folder.canonicalize().map_err(display)? == database_dir.canonicalize().map_err(display)? {
        let file = name.to_string_lossy().to_lowercase();
        let db = database
            .file_name()
            .ok_or("Missing database name.")?
            .to_string_lossy()
            .to_lowercase();
        let lock = database.with_extension("lock");
        if file == db
            || file.starts_with(&format!("{db}-"))
            || lock
                .file_name()
                .is_some_and(|s| s.to_string_lossy().eq_ignore_ascii_case(&file))
        {
            return Err("Choose a location outside the active database.".to_string());
        }
    }
    let tmp = folder.join(format!(".produktive-{}.tmp", new_id()));
    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut output = options.open(&tmp).map_err(display)?;
    let result = (|| {
        output.write_all(bytes)?;
        output.sync_all()?;
        drop(output);
        std::fs::rename(&tmp, destination)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(tmp);
    }
    result.map_err(display)
}
