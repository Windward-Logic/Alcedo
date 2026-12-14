//! Lets a test wait for the mock engine to catch up. The engine answers in
//! its own task, and an answer can make no visible change (a prefetched
//! body), so a test cannot tell from the screen whether it has come yet.

/// Asks a running mock engine to catch up (see
/// [`super::MockEngine::start_with_probe`]).
#[derive(Clone, Debug)]
pub struct MockProbe {
    asks: flume::Sender<CatchUpAsk>,
}

/// One ask, answered with the number of commands answered so far.
pub(super) struct CatchUpAsk(flume::Sender<u64>);

impl MockProbe {
    pub(super) fn new() -> (Self, flume::Receiver<CatchUpAsk>) {
        let (asks, asked) = flume::unbounded();
        (Self { asks }, asked)
    }

    /// Once the engine has answered every command sent before this call (all
    /// of their events are sent), the number of commands it has answered since
    /// it started. `None` once the engine has stopped.
    pub async fn caught_up(&self) -> Option<u64> {
        let (reply, answer) = flume::bounded(1);
        self.asks.send(CatchUpAsk(reply)).ok()?;
        answer.recv_async().await.ok()
    }
}

impl CatchUpAsk {
    pub(super) fn answer(self, answered: u64) {
        // The asker may have stopped waiting.
        let _ = self.0.send(answered);
    }
}
