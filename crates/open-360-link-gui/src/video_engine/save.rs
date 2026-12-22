use egui::Context;
use std::{sync::mpsc, thread};

/// Keep the worker until it reports a result or the application exits.
pub(super) struct PendingSave<T> {
    result: mpsc::Receiver<Result<T, String>>,
    worker: thread::JoinHandle<()>,
}

impl<T: Send + 'static> PendingSave<T> {
    pub(super) fn start(
        ctx: Option<Context>,
        save: impl FnOnce() -> Result<T, String> + Send + 'static,
    ) -> Self {
        let (send, result) = mpsc::channel();
        let worker = thread::spawn(move || {
            let _ = send.send(save());
            if let Some(ctx) = ctx {
                ctx.request_repaint();
            }
        });
        Self { result, worker }
    }

    pub(super) fn poll(slot: &mut Option<Self>) -> Option<Result<T, String>> {
        let result = match slot.as_ref()?.result.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => {
                Err("Capture save stopped unexpectedly.".into())
            }
        };
        *slot = None;
        Some(result)
    }

    pub(super) fn finish_on_exit(self) {
        let _ = self.worker.join();
    }
}
