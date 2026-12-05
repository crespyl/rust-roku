//! Error type for the whole `roku` module.
//!
//! Library code returns this instead of panicking; `Display` messages are
//! written to be safe to show in the UI status bar.

use thiserror::Error;

#[derive(Debug, Error)]
pub enum RokuError {
    #[error("device at {host} unreachable: {source}")]
    Unreachable {
        host: String,
        #[source]
        source: reqwest::Error,
    },

    #[error("device at {host} returned HTTP {status} for /{path}")]
    HttpStatus {
        host: String,
        status: u16,
        path: String,
    },

    #[error("error reading response from device at {host}: {source}")]
    BadResponse {
        host: String,
        #[source]
        source: reqwest::Error,
    },

    #[error("could not build request URL: {0}")]
    BadUrl(#[source] url::ParseError),

    #[error("malformed device info XML: {0}")]
    BadDeviceInfo(#[from] roxmltree::Error),

    // No #[from]: roxmltree::Error already maps into BadDeviceInfo, and
    // thiserror refuses two From impls for the same type. Construct it
    // explicitly in apps.rs.
    #[error("malformed app list XML: {0}")]
    BadAppList(roxmltree::Error),

    #[error("discovery failed: {0}")]
    Discovery(#[source] std::io::Error),

    #[error("no devices found")]
    NoDevices,
}

pub type Result<T> = std::result::Result<T, RokuError>;

#[cfg(test)]
mod tests {
    use super::RokuError;

    #[test]
    fn display_messages_are_ui_safe() {
        assert_eq!(RokuError::NoDevices.to_string(), "no devices found");

        let io = std::io::Error::new(std::io::ErrorKind::Other, "socket blew up");
        assert_eq!(
            RokuError::Discovery(io).to_string(),
            "discovery failed: socket blew up"
        );

        let host = "10.0.0.200".to_string();
        let err = RokuError::HttpStatus {
            host,
            status: 500,
            path: "keypress/Home".into(),
        };
        assert_eq!(
            err.to_string(),
            "device at 10.0.0.200 returned HTTP 500 for /keypress/Home"
        );
    }
}
