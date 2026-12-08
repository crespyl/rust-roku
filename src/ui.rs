use qmetaobject::*;
use std::sync::Arc;
use std::thread;
use tokio::runtime::Runtime;

use crate::roku::{discover, Roku, RokuApp, RokuKey};

/// This struct is our interface with the Qt/QML environment; we use the
/// qmetaobject macros to connect all the relevant pieces together.
#[derive(QObject, Default)]
pub struct RokuRemote {
    base: qt_base_class!(trait QAbstractListModel),

    /// Shared async client; cheap to clone (`reqwest::Client` is an Arc).
    roku: Option<Arc<Roku>>,

    /// tokio runtime backing all Roku commands. Created with the first
    /// successful connection in [`find_roku`](Self::find_roku); Phase 3
    /// replaces this worker-thread bridge with an app-wide runtime.
    rt: Option<Runtime>,

    name: qt_property!(QString; NOTIFY name_changed WRITE set_name),
    name_changed: qt_signal!(),

    status: qt_property!(QString; NOTIFY status_changed WRITE set_status),
    status_changed: qt_signal!(),

    apps: Vec<RokuApp>,
    count: qt_property!(usize; NOTIFY count_changed),
    count_changed: qt_signal!(),

    find_roku: qt_method!(fn(&mut self)),

    launch_app: qt_method!(fn(&mut self, app_id: usize)),
    launch_netflix: qt_method!(fn(&mut self)),
    launch_youtube: qt_method!(fn(&mut self)),
    launch_twitch: qt_method!(fn(&mut self)),

    home: qt_method!(fn(&mut self)),
    back: qt_method!(fn(&mut self)),
    select: qt_method!(fn(&mut self)),
    up: qt_method!(fn(&mut self)),
    down: qt_method!(fn(&mut self)),
    left: qt_method!(fn(&mut self)),
    right: qt_method!(fn(&mut self)),
    play: qt_method!(fn(&mut self)),
    rev: qt_method!(fn(&mut self)),
    fwd: qt_method!(fn(&mut self)),
    instant_replay: qt_method!(fn(&mut self)),
    info: qt_method!(fn(&mut self)),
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

    /// Kick off a background thread to search for Roku devices using SSDP
    ///
    /// This thread will use a queued_callback to update the main thread when
    /// the search has finished.
    fn find_roku(&mut self) {
        self.set_status("Searching");

        // here we use a QPointer to wrap access to self from our callback closure
        let qptr = QPointer::from(&*self);

        // we use queued_callback to create a function that can be safely called
        // from our background thread and will still execute in the main Qt
        // thread, ensuring that we can still access self and the relevant
        // signals and setters
        // qmetaobject 0.2's queued_callback takes a single-argument
        // closure, so the two results ride in together as a tuple.
        let search_done =
            queued_callback(move |(roku, rt): (Option<Arc<Roku>>, Option<Runtime>)| {
                if let Some(self_) = qptr.as_pinned() {
                    match roku {
                        Some(roku) => {
                            let info = roku.device_info();
                            println!("Connected to {}: {}", info.model_name, info.friendly_name);

                            self_.borrow_mut().set_name(info.friendly_name.as_str());
                            self_.borrow_mut().set_apps(roku.apps());

                            println!("App List:\n{:#?}", self_.borrow().apps);

                            self_.borrow_mut().roku = Some(roku);
                            self_.borrow_mut().rt = rt;
                        }
                        None => {
                            println!("No devices found!");
                            self_.borrow_mut().set_name("<Not Connected>");
                            // no connection, no runtime to keep alive
                            self_.borrow_mut().rt = None;
                        }
                    }

                    self_.borrow_mut().set_status("Idle");
                }
            });

        thread::spawn(move || {
            // Phase 1 bridge: this worker owns a tokio runtime for the
            // Roku handshake and all subsequent keypress/launch commands.
            // Phase 3 replaces this with an app-wide runtime + proper
            // Qt async integration.
            let rt = match tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(e) => {
                    eprintln!("could not start tokio runtime: {e}");
                    search_done((None, None));
                    return;
                }
            };

            // Async SSDP discovery (waits out the responder window),
            // then the ECP handshake with the first device found. The
            // multi-device picker lands in the rest of Phase 2.
            let roku = match rt.block_on(discover(crate::roku::discovery::DEFAULT_TIMEOUT)) {
                Ok(devices) => match devices.first() {
                    Some(device) => match rt.block_on(Roku::new(&device.host)) {
                        Ok(r) => Some(r),
                        Err(e) => {
                            eprintln!("failed to initialize Roku at {}: {e}", device.host);
                            None
                        }
                    },
                    None => None,
                },
                Err(e) => {
                    eprintln!("discovery failed: {e}");
                    None
                }
            };

            search_done((roku.map(Arc::new), Some(rt)));
        });
    }

    /// Queue an app launch on the shared runtime; failures are logged
    /// by the detached task rather than panicking the UI thread.
    fn launch_app(&mut self, app_id: usize) {
        if let (Some(roku), Some(rt)) = (self.roku.clone(), self.rt.as_ref()) {
            roku.launch_app_detached(rt.handle(), app_id as u32);
        }
    }

    /// Queue a keypress on the shared runtime; failures are logged
    /// by the detached task rather than panicking the UI thread.
    fn send_key(&mut self, key: RokuKey) {
        if let (Some(roku), Some(rt)) = (self.roku.clone(), self.rt.as_ref()) {
            roku.keypress_detached(rt.handle(), key);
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

    fn home(&mut self) {
        self.send_key(RokuKey::Home);
    }

    fn back(&mut self) {
        self.send_key(RokuKey::Back);
    }

    fn select(&mut self) {
        self.send_key(RokuKey::Select);
    }

    fn up(&mut self) {
        self.send_key(RokuKey::Up);
    }

    fn down(&mut self) {
        self.send_key(RokuKey::Down);
    }

    fn left(&mut self) {
        self.send_key(RokuKey::Left);
    }

    fn right(&mut self) {
        self.send_key(RokuKey::Right);
    }

    fn play(&mut self) {
        self.send_key(RokuKey::Play);
    }

    fn rev(&mut self) {
        self.send_key(RokuKey::Rev);
    }

    fn fwd(&mut self) {
        self.send_key(RokuKey::Fwd);
    }

    fn instant_replay(&mut self) {
        self.send_key(RokuKey::InstantReplay);
    }

    fn info(&mut self) {
        self.send_key(RokuKey::Info);
    }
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
                use rand::prelude::*;

                // TODO use actual channel icons
                let (r, g, b): (u8, u8, u8) = (
                    rand::rng().random_range(0..255),
                    rand::rng().random_range(0..255),
                    rand::rng().random_range(0..255),
                );
                let s = format!("#{:02x}{:02x}{:02x}", r, g, b);
                QString::from(s).into()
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
        map
    }
}
