//! Background jobs. Heavy file work (trash, rename, extract, move) runs on a worker thread;
//! the result is applied on the UI thread in a later frame, so the window never blocks.

use std::sync::mpsc::{channel, TryRecvError};

use super::SortwiseApp;

/// Applies a finished job on the UI thread. Built on the worker, so it must be `Send`.
pub(crate) type Finish = Box<dyn FnOnce(&mut SortwiseApp) + Send>;

impl SortwiseApp {
    /// Run `work` on a worker thread, then `done` with its result on the UI thread.
    pub(crate) fn spawn_job<R, W, D>(&mut self, work: W, done: D)
    where
        R: Send + 'static,
        W: FnOnce() -> R + Send + 'static,
        D: FnOnce(&mut SortwiseApp, R) + Send + 'static,
    {
        if cfg!(test) {
            // Tests check results straight away, so run the job inline.
            let result = work();
            done(self, result);
            return;
        }
        let (tx, rx) = channel::<Finish>();
        std::thread::spawn(move || {
            let result = work();
            let finish: Finish = Box::new(move |app: &mut SortwiseApp| done(app, result));
            // Receiver gone means the app is closing: nothing left to apply.
            let _ = tx.send(finish);
        });
        self.bg_jobs.push(rx);
    }

    /// True while any background job has not been applied yet.
    pub(crate) fn bg_busy(&self) -> bool {
        !self.bg_jobs.is_empty()
    }

    /// Apply every finished job. Called once per UI frame.
    pub(crate) fn poll_bg_jobs(&mut self) {
        let mut i = 0;
        while i < self.bg_jobs.len() {
            match self.bg_jobs[i].try_recv() {
                Ok(finish) => {
                    self.bg_jobs.swap_remove(i);
                    finish(self);
                }
                Err(TryRecvError::Empty) => i += 1,
                Err(TryRecvError::Disconnected) => {
                    // The worker panicked before reporting. Re-list so the view matches the disk.
                    self.bg_jobs.swap_remove(i);
                    self.explorer_status =
                        Some("A background operation stopped unexpectedly. Check both folders.".into());
                    self.dual_invalidate();
                    self.explorer_reload();
                }
            }
        }
    }
}
