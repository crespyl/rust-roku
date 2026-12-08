//! The tokio ↔ Qt bridge.
//!
//! One app-wide tokio runtime (installed at startup via [`init`]) backs
//! every network operation. Results are handed back to the Qt main
//! thread with [`queued_callback`], so QObject state is only ever
//! touched from the thread that owns the engine.
//!
//! This replaces the per-method `thread::spawn` + private-runtime dance
//! the Phase 1 UI bridge used; the plan's §3.2 "run_async" helper.

use std::future::Future;
use std::sync::{Arc, OnceLock};

use qmetaobject::{queued_callback, QObject, QObjectPinned, QPointer};

static RUNTIME: OnceLock<Arc<tokio::runtime::Runtime>> = OnceLock::new();

/// Install the app-wide tokio runtime.
///
/// Called once from `main` before the QML engine starts; later calls are
/// ignored. Qt Designer previews never install a runtime, in which case
/// [`run_async`] declines the work and returns `false`.
pub fn init(runtime: tokio::runtime::Runtime) {
    let _ = RUNTIME.set(Arc::new(runtime));
}

/// Run `fut` on the app-wide runtime and deliver its result to `qptr` on
/// the Qt main thread, where `done` may freely mutate the object and
/// fire signals.
///
/// Returns `false` if no runtime has been installed (e.g. a Qt Designer
/// preview), in which case `fut` is dropped unrun and `done` never
/// fires.
pub fn run_async<Q, T, D>(
    qptr: QPointer<Q>,
    fut: impl Future<Output = T> + Send + 'static,
    done: D,
) -> bool
where
    Q: QObject + 'static,
    T: Send + 'static,
    D: Fn(T, QObjectPinned<'_, Q>) + Send + 'static,
{
    let Some(runtime) = RUNTIME.get() else {
        return false;
    };

    let deliver = queued_callback(move |value: T| {
        if let Some(q) = qptr.as_pinned() {
            done(value, q);
        }
    });

    runtime.handle().spawn(async move {
        deliver(fut.await);
    });
    true
}
