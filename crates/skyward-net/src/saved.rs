//! The WLAN network kept between starts of the recovery, as its file
//! on /metadata holds it, so that the recovery joins it again as it
//! comes up rather than asking for its password every time. Only the
//! last network joined that gave an address is kept.

use crate::supplicant::Security;
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};

/// The network kept from before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Saved {
    /// Its name as the access point sends it, which need not be UTF-8.
    pub ssid: Vec<u8>,
    /// Its name to show, as the pages showed it when it was joined.
    pub name: String,
    /// How it is protected.
    pub security: Security,
    /// Its password; empty for one that takes none.
    pub password: String,
    /// Whether it hid its name when it was joined.
    pub hidden: bool,
}

/// The network as its file holds it: each value as what it means, the
/// network's name as the bytes it is, and its protection by its name.
#[derive(Serialize, Deserialize)]
struct Kept {
    ssid: Vec<u8>,
    name: String,
    security: String,
    password: String,
    hidden: bool,
}

/// The name a protection is kept under.
fn name(security: Security) -> &'static str {
    match security {
        Security::Open => "open",
        Security::Owe => "owe",
        Security::Wep => "wep",
        Security::Psk => "psk",
        Security::Sae => "sae",
        Security::PskSae => "psk_sae",
        Security::Enterprise => "enterprise",
    }
}

/// The protection kept under a name, where the name is one.
fn named(name: &str) -> Option<Security> {
    Some(match name {
        "open" => Security::Open,
        "owe" => Security::Owe,
        "wep" => Security::Wep,
        "psk" => Security::Psk,
        "sae" => Security::Sae,
        "psk_sae" => Security::PskSae,
        "enterprise" => Security::Enterprise,
        _ => return None,
    })
}

impl Saved {
    /// Read a kept network as [`Saved::text`] writes it. One whose name
    /// is no name a network can have, or whose protection is named by
    /// no name here, does not read: a file this version does not
    /// understand is left to be written afresh, as the settings are.
    pub fn read(text: &str) -> Result<Saved> {
        let kept: Kept = serde_json::from_str(text).context("read the kept network")?;
        let security = named(&kept.security).with_context(|| format!("{} names no protection", kept.security))?;
        ensure!(!kept.ssid.is_empty() && kept.ssid.len() <= 32, "the kept network's name is no name a network can have");
        Ok(Saved { ssid: kept.ssid, name: kept.name, security, password: kept.password, hidden: kept.hidden })
    }

    /// The network as its file holds it.
    pub fn text(&self) -> String {
        let kept = Kept {
            ssid: self.ssid.clone(),
            name: self.name.clone(),
            security: name(self.security).to_string(),
            password: self.password.clone(),
            hidden: self.hidden,
        };
        serde_json::to_string_pretty(&kept).expect("a kept network always makes JSON") + "\n"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saved() -> Saved {
        Saved { ssid: b"Home\xffNet".to_vec(), name: "Home�Net".into(), security: Security::PskSae, password: "secret12".into(), hidden: true }
    }

    #[test]
    fn a_kept_network_goes_round_through_its_file() {
        for security in [Security::Open, Security::Owe, Security::Wep, Security::Psk, Security::Sae, Security::PskSae, Security::Enterprise] {
            let one = Saved { security, ..saved() };
            assert_eq!(Saved::read(&one.text()).unwrap(), one, "{security:?} by its name");
        }
        let one = saved();
        assert_eq!(Saved::read(&one.text()).unwrap(), one, "a name that is not UTF-8 is kept as its bytes");
        let json: serde_json::Value = serde_json::from_str(&one.text()).unwrap();
        assert_eq!(json["security"], "psk_sae", "the protection by its name");
        assert_eq!(json["ssid"], serde_json::json!([72, 111, 109, 101, 255, 78, 101, 116]), "the name as its bytes");
        assert_eq!(json["hidden"], true);
    }

    #[test]
    fn a_file_that_does_not_read_as_a_network_is_none_kept() {
        assert!(Saved::read("").is_err(), "empty");
        assert!(Saved::read("ssid = 1").is_err(), "not JSON");
        assert!(Saved::read(r#"{ "ssid": [72], "name": "H" }"#).is_err(), "what it leaves out does not read");
        let unknown = r#"{ "ssid": [72], "name": "H", "security": "wpa9", "password": "", "hidden": false }"#;
        assert!(Saved::read(unknown).is_err(), "a protection named by no name here");
        let nameless = r#"{ "ssid": [], "name": "", "security": "open", "password": "", "hidden": false }"#;
        assert!(Saved::read(nameless).is_err(), "a name no network can have");
        let long = serde_json::json!({ "ssid": vec![b'a'; 33], "name": "a", "security": "open", "password": "", "hidden": false });
        assert!(Saved::read(&long.to_string()).is_err(), "a name too long to be a network's");
    }
}
