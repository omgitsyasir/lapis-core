//! `spawn_blocking` for the engine. In tests it also counts the work in flight on the
//! thread that started it, so a paused-time test can wait for work that runs on other threads
//! (the store, the files) instead of sleeping and hoping.

#[cfg(not(test))]
use tokio::task::JoinHandle;

#[cfg(not(test))]
pub(crate) fn spawn<T, F>(work: F) -> JoinHandle<T>
where
    F: FnOnce() -> T + Send + 'static,
    T: Send + 'static,
{
    tokio::task::spawn_blocking(work)
}

#[cfg(test)]
pub(crate) use counted::{in_flight, spawn};

#[cfg(test)]
mod counted {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use tokio::task::JoinHandle;

    thread_local! {
        static BUSY: Arc<AtomicUsize> = Arc::default();
    }

    struct Done(Arc<AtomicUsize>);

    impl Drop for Done {
        fn drop(&mut self) {
            self.0.fetch_sub(1, Ordering::SeqCst);
        }
    }

    /// Blocking work started from this thread and not finished.
    pub(crate) fn in_flight() -> usize {
        BUSY.with(|busy| busy.load(Ordering::SeqCst))
    }

    pub(crate) fn spawn<T, F>(work: F) -> JoinHandle<T>
    where
        F: FnOnce() -> T + Send + 'static,
        T: Send + 'static,
    {
        let busy = BUSY.with(Arc::clone);
        busy.fetch_add(1, Ordering::SeqCst);
        let done = Done(busy);
        tokio::task::spawn_blocking(move || {
            let _done = done;
            work()
        })
    }
}
