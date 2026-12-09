//! The `RokuRemote` QObject: pure QML glue.
//!
//! All network work runs on the app-wide tokio runtime via [`bridge`];
//! results come back through `queued_callback`, so this object's
//! properties and signals are only ever touched from the thread that
//! owns the engine.

pub mod bridge;

use std::str::FromStr;
use std::sync::Arc;

use qmetaobject::*;

use crate::roku::{discover, Roku, RokuApp, RokuError, RokuKey};

/// This struct is our interface with the Qt/QML environment; we use the
/// qmetaobject macros to connect all the relevant pieces together.
#[derive(QObject, Default)]
pub struct RokuRemote {
    base: qt_base_class!(trait QAbstractListModel),

    /// The connected Roku, if any; cheap to clone (`Roku` holds an
    /// Arc-based `reqwest::Client`).
    roku: Option<Arc<Roku>>,

    name: qt_property!(QString; NOTIFY name_changed WRITE set_name),
    name_changed: qt_signal!(),

    status: qt_property!(QString; NOTIFY status_changed WRITE set_status),
    status_changed: qt_signal!(),

    apps: Vec<RokuApp>,
    count: qt_property!(usize; NOTIFY count_changed),
    count_changed: qt_signal!(),

    find_roku: qt_method!(fn(&mut self)),

    /// Send a single keypress, named by its ECP spelling (e.g. `"Home"`).
    keypress: qt_method!(fn(&mut self, key: QString)),

    launch_app: qt_method!(fn(&mut self, app_id: usize)),
    launch_netflix: qt_method!(fn(&mut self)),
    launch_youtube: qt_method!(fn(&mut self)),
    launch_twitch: qt_method!(fn(&mut self)),
}

impl RokuRemote {
    /// Property setter for name, will trigger the name_changed signal
    fn set_name<T: Into<QString>>(&mut self, name: T) {
        self.name = name.into();
        self.name_changed();
    }

    /// Property setter for status, will trigger the status_changed signal
    fn set_status<T: Into<QString>>(&mut self, status: T) {
        self.status = status.into();
        self.status_changed();
    }

    /// Property setter for the app/channel list, will trigger the count_changed signal
    fn set_apps(&mut self, apps: &[RokuApp]) {
        self.apps.clear();
        (self as &mut dyn QAbstractListModel).begin_reset_model();
        for app in apps {
            self.apps.push(app.clone());
        }
        (self as &mut dyn QAbstractListModel).end_reset_model();
        self.count = self.apps.len();
        self.count_changed();
    }

    /// Search for Roku devices with async SSDP discovery, then handshake
    /// with the first device found (the multi-device picker is deferred).
    ///
    /// Runs entirely on the app-wide runtime; the result — or the error —
    /// is delivered back to the Qt thread by the bridge.
    fn find_roku(&mut self) {
        self.set_status("Searching");

        let qptr = QPointer::from(&*self);
        let fut = async {
            let devices = discover(crate::roku::discovery::DEFAULT_TIMEOUT).await?;
            let device = devices.first().ok_or(RokuError::NoDevices)?;
            Ok::<Arc<Roku>, RokuError>(Arc::new(Roku::new(&device.host).await?))
        };

        if !bridge::run_async(qptr, fut, |result, self_| {
            let mut self_ = self_.borrow_mut();
            match result {
                Ok(roku) => {
                    let info = roku.device_info();
                    println!("Connected to {}: {}", info.model_name, info.friendly_name);

                    self_.set_name(info.friendly_name.as_str());
                    self_.roku = Some(roku.clone());
                    self_.set_apps(roku.apps());
                    self_.set_status("Idle");
                }
                Err(e) => {
                    eprintln!("device search failed: {e}");
                    self_.set_name("<Not Connected>");
                    self_.set_status(format!("Search failed: {e}"));
                }
            }
        }) {
            // No tokio runtime installed (Qt Designer preview): the QML
            // type is only there for layout, not for real device access.
            self.set_status("<No Runtime>");
        }
    }

    /// Send one keypress on the shared runtime; failures surface through
    /// the `status` property instead of being swallowed.
    fn keypress(&mut self, key: QString) {
        let name: String = key.into();
        let Ok(key) = RokuKey::from_str(&name) else {
            eprintln!("ignoring unknown key name: {name}");
            return;
        };
        let Some(roku) = self.roku.clone() else {
            eprintln!("keypress {key} dropped: not connected");
            return;
        };

        let qptr = QPointer::from(&*self);
        if !bridge::run_async(qptr, async move { roku.keypress(key).await }, move |result, self_| {
            match result {
                Ok(()) => self_.borrow_mut().set_status("Idle"),
                Err(e) => self_.borrow_mut().set_status(format!("keypress {key} failed: {e}")),
            }
        }) {
            eprintln!("keypress {key} dropped: no runtime");
        }
    }

    /// Queue an app launch on the shared runtime; failures surface
    /// through the `status` property.
    fn launch_app(&mut self, app_id: usize) {
        let Some(roku) = self.roku.clone() else {
            eprintln!("launch {app_id} dropped: not connected");
            return;
        };

        let qptr = QPointer::from(&*self);
        if !bridge::run_async(
            qptr,
            async move { roku.launch_app(app_id as u32).await },
            move |result, self_| match result {
                Ok(()) => self_.borrow_mut().set_status("Idle"),
                Err(e) => self_.borrow_mut().set_status(format!("launch {app_id} failed: {e}")),
            },
        ) {
            eprintln!("launch {app_id} dropped: no runtime");
        }
    }

    fn launch_netflix(&mut self) {
        self.launch_app(12)
    }

    fn launch_youtube(&mut self) {
        self.launch_app(837)
    }

    fn launch_twitch(&mut self) {
        self.launch_app(50539)
    }
}

/// Deterministic channel tile color: a pastel hue derived from the app
/// id, stable across runs and testable without a device.
fn color_for_app(id: u32) -> String {
    let hue = fnv1a(&id.to_le_bytes()) % 360;
    let (r, g, b) = hsl_to_rgb(hue as f32 / 360.0, 0.55, 0.72);
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// FNV-1a, 32-bit: tiny, dependency-free, and more than enough spread
/// for picking hues.
fn fnv1a(bytes: &[u8]) -> u32 {
    let mut hash = 2166136261u32;
    for &b in bytes {
        hash ^= u32::from(b);
        hash = hash.wrapping_mul(16777619);
    }
    hash
}

/// Standard HSL → RGB conversion; `h` and the result components are
/// fractions in `0.0..=1.0`, scaled to `0..=255` on the way out.
fn hsl_to_rgb(h: f32, s: f32, l: f32) -> (u8, u8, u8) {
    let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let p = 2.0 * l - q;
    let f = |t: f32| {
        let t = t.rem_euclid(1.0);
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    let to_u8 = |v: f32| (v * 255.0).round() as u8;
    (to_u8(f(h + 1.0 / 3.0)), to_u8(f(h)), to_u8(f(h - 1.0 / 3.0)))
}

/// Make RokuRemote a ListModel, with each available app/channel being an item
/// row_count does what it says on the tin, data fetches the value of a
/// particular "role" for the given index, and role_names maps internal role ids
/// to QML-side variable names
impl QAbstractListModel for RokuRemote {
    fn row_count(&self) -> i32 {
        self.apps.len() as i32
    }

    fn data(&self, index: QModelIndex, role: i32) -> QVariant {
        let idx = index.row() as usize;
        if idx < self.apps.len() {
            if role == USER_ROLE {
                // name
                QString::from(self.apps[idx].name.clone()).into()
            } else if role == USER_ROLE + 1 {
                // appId
                ((self.apps[idx].id) as i32).into()
            } else if role == USER_ROLE + 2 {
                // colorCode
                QString::from(color_for_app(self.apps[idx].id)).into()
            } else if role == USER_ROLE + 3 {
                // iconUrl: the device-local PNG for this channel, or
                // empty when not connected (QML renders nothing, and the
                // color swatch placeholder shows through).
                match self.roku.as_ref() {
                    Some(roku) => QString::from(roku.icon_url(self.apps[idx].id)).into(),
                    None => QVariant::from(QString::default()).into(),
                }
            } else {
                QVariant::default()
            }
        } else {
            QVariant::default()
        }
    }

    fn role_names(&self) -> std::collections::HashMap<i32, QByteArray> {
        let mut map = std::collections::HashMap::new();
        map.insert(USER_ROLE, "name".into());
        map.insert(USER_ROLE + 1, "appId".into());
        map.insert(USER_ROLE + 2, "colorCode".into());
        map.insert(USER_ROLE + 3, "iconUrl".into());
        map
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_are_deterministic_and_well_formed() {
        let a = color_for_app(12);
        assert_eq!(a, color_for_app(12), "same app id must give the same color");
        assert!(a.starts_with('#') && a.len() == 7);
        assert_ne!(a, color_for_app(837), "different ids should differ");
    }

    #[test]
    fn hsl_to_rgb_known_values() {
        assert_eq!(hsl_to_rgb(0.0, 1.0, 0.5), (255, 0, 0));
        assert_eq!(hsl_to_rgb(1.0 / 3.0, 1.0, 0.5), (0, 255, 0));
        assert_eq!(hsl_to_rgb(2.0 / 3.0, 1.0, 0.5), (0, 0, 255));
        assert_eq!(hsl_to_rgb(0.0, 0.0, 1.0), (255, 255, 255));
        assert_eq!(hsl_to_rgb(0.0, 0.0, 0.0), (0, 0, 0));
    }

    #[test]
    fn fnv1a_is_stable() {
        assert_eq!(fnv1a(b"roku"), fnv1a(b"roku"));
        assert_ne!(fnv1a(b"roku"), fnv1a(b"rokU"));
    }
}
