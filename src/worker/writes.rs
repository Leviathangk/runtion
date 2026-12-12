//! The local queue and HTTP sender run independently. A slow request cannot
//! prevent the next edit, or the window closing, from reaching local storage.
use super::outbox::{self, Batch, Disk, Phase, Receipt};
use super::{Client, Done, Inbox, Job, Waker, run};
use crate::{notion, session::Recovery};
use std::collections::HashMap;
use std::io;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

const UNCERTAIN: &str = "Save outcome unknown. Check Notion before retrying to avoid a duplicate.";
const FLUSH_LIMIT: Duration = Duration::from_secs(3);

#[derive(Default)]
struct State {
    count: AtomicUsize,
    waiting: AtomicBool,
    paused: AtomicBool,
    closing: AtomicBool,
    stopped: AtomicBool,
}

type Reply = mpsc::Sender<Result<(), String>>;
enum Command {
    Enqueue(Job),
    Completed(Job, Box<Option<Done>>),
    Retry(Arc<Client>),
    Reconnected,
    Rebind(String, Reply),
    Checkpoint(Box<Recovery>, Reply),
    Discard(Reply),
    Continue,
    Stop,
}

pub(super) struct Writer {
    tx: mpsc::Sender<Command>,
    state: Arc<State>,
    durable: bool,
    unavailable: bool,
    finished: mpsc::Receiver<()>,
}

impl Drop for Writer {
    fn drop(&mut self) {
        self.state.closing.store(true, SeqCst);
        if !self.state.stopped.swap(true, SeqCst) && self.tx.send(Command::Stop).is_ok() {
            // Release the workspace lease before a second window can reopen it.
            // No HTTP thread is joined here.
            let _ = self.finished.recv_timeout(FLUSH_LIMIT);
        }
    }
}

impl Writer {
    pub(super) fn start(
        client: Arc<Client>,
        done: Arc<Mutex<Inbox>>,
        wake: Waker,
        scope: Option<&str>,
    ) -> Self {
        let (tx, rx) = mpsc::channel();
        let (finish, finished) = mpsc::channel();
        let state = Arc::<State>::default();
        let mut writer = Self {
            tx,
            state: state.clone(),
            durable: scope.is_some(),
            unavailable: false,
            finished,
        };
        let report = |e: String| {
            done.lock()
                .expect("worker results")
                .push(Done::QueueUnavailable(e));
            wake();
        };
        let (disk, batch, snapshot) = match load(scope) {
            Ok(data) => data,
            Err(error) => {
                writer.unavailable = true;
                report(error.to_string());
                return writer;
            }
        };
        state.count.store(batch.pending.len(), SeqCst);
        let (request, work) = mpsc::channel::<(Arc<Client>, Job)>();
        let response = writer.tx.clone();
        let network = std::thread::Builder::new()
            .name("produktive-writes".into())
            .spawn(move || {
                for (client, mut job) in work {
                    let answer = run(&client, &mut job);
                    if response
                        .send(Command::Completed(job, Box::new(answer)))
                        .is_err()
                    {
                        break;
                    }
                }
            });
        if let Err(e) = network {
            writer.unavailable = true;
            report(e.to_string());
            return writer;
        }
        let mut queue = Queue {
            client,
            done: done.clone(),
            wake: wake.clone(),
            state,
            disk,
            batch,
            ids: HashMap::new(),
            missing: HashMap::new(),
            request,
            busy: false,
            removal: None,
            storage_failure: false,
            wait: 2,
            retry_at: None,
        };
        queue.resume(snapshot);
        let local = std::thread::Builder::new()
            .name("produktive-outbox".into())
            .spawn(move || {
                queue.drain(rx);
                // Dropping the queue releases the file lock.
                drop(queue);
                let _ = finish.send(());
            });
        if let Err(e) = local {
            writer.unavailable = true;
            report(e.to_string());
        }
        writer
    }

    pub(super) fn send(&self, job: Job) -> bool {
        self.state.count.fetch_add(1, SeqCst);
        if self.tx.send(Command::Enqueue(job)).is_err() {
            self.state.count.fetch_sub(1, SeqCst);
            return false;
        }
        true
    }

    pub(super) fn unavailable(&self) -> bool {
        self.unavailable
    }

    pub(super) fn paused(&self) -> bool {
        self.state.paused.load(SeqCst)
    }

    pub(super) fn reconnected(&self) {
        let _ = self.tx.send(Command::Reconnected);
    }

    pub(super) fn retry(&self, client: Arc<Client>) -> bool {
        self.state.paused.swap(false, SeqCst) && self.tx.send(Command::Retry(client)).is_ok()
    }

    #[cfg(test)]
    pub(super) fn waiting(&self) -> Option<usize> {
        self.state
            .waiting
            .load(SeqCst)
            .then(|| self.state.count.load(SeqCst))
    }

    pub(super) fn idle(&self) -> bool {
        self.state.count.load(SeqCst) == 0 && !self.paused()
    }

    /// Return the previous state. Rune may report a single quit through
    /// the request, close and quit hooks on the same window.
    pub(super) fn set_closing(&self, closing: bool) -> bool {
        let was_closing = self.state.closing.swap(closing, SeqCst);
        if was_closing && !closing {
            let _ = self.tx.send(Command::Continue);
        }
        was_closing
    }

    fn local(&self, make: impl FnOnce(Reply) -> Command) -> Result<(), String> {
        let (tx, rx) = mpsc::channel();
        self.tx
            .send(make(tx))
            .map_err(|_| "The local queue stopped.".to_string())?;
        rx.recv_timeout(FLUSH_LIMIT)
            .map_err(|_| "The local queue has not finished writing.".to_string())?
    }

    pub(super) fn checkpoint(&self, snapshot: Recovery) -> Result<(), String> {
        if !self.durable || self.unavailable {
            return Err("Local storage is unavailable.".into());
        }
        self.local(|reply| Command::Checkpoint(Box::new(snapshot), reply))
    }

    pub(super) fn rebind(&self, scope: String) -> Result<(), String> {
        self.local(|reply| Command::Rebind(scope, reply))
    }

    pub(super) fn discard(&self) -> Result<(), String> {
        self.local(Command::Discard)?;
        self.state.stopped.store(true, SeqCst);
        let _ = self.finished.recv_timeout(FLUSH_LIMIT);
        Ok(())
    }
}

fn load(scope: Option<&str>) -> io::Result<(Option<Disk>, Batch, Option<Recovery>)> {
    let Some(scope) = scope else {
        return Ok((None, Batch::default(), None));
    };
    let disk = Disk::acquire(outbox::folder(scope)?)?;
    let batch = disk.read()?;
    let snapshot = disk.restore(&batch)?;
    disk.sweep(&batch);
    Ok((Some(disk), batch, snapshot))
}

struct Queue {
    client: Arc<Client>,
    done: Arc<Mutex<Inbox>>,
    wake: Waker,
    state: Arc<State>,
    disk: Option<Disk>,
    batch: Batch,
    ids: HashMap<String, String>,
    missing: HashMap<String, notion::Place>,
    request: mpsc::Sender<(Arc<Client>, Job)>,
    busy: bool,
    removal: Option<Done>,
    storage_failure: bool,
    wait: u64,
    retry_at: Option<Instant>,
}

impl Queue {
    fn post(&self, result: Done) {
        self.done.lock().expect("worker results").push(result);
        (self.wake)();
    }

    /// Restore the optimistic pages before the first cached read or response.
    /// A replay will never use IDs issued by a different credential.
    fn resume(&mut self, snapshot: Option<Recovery>) {
        if self.batch.pending.is_empty() {
            return;
        }
        let floor = self
            .batch
            .pending
            .iter()
            .filter_map(Job::temp)
            .chain(self.batch.receipts.iter().map(Receipt::temp))
            .filter_map(|s| s.strip_prefix("local-")?.parse::<u64>().ok())
            .max()
            .unwrap_or(0);
        let restore = snapshot.is_some();
        self.post(Done::Recovered {
            snapshot: snapshot.map(Box::new),
            floor,
        });
        for receipt in &self.batch.receipts {
            receipt.record(&mut self.ids, &mut self.missing);
            if restore && let Some(delivered) = receipt.clone().delivered() {
                self.post(delivered);
            }
        }
        if matches!(self.batch.phase, Phase::Sending) {
            // The previous process might have exited between a create
            // reaching the server and the reply reaching this machine.
            self.batch.phase = Phase::Paused(UNCERTAIN.into());
        }
        if let Phase::Paused(error) = &self.batch.phase {
            self.state.paused.store(true, SeqCst);
            self.post(Done::WriteFailed(error.clone()));
        }
    }

    fn drain(&mut self, rx: mpsc::Receiver<Command>) {
        self.advance();
        let mut next = None;
        loop {
            let cmd = if let Some(c) = next.take() {
                c
            } else if let Some(at) = self.retry_at {
                match rx.recv_timeout(at.saturating_duration_since(Instant::now())) {
                    Ok(c) => c,
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        self.retry_at = None;
                        self.advance();
                        continue;
                    }
                }
            } else {
                let Ok(c) = rx.recv() else { break };
                c
            };
            match cmd {
                Command::Enqueue(job) => {
                    self.enqueue(job);
                    // Coalesce a burst such as a multiline paste into one disk
                    // commit. Never cross a network result or a close barrier.
                    while let Ok(command) = rx.try_recv() {
                        match command {
                            Command::Enqueue(job) => self.enqueue(job),
                            other => {
                                next = Some(other);
                                break;
                            }
                        }
                    }
                    self.persist();
                }
                Command::Completed(job, answer) => self.completed(job, *answer),
                Command::Reconnected => {
                    // Verification fixes authentication, but only an explicit
                    // retry may resume a rejected write. Remember that distinction.
                    if let Phase::Paused(error) = &mut self.batch.phase
                        && error.contains(notion::AUTH_ERROR)
                    {
                        *error = error.replace(notion::AUTH_ERROR, super::RECONNECTED);
                        self.persist();
                    }
                }
                Command::Retry(client) => {
                    self.client = client;
                    let repair = self.storage_failure;
                    self.storage_failure = false;
                    if !repair {
                        self.batch.phase = Phase::Ready;
                    }
                    self.retry_at = None;
                    self.wait = 2;
                    if self.persist() {
                        if let Phase::Paused(error) = &self.batch.phase {
                            // Fixing a disk error is not permission to repeat
                            // an ambiguous server-side creation.
                            self.state.paused.store(true, SeqCst);
                            self.post(Done::WriteFailed(error.clone()));
                        } else if self.batch.pending.is_empty() {
                            self.post(Done::Written);
                        }
                    }
                }
                Command::Continue => {}
                Command::Rebind(scope, reply) => {
                    let result = if self.busy || self.storage_failure {
                        Err("The previous request has not been settled locally.".to_string())
                    } else if let Some(disk) = &mut self.disk {
                        disk.rebind(&scope, &self.batch).map_err(|e| e.to_string())
                    } else {
                        Ok(())
                    };
                    let _ = reply.send(result);
                }
                Command::Checkpoint(snapshot, reply) => {
                    let result = self.checkpoint(&snapshot);
                    let _ = reply.send(result);
                }
                Command::Discard(reply) => {
                    let result = if self.busy {
                        Err("A request is still in progress.".into())
                    } else {
                        self.disk
                            .as_ref()
                            .map_or(Ok(()), Disk::clear)
                            .map_err(|e| e.to_string())
                    };
                    let ok = result.is_ok();
                    let _ = reply.send(result);
                    if ok {
                        break;
                    }
                }
                Command::Stop => break,
            }
            self.advance();
        }
    }

    fn checkpoint(&mut self, snapshot: &Recovery) -> Result<(), String> {
        let Some(disk) = &self.disk else {
            return Err("The queue is not persistent.".into());
        };
        disk.snapshot(&mut self.batch, snapshot)
            .and_then(|_| disk.save(&mut self.batch))
            .map_err(|e| e.to_string())?;
        disk.sweep(&self.batch);
        Ok(())
    }

    fn pause_storage(&mut self, error: impl std::fmt::Display) {
        if !self.storage_failure {
            self.storage_failure = true;
            self.state.paused.store(true, SeqCst);
            self.post(Done::WriteFailed(format!(
                "Couldn’t save changes on this computer. {error}"
            )));
        }
    }

    fn persist(&mut self) -> bool {
        if let Some(disk) = &self.disk
            && let Err(error) = disk.save(&mut self.batch)
        {
            self.pause_storage(error);
            return false;
        }
        true
    }

    fn enqueue(&mut self, job: Job) {
        let Some(job) = self.resolve(job) else {
            self.finish(None);
            return;
        };
        if let Job::Upload {
            bytes,
            temp,
            at,
            name,
            ..
        } = &job
            && let Err(error) = bytes.wait()
        {
            let receipt = Receipt::Missing {
                temp: temp.clone(),
                at: at.clone(),
            };
            self.record(receipt);
            self.finish(Some(Done::UploadFailed {
                temp: temp.clone(),
                name: name.clone(),
                error: error.clone(),
            }));
            return;
        }
        self.batch.pending.push_back(job);
    }

    fn advance(&mut self) {
        if self.busy
            || self.storage_failure
            || self.retry_at.is_some()
            || self.state.closing.load(SeqCst)
            || matches!(self.batch.phase, Phase::Paused(_))
        {
            return;
        }
        while let Some(first) = self.batch.pending.front() {
            if let Some(disk) = &self.disk
                && let Err(error) = disk.hydrate(first, &self.batch)
            {
                self.pause_storage(error);
                return;
            }
            let Some(job) = self.resolve(first.clone()).filter(|job| {
                !matches!(job, Job::EditComment { id, .. } | Job::DeleteComment { id } if id.starts_with("local-"))
            }) else {
                self.batch.pending.pop_front();
                self.finish(None);
                if self.storage_failure {
                    return;
                }
                continue;
            };
            if job.creates() {
                self.batch.phase = Phase::Sending;
                if !self.persist() {
                    return;
                }
            }
            if self.request.send((self.client.clone(), job)).is_err() {
                self.pause_storage("The network worker stopped.");
                return;
            }
            self.busy = true;
            return;
        }
    }

    /// Resolve at enqueue time as well as dispatch. An unreadable attachment
    /// can be gone from the journal before the next edit reaches this thread.
    fn resolve(&self, mut job: Job) -> Option<Job> {
        match &mut job {
            Job::Append { at, .. } | Job::Replace { at, .. } | Job::Upload { at, .. } => {
                // A sequence of failed files still has one original position.
                for _ in 0..self.missing.len() {
                    let notion::Place::After(id) = at else { break };
                    let Some(place) = self.missing.get(id) else {
                        break;
                    };
                    *at = place.clone();
                }
            }
            Job::Delete { block } | Job::RestoreBlock { id: block }
                if self.missing.contains_key(block) =>
            {
                return None;
            }
            _ => {}
        }
        Some(job.resolve(&self.ids))
    }

    fn record(&mut self, receipt: Receipt) {
        receipt.record(&mut self.ids, &mut self.missing);
        self.batch.receipts.push(receipt);
    }

    fn completed(&mut self, job: Job, mut answer: Option<Done>) {
        self.busy = false;
        self.batch.phase = Phase::Ready;
        // The transfer is complete. Commit the file ID before appending
        // a visible block, even if the rest of the queue is offline.
        if matches!(self.batch.pending.front(), Some(Job::Upload { .. }))
            && matches!(job, Job::Append { .. })
        {
            self.batch.pending[0] = job;
            self.persist();
            return;
        }
        let failure = answer.as_ref().and_then(Done::error);
        let uncertain = job.creates() && failure.is_some_and(notion::uncertain);
        if !uncertain && failure.is_some_and(notion::is_transient) {
            self.retry_at = Some(Instant::now() + Duration::from_secs(self.wait));
            self.wait = (self.wait * 2).min(30);
            self.persist();
            if !self.state.waiting.swap(true, SeqCst) {
                self.post(Done::Waiting);
            }
            return;
        }
        self.state.waiting.store(false, SeqCst);
        self.wait = 2;
        if let Some(error) = failure {
            let error = if uncertain {
                UNCERTAIN.to_string()
            } else {
                error.to_owned()
            };
            let result = if let Some(Done::Placed { page, temp, block }) = self.removal.take() {
                Done::RemovalFailed {
                    page,
                    temp,
                    block,
                    error: error.clone(),
                }
            } else if uncertain
                || matches!(
                    answer,
                    Some(Done::Commented { .. } | Done::UploadFailed { .. })
                )
            {
                Done::WriteFailed(error.clone())
            } else {
                answer.expect("a refused write has a reply")
            };
            self.batch.phase = Phase::Paused(if matches!(result, Done::RemovalFailed { .. }) {
                format!("The replacement was saved. Retry removes only the original. {error}")
            } else {
                error
            });
            self.state.paused.store(true, SeqCst);
            self.persist();
            self.post(result);
            return;
        }
        match &answer {
            Some(Done::Placed { temp, block, page }) => {
                self.record(Receipt::Block {
                    temp: temp.clone(),
                    page: page.clone(),
                    block: block.clone(),
                });
                if let Job::Replace { old, .. } = job {
                    // The append committed. Never retry it after a failed removal.
                    self.batch.pending[0] = Job::Delete { block: old };
                    self.removal = answer;
                    self.persist();
                    return;
                }
            }
            Some(Done::Created { temp, item }) => self.record(Receipt::Page {
                temp: temp.clone(),
                item: item.clone(),
            }),
            Some(Done::Commented {
                page,
                temp,
                comment: Ok(c),
            }) => self.record(Receipt::Comment {
                temp: temp.clone(),
                page: page.clone(),
                comment: c.clone(),
            }),
            _ => {}
        }
        if self.removal.is_some() {
            answer = self.removal.take();
        }
        self.batch.pending.pop_front();
        self.finish(answer);
    }

    fn finish(&mut self, answer: Option<Done>) {
        self.persist();
        // Keep publication of receipts atomic with observing an idle writer.
        let mut done = self.done.lock().expect("worker results");
        if let Some(d) = answer {
            done.push(d);
        }
        if self.state.count.fetch_sub(1, SeqCst) == 1 && !self.storage_failure {
            done.push(Done::Written);
        }
        drop(done);
        (self.wake)();
    }
}

impl Receipt {
    fn record(
        &self,
        ids: &mut HashMap<String, String>,
        missing: &mut HashMap<String, notion::Place>,
    ) {
        let id = match self {
            Self::Block { block, .. } => &block.id,
            Self::Page { item, .. } => &item.id,
            Self::Comment { comment, .. } => &comment.id,
            Self::Missing { temp, at } => {
                missing.insert(temp.clone(), at.clone());
                return;
            }
        };
        ids.insert(self.temp().to_owned(), id.clone());
    }
}

impl Job {
    fn temp(&self) -> Option<&str> {
        match self {
            Job::Append { temp, .. }
            | Job::Replace { temp, .. }
            | Job::Upload { temp, .. }
            | Job::CreatePage { temp, .. }
            | Job::AddComment { temp, .. } => Some(temp),
            _ => None,
        }
    }

    fn creates(&self) -> bool {
        matches!(
            self,
            Job::Append { .. }
                | Job::Replace { .. }
                | Job::CreatePage { .. }
                | Job::AddComment { .. }
                | Job::Schema { .. }
        )
    }
}

impl Done {
    fn error(&self) -> Option<&str> {
        match self {
            Self::WriteFailed(e)
            | Self::CreateFailed { error: e, .. }
            | Self::UploadFailed { error: e, .. }
            | Self::Commented {
                comment: Err(e), ..
            }
            | Self::Schema { error: Some(e), .. } => Some(e),
            _ => None,
        }
    }
}
