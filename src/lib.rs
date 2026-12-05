//! rust-roku: a Roku remote client library.
//!
//! The [`roku`] module is a Qt-free async (tokio) core; [`discovery`] is
//! still blocking until Phase 2 makes it async.
//! [`ui`] provides the `RokuRemote` QObject exposed to QML; it lives in the
//! library (not the binary) so the built cdylib is a usable artifact for
//! Qt Designer QML-preview workflows.

pub mod discovery;
pub mod roku;
pub mod ui;

use qmetaobject::*;

/// Registers the `RokuRemote` type so QML can use it.
///
/// This is the same entry point the binary calls at startup; external
/// loaders (e.g. a Qt Designer preview harness) call it via the C ABI
/// wrapper below instead.
pub fn init_ui() {
    qml_register_type::<ui::RokuRemote>(c"RokuRemote", 0, 2, c"RokuRemote");
}

/// C ABI entry point for loading this crate as a shared library.
///
/// The original `crate-type = ["dylib"]` setup exported nothing callable
/// from C (plain Rust symbols are not part of the dylib ABI), so this
/// explicit wrapper is what makes the Designer workflow real.
#[no_mangle]
pub extern "C" fn rust_roku_init_ui() {
    init_ui();
}
