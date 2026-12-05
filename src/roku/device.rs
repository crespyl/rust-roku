//! Parsed `/query/device-info` responses as a typed struct.
 
use crate::roku::error::Result;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DeviceInfo {
    pub friendly_name: String,
    pub model_name: String,
    pub model_number: String,
    pub serial_number: String,
    pub software_version: String,
    pub vendor_name: String,
}

/// Parse an ECP `/query/device-info` body. Only the tags above are kept;
/// extra tags the device reports are dropped.
pub fn parse_device_info(xml: &str) -> Result<DeviceInfo> {
    let doc = roxmltree::Document::parse(xml)?;

    Ok(DeviceInfo {
        friendly_name: tag_text(&doc, "friendly-device-name"),
        model_name: tag_text(&doc, "model-name"),
        model_number: tag_text(&doc, "model-number"),
        serial_number: tag_text(&doc, "serial-number"),
        software_version: tag_text(&doc, "software-version"),
        vendor_name: tag_text(&doc, "vendor-name"),
    })
}

fn tag_text(doc: &roxmltree::Document<'_>, name: &str) -> String {
    doc.descendants()
        .find(|n| n.is_element() && n.tag_name().name() == name)
        .and_then(|n| n.text())
        .unwrap_or_default()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("../../tests/fixtures/device-info.xml");

    #[test]
    fn parses_real_fixture() {
        let info = parse_device_info(FIXTURE).unwrap();
        assert_eq!(info.friendly_name, "Test Roku");
        assert_eq!(info.model_name, "Ultra (2021)");
        assert_eq!(info.model_number, "9600X");
        assert_eq!(info.vendor_name, "Roku");
        // redacted in the fixture, but present
        assert_eq!(info.serial_number, "Y123456789");
        assert!(!info.software_version.is_empty());
    }

    #[test]
    fn missing_tags_yield_empty_strings() {
        let info = parse_device_info("<device-info><vendor-name>Roku</vendor-name></device-info>")
            .unwrap();
        assert_eq!(info.vendor_name, "Roku");
        assert_eq!(info.friendly_name, "");
        assert_eq!(
            info,
            DeviceInfo {
                vendor_name: "Roku".into(),
                ..Default::default()
            }
        );
    }

    #[test]
    fn malformed_xml_is_an_error() {
        let err = parse_device_info("<device-info>").unwrap_err();
        assert!(matches!(
            err,
            crate::roku::error::RokuError::BadDeviceInfo(_)
        ));
        assert!(err.to_string().starts_with("malformed device info XML"));
    }

    #[test]
    fn unknown_tags_are_dropped() {
        let xml = "<device-info><friendly-device-name>Hi</friendly-device-name>".to_string()
            + "<future-tag>whatever</future-tag></device-info>";
        let info = parse_device_info(&xml).unwrap();
        assert_eq!(info.friendly_name, "Hi");
    }
}
