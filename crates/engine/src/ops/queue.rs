//! The queue operations wait on, and what a newer operation cancels.

use std::future::Future;
use std::rc::Rc;

use snappy_core::placement::bounds::CancelToken;
use snappy_platform::Platform;
use tokio::task::JoinHandle;

use crate::send_to_back;

use super::Shared;

#[derive(Default)]
pub(super) struct Queue {
    generation: u64,
    running: Option<JoinHandle<()>>,
    /// The workspace change in flight or waiting, which other operations wait behind rather
    /// than cancel.
    change: Option<Change>,
    /// What cancels the newest operation that isn't a workspace change.
    other: Option<CancelToken>,
}

/// A workspace change on the queue: what cancels it, and its last operation, whose end ends it.
struct Change {
    cancel: CancelToken,
    generation: u64,
}

/// Whether an operation is a workspace change, which other operations wait behind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OpKind {
    WorkspaceChange,
    Other,
}

/// The operations in flight or waiting that something newer cancels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Cancel {
    /// Every one, a workspace change included, as a newer change, stopping workspaces, or
    /// quitting does.
    All,
    /// Every one but a workspace change, which goes on with whatever waits behind it
    /// cancelled. A change is desktop-wide and soon over, it was asked for first, and stopped
    /// halfway it would leave windows of a workspace that isn't showing on screen. It leaves
    /// pressed windows alone, holds off while displays settle, and doesn't depend on settings
    /// a change can make while it runs.
    AllButWorkspaceChange,
}

impl<P: Platform + 'static> Shared<P> {
    /// Cancel the operations `which` says and forget where they were headed, a window held
    /// back to be put back by sending to the back included.
    pub fn cancel(&self, which: Cancel) {
        self.stop(which);
        send_to_back::cancel_put_back(&mut self.core.borrow_mut());
    }

    /// Cancel the operations `which` says and forget where they were headed. A cancelled
    /// operation that hadn't started is skipped, so nothing else would clear that.
    fn stop(&self, which: Cancel) {
        if which == Cancel::AllButWorkspaceChange && self.workspace_change_in_flight() {
            if let Some(cancel) = &self.queue.borrow().other {
                cancel.cancel();
            }
            self.core.borrow_mut().pending_navigation = None;
            return;
        }
        {
            let queue = self.queue.borrow();
            let change = queue.change.as_ref().map(|change| &change.cancel);
            for cancel in change.into_iter().chain(&queue.other) {
                cancel.cancel();
            }
        }
        let mut core = self.core.borrow_mut();
        core.pending_navigation = None;
        core.workspaces.requested = None;
    }

    /// Run `operation` after the one in flight has stopped. The newest operation wins:
    /// submitting cancels the previous one first, except a workspace change, which it waits
    /// for (`Cancel::AllButWorkspaceChange`).
    pub fn submit<F, Fut>(self: &Rc<Self>, operation: F)
    where
        F: FnOnce(Rc<Self>, CancelToken) -> Fut + 'static,
        Fut: Future<Output = ()> + 'static,
    {
        self.cancel(Cancel::AllButWorkspaceChange);
        self.enqueue(operation, OpKind::Other, CancelToken::default());
    }

    /// Submit a workspace change. A newer one, a stop, or quitting cancels it; anything else
    /// waits for it.
    pub fn submit_workspace<F, Fut>(self: &Rc<Self>, operation: F)
    where
        F: FnOnce(Rc<Self>, CancelToken) -> Fut + 'static,
        Fut: Future<Output = ()> + 'static,
    {
        self.cancel(Cancel::All);
        self.enqueue(operation, OpKind::WorkspaceChange, CancelToken::default());
    }

    /// Submit a workspace change to run once the workspace change in flight, if any, is done,
    /// instead of cancelling it; anything else in flight or waiting is cancelled as
    /// `submit_workspace` does. The two share what cancels them, so a newer change still
    /// stops both.
    pub fn submit_after_workspace_change<F, Fut>(self: &Rc<Self>, operation: F)
    where
        F: FnOnce(Rc<Self>, CancelToken) -> Fut + 'static,
        Fut: Future<Output = ()> + 'static,
    {
        let running = self
            .queue
            .borrow()
            .change
            .as_ref()
            .map(|change| change.cancel.clone())
            .filter(|cancel| !cancel.is_cancelled());
        match running {
            Some(cancel) => {
                self.cancel(Cancel::AllButWorkspaceChange);
                self.enqueue(operation, OpKind::WorkspaceChange, cancel);
            }
            None => self.submit_workspace(operation),
        }
    }

    /// Submit the catch-up round of a workspace change to run once the operation in flight,
    /// if any, is done, cancelling nothing, so it never cancels a newer operation. Skipped
    /// while another workspace change is in flight or waiting, which visits the windows out of
    /// step itself, and since what cancels one wouldn't cancel the other.
    pub fn submit_catch_up<F, Fut>(self: &Rc<Self>, operation: F)
    where
        F: FnOnce(Rc<Self>, CancelToken) -> Fut + 'static,
        Fut: Future<Output = ()> + 'static,
    {
        if !self.workspace_change_in_flight() {
            self.enqueue(operation, OpKind::WorkspaceChange, CancelToken::default());
        }
    }

    /// Submit a look at a few windows, run as a workspace change once the operation in flight,
    /// if any, is done, cancelling nothing. Behind a workspace change in flight or waiting,
    /// it shares what cancels that change, so a newer change, which visits the windows out
    /// of step itself, stops both. Returns what cancels it.
    pub fn submit_look<F, Fut>(self: &Rc<Self>, operation: F) -> CancelToken
    where
        F: FnOnce(Rc<Self>, CancelToken) -> Fut + 'static,
        Fut: Future<Output = ()> + 'static,
    {
        let cancel = self
            .queue
            .borrow()
            .change
            .as_ref()
            .map(|change| change.cancel.clone())
            .filter(|cancel| !cancel.is_cancelled())
            .unwrap_or_default();
        self.enqueue(operation, OpKind::WorkspaceChange, cancel)
    }

    /// Run sending to the back's own turns as `submit` runs an operation, but leave a window
    /// held back to be put back, as putting it back is one of those turns. Returns what
    /// cancels them, to tell whether they still have their turn.
    pub fn submit_send_to_back<F, Fut>(self: &Rc<Self>, operation: F) -> CancelToken
    where
        F: FnOnce(Rc<Self>, CancelToken) -> Fut + 'static,
        Fut: Future<Output = ()> + 'static,
    {
        self.stop(Cancel::AllButWorkspaceChange);
        self.enqueue(operation, OpKind::Other, CancelToken::default())
    }

    /// Whether a workspace change is in flight or waiting, and not cancelled.
    fn workspace_change_in_flight(&self) -> bool {
        self.queue
            .borrow()
            .change
            .as_ref()
            .is_some_and(|change| !change.cancel.is_cancelled())
    }

    fn enqueue<F, Fut>(self: &Rc<Self>, operation: F, kind: OpKind, cancel: CancelToken) -> CancelToken
    where
        F: FnOnce(Rc<Self>, CancelToken) -> Fut + 'static,
        Fut: Future<Output = ()> + 'static,
    {
        let (generation, previous) = {
            let mut queue = self.queue.borrow_mut();
            queue.generation += 1;
            let generation = queue.generation;
            match kind {
                OpKind::WorkspaceChange => {
                    queue.change = Some(Change {
                        cancel: cancel.clone(),
                        generation,
                    });
                }
                OpKind::Other => queue.other = Some(cancel.clone()),
            }
            (generation, queue.running.take())
        };
        self.core.borrow_mut().op_in_flight = true;

        let shared = Rc::clone(self);
        let token = cancel.clone();
        let task = tokio::task::spawn_local(async move {
            if let Some(previous) = previous {
                let _ = previous.await;
            }
            if !cancel.is_cancelled() {
                operation(Rc::clone(&shared), cancel).await;
            }
            shared.finish(generation);
        });
        self.queue.borrow_mut().running = Some(task);
        token
    }

    fn finish(&self, generation: u64) {
        {
            let mut queue = self.queue.borrow_mut();
            if queue
                .change
                .as_ref()
                .is_some_and(|change| change.generation == generation)
            {
                queue.change = None;
            }
            if queue.generation != generation {
                return;
            }
        }
        let mut core = self.core.borrow_mut();
        core.op_in_flight = false;
        core.op_windows.clear();
        core.protected.clear();
        core.publish_state();
    }

    /// Wait for the queue to drain. Used at quit and by tests.
    pub async fn idle(&self) {
        loop {
            let running = self.queue.borrow_mut().running.take();
            match running {
                Some(task) => {
                    let _ = task.await;
                }
                None => return,
            }
        }
    }
}
