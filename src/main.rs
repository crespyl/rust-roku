use qmetaobject::*;

fn main() {
    // One app-wide tokio runtime backs every Roku network operation; the
    // UI bridge hands results back to the Qt thread via queued_callback.
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("failed to start tokio runtime");
    rust_roku::ui::bridge::init(runtime);

    rust_roku::init_ui();
    let mut engine = QmlEngine::new();
    engine.load_file("ui/remote.qml".into());
    engine.exec();
}
