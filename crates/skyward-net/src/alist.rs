//! A package site that is an AList over a cloud drive: its folders are
//! listed and a file in one is handed out at a signed address of the
//! drive itself, which runs out within minutes and is asked for again
//! when it does. No account is signed in; the site lets anyone read it.

use anyhow::{bail, ensure, Context, Result};
use serde::Deserialize;

/// The site the packages page browses.
pub const BASE: &str = "https://jn.milkc.us.kg";

/// The folder the packages page opens at: the site's own top answers
/// nothing to a listing, so browsing starts in the cloud drive's folder.
pub const ROOT: &str = "/139YunCloud";

/// How many entries a listing asks for at a time.
const PER_PAGE: u64 = 100;

/// One entry of a folder of a source: the shape every source's
/// listing is read into, whichever site stands behind it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    /// A folder to look in, rather than a file to download.
    pub dir: bool,
    /// Bytes; nothing for a folder.
    pub size: u64,
    /// The address the file is downloaded from, where the source
    /// hands one out with its listing (NeoHyperOS does); a source
    /// asked for a file's address as the download starts (the AList
    /// site) leaves this empty.
    pub url: Option<String>,
}

/// The folder under `path` that `name` is in.
pub fn child(path: &str, name: &str) -> String {
    format!("{}/{name}", path.trim_end_matches('/'))
}

/// The folder `path` is in; none for [`ROOT`], over which the page does
/// not climb.
pub fn parent(path: &str) -> Option<String> {
    if path == ROOT {
        return None;
    }
    let (up, _) = path.rsplit_once('/')?;
    Some(if up.is_empty() { ROOT.to_string() } else { up.to_string() })
}

#[derive(Deserialize)]
struct Envelope<T> {
    code: i64,
    message: String,
    data: Option<T>,
}

#[derive(Deserialize)]
struct Listed {
    content: Option<Vec<Raw>>,
    total: u64,
}

#[derive(Deserialize)]
struct Raw {
    name: String,
    size: u64,
    is_dir: bool,
}

#[derive(Deserialize)]
struct Got {
    raw_url: String,
}

/// What an answer of the site holds: its `data`, where it answered; a
/// refusal in the answer's own words where it did not.
fn held<T: serde::de::DeserializeOwned>(answer: &str) -> Result<T> {
    let e: Envelope<T> = serde_json::from_str(answer).context("read the package site's answer")?;
    ensure!(e.code == 200, "the package site answered {}: {}", e.code, e.message);
    e.data.context("the package site's answer holds nothing")
}

/// The entries of a folder, as one page of its listing tells of them, and
/// how many the folder holds in all: folders first, then by name, as the
/// file manager orders its own.
pub fn listing(answer: &str) -> Result<(Vec<Entry>, u64)> {
    let listed: Listed = held(answer)?;
    let mut entries: Vec<Entry> = listed
        .content
        .unwrap_or_default()
        .into_iter()
        .map(|raw| Entry { name: raw.name, dir: raw.is_dir, size: raw.size, url: None })
        .collect();
    entries.sort_by(|a, b| b.dir.cmp(&a.dir).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    Ok((entries, listed.total))
}

/// The signed address a file is downloaded from, as the site's answer
/// asking for the file tells of it.
pub fn raw_url(answer: &str) -> Result<String> {
    let got: Got = held(answer)?;
    ensure!(!got.raw_url.is_empty(), "the package site gives no address to download from");
    Ok(got.raw_url)
}

/// Ask the site at `url` with `body` as JSON, and read its answer. Each
/// ask takes a connection of its own, never one the agent is holding
/// over: a held connection the site's edge has since closed is answered
/// with silence — the asking meets an end of file before a word of the
/// answer — where a fresh one is answered at once.
fn ask(agent: &ureq::Agent, url: &str, body: serde_json::Value) -> Result<String> {
    let mut response = agent
        .post(url)
        .header("Content-Type", "application/json")
        .header("Connection", "close")

        .send(body.to_string())
        .with_context(|| format!("ask {url}"))?;
    let status = response.status();
    let text = response.body_mut().read_to_string().with_context(|| format!("read the answer of {url}"))?;
    if !status.is_success() {
        bail!("{url} answered {status}");
    }
    Ok(text)
}

/// Every entry of the folder at `path` on the site `base` is at, asked
/// for a page at a time until the folder has told of all of them.
pub fn list(agent: &ureq::Agent, base: &str, path: &str) -> Result<Vec<Entry>> {
    let url = format!("{}/api/fs/list", base.trim_end_matches('/'));
    let mut entries = Vec::new();
    let mut page = 1;
    loop {
        let body = serde_json::json!({ "path": path, "password": "", "page": page, "per_page": PER_PAGE, "refresh": false });
        let (mut got, total) = listing(&ask(agent, &url, body)?)?;
        let told = got.len();
        entries.append(&mut got);
        if told == 0 || (entries.len() as u64) >= total {
            break;
        }
        page += 1;
    }
    Ok(entries)
}

/// The address to download the file at `path` on the site `base` is at
/// from, signed for minutes: it is asked for as the download starts, and
/// again once one is turned down.
pub fn locate(agent: &ureq::Agent, base: &str, path: &str) -> Result<String> {
    let url = format!("{}/api/fs/get", base.trim_end_matches('/'));
    let body = serde_json::json!({ "path": path, "password": "" });
    raw_url(&ask(agent, &url, body)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the site answered of the K90 Pro Max's folder on 2026-11-29,
    /// with two of its eight packages kept.
    const K90PM: &str = r#"{"code":200,"message":"success","data":{"content":[{"name":"K90PM 3.0.4.0[1DD08].zip","size":8172367834,"is_dir":false,"modified":"2026-03-12T22:18:50.765+08:00"},{"name":"K90PM 4.0.8.0[0244C].zip","size":8610674627,"is_dir":false,"modified":"2026-11-27T21:21:05.009+08:00"}],"total":8,"provider":"unknown"}}"#;

    /// What the site answered of the cloud drive's folder the same day.
    const DRIVE: &str = r#"{"code":200,"message":"success","data":{"content":[{"name":"→[包]新机型","size":0,"is_dir":true},{"name":"[实用]_工具","size":0,"is_dir":true}],"total":2}}"#;

    #[test]
    fn a_listing_gives_its_entries_and_how_many_the_folder_holds() {
        let (entries, total) = listing(K90PM).unwrap();
        assert_eq!(total, 8, "the folder holds more than one page tells of");
        assert_eq!(
            entries,
            [
                Entry { name: "K90PM 3.0.4.0[1DD08].zip".into(), dir: false, size: 8_172_367_834, url: None },
                Entry { name: "K90PM 4.0.8.0[0244C].zip".into(), dir: false, size: 8_610_674_627, url: None },
            ]
        );
        let (entries, _) = listing(DRIVE).unwrap();
        assert!(entries.iter().all(|e| e.dir), "folders, to look in");
        assert_eq!(entries[0].name, "[实用]_工具", "folders first, then by name");
    }

    #[test]
    fn an_empty_folder_and_a_refusal_are_read_as_they_are() {
        let (entries, total) = listing(r#"{"code":200,"message":"success","data":{"content":null,"total":0}}"#).unwrap();
        assert!(entries.is_empty());
        assert_eq!(total, 0);
        let e = listing(r#"{"code":403,"message":"password is incorrect or you have no permission","data":null}"#).unwrap_err();
        assert_eq!(e.to_string(), "the package site answered 403: password is incorrect or you have no permission");
        assert!(listing("not json").is_err());
        assert!(listing(r#"{"code":200,"message":"success","data":null}"#).is_err(), "an answer that holds nothing");
    }

    #[test]
    fn asking_for_a_file_gives_the_signed_address() {
        let answer = r#"{"code":200,"message":"success","data":{"name":"a.zip","size":3,"is_dir":false,"raw_url":"https://example.cn/a.zip?X-Amz-Expires=900"}}"#;
        assert_eq!(raw_url(answer).unwrap(), "https://example.cn/a.zip?X-Amz-Expires=900");
        assert!(raw_url(r#"{"code":200,"message":"success","data":{"raw_url":""}}"#).is_err(), "no address to download from");
    }

    #[test]
    fn folders_climb_to_the_top_the_page_opens_at_and_no_further() {
        assert_eq!(child(ROOT, "→[包]新机型"), "/139YunCloud/→[包]新机型");
        assert_eq!(child("/139YunCloud/→[包]新机型", "K90PM"), "/139YunCloud/→[包]新机型/K90PM");
        assert_eq!(parent("/139YunCloud/→[包]新机型/K90PM").as_deref(), Some("/139YunCloud/→[包]新机型"));
        assert_eq!(parent("/139YunCloud/→[包]新机型").as_deref(), Some(ROOT));
        assert_eq!(parent(ROOT), None);
    }

    /// A server on this computer that answers the listings of a folder of
    /// 3 entries a page of 2 at a time, and gives the pages it was asked
    /// for.
    fn server() -> (String, std::thread::JoinHandle<Vec<String>>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let held = std::thread::spawn(move || {
            let mut asked = Vec::new();
            for page in 1..=2 {
                let (mut s, _) = listener.accept().unwrap();
                let mut request = Vec::new();
                let mut chunk = [0u8; 1024];
                let mut body_at = None;
                while body_at.is_none() || request.len() < body_at.unwrap() {
                    let n = s.read(&mut chunk).unwrap();
                    if n == 0 {
                        break;
                    }
                    request.extend_from_slice(&chunk[..n]);
                    if body_at.is_none()
                        && let Some(at) = request.windows(4).position(|w| w == b"\r\n\r\n")
                    {
                        let head = String::from_utf8_lossy(&request[..at]).into_owned();
                        let len: usize = head
                            .lines()
                            .find_map(|line| line.to_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse().unwrap()))
                            .unwrap_or(0);
                        body_at = Some(at + 4 + len);
                    }
                }
                let text = String::from_utf8(request).unwrap();
                asked.push(text);
                let entries: Vec<String> = (0..2)
                    .filter_map(|k| {
                        let i = (page - 1) * 2 + k;
                        (i < 3).then(|| format!(r#"{{"name":"f{i}.zip","size":{},"is_dir":false}}"#, i + 1))
                    })
                    .collect();
                let answer = format!(r#"{{"code":200,"message":"success","data":{{"content":[{}],"total":3}}}}"#, entries.join(","));
                write!(s, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}", answer.len(), answer).unwrap();
            }
            asked
        });
        (url, held)
    }

    #[test]
    fn a_folder_is_listed_a_page_at_a_time_until_it_has_told_of_all() {
        let agent = crate::http::agent(Default::default());
        let (base, held) = server();
        let entries = list(&agent, &base, "/139YunCloud").unwrap();
        assert_eq!(entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["f0.zip", "f1.zip", "f2.zip"]);
        let asked = held.join().unwrap();
        assert_eq!(asked.len(), 2, "two pages for three entries");
        assert!(asked[0].contains(r#""page":1"#) && asked[0].contains(r#""path":"/139YunCloud""#), "{}", asked[0]);
        assert!(asked[1].contains(r#""page":2"#));
        assert!(
            asked.iter().all(|a| a.to_lowercase().contains("connection: close")),
            "each ask takes a connection of its own: {asked:?}"
        );
    }

    /// A server that answers one ask per connection and drops the
    /// connection as it answers: a second ask arriving on a connection
    /// already used is met with silence, as the site's edge meets one.
    /// It gives the asks it was made and how many came on a connection
    /// already used.
    fn one_ask_per_connection() -> (String, std::thread::JoinHandle<(Vec<String>, usize)>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let held = std::thread::spawn(move || {
            let mut asked = Vec::new();
            let mut reused = 0;
            for page in 1..=2 {
                let (mut s, _) = listener.accept().unwrap();
                let mut request = Vec::new();
                let mut chunk = [0u8; 1024];
                let mut body_at = None;
                while body_at.is_none() || request.len() < body_at.unwrap() {
                    let n = s.read(&mut chunk).unwrap();
                    if n == 0 {
                        break;
                    }
                    request.extend_from_slice(&chunk[..n]);
                    if body_at.is_none()
                        && let Some(at) = request.windows(4).position(|w| w == b"\r\n\r\n")
                    {
                        let head = String::from_utf8_lossy(&request[..at]).into_owned();
                        let len: usize = head
                            .lines()
                            .find_map(|line| line.to_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse().unwrap()))
                            .unwrap_or(0);
                        body_at = Some(at + 4 + len);
                    }
                }
                asked.push(String::from_utf8(request).unwrap());
                let entries: Vec<String> = (0..2)
                    .filter_map(|k| {
                        let i = (page - 1) * 2 + k;
                        (i < 3).then(|| format!(r#"{{"name":"f{i}.zip","size":{},"is_dir":false}}"#, i + 1))
                    })
                    .collect();
                let answer = format!(r#"{{"code":200,"message":"success","data":{{"content":[{}],"total":3}}}}"#, entries.join(","));
                write!(s, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}", answer.len(), answer).unwrap();
                // A second ask on this connection is a reuse: it is met
                // with silence, and counted.
                s.set_read_timeout(Some(std::time::Duration::from_millis(300))).unwrap();
                let mut extra = [0u8; 64];
                if let Ok(n) = s.read(&mut extra)
                    && n > 0
                {
                    reused += 1;
                }
            }
            (asked, reused)
        });
        (url, held)
    }

    #[test]
    fn a_listing_never_asks_twice_on_one_connection() {
        let agent = crate::http::agent(Default::default());
        let (base, held) = one_ask_per_connection();
        let entries = list(&agent, &base, "/139YunCloud").unwrap();
        assert_eq!(entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["f0.zip", "f1.zip", "f2.zip"]);
        let (asked, reused) = held.join().unwrap();
        assert_eq!(asked.len(), 2, "two pages for three entries");
        assert_eq!(reused, 0, "no ask rode a connection already used");
    }
}
