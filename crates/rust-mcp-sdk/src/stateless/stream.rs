use super::{frame_sse_event, hub::SubscriptionHub, StatelessResponse};
use ::http::StatusCode;
use bytes::Bytes;
use std::collections::VecDeque;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};

#[cfg(target_arch = "wasm32")]
pub(crate) type LocalBoxFuture = Pin<Box<dyn Future<Output = ()> + 'static>>;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) type LocalBoxFuture = Pin<Box<dyn Future<Output = ()> + Send + 'static>>;

/// Response from the streaming HTTP entrypoint.
pub enum StatelessStreamResponse {
    /// Fully buffered response (JSON, 202, or buffered SSE).
    Response(StatelessResponse),
    /// Live SSE response driven by the returned stream.
    Stream {
        /// HTTP status code for the response.
        status: StatusCode,
        /// Live SSE event frames to adapt to the runtime's response body.
        stream: StatelessEventStream,
    },
}

pub(crate) struct StreamState {
    events: VecDeque<Bytes>,
    closed: bool,
    keep_open: bool,
    waker: Option<Waker>,
}

impl StreamState {
    pub(crate) fn new(keep_open: bool) -> Self {
        Self {
            events: VecDeque::new(),
            closed: false,
            keep_open,
            waker: None,
        }
    }
}

pub(crate) fn push_event(state: &Arc<Mutex<StreamState>>, payload: &[u8]) {
    let waker = {
        let mut guard = state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.events.push_back(frame_sse_event(payload));
        guard.waker.take()
    };
    if let Some(waker) = waker {
        waker.wake();
    }
}

pub(crate) fn close_stream(state: &Arc<Mutex<StreamState>>) {
    let waker = {
        let mut guard = state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.closed = true;
        guard.waker.take()
    };
    if let Some(waker) = waker {
        waker.wake();
    }
}

/// Live SSE event stream for a request-scoped handler future.
///
/// The stream is poll-based so runtimes can adapt it to their own response
/// body without adding an executor or stream-trait dependency.
pub struct StatelessEventStream {
    state: Arc<Mutex<StreamState>>,
    future: LocalBoxFuture,
    future_done: bool,
    cleanup_hub: Option<Arc<SubscriptionHub>>,
}

impl StatelessEventStream {
    pub(crate) fn new(
        state: Arc<Mutex<StreamState>>,
        future: LocalBoxFuture,
        cleanup_hub: Option<Arc<SubscriptionHub>>,
    ) -> Self {
        Self {
            state,
            future,
            future_done: false,
            cleanup_hub,
        }
    }

    /// Returns true when the stream stays open after its handler future finishes.
    pub fn keeps_open(&self) -> bool {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .keep_open
    }

    /// Polls the next SSE event frame, returning `None` once the stream closes.
    pub fn poll_next_event(&mut self, cx: &mut Context<'_>) -> Poll<Option<Bytes>> {
        loop {
            {
                let mut guard = self
                    .state
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                if let Some(event) = guard.events.pop_front() {
                    return Poll::Ready(Some(event));
                }
                if guard.closed {
                    return Poll::Ready(None);
                }
                guard.waker = Some(cx.waker().clone());
                if self.future_done {
                    if guard.keep_open {
                        return Poll::Pending;
                    }
                    return Poll::Ready(None);
                }
            }

            match self.future.as_mut().poll(cx) {
                Poll::Ready(()) => {
                    self.future_done = true;
                }
                Poll::Pending => {
                    let mut guard = self
                        .state
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    if let Some(event) = guard.events.pop_front() {
                        return Poll::Ready(Some(event));
                    }
                    if guard.closed {
                        return Poll::Ready(None);
                    }
                    guard.waker = Some(cx.waker().clone());
                    return Poll::Pending;
                }
            }
        }
    }
}

impl Drop for StatelessEventStream {
    fn drop(&mut self) {
        if let Some(hub) = &self.cleanup_hub {
            hub.unsubscribe(&self.state);
        }
    }
}
