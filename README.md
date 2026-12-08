# rust-roku
A simple Roku remote client with SSDP discovery, using Rust and QML

The QML UI does not expose all features of the backend yet, most notably
being able to select one of several available Roku devices (it just grabs
the first one it sees), as well as app/channel support or general text
entry.

This project primarily just a way for me to get my feet wet with Qt/QML
and Rust UI; a more sensible client would probably be written in Python
or similar, but it meets my needs and might be a useful example for
others.

# Features/Limitations
- Automatic device discovery, only uses the first device found
- Keyboard shortcuts, Left/Right/Up/Down, Space to play/pause, Enter to
  select, and a few others

# Screenshot
![Screenshot](screenshot.png)

# Building

## Requirements
- A recent stable Rust toolchain (edition 2021; tested with 1.100)
- Qt 6 development packages (the app links Qt 6 Core/Gui/Qml/Quick):
  - Debian/Ubuntu: `qt6-base-dev qt6-declarative-dev`
  - Fedora: `qt6-qtbase-devel qt6-qtdeclarative-devel`
  - Arch: `qt6-base qt6-declarative`

## Build & run

```sh
cargo build
cargo run   # loads ui/remote.qml relative to the working directory
```
