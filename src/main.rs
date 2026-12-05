use qmetaobject::*;

fn main() {
    rust_roku::init_ui();
    let mut engine = QmlEngine::new();
    engine.load_file("ui/remote.qml".into());
    engine.exec();
}
