//! Async library for talking to a Roku on the local network.
//!
//! Everything here runs on tokio and reports failures through
//! [`RokuError`] — no `unwrap`/`expect`/`panic!` in this module (the
//! single documented exception is the infallible reqwest client
//! builder in [`client`]).

pub mod apps;
pub mod client;
pub mod device;
pub mod discovery;
pub mod error;
pub mod keys;

pub use apps::{parse_app_list, RokuApp};
pub use client::Roku;
pub use device::{parse_device_info, DeviceInfo};
pub use discovery::{discover, DiscoveredDevice};
pub use error::{Result, RokuError};
pub use keys::RokuKey;
