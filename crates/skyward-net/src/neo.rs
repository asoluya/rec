//! NeoHyperOS's own file service: not an AList, but the site's own
//! API. Anonymously it serves one channel, `stable`: a folder of
//! version folders, and in each, the builds for every phone it
//! supports, each with the signed address it is downloaded from in
//! the listing itself. The address runs out; a turned-down download
//! lists the folder again for a fresh one. No account is signed in.
//!
//! The packages page shows this phone's builds alone: in a version
//! folder, a file is listed only where its name carries `-myron-`,
//! this phone's codename, as the site names its builds
//! `NeoHyper-<version>-myron-…`. A version folder with no build for
//! this phone lists as empty.

use crate::alist::Entry;
use anyhow::{bail, Context, Result};
use serde::Deserialize;

/// The site's name as the packages page shows it, in one place so it
/// is changed in one place.
pub const NAME: &str = "NeoHyperOS";

/// The site the packages page browses.
pub const BASE: &str = "https://nh.nekonemo.cn";

/// The one channel the site serves without an account.
const CHANNEL: &str = "stable";

/// What the site is asked as: it serves any browser string.
const UA: &str = "Mozilla/5.0 (Linux; Android 17; myron) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Mobile Safari/537.36";

/// The mark of this phone's builds in a file's name.
const MYRON: &str = "-myron-";

/// The folder under `path` that `name` is in; the top is the empty
/// path, the channel's own root.
pub fn child(path: &str, name: &str) -> String {
    if path.is_empty() {
        name.to_string()
    } else {
        format!("{}/{name}", path.trim_end_matches('/'))
    }
}

/// The folder `path` is in; none for the top.
pub fn parent(path: &str) -> Option<String> {
    if path.is_empty() {
        return None;
    }
    match path.rsplit_once('/') {
        Some((up, _)) => Some(up.to_string()),
        None => Some(String::new()),
    }
}

#[derive(Deserialize)]
struct Listed {
    entries: Option<Vec<Raw>>,
}

#[derive(Deserialize)]
struct Raw {
    name: String,
    is_dir: bool,
    size: u64,
    download_url: Option<String>,
}

/// The entries of the folder at `path`, as the site's answer `answer`
/// tells of them: folders first, then by name, as the other source
/// orders its own; below the top, this phone's files alone.
pub fn listing(answer: &str, path: &str) -> Result<Vec<Entry>> {
    let listed: Listed = serde_json::from_str(answer).context("read the site's answer")?;
    let mut entries: Vec<Entry> = listed
        .entries
        .unwrap_or_default()
        .into_iter()
        .filter(|raw| raw.is_dir || path.is_empty() || raw.name.contains(MYRON))
        .map(|raw| Entry { name: raw.name, dir: raw.is_dir, size: raw.size, url: raw.download_url })
        .collect();
    entries.sort_by(|a, b| b.dir.cmp(&a.dir).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    Ok(entries)
}

/// `path` as a query value: all but the unreserved and the folder
/// mark are written as the bytes they are.
fn encoded(path: &str) -> String {
    let mut out = String::new();
    for byte in path.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Every entry of the folder at `path` on the site `base` is at, in
/// the one channel served without an account. Each ask takes a
/// connection of its own, as the other source's asks do.
pub fn list(agent: &ureq::Agent, base: &str, path: &str) -> Result<Vec<Entry>> {
    let url = format!("{}/api/files/{}?path={}", base.trim_end_matches('/'), CHANNEL, encoded(path));
    let mut response = agent
        .get(&url)
        .header("User-Agent", UA)
        .header("Connection", "close")
        .call()
        .with_context(|| format!("ask {url}"))?;
    let status = response.status();
    let text = response.body_mut().read_to_string().with_context(|| format!("read the answer of {url}"))?;
    if !status.is_success() {
        bail!("{url} answered {status}");
    }
    listing(&text, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the site answered of its top on 2026-11-29: version
    /// folders, newest first as it names them.
    const TOP: &str = r#"{"channel":"stable","entries":[{"name":"2.0.9.0","is_dir":true,"size":0,"modified":"2026-11-20T00:00:00Z","download_url":null},{"name":"2.0.7.5-Enhanced","is_dir":true,"size":0,"modified":"2026-11-01T00:00:00Z","download_url":null}]}"#;

    /// What it answered of one version folder the same day, with this
    /// phone's build among other phones'.
    const VERSION: &str = r#"{"channel":"stable","entries":[
        {"name":"NeoHyper-2.0.9.0-myron-ota_full-OS4.0.6.0.XPMCNXM-nemo-17.0-9ce12d70f8.zip","is_dir":false,"size":9391242264,"modified":"2026-11-20T00:00:00Z","download_url":"https://nh.nekonemo.cn/dl/1796000000.deadbeef/stable/2.0.9.0/NeoHyper-2.0.9.0-myron-ota_full-OS4.0.6.0.XPMCNXM-nemo-17.0-9ce12d70f8.zip"},
        {"name":"NeoHyper-2.0.9.0-haotian-ota_full-OS4.0.6.0.XPMCXXX-nemo-17.0-11111111.zip","is_dir":false,"size":9000000000,"modified":"2026-11-20T00:00:00Z","download_url":"https://nh.nekonemo.cn/dl/1796000000.deadbeef/stable/2.0.9.0/other.zip"},
        {"name":"NeoHyper-2.0.9.0-myron-recovery-OS4.0.6.0.zip","is_dir":false,"size":104857600,"modified":"2026-11-20T00:00:00Z","download_url":null}
    ]}"#;

    #[test]
    fn the_top_lists_its_version_folders_unfiltered() {
        let entries = listing(TOP, "").unwrap();
        assert_eq!(entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["2.0.7.5-Enhanced", "2.0.9.0"], "folders by name");
        assert!(entries.iter().all(|e| e.dir && e.url.is_none()));
    }

    #[test]
    fn a_version_folder_lists_this_phones_builds_alone_with_their_addresses() {
        let entries = listing(VERSION, "2.0.9.0").unwrap();
        assert_eq!(entries.len(), 2, "the other phone's build is left out: {entries:?}");
        let full = &entries[0];
        assert_eq!(full.size, 9_391_242_264);
        assert!(full.url.as_deref().is_some_and(|u| u.starts_with("https://nh.nekonemo.cn/dl/")), "its signed address comes with it");
        assert_eq!(entries[1].url, None, "a build the site gives no address for keeps none");
        assert!(listing("not json", "").is_err());
        assert_eq!(listing(r#"{"channel":"stable","entries":null}"#, "2.0.9.0").unwrap(), Vec::new(), "a folder with nothing for this phone is empty");
    }

    #[test]
    fn folders_climb_to_the_top_and_no_further() {
        assert_eq!(child("", "2.0.9.0"), "2.0.9.0");
        assert_eq!(child("2.0.9.0", "sub"), "2.0.9.0/sub");
        assert_eq!(parent("2.0.9.0").as_deref(), Some(""));
        assert_eq!(parent("2.0.9.0/sub").as_deref(), Some("2.0.9.0"));
        assert_eq!(parent(""), None);
    }

    #[test]
    fn a_path_is_written_into_a_query_whole() {
        assert_eq!(encoded("2.0.9.0"), "2.0.9.0");
        assert_eq!(encoded("a b/c+d"), "a%20b/c%2Bd");
    }

    /// A server on this computer that answers the one listing asked
    /// for, and gives the ask it was made.
    fn server() -> (String, std::thread::JoinHandle<String>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let held = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut chunk = [0u8; 1024];
            while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                let n = s.read(&mut chunk).unwrap();
                if n == 0 {
                    break;
                }
                request.extend_from_slice(&chunk[..n]);
            }
            write!(s, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}", TOP.len(), TOP).unwrap();
            String::from_utf8(request).unwrap()
        });
        (url, held)
    }

    #[test]
    fn a_folder_is_asked_for_over_get_with_a_browser_name() {
        let agent = crate::http::agent(Default::default());
        let (base, held) = server();
        let entries = list(&agent, &base, "").unwrap();
        assert_eq!(entries.len(), 2);
        let asked = held.join().unwrap();
        assert!(asked.starts_with("GET /api/files/stable?path= HTTP/"), "the channel's top: {asked}");
        assert!(asked.to_lowercase().contains("user-agent: mozilla/5.0"), "asked as a browser: {asked}");
        assert!(asked.to_lowercase().contains("connection: close"), "a connection of its own: {asked}");
    }
}
