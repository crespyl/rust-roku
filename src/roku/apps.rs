//! Parsed `/query/apps` responses.

use crate::roku::error::{Result, RokuError};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RokuApp {
    pub id: u32,
    pub name: String,
}

/// Parse an ECP `/query/apps` body into launchable channels.
///
/// Non-`appl` entries (imagers, etc.) and `<app>` nodes with a missing or
/// non-numeric id are skipped rather than treated as errors: a single
/// malformed entry should not take down the whole channel list.
/// Well-formed XML with no apps yields an empty list.
pub fn parse_app_list(xml: &str) -> Result<Vec<RokuApp>> {
    let doc = roxmltree::Document::parse(xml).map_err(RokuError::BadAppList)?;

    let mut apps = Vec::new();
    for node in doc.descendants() {
        if !node.is_element() || node.tag_name().name() != "app" {
            continue;
        }
        if node.attribute("type") != Some("appl") {
            continue;
        }
        let (Some(id), Some(name)) = (node.attribute("id"), node.text()) else {
            continue;
        };
        let Ok(id) = id.parse() else {
            continue;
        };
        apps.push(RokuApp {
            id,
            name: name.to_string(),
        });
    }

    Ok(apps)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("../../tests/fixtures/apps.xml");

    #[test]
    fn parses_real_fixture() {
        let apps = parse_app_list(FIXTURE).unwrap();
        assert!(apps.contains(&RokuApp {
            id: 12,
            name: "Netflix".into(),
        }));
        assert!(apps.contains(&RokuApp {
            id: 837,
            name: "YouTube".into(),
        }));
        // the non-`appl` imager and the id-less node are skipped
        assert_eq!(apps.len(), 4);
        assert!(apps
            .iter()
            .all(|a| a.name != "Fake Imager" && !a.name.is_empty()));
    }

    #[test]
    fn empty_app_list() {
        assert_eq!(
            parse_app_list("<?xml version=\"1.0\"?><apps></apps>").unwrap(),
            vec![]
        );
    }

    #[test]
    fn skips_nodes_with_bad_id_or_missing_name() {
        let xml = r#"<apps>
            <app id="abc" type="appl">Broken Id</app>
            <app id="5" type="appl"></app>
            <app type="appl">No Id At All</app>
            <app id="7" type="appl">Good</app>
        </apps>"#;
        let apps = parse_app_list(xml).unwrap();
        assert_eq!(
            apps,
            vec![RokuApp {
                id: 7,
                name: "Good".into()
            }]
        );
    }

    #[test]
    fn malformed_xml_is_an_error() {
        let err = parse_app_list("<apps><app></apps>").unwrap_err();
        assert!(matches!(err, RokuError::BadAppList(_)));
        assert!(err.to_string().starts_with("malformed app list XML"));
    }
}
