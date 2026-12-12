//! Order competing reads at delivery time. A response already sitting in the
//! inbox can still become stale before the next UI frame.
use super::{Done, Job};
use std::collections::HashMap;

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
enum Resource {
    Workspace,
    Document(String),
    View(String),
    Thread(String),
    Children(String),
    Inline(String),
}

#[derive(Clone)]
pub(super) struct Ticket {
    resource: Option<Resource>,
    request: u64,
    revision: u64,
    overlapping_write: bool,
}

#[derive(Default)]
pub(super) struct Inbox {
    request: u64,
    revision: u64,
    invalid_through: u64,
    latest: HashMap<Resource, u64>,
    results: Vec<(Option<Ticket>, Done)>,
}

impl Inbox {
    pub(super) fn invalidate_reads(&mut self) {
        self.invalid_through = self.request;
        self.latest.clear();
    }

    pub(super) fn write_started(&mut self) {
        self.revision += 1;
        // A later batch now owns the final acknowledgement.
        self.results.retain(|(_, d)| !matches!(d, Done::Written));
    }

    pub(super) fn begin(&mut self, job: &Job, overlapping_write: bool) -> Ticket {
        let resource = match job {
            Job::Sync => Some(Resource::Workspace),
            Job::Open { id, .. } | Job::Refresh { id, .. } => Some(Resource::Document(id.clone())),
            Job::QueryView { db, .. } => Some(Resource::View(db.clone())),
            Job::Comments { page } => Some(Resource::Thread(page.clone())),
            Job::Children { block, .. } => Some(Resource::Children(block.clone())),
            Job::Inline { id } => Some(Resource::Inline(id.clone())),
            _ => None,
        };
        self.request += 1;
        if let Some(key) = &resource {
            self.latest.insert(key.clone(), self.request);
        }
        Ticket {
            resource,
            request: self.request,
            revision: self.revision,
            overlapping_write,
        }
    }

    pub(super) fn push(&mut self, d: Done) {
        self.results.push((None, d));
    }

    pub(super) fn post(&mut self, ticket: &Ticket, d: Done) {
        self.results.push((Some(ticket.clone()), d));
    }

    /// Only write replies lack a read ticket. At close we cannot wait for
    /// network activity, but we can still apply completed writes in order.
    pub(super) fn take_writes(&mut self) -> Vec<Done> {
        self.results
            .extract_if(.., |(ticket, _)| ticket.is_none())
            .map(|(_, d)| d)
            .collect()
    }

    pub(super) fn take(&mut self) -> Vec<Done> {
        let mut current = Vec::new();
        for (ticket, d) in self.results.drain(..) {
            if let Some(ticket) = ticket {
                if ticket.request <= self.invalid_through {
                    continue;
                }
                if let Some(key) = &ticket.resource
                    && self.latest.get(key) != Some(&ticket.request)
                    && !matches!(d, Done::CachedSession { .. })
                {
                    continue;
                }
                if (ticket.revision != self.revision || ticket.overlapping_write)
                    && matches!(
                        d,
                        Done::Synced { .. }
                            | Done::Opened { .. }
                            | Done::Inline { .. }
                            | Done::ViewRows { .. }
                            | Done::ViewLoaded { .. }
                            | Done::Comments { .. }
                            | Done::BlockComments(_)
                            | Done::Children { .. }
                    )
                {
                    current.push(Done::Stale(Box::new(d)));
                    continue;
                }
            }
            current.push(d);
        }
        current
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Kind, demo};

    #[test]
    fn a_queued_read_cannot_overtake_a_write_or_a_later_request() {
        let mut inbox = Inbox::default();
        let open = Job::Open {
            view: None,
            seq: 1,
            id: "home".into(),
            kind: Kind::Page,
        };
        let answer = || Done::Opened {
            seq: 1,
            doc: demo::doc("home").unwrap(),
        };
        let first = inbox.begin(&open, false);
        inbox.post(&first, answer());
        let next = inbox.begin(&open, false);
        assert!(inbox.take().is_empty());
        inbox.post(&next, answer());
        inbox.write_started();
        assert!(matches!(inbox.take().as_slice(), [Done::Stale(_)]));
        let during = inbox.begin(&open, true);
        inbox.post(&during, answer());
        assert!(matches!(inbox.take().as_slice(), [Done::Stale(_)]));
        let current = inbox.begin(&open, false);
        inbox.post(&current, answer());
        assert!(matches!(inbox.take().as_slice(), [Done::Opened { .. }]));
    }
}
