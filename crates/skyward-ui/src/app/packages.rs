//! The packages page: browsing the package site's folders for a system
//! package, choosing the folder of internal storage it goes to, and
//! downloading it there, from where it installs as a package chosen in
//! the storage does.

use super::*;

/// How far browsing the package site has come.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum PkgListing {
    #[default]
    Idle,
    Loading,
    /// The site could not be asked, or its answer not read: why.
    Failed(String),
    Ready(Vec<PkgEntry>),
}

impl App {
    /// What the package site answered of the folder shown.
    pub fn packages_listed(&mut self, answer: Result<Vec<PkgEntry>, String>) {
        self.state.pkg_listing = match answer {
            Ok(entries) => PkgListing::Ready(entries),
            Err(why) => PkgListing::Failed(why),
        };
        if self.screen() == Screen::Packages {
            self.refresh();
        }
    }

    /// How far downloading a package from the site has come, and how fast
    /// it goes, in bytes a second.
    pub fn package_progress(&mut self, progress: Progress, rate: u64) {
        let job = self.state.pkg_job.as_mut().expect("only a download under way moves on");
        job.progress = Some(progress);
        job.rate = rate;
        if self.screen() == Screen::Packages {
            self.refresh();
        }
    }

    /// Downloading a package from the site has ended; `rel`, on a package
    /// that came whole, is its path from the top of internal storage,
    /// ready to install. The end lights the panel, for the user to read.
    pub fn package_ended(&mut self, end: DownloadEnd, rel: Option<String>, now: u64) {
        let job = self.state.pkg_job.as_mut().expect("only a download under way ends");
        job.stopping = false;
        job.outcome = Some(end);
        if let Some(rel) = rel {
            let size = match job.progress {
                Some(Progress::Downloading { total, .. }) | Some(Progress::Checking { total, .. }) => total,
                None => self.state.pkg_picked.as_ref().map_or(0, |p| p.size),
            };
            self.state.pkg_saved = Some((rel, size));
        }
        self.wake(now);
        self.refresh();
    }

    /// The runtime listed a folder of internal storage for choosing where
    /// a package goes: it becomes the folder shown there, with the
    /// folders it holds to look in.
    pub fn set_pkg_folder(&mut self, folder: String, files: Result<Vec<FileRow>, String>, listed: i64) {
        let files = files.map(|entries| {
            entries
                .into_iter()
                .filter(|e| matches!(e.kind, FileKind::Folder { .. } | FileKind::Link { folder: true, .. }))
                .collect()
        });
        self.show_folder(Screen::PackageFolder, folder, files, listed);
    }

    /// Go up a folder of the package site, asking for the one over the
    /// one shown; nothing at the top the page opens at, and nothing
    /// while the folder shown is still being read — asking for its
    /// parent then would set a second asking over the one under way,
    /// which the runtime cannot hold beside it.
    pub(super) fn pkg_up(&mut self) -> Vec<Effect> {
        if self.state.pkg_listing == PkgListing::Loading {
            return Vec::new();
        }
        let Some(up) = alist::parent(&self.state.pkg_path) else { return Vec::new() };
        self.state.pkg_path = up.clone();
        self.state.pkg_listing = PkgListing::Loading;
        self.refresh();
        vec![Effect::ListPackages(up)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::testing::*;

    fn pkg(name: &str, size: u64) -> PkgEntry {
        PkgEntry { name: name.into(), dir: false, size }
    }

    fn dir(name: &str) -> PkgEntry {
        PkgEntry { name: name.into(), dir: true, size: 0 }
    }

    /// The packages page, opened from the advanced page on a phone joined
    /// to a network, with the site's top folder told of.
    fn browsing(f: &Fonts, i: &DeviceInfo) -> App {
        let mut app = App::new(Screen::Advanced, W, H, PPD);
        app.state.wlan = Some(connected("Skyward"));
        assert_eq!(tap(&mut app, f, i, Action::Open(Screen::Packages)), vec![Effect::ListPackages(alist::ROOT.into())]);
        assert_eq!(app.state.pkg_listing, PkgListing::Loading);
        app.packages_listed(Ok(vec![dir("→[包]新机型"), dir("[实用]_工具")]));
        app
    }

    #[test]
    fn a_package_is_browsed_for_chosen_a_folder_for_and_downloaded_to_install() {
        let (f, i) = (fonts(), info());
        let mut app = browsing(&f, &i);
        // Into a folder of the site, and back up out of it.
        assert_eq!(tap(&mut app, &f, &i, Action::PackageEntry(0)), vec![Effect::ListPackages("/139YunCloud/→[包]新机型".into())]);
        assert_eq!(app.state.pkg_path, "/139YunCloud/→[包]新机型");
        app.packages_listed(Ok(vec![dir("K90PM")]));
        assert_eq!(tap(&mut app, &f, &i, Action::PackageUp), vec![Effect::ListPackages(alist::ROOT.into())]);
        app.packages_listed(Ok(vec![dir("→[包]新机型")]));
        tap(&mut app, &f, &i, Action::PackageEntry(0));
        app.packages_listed(Ok(vec![pkg("K90PM 4.0.8.0[0244C].zip", 8_610_674_627)]));
        // A package goes to internal storage, which the decrypt page opens.
        app.state.data = Data::Locked { user: 0, keys: Keys::Digits, checking: false };
        assert!(tap(&mut app, &f, &i, Action::PackageEntry(0)).is_empty());
        assert_eq!(app.screen(), Screen::Decrypt);
        app.key(Key::Back, 0);
        app.state.data = Data::Open;
        assert_eq!(app.screen(), Screen::Packages);
        // Choosing it opens where in the storage it goes.
        tap(&mut app, &f, &i, Action::PackageEntry(0));
        assert_eq!(app.screen(), Screen::PackageFolder);
        app.set_pkg_folder(String::new(), Ok(vec![entry("Download", folder(3)), entry("a.zip", FileKind::File)]), LISTED);
        assert_eq!(app.state.pkg_folder.entries.as_ref().unwrap().len(), 1, "folders alone are chosen among");
        assert_eq!(tap(&mut app, &f, &i, Action::PackageFolderEntry(0)), vec![Effect::ReadPkgFolder("Download".into())]);
        app.set_pkg_folder("Download".into(), Ok(vec![]), LISTED);
        // The round button downloads it there, back on the packages page.
        let download = Effect::DownloadPackage {
            path: "/139YunCloud/→[包]新机型/K90PM 4.0.8.0[0244C].zip".into(),
            name: "K90PM 4.0.8.0[0244C].zip".into(),
            size: 8_610_674_627,
            into: "Download".into(),
        };
        assert_eq!(tap_button(&mut app, &f, &i, 0), vec![download]);
        assert_eq!(app.screen(), Screen::Packages);
        assert!(app.state.downloading_package());
        app.package_progress(Progress::Downloading { done: 1_000_000_000, total: 8_610_674_627 }, 12_000_000);
        assert_eq!(tap(&mut app, &f, &i, Action::StopPackageDownload), vec![Effect::StopPackageDownload]);
        app.package_ended(DownloadEnd::Stopped, None, 1000);
        assert!(!app.state.downloading_package());
        // Stopped, it is picked again and carried on to its end, and then
        // installs as a package chosen in the storage does.
        tap_at(&mut app, &f, &i, Action::PackageEntry(0), 2000);
        assert_eq!(app.screen(), Screen::PackageFolder);
        app.set_pkg_folder("Download".into(), Ok(vec![]), LISTED);
        tap_button(&mut app, &f, &i, 2000);
        app.package_progress(Progress::Downloading { done: 8_610_674_627, total: 8_610_674_627 }, 0);
        app.package_ended(DownloadEnd::Downloaded, Some("Download/K90PM 4.0.8.0[0244C].zip".into()), 3000);
        assert_eq!(app.state.pkg_saved, Some(("Download/K90PM 4.0.8.0[0244C].zip".into(), 8_610_674_627)));
        let fx = tap_at(&mut app, &f, &i, Action::InstallPackage, 4000);
        assert_eq!(fx, vec![Effect::InstallFile(Place::Storage, "Download/K90PM 4.0.8.0[0244C].zip".into())]);
        assert_eq!(app.screen(), Screen::Installing);
    }

    #[test]
    fn back_while_a_folder_is_being_read_asks_nothing_more() {
        let (f, i) = (fonts(), info());
        let mut app = browsing(&f, &i);
        // Into a folder whose answer has not come yet: back is a page
        // key here, and it must not set a second asking over the one
        // under way — the runtime holds only one.
        assert_eq!(tap(&mut app, &f, &i, Action::PackageEntry(0)), vec![Effect::ListPackages("/139YunCloud/→[包]新机型".into())]);
        assert_eq!(app.state.pkg_listing, PkgListing::Loading);
        assert!(app.key(Key::Back, 0).is_empty(), "no second asking while one is under way");
        assert_eq!(app.screen(), Screen::Packages);
        assert_eq!(app.state.pkg_path, "/139YunCloud/→[包]新机型");
        assert_eq!(app.state.pkg_listing, PkgListing::Loading);
        // Once the answer is in, back climbs as it ever did.
        app.packages_listed(Ok(vec![dir("K90PM")]));
        assert_eq!(app.key(Key::Back, 0), vec![Effect::ListPackages(alist::ROOT.into())]);
        assert_eq!(app.state.pkg_path, alist::ROOT);
    }

    #[test]
    fn the_packages_page_asks_a_network_of_the_wlan_page_and_says_when_the_site_cannot_be_read() {
        let (f, i) = (fonts(), info());
        let mut app = App::new(Screen::Advanced, W, H, PPD);
        app.open(Screen::Packages);
        assert_eq!(app.state.pkg_listing, PkgListing::Idle, "nothing is asked without a network");
        app.state.wlan = Some(connected("Skyward"));
        app.packages_listed(Err("the package site answered 403: no permission".into()));
        assert_eq!(tap(&mut app, &f, &i, Action::PackageReload), vec![Effect::ListPackages(alist::ROOT.into())]);
        assert_eq!(app.state.pkg_listing, PkgListing::Loading);
        // Back from a folder of the site climbs it before it leaves.
        app.state.pkg_path = "/139YunCloud/→[包]新机型".into();
        app.packages_listed(Ok(vec![dir("K90PM")]));
        assert_eq!(app.key(Key::Back, 0), vec![Effect::ListPackages(alist::ROOT.into())]);
        assert_eq!(app.screen(), Screen::Packages);
        assert_eq!(app.state.pkg_path, alist::ROOT);
        app.key(Key::Back, 0);
        assert_eq!(app.screen(), Screen::Advanced, "at the top, back leaves");
    }
}
