//! Async SSDP discovery of Roku devices on the local network.
//!
//! Sends `M-SEARCH` multicast datagrams for `roku:ecp` devices, spaced
//! across the timeout window (SSDP resiliency best practice), and
//! collects the `LOCATION` headers of all responders until the deadline.
//!
//! This replaces the abandoned blocking `ssdp` crate (and the temporary
//! std-only M-SEARCH it stood in for); the whole flow is a single
//! `async fn` with a real deadline and structured results.

use std::net::Ipv4Addr;
use std::time::Duration;

use tokio::net::UdpSocket;
use url::Url;

use crate::roku::error::{Result, RokuError};

const SSDP_ADDR: &str = "239.255.255.250:1900";
const SSDP_MULTICAST: Ipv4Addr = Ipv4Addr::new(239, 255, 255, 250);

/// Default discovery window; devices get up to `MX` (3s) to answer.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(5);

/// Number of M-SEARCH probes sent, spaced across the timeout window.
const PROBE_COUNT: u32 = 3;

const MSEARCH_REQUEST: &str = concat!(
    "M-SEARCH * HTTP/1.1\r\n",
    "HOST: 239.255.255.250:1900\r\n",
    "MAN: \"ssdp:discover\"\r\n",
    "MX: 3\r\n",
    "ST: roku:ecp\r\n",
    "\r\n",
);

/// A Roku that answered the M-SEARCH.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredDevice {
    /// Full `LOCATION` URL, e.g. `http://192.168.1.42:8060/`.
    pub location: Url,
    /// Host part of the location; feed straight into [`Roku::new`].
    pub host: String,
}

impl DiscoveredDevice {
    fn from_url(location: Url) -> Self {
        let host = location.host_str().unwrap_or_default().to_string();
        DiscoveredDevice { location, host }
    }
}

/// Broadcast a Roku SSDP query and return every device that responds
/// within `timeout`, deduplicated by LOCATION.
///
/// Malformed or non-Roku responses are ignored; the only error cases are
/// a socket that cannot be bound/used ([`RokuError::Discovery`]) or an
/// empty result ([`RokuError::NoDevices`]).
pub async fn discover(timeout: Duration) -> Result<Vec<DiscoveredDevice>> {
    let socket = UdpSocket::bind("0.0.0.0:0")
        .await
        .map_err(RokuError::Discovery)?;

    // Joining the multicast group is best-effort: some VPN/virtual
    // interfaces reject it, and we still receive the unicast replies.
    let _ = socket.join_multicast_v4(SSDP_MULTICAST, Ipv4Addr::UNSPECIFIED);

    // First probe goes out immediately; if it cannot even be sent, there
    // is no point waiting out the window.
    socket
        .send_to(MSEARCH_REQUEST.as_bytes(), SSDP_ADDR)
        .await
        .map_err(RokuError::Discovery)?;

    let deadline = tokio::time::Instant::now() + timeout;
    let probe_gap = timeout / PROBE_COUNT;
    let mut next_probe = tokio::time::Instant::now() + probe_gap;
    let mut probes_left = PROBE_COUNT - 1;

    let mut devices: Vec<DiscoveredDevice> = Vec::new();
    let mut buf = [0u8; 2048];

    loop {
        if tokio::time::Instant::now() >= deadline {
            break;
        }
        // Wait for whichever comes first: the next probe or the deadline.
        let wake = next_probe.min(deadline);

        tokio::select! {
            received = socket.recv(&mut buf) => {
                if let Ok(n) = received {
                    if let Some(device) = device_from_reply(&buf[..n]) {
                        if !devices
                            .iter()
                            .any(|d: &DiscoveredDevice| d.location == device.location)
                        {
                            devices.push(device);
                        }
                    }
                }
                // transient recv errors just keep us listening
            }
            _ = tokio::time::sleep_until(wake) => {
                if wake < deadline && probes_left > 0 {
                    // Later probe failures are not fatal: the first send
                    // worked, so keep collecting whatever does answer.
                    let _ = socket
                        .send_to(MSEARCH_REQUEST.as_bytes(), SSDP_ADDR)
                        .await;
                    probes_left -= 1;
                    next_probe = wake + probe_gap;
                }
                // otherwise `wake` was the deadline and the loop-top
                // check ends the search on the next pass
            }
        }
    }

    if devices.is_empty() {
        Err(RokuError::NoDevices)
    } else {
        Ok(devices)
    }
}

/// Parse one SSDP reply into a [`DiscoveredDevice`], if it carries a
/// usable `LOCATION` header.
fn device_from_reply(msg: &[u8]) -> Option<DiscoveredDevice> {
    let location = parse_location(msg)?;
    Url::parse(&location).ok().map(DiscoveredDevice::from_url)
}

/// Extract the `LOCATION` header value from an SSDP response, if present.
///
/// Header names are matched case-insensitively per SSDP/HTTP rules.
fn parse_location(msg: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(msg).ok()?;
    for line in text.lines() {
        if let Some((name, value)) = line.split_once(':') {
            if name.eq_ignore_ascii_case("location") {
                let value = value.trim();
                if !value.is_empty() {
                    return Some(value.to_string());
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_REPLY: &str = "HTTP/1.1 200 OK\r\nCACHE-CONTROL: max-age=1800\r\nLOCATION: http://192.168.1.42:8060/\r\nST:roku:ecp\r\n\r\n";

    #[test]
    fn parses_location_header() {
        assert_eq!(
            parse_location(SAMPLE_REPLY.as_bytes()).as_deref(),
            Some("http://192.168.1.42:8060/")
        );
    }

    #[test]
    fn location_header_is_case_insensitive() {
        let msg = "HTTP/1.1 200 OK\r\nlocation: http://10.0.0.5:8060/\r\n\r\n";
        assert_eq!(
            parse_location(msg.as_bytes()).as_deref(),
            Some("http://10.0.0.5:8060/")
        );
    }

    #[test]
    fn missing_location_returns_none() {
        let msg = "HTTP/1.1 200 OK\r\nST:roku:ecp\r\n\r\n";
        assert_eq!(parse_location(msg.as_bytes()), None);
    }

    #[test]
    fn empty_location_returns_none() {
        let msg = "HTTP/1.1 200 OK\r\nLOCATION:\r\n\r\n";
        assert_eq!(parse_location(msg.as_bytes()), None);
    }

    #[test]
    fn invalid_utf8_returns_none() {
        let msg = b"HTTP/1.1 200 OK\r\nLOCATION: http://\xff\xfe/\r\n\r\n";
        assert_eq!(parse_location(msg), None);
    }

    #[test]
    fn reply_becomes_device_with_host() {
        let device = device_from_reply(SAMPLE_REPLY.as_bytes()).expect("sample has a LOCATION");
        assert_eq!(device.host, "192.168.1.42");
        assert_eq!(device.location.as_str(), "http://192.168.1.42:8060/");
    }

    #[test]
    fn junk_reply_is_ignored() {
        assert!(device_from_reply(b"garbage").is_none());
        assert!(device_from_reply(b"\xff\xfe\xfd").is_none());
    }

    // Exercises the real select loop on the paused clock: with nothing
    // answering, the search must consume exactly one timeout window and
    // then stop with NoDevices — no spinning, no hanging, no early exit.
    #[tokio::test(start_paused = true)]
    async fn quiet_window_ends_with_no_devices() {
        let started = tokio::time::Instant::now();
        let result = discover(Duration::from_secs(5)).await;
        assert!(matches!(result, Err(RokuError::NoDevices)));
        // The paused clock only advances to pending timers, so elapsed is
        // exactly 5s iff the loop stopped at the deadline.
        assert_eq!(started.elapsed(), Duration::from_secs(5));
    }
}
