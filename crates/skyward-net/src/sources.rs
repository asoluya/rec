//! The sources the packages page offers, as one table the page and
//! the runtime both read: a name to show, the site behind it, and
//! the folder it opens at. A new source is a row here and a client
//! beside the two there are; nothing else in the page changes.

use crate::alist::{self, Entry};
use crate::neo;
use anyhow::{Context, Result};

/// How a source's site is spoken to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// An AList over a cloud drive: [`alist`].
    AList,
    /// NeoHyperOS's own file service: [`neo`].
    Neo,
}

/// One source of packages.
pub struct Source {
    /// Its name as the page shows it.
    pub name: &'static str,
    pub kind: Kind,
    /// The site's root address.
    pub base: &'static str,
    /// The folder the source opens at, in its own site's paths.
    pub landing: &'static str,
}

/// Every source there is, in the order the page lists them.
pub const SOURCES: &[Source] = &[
    Source { name: "江南", kind: Kind::AList, base: alist::BASE, landing: "/139YunCloud/→[包]新机型/K90PM" },
    Source { name: neo::NAME, kind: Kind::Neo, base: neo::BASE, landing: "" },
];

/// The source at `at` in [`SOURCES`].
pub fn source(at: usize) -> &'static Source {
    &SOURCES[at]
}

/// The folder under `path` of source `at` that `name` is in.
pub fn child(at: usize, path: &str, name: &str) -> String {
    match source(at).kind {
        Kind::AList => alist::child(path, name),
        Kind::Neo => neo::child(path, name),
    }
}

/// The folder `path` of source `at` is in; none at the top the
/// source's own paths stop at — for the AList source that is its
/// [`alist::ROOT`], not the folder it opens at, so a folder over the
/// landing folder can still be climbed to.
pub fn parent(at: usize, path: &str) -> Option<String> {
    match source(at).kind {
        Kind::AList => alist::parent(path),
        Kind::Neo => neo::parent(path),
    }
}

/// Every entry of the folder at `path` of source `at`.
pub fn list(agent: &ureq::Agent, at: usize, path: &str) -> Result<Vec<Entry>> {
    let s = source(at);
    match s.kind {
        Kind::AList => alist::list(agent, s.base, path),
        Kind::Neo => neo::list(agent, s.base, path),
    }
}

/// A fresh address to download the file `name` in the folder at
/// `dir` of source `at` from, asked for as a download starts and
/// again once one is turned down: the AList site is asked for the
/// file itself; NeoHyperOS is asked for the folder again, whose
/// listing carries each file's new address.
pub fn fresh_url(agent: &ureq::Agent, at: usize, dir: &str, name: &str) -> Result<String> {
    let s = source(at);
    match s.kind {
        Kind::AList => alist::locate(agent, s.base, &alist::child(dir, name)),
        Kind::Neo => neo::list(agent, s.base, dir)?
            .into_iter()
            .find(|e| e.name == name)
            .and_then(|e| e.url)
            .context("the site no longer gives an address for the file"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sources_are_the_two_there_are() {
        assert_eq!(SOURCES.len(), 2);
        assert_eq!(SOURCES[0].name, "江南");
        assert_eq!(SOURCES[0].landing, "/139YunCloud/→[包]新机型/K90PM", "the first source opens at this phone's folder");
        assert_eq!(SOURCES[1].name, "NeoHyperOS");
        assert_eq!(SOURCES[1].landing, "", "the second opens at its channel's top");
    }

    #[test]
    fn paths_climb_in_each_sources_own_way() {
        assert_eq!(child(0, alist::ROOT, "→[包]新机型"), "/139YunCloud/→[包]新机型");
        assert_eq!(parent(0, "/139YunCloud/→[包]新机型/K90PM").as_deref(), Some("/139YunCloud/→[包]新机型"));
        assert_eq!(parent(0, alist::ROOT), None);
        assert_eq!(child(1, "", "2.0.9.0"), "2.0.9.0");
        assert_eq!(parent(1, "2.0.9.0").as_deref(), Some(""));
        assert_eq!(parent(1, ""), None);
    }
}
