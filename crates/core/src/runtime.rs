//! Shared tokio runtime for the app.
//!
//! GPUI's background executor is not a tokio runtime, so async work that needs
//! tokio (SQLite via sqlx, reqwest, scrapers) is driven on this shared runtime
//! from background threads. Never call [`block_on`] on the UI thread.

use std::sync::OnceLock;

fn runtime() -> &'static tokio::runtime::Runtime {
    static RT: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RT.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .thread_name("wolfshelf-runtime")
            .build()
            .expect("wolfshelf runtime")
    })
}

/// Drive a future to completion on the shared runtime.
/// Call from a background thread, never from the UI thread.
pub fn block_on<F: std::future::Future>(future: F) -> F::Output {
    runtime().block_on(future)
}

/// Spawn a long-lived task on the shared runtime.
pub fn spawn<F>(future: F)
where
    F: std::future::Future<Output = ()> + Send + 'static,
{
    runtime().spawn(future);
}
