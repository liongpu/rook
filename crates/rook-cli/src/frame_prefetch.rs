//! Held eager iframe documents while the owner parser waits.
use crate::{
    agent::EarlyFramePage, resource_guard::Cancellation, wait_wake::WaitWake, worker::Session,
};
use rook_net::{CookieStore, Fetched, FrameEmbedding};
use rook_protocol::{
    FrameDescriptor, FrameDiscovery, FramePrefetchTarget, FramePrefetches, FrameSource, Response,
    WorkerCommand,
};
use std::{
    collections::BTreeMap,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
};

const MAX_PENDING: usize = 3;

struct Permit(Arc<AtomicUsize>);
impl Permit {
    fn acquire(counter: &Arc<AtomicUsize>) -> Option<Arc<Self>> {
        counter
            .try_update(Ordering::AcqRel, Ordering::Acquire, |used| {
                (used < MAX_PENDING).then_some(used + 1)
            })
            .ok()?;
        Some(Arc::new(Self(counter.clone())))
    }
}
impl Drop for Permit {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Release);
    }
}

pub(crate) struct Pending {
    target: FramePrefetchTarget,
    parent_url: String,
    active: Arc<AtomicBool>,
    fetched: Arc<AtomicBool>,
    work: Option<Work>,
    prepared: Option<Session>,
    tried_early: bool,
    _permit: Arc<Permit>,
}
enum Work {
    Fetching(mpsc::Receiver<Result<Fetched, String>>),
    Buffered(Result<Box<Fetched>, String>),
    Started(
        mpsc::Receiver<Result<Box<EarlyFramePage>, String>>,
        Cancellation,
    ),
}
impl Pending {
    fn take_document(&mut self) -> Result<Fetched, String> {
        match self.work.take() {
            Some(Work::Fetching(task)) => task.recv().map_err(|_| "iframe prefetch task failed")?,
            Some(Work::Buffered(result)) => result.map(|doc| *doc),
            _ => Err("missing iframe prefetch task".into()),
        }
    }
    pub(crate) fn attach_document(
        mut self,
        service: Arc<crate::resources::Service>,
    ) -> Result<(Session, Fetched), String> {
        // The network job already owns this fetch. Start or adopt the
        // guarded worker here and then take the existing checked response.
        let worker = match self.prepared.take().filter(Session::can_accept_work) {
            Some(worker) => worker,
            None => Session::prepare_frame(service, &self.fetched)?,
        };
        self.take_document().map(|document| (worker, document))
    }
    pub(crate) fn has_started(&self) -> bool {
        matches!(self.work, Some(Work::Started(..)))
    }
    pub(crate) fn started_frame(mut self) -> Result<Box<EarlyFramePage>, String> {
        let Some(Work::Started(result, _guard)) = self.work.take() else {
            return Err("missing parser iframe worker".into());
        };
        result
            .recv()
            .map_err(|_| "parser iframe load task failed")?
    }
    fn matches_target(&self, target: &FramePrefetchTarget) -> bool {
        self.target.signature == target.signature
            && self.target.url == target.url
            && self.target.sandboxed == target.sandboxed
    }
    fn matches_descriptor(&self, descriptor: &FrameDescriptor) -> bool {
        descriptor.parent_url == self.parent_url
            && descriptor.signature == self.target.signature
            && descriptor.sandboxed == self.target.sandboxed
            && matches!(&descriptor.source, FrameSource::Url(url) if *url == self.target.url)
    }
    fn may_start(&self) -> bool {
        !self.tried_early && matches!(self.work, Some(Work::Fetching(_) | Work::Buffered(Ok(_))))
    }
    fn inspect(&self, owner: &mut Session) -> Option<rook_protocol::Viewport> {
        let response = owner
            .call(rook_protocol::WorkerCommand::InspectParserFrame {
                node: self.target.node,
            })
            .ok()?;
        if !response.ok
            || response.navigation.is_some()
            || owner.document_url().ok()? != self.parent_url
        {
            return None;
        }
        let descriptor =
            serde_json::from_str::<Option<FrameDescriptor>>(response.result.as_deref()?).ok()??;
        self.matches_descriptor(&descriptor)
            .then_some(descriptor.viewport)
            .flatten()
    }
    fn poll_document(&mut self) {
        if let Some(Work::Fetching(fetch)) = &self.work {
            match fetch.try_recv() {
                Ok(document) => self.work = Some(Work::Buffered(document.map(Box::new))),
                Err(mpsc::TryRecvError::Empty) => (),
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.work = Some(Work::Buffered(Err("iframe prefetch task failed".into())));
                }
            }
        }
    }
    fn try_start(
        &mut self,
        owner: &mut Session,
        scripts: bool,
        depth: u8,
        check_owner: &mut dyn FnMut() -> Result<(), String>,
    ) -> Result<(), String> {
        if !self.may_start() {
            return Ok(());
        }
        self.poll_document();
        if !self.may_start() {
            self.prepared = None;
            return Ok(());
        }
        if self.prepared.is_none() {
            if self.inspect(owner).is_none() {
                return Ok(());
            }
            check_owner()?;
            let launched = if matches!(self.work, Some(Work::Fetching(_))) {
                Session::prepare_frame(owner.child_service(), &self.fetched)
            } else {
                Session::start(owner.child_service())
            };
            let Ok(worker) = launched else {
                self.tried_early = true;
                return Ok(());
            };
            self.prepared = Some(worker);
            self.poll_document();
        }
        if matches!(self.work, Some(Work::Fetching(_))) {
            return Ok(());
        }
        let Some(worker) = self.prepared.take() else {
            return Ok(());
        };
        self.tried_early = true;
        if !matches!(self.work, Some(Work::Buffered(Ok(_)))) || !worker.can_accept_work() {
            return Ok(());
        }
        // The owner may have changed during either the fetch or bootstrap.
        let Some(viewport) = self.inspect(owner) else {
            // Ordinary attachment can still reuse the empty worker after
            // validating a binding against the completed owner document.
            self.prepared = Some(worker);
            return Ok(());
        };
        check_owner()?;
        let Some(Work::Buffered(Ok(fetched))) = self.work.take() else {
            return Ok(());
        };
        let fetched = *fetched;
        let cancel = worker.cancellation();
        let scripts = scripts && !self.target.sandboxed;
        let (sender, result) = mpsc::sync_channel(1);
        match std::thread::Builder::new()
            .name("rook-parser-iframe".into())
            .spawn(move || {
                let _ = sender.send(EarlyFramePage::load(
                    worker, fetched, viewport, scripts, depth,
                ));
            }) {
            Ok(_) => self.work = Some(Work::Started(result, cancel)),
            Err(error) => {
                self.work = Some(Work::Buffered(Err(format!(
                    "could not start iframe load task: {error}"
                ))))
            }
        }
        Ok(())
    }
}
impl Drop for Pending {
    fn drop(&mut self) {
        // An on-wire request can finish under the transport deadline. The
        // thread keeps its permit until it exits and redirects recheck active.
        self.active.store(false, Ordering::Release);
        if let Some(Work::Started(_, cancel)) = &self.work {
            cancel.cancel();
        }
    }
}

#[derive(Default)]
pub(crate) struct Prefetches {
    entries: BTreeMap<usize, Pending>,
    started: usize,
    ready: Option<FetchReady>,
}

struct FetchReady {
    script_notify: mpsc::SyncSender<()>,
    script_ready: mpsc::Receiver<()>,
    load_wake: WaitWake,
}
impl Default for FetchReady {
    fn default() -> Self {
        let (script_notify, script_ready) = mpsc::sync_channel(1);
        Self {
            script_notify,
            script_ready,
            load_wake: WaitWake::default(),
        }
    }
}
impl Prefetches {
    pub(crate) fn cancel(&mut self) {
        self.entries.clear();
    }
    pub(crate) fn retire_unclaimed_workers(&mut self) {
        self.entries.retain(|_, pending| !pending.has_started());
        for pending in self.entries.values_mut() {
            pending.prepared = None;
        }
    }
    fn observe(
        &mut self,
        report: FramePrefetches,
        context_url: &str,
        embedding: &Arc<FrameEmbedding>,
        service: &crate::resources::Service,
        scripts: bool,
        slots: usize,
    ) {
        if report.parent_url != context_url || report.targets.len() > 16 {
            self.cancel();
            return;
        }
        self.entries.retain(|node, request| {
            request.parent_url == context_url
                && report
                    .targets
                    .iter()
                    .any(|target| target.node == *node && request.matches_target(target))
        });
        if self.started >= slots || report.targets.is_empty() {
            return;
        }
        for target in report.targets {
            if self.started >= slots {
                break;
            }
            if self.entries.contains_key(&target.node)
                || embedding.check_initial_source(&target.url).is_err()
            {
                continue;
            }
            let Some(permit) = Permit::acquire(&service.frame_prefetches) else {
                break;
            };
            let active = Arc::new(AtomicBool::new(true));
            let cookies = Arc::new(CookieStore::default());
            let broker = service
                .session_broker(cookies.clone())
                .with_cookie_store(cookies, false, Some(active.clone()))
                .with_document_scripting(scripts && !target.sandboxed)
                .for_frame(embedding.clone());
            let url = target.url.clone();
            let running = permit.clone();
            let ready = self.ready.get_or_insert_with(FetchReady::default);
            let completion = ready.script_notify.clone();
            let (finished, result) = mpsc::sync_channel(1);
            let load_wake = ready.load_wake.clone();
            let fetched = Arc::new(AtomicBool::new(false));
            let fetch_complete = fetched.clone();
            let task = std::thread::Builder::new()
                .name("rook-iframe-prefetch".into())
                .spawn(move || {
                    let _permit = running;
                    let result = broker.fetch(&url);
                    fetch_complete.store(true, Ordering::Release);
                    let _ = finished.send(result);
                    let _ = completion.try_send(());
                    load_wake.notify();
                });
            if task.is_ok() {
                self.started += 1;
                self.entries.insert(
                    target.node,
                    Pending {
                        target,
                        parent_url: context_url.into(),
                        active,
                        fetched,
                        work: Some(Work::Fetching(result)),
                        prepared: None,
                        tried_early: false,
                        _permit: permit,
                    },
                );
            }
        }
    }
    pub(crate) fn retain_current(&mut self, discovery: &FrameDiscovery) {
        self.entries.retain(|node, request| {
            request.parent_url == discovery.parent_url
                && discovery.candidates.iter().any(|candidate| {
                    !candidate.lazy
                        && candidate.node == *node
                        && candidate.signature == request.target.signature
                })
        });
    }
    pub(crate) fn take(&mut self, node: usize, descriptor: &FrameDescriptor) -> Option<Pending> {
        self.entries
            .remove(&node)
            .filter(|pending| pending.matches_descriptor(descriptor))
    }
}

pub(crate) struct ParserLoad<'a> {
    pub(crate) prefetches: &'a mut Prefetches,
    pub(crate) url: &'a str,
    pub(crate) embedding: &'a Arc<FrameEmbedding>,
    pub(crate) scripts: bool,
    pub(crate) slots: usize,
    pub(crate) child_depth: u8,
    pub(crate) check_owner: &'a mut dyn FnMut() -> Result<(), String>,
}
impl ParserLoad<'_> {
    pub(crate) fn observe(
        &mut self,
        worker: &Session,
        report: FramePrefetches,
        admit: bool,
    ) -> Result<(), String> {
        if worker.document_url().is_ok_and(|scope| scope == self.url) {
            if admit && !report.targets.is_empty() {
                (self.check_owner)()?;
            }
            self.prefetches.observe(
                report,
                self.url,
                self.embedding,
                worker.resource_service(),
                self.scripts,
                if admit { self.slots } else { 0 },
            );
        } else {
            self.prefetches.cancel();
        }
        Ok(())
    }
    pub(crate) fn wait_for_load(
        &mut self,
        owner: &mut Session,
        command: WorkerCommand,
    ) -> Result<Response, String> {
        let Some(ready) = &self.prefetches.ready else {
            return owner.call(command);
        };
        let observed = ready.load_wake.completed();
        for entry in self.prefetches.entries.values_mut() {
            entry.try_start(owner, self.scripts, self.child_depth, self.check_owner)?;
        }
        let fetching = self
            .prefetches
            .entries
            .values()
            .any(|entry| matches!(entry.work, Some(Work::Fetching(_))));
        let wake = fetching.then_some((&ready.load_wake, observed));
        owner.call_with_wait_wake(command, wake)
    }
    pub(crate) fn wait_for_script(
        &mut self,
        owner: &mut Session,
        fetch: impl FnOnce() -> Result<rook_protocol::ResourceReply, String> + Send,
    ) -> Result<rook_protocol::ResourceReply, String> {
        let Some(ready) = &self.prefetches.ready else {
            return fetch();
        };
        if !self.prefetches.entries.values().any(Pending::may_start) {
            return fetch();
        }
        std::thread::scope(|scope| {
            let (send, reply) = mpsc::sync_channel(1);
            let notify = ready.script_notify.clone();
            std::thread::Builder::new()
                .name("rook-parser-script".into())
                .spawn_scoped(scope, move || {
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(fetch))
                        .unwrap_or_else(|_| Err("parser script fetch task failed".into()));
                    let _ = send.send(result);
                    let _ = notify.try_send(());
                })
                .map_err(|error| format!("could not start parser script fetch: {error}"))?;
            loop {
                for entry in self.prefetches.entries.values_mut() {
                    match reply.try_recv() {
                        Ok(result) => return result,
                        Err(mpsc::TryRecvError::Disconnected) => {
                            return Err("missing parser script reply".into());
                        }
                        Err(mpsc::TryRecvError::Empty) => {
                            let activation = entry.try_start(
                                owner,
                                self.scripts,
                                self.child_depth,
                                self.check_owner,
                            );
                            if let Err(error) = activation {
                                // Cancel speculative work before joining the
                                // owner's still-blocked script fetch.
                                self.prefetches.entries.clear();
                                return Err(error);
                            }
                        }
                    }
                }
                if !self.prefetches.entries.values().any(Pending::may_start) {
                    return reply.recv().map_err(|_| "missing parser script reply")?;
                }
                ready
                    .script_ready
                    .recv()
                    .map_err(|_| "parser fetch wake channel closed")?;
            }
        })
    }
}
