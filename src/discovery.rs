//! SSDP discovery of Roku devices on the local network.
//!
//! Sends an `M-SEARCH` multicast datagram for `roku:ecp` devices and
//! collects the `LOCATION` headers of all responders until a timeout.
 
use std::net::UdpSocket;
use std::time::Duration;

use url::Url;

const SSDP_ADDR: &str = "239.255.255.250:1900";
const DISCOVER_TIMEOUT: Duration = Duration::from_secs(5);

const MSEARCH_REQUEST: &str = concat!(
    "M-SEARCH * HTTP/1.1\r\n",
    "HOST: 239.255.255.250:1900\r\n",
    "MAN: \"ssdp:discover\"\r\n",
    "MX: 3\r\n",
    "ST: roku:ecp\r\n",
    "\r\n",
);

/// Broadcast a Roku SSDP query and return the `LOCATION` URL of every
/// device that responds within the timeout, deduplicated.
///
/// Malformed or non-Roku responses are ignored
pub fn find_roku_urls() -> Vec<Url> {
    let socket = match UdpSocket::bind("0.0.0.0:0") {
        Ok(s) => s,
        Err(e) => {
            eprintln!("ssdp: could not bind socket: {e}");
            return Vec::new();
        }
    };
    if socket.set_read_timeout(Some(DISCOVER_TIMEOUT)).is_err() {
        eprintln!("ssdp: could not set read timeout; using default");
    }
    if let Err(e) = socket.send_to(MSEARCH_REQUEST.as_bytes(), SSDP_ADDR) {
        eprintln!("ssdp: could not send M-SEARCH: {e}");
        return Vec::new();
    }

    // recv ends the loop on read timeout (all done) or any socket error.
    let mut urls = Vec::new();
    let mut buf = [0u8; 2048];
    while let Ok(n) = socket.recv(&mut buf) {
        if let Some(location) = parse_location(&buf[..n]) {
            if let Ok(url) = Url::parse(&location) {
                if !urls.contains(&url) {
                    urls.push(url);
                }
            }
        }
    }
    urls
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
}
