//! rust-roku: a Roku remote client library.
//!
//! The [`roku`] module is the Qt-free async (tokio) core: client, SSDP
//! discovery, parsers, and error types.
//! [`ui`] provides the `RokuRemote` QObject exposed to QML; it lives in the
//! library (not the binary) so the built cdylib is a usable artifact for
//! Qt Creator QML-preview workflows. All Roku work runs on the app-wide
//! tokio runtime installed via [`ui::bridge::init`].

pub mod roku;
pub mod ui;

use qmetaobject::*;

/// Registers the `RokuRemote` type so QML can use it.
///
/// This is the same entry point the binary calls at startup; external
/// loaders (e.g. a Qt Creator preview harness) call it via the C ABI
/// wrapper below instead.
pub fn init_ui() {
    qml_register_type::<ui::RokuRemote>(c"RokuRemote", 0, 2, c"RokuRemote");
}

/// C ABI entry point for loading this crate as a shared library.
#[no_mangle]
pub extern "C" fn rust_roku_init_ui() {
    init_ui();
}
