//! Remote-control keys accepted by the Roku ECP API.

use std::str::FromStr;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum RokuKey {
    Home,
    Rev,
    Fwd,
    Play,
    #[default] Select,
    Left,
    Right,
    Down,
    Up,
    Back,
    InstantReplay,
    Info,
    Backspace,
    Search,
    Enter,
}

impl RokuKey {
    /// The key name as spelled in the ECP URL path (e.g. `keypress/Info`).
    pub fn as_str(&self) -> &'static str {
        match *self {
            RokuKey::Home => "Home",
            RokuKey::Rev => "Rev",
            RokuKey::Fwd => "Fwd",
            RokuKey::Play => "Play",
            RokuKey::Select => "Select",
            RokuKey::Left => "Left",
            RokuKey::Right => "Right",
            RokuKey::Down => "Down",
            RokuKey::Up => "Up",
            RokuKey::Back => "Back",
            RokuKey::InstantReplay => "InstantReplay",
            RokuKey::Info => "Info",
            RokuKey::Backspace => "Backspace",
            RokuKey::Search => "Search",
            RokuKey::Enter => "Enter",
        }
    }
}

impl std::fmt::Display for RokuKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for RokuKey {
    type Err = ();

    /// Parse an ECP key name. Case-sensitive, matching Roku's own spelling;
    /// Phase 3's unified QML keypress method relies on this.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(match s {
            "Home" => RokuKey::Home,
            "Rev" => RokuKey::Rev,
            "Fwd" => RokuKey::Fwd,
            "Play" => RokuKey::Play,
            "Select" => RokuKey::Select,
            "Left" => RokuKey::Left,
            "Right" => RokuKey::Right,
            "Down" => RokuKey::Down,
            "Up" => RokuKey::Up,
            "Back" => RokuKey::Back,
            "InstantReplay" => RokuKey::InstantReplay,
            "Info" => RokuKey::Info,
            "Backspace" => RokuKey::Backspace,
            "Search" => RokuKey::Search,
            "Enter" => RokuKey::Enter,
            _ => return Err(()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::RokuKey;
    use std::str::FromStr;

    #[test]
    fn roundtrips_through_from_str() {
        for key in [
            RokuKey::Home,
            RokuKey::Rev,
            RokuKey::Fwd,
            RokuKey::Play,
            RokuKey::Select,
            RokuKey::Left,
            RokuKey::Right,
            RokuKey::Down,
            RokuKey::Up,
            RokuKey::Back,
            RokuKey::InstantReplay,
            RokuKey::Info,
            RokuKey::Backspace,
            RokuKey::Search,
            RokuKey::Enter,
        ] {
            assert_eq!(RokuKey::from_str(key.as_str()).unwrap(), key);
        }
    }

    #[test]
    fn rejects_unknown_names_case_sensitively() {
        assert!(RokuKey::from_str("home").is_err());
        assert!(RokuKey::from_str("VolumeUp").is_err());
    }

    #[test]
    fn default_is_select() {
        assert_eq!(RokuKey::default(), RokuKey::Select);
    }
}
