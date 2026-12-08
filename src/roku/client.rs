//! The async Roku ECP client.
//!
//! One `reqwest::Client` is built in [`Roku::new`] and shared by every
//! request; `keypress`/`launch_app` are real `async fn`s that report
//! success or failure through [`RokuError`].

use std::time::Duration;

use url::Url;

use crate::roku::apps::{parse_app_list, RokuApp};
use crate::roku::device::{parse_device_info, DeviceInfo};
use crate::roku::error::{Result, RokuError};
use crate::roku::keys::RokuKey;

const ECP_PORT: u16 = 8060;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug)]
pub struct Roku {
    http: reqwest::Client,
    base: Url,
    app_list: Vec<RokuApp>,
    device_info: DeviceInfo,
}

impl Roku {
    /// One shared client; connects lazily per request via the pool.
    fn client() -> reqwest::Client {
        reqwest::Client::builder()
            .timeout(REQUEST_TIMEOUT)
            .build()
            // The only documented expect in the `roku` module: with
            // `default-features = false` (no TLS) the builder is infallible.
            .expect("reqwest client build is infallible without TLS")
    }

    /// Connect to a Roku by host name/address: fetch device info and the
    /// app list concurrently, failing with [`RokuError`] if either does.
    pub async fn new(host: &str) -> Result<Roku> {
        let http = Self::client();
        let base = Url::parse(&format!("http://{host}:{ECP_PORT}/")).map_err(RokuError::BadUrl)?;

        let (device_info, app_list) = tokio::try_join!(
            Roku::fetch_device_info(&http, &base),
            Roku::fetch_app_list(&http, &base),
        )?;

        Ok(Roku {
            http,
            base,
            app_list,
            device_info,
        })
    }

    async fn fetch_device_info(http: &reqwest::Client, base: &Url) -> Result<DeviceInfo> {
        let body = get_text(http, base, "query/device-info").await?;
        parse_device_info(&body)
    }

    async fn fetch_app_list(http: &reqwest::Client, base: &Url) -> Result<Vec<RokuApp>> {
        let body = get_text(http, base, "query/apps").await?;
        parse_app_list(&body)
    }

    /// The device info captured at construction time.
    pub fn device_info(&self) -> &DeviceInfo {
        &self.device_info
    }

    /// The channel list captured at construction time.
    pub fn apps(&self) -> &[RokuApp] {
        &self.app_list
    }

    /// Fire a keypress and await Roku's acknowledgement.
    pub async fn keypress(&self, key: RokuKey) -> Result<()> {
        self.post_path(&format!("keypress/{}", key.as_str())).await
    }

    /// Launch a specific app and await Roku's acknowledgement.
    pub async fn launch_app(&self, app_id: u32) -> Result<()> {
        self.post_path(&format!("launch/{app_id}")).await
    }

    pub fn icon_url(&self, app_id: u32) -> String {
        icon_url(&self.base, app_id)
    }

    async fn post_path(&self, path: &str) -> Result<()> {
        let url = self.base.join(path).map_err(RokuError::BadUrl)?;
        let host = get_host(&url);

        let resp = match self.http.post(url).send().await {
            Ok(resp) => resp,
            Err(e) => return Err(RokuError::Unreachable { host, source: e }),
        };

        if resp.status().is_success() {
            Ok(())
        } else {
            Err(RokuError::HttpStatus {
                host,
                status: resp.status().as_u16(),
                path: path.to_string(),
            })
        }
    }
}

async fn get_text(http: &reqwest::Client, base: &Url, path: &str) -> Result<String> {
    let url = base.join(path).map_err(RokuError::BadUrl)?;
    let host = get_host(&url);

    let resp = match http.get(url).send().await {
        Ok(resp) => resp,
        Err(e) => return Err(RokuError::Unreachable { host, source: e }),
    };

    if !resp.status().is_success() {
        return Err(RokuError::HttpStatus {
            host,
            status: resp.status().as_u16(),
            path: path.to_string(),
        });
    }

    resp.text()
        .await
        .map_err(|e| RokuError::BadResponse { host, source: e })
}

fn get_host(url: &Url) -> String {
    url.host_str().unwrap_or_default().to_string()
}

/// Build the `/query/icon/<app_id>` URL against a device's base URL.
/// Split out from [`Roku::icon_url`] so the formatting is testable
/// without a live device.
fn icon_url(base: &Url, app_id: u32) -> String {
    base.join(&format!("query/icon/{app_id}"))
        .map(|u| u.as_str().to_string())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_url_is_well_formed() {
        let base = Url::parse("http://10.0.0.200:8060/").unwrap();
        assert_eq!(icon_url(&base, 12), "http://10.0.0.200:8060/query/icon/12");
        assert_eq!(icon_url(&base, 50539), "http://10.0.0.200:8060/query/icon/50539");
    }

    #[test]
    fn icon_url_survives_base_without_trailing_slash() {
        // Url::parse keeps the trailing slash off; join() replaces the
        // last path segment, so a trailing slash is essential.
        let base = Url::parse("http://roku.local:8060").unwrap();
        assert_eq!(base.path(), "/");
        assert_eq!(icon_url(&base, 837), "http://roku.local:8060/query/icon/837");
    }
}
