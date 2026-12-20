use super::{Agent, Page};
use rook_protocol::{
    FrameMessage, FrameMessageDelivery, FrameMessagePeer, MAX_FRAME_DEPTH, MAX_FRAME_ENDPOINTS,
    Response, WorkerCommand,
};
use std::time::{Duration, Instant};

#[cfg(target_os = "macos")]
const IDLE_MESSAGE_BATCH: u64 = 8;

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Endpoint {
    session: String,
    generation: u64,
}

impl Page {
    pub(super) fn frame_message_origin(&self) -> Option<&str> {
        if self.frame.as_ref().is_some_and(|frame| frame.sandboxed) {
            return None;
        }
        self.message_origin.as_deref()
    }
}

impl Agent {
    #[cfg(target_os = "macos")]
    pub(crate) fn frame_message_wake(&self) -> crate::wait_wake::WaitWake {
        self.service.frame_message_wake.clone()
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn frame_message_cursor(&self) -> u64 {
        self.frame_message_cursor
    }

    fn ancestor<'a>(&'a self, mut session: &'a str, levels: u8) -> Option<&'a str> {
        for _ in 0..levels {
            let binding = self.sessions.get(session)?.frame.as_ref()?;
            let owner = self.sessions.get(&binding.owner)?;
            if !owner.loaded || owner.generation != binding.generation {
                return None;
            }
            session = &binding.owner;
        }
        Some(session)
    }

    fn frame_message_recipient(
        &mut self,
        sender: &str,
        target: &FrameMessagePeer,
    ) -> Option<String> {
        let page = self.sessions.get(sender)?;
        let generation = page.generation;
        let owner = page.frame.clone();
        // A route can share attachment edges between sender and recipient.
        // These proofs are scoped to this delivery because the DOM can change.
        let mut checked = Vec::new();
        if owner
            .as_ref()
            .is_some_and(|binding| !self.validate_frame_chain(binding, &mut checked))
        {
            return None;
        }
        match target {
            FrameMessagePeer::Local => Some(sender.into()),
            FrameMessagePeer::Ancestor { levels } => {
                self.ancestor(sender, *levels).map(str::to_owned)
            }
            FrameMessagePeer::Endpoint { id } => {
                let sender_page = self.sessions.get(sender)?;
                let endpoint = sender_page.frame_endpoints.get(id.checked_sub(1)?)?.clone();
                let target = self.sessions.get(&endpoint.session)?;
                if !target.loaded
                    || target.generation != endpoint.generation
                    || self.ancestor(sender, sender_page.frame_depth)?
                        != self.ancestor(&endpoint.session, target.frame_depth)?
                {
                    return None;
                }
                if let Some(binding) = target.frame.clone()
                    && !self.validate_frame_chain(&binding, &mut checked)
                {
                    return None;
                }
                Some(endpoint.session)
            }
            FrameMessagePeer::Child { node, signature } => {
                let (name, binding) = self.sessions.iter().find_map(|(name, child)| {
                    let binding = child.frame.as_ref()?;
                    (child.loaded
                        && binding.owner == sender
                        && binding.generation == generation
                        && binding.node == *node
                        && binding.descriptor.signature == *signature)
                        .then(|| (name.clone(), binding.clone()))
                })?;
                self.validate_frame_chain(&binding, &mut checked)
                    .then_some(name)
            }
        }
    }

    fn frame_message_source(&mut self, sender: &str, recipient: &str) -> Option<FrameMessagePeer> {
        if sender == recipient {
            return Some(FrameMessagePeer::Local);
        }
        let page = self.sessions.get(sender)?;
        if let Some(binding) = &page.frame
            && binding.owner == recipient
        {
            return Some(FrameMessagePeer::Child {
                node: binding.node,
                signature: binding.descriptor.signature,
            });
        }
        for levels in 1..=MAX_FRAME_DEPTH {
            let Some(ancestor) = self.ancestor(recipient, levels) else {
                break;
            };
            if ancestor == sender {
                return Some(FrameMessagePeer::Ancestor { levels });
            }
        }

        // Nonadjacent event sources confer one data-only reply endpoint.
        // Its index is scoped to the receiving document, with a generation
        // check on every use so navigation cannot retarget retained handles.
        let endpoint = Endpoint {
            session: sender.into(),
            generation: page.generation,
        };
        let endpoints = &mut self.sessions.get_mut(recipient)?.frame_endpoints;
        if let Some(index) = endpoints.iter().position(|known| known == &endpoint) {
            return Some(FrameMessagePeer::Endpoint { id: index + 1 });
        }
        if endpoints.len() == MAX_FRAME_ENDPOINTS {
            return None;
        }
        endpoints.push(endpoint);
        Some(FrameMessagePeer::Endpoint {
            id: endpoints.len(),
        })
    }

    fn run_frame_message(&mut self, sender: &str, message: FrameMessage, idle: bool) {
        let Some(recipient) = self.frame_message_recipient(sender, &message.target) else {
            return;
        };
        let origin = self
            .sessions
            .get(sender)
            .and_then(Page::frame_message_origin)
            .map(str::to_owned);
        let Some(page) = self.sessions.get(&recipient) else {
            return;
        };
        // Derive both origins from broker-owned navigation state. The payload
        // may select a destination origin, but never supplies its own origin.
        if !allows_message(
            &message.target_origin,
            origin.as_deref(),
            page.frame_message_origin(),
            sender == recipient,
        ) {
            return;
        }
        let Some(source) = self.frame_message_source(sender, &recipient) else {
            return;
        };
        let Some(page) = self.sessions.get_mut(&recipient) else {
            return;
        };
        let request = WorkerCommand::DeliverFrameMessage {
            generation: 0,
            delivery: FrameMessageDelivery {
                source,
                origin: origin.unwrap_or_else(|| "null".into()),
                data: message.data,
            },
        };
        let Ok(response) = page.call_worker(request) else {
            return;
        };
        if response.navigation.is_some() {
            if self
                .follow_with_snapshot(&recipient, response, Some(false))
                .is_ok()
            {
                let _ = self.settle_frame_lifecycle(&recipient, false, None);
            }
        } else if let Some(automatic) = &mut page.automatic_frames {
            let changed = automatic.observed != response.frame_stamp;
            automatic.observed = response.frame_stamp;
            if idle && changed {
                let _ = self.settle_frame_lifecycle(&recipient, false, None);
            }
        }
    }

    pub(super) fn pump_frame_messages(&mut self) {
        self.run_frame_messages(rook_protocol::MAX_FRAME_MESSAGES, false);
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn pump_idle_frame_messages(&mut self) {
        self.run_frame_messages(IDLE_MESSAGE_BATCH, true);
        drop(self.retire_detached_frames(Vec::new()));
    }

    fn run_frame_messages(&mut self, limit: u64, idle: bool) {
        let observed = self.service.frame_message_wake.completed();
        if observed == self.frame_message_cursor {
            return;
        }
        for _ in 0..limit {
            let next = self.sessions.iter().find_map(|(name, page)| {
                if !page.loaded {
                    return None;
                }
                page.worker
                    .as_ref()?
                    .pop_frame_message()
                    .map(|message| (name.clone(), message))
            });
            let Some((sender, message)) = next else {
                self.frame_message_cursor = observed;
                break;
            };
            self.run_frame_message(&sender, message, idle);
        }
    }

    pub(super) fn wait_with_frame_messages(
        &mut self,
        name: &str,
        selector: String,
        timeout_ms: u64,
    ) -> Result<Response, String> {
        let deadline = Instant::now() + Duration::from_millis(timeout_ms);
        let wake = self.service.frame_message_wake.clone();
        let mut console = Vec::new();
        let mut bytes = 0;
        loop {
            let observed = wake.completed();
            self.pump_frame_messages();
            let remaining = deadline
                .saturating_duration_since(Instant::now())
                .as_nanos()
                .div_ceil(1_000_000) as u64;
            let mut reply =
                self.session(name)?
                    .wait(selector.clone(), remaining, &wake, observed)?;
            bytes += reply
                .console
                .iter()
                .map(|line| line.len() + 1)
                .sum::<usize>();
            if bytes > rook_protocol::MAX_OUTPUT_BYTES {
                return Err("page wait console output limit exceeded".into());
            }
            console.append(&mut reply.console);
            if reply.condition_met == Some(true)
                || !reply.ok
                || reply.navigation.is_some()
                || remaining == 0
                || wake.completed() == observed
            {
                reply.console = console;
                return Ok(reply);
            }
        }
    }
}

fn allows_message(target: &str, sender: Option<&str>, receiver: Option<&str>, local: bool) -> bool {
    match target {
        "*" => true,
        "/" => local || (sender.is_some() && sender == receiver),
        origin => receiver == Some(origin),
    }
}
