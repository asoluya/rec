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

    /// Go up a folder of the source shown, asking for the one over
    /// the one shown; nothing at the top the source's own paths stop
    /// at, and nothing while the folder shown is still being read —
    /// asking for its parent then would set a second asking over the
    /// one under way, which the runtime cannot hold beside it.
    pub(super) fn pkg_up(&mut self) -> Vec<Effect> {
        if self.state.pkg_listing == PkgListing::Loading {
            return Vec::new();
        }
        let Some(at) = self.state.pkg_source else { return Vec::new() };
        let Some(up) = sources::parent(at, &self.state.pkg_path) else { return Vec::new() };
        self.state.pkg_path = up.clone();
        self.state.pkg_listing = PkgListing::Loading;
        self.refresh();
        vec![Effect::ListPackages { source: at, path: up }]
    }

    /// Back at the folder the source chosen opens at: the page goes
    /// back to listing the sources, for another to be chosen.
    pub(super) fn pkg_to_sources(&mut self) {
        self.state.pkg_source = None;
        self.state.pkg_listing = PkgListing::Idle;
        self.refresh();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::testing::*;

    /// The folder the first source opens at.
    const LANDING: &str = "/139YunCloud/→[包]新机型/K90PM";

    fn pkg(name: &str, size: u64) -> PkgEntry {
        PkgEntry { name: name.into(), dir: false, size, url: None }
    }

    fn pkg_url(name: &str, size: u64, url: &str) -> PkgEntry {
        PkgEntry { name: name.into(), dir: false, size, url: Some(url.into()) }
    }

    fn dir(name: &str) -> PkgEntry {
        PkgEntry { name: name.into(), dir: true, size: 0, url: None }
    }

    /// The packages page, opened from the advanced page on a phone
    /// joined to a network: the sources are listed first, and choosing
    /// the first asks it for the folder it opens at.
    fn choosing(f: &Fonts, i: &DeviceInfo) -> App {
        let mut app = App::new(Screen::Advanced, W, H, PPD);
        app.state.wlan = Some(connected("Skyward"));
        assert_eq!(tap(&mut app, f, i, Action::Open(Screen::Packages)), Vec::new(), "the sources are listed before anything is asked");
        assert_eq!(app.state.pkg_source, None);
        app
    }

    /// The packages page in the first source, at the folder it opens
    /// at, with that folder's packages told of.
    fn browsing(f: &Fonts, i: &DeviceInfo) -> App {
        let mut app = choosing(f, i);
        assert_eq!(
            tap(&mut app, f, i, Action::PackageSource(0)),
            vec![Effect::ListPackages { source: 0, path: LANDING.into() }],
            "the first source opens at this phone's folder, not the drive's top"
        );
        assert_eq!(app.state.pkg_listing, PkgListing::Loading);
        app.packages_listed(Ok(vec![pkg("K90PM 4.0.8.0[0244C].zip", 8_610_674_627)]));
        app
    }

    #[test]
    fn a_package_is_browsed_for_chosen_a_folder_for_and_downloaded_to_install() {
        let (f, i) = (fonts(), info());
        let mut app = browsing(&f, &i);
        // Up out of the folder the source opens at, and back into it.
        assert_eq!(tap(&mut app, &f, &i, Action::PackageUp), vec![Effect::ListPackages { source: 0, path: "/139YunCloud/→[包]新机型".into() }]);
        assert_eq!(app.state.pkg_path, "/139YunCloud/→[包]新机型");
        app.packages_listed(Ok(vec![dir("K90PM")]));
        assert_eq!(tap(&mut app, &f, &i, Action::PackageEntry(0)), vec![Effect::ListPackages { source: 0, path: LANDING.into() }]);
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
            source: 0,
            dir: LANDING.into(),
            name: "K90PM 4.0.8.0[0244C].zip".into(),
            size: 8_610_674_627,
            into: "Download".into(),
            url: None,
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

    /// The shape the first source's site really has, driven the way a
    /// finger drives it: the folder over the landing folder holds 17
    /// folders and stands taller than the screen, and the landing
    /// folder holds 8 packages of some 8 GB each. Regression: on the
    /// phone this browsing killed the recovery outright on one plain
    /// tap — a row held past its darkening, lifted to open the
    /// folder, left the page replaced by the far shorter reading
    /// page while the row still faded back, and making the row's
    /// held art again against the new page ran its rect, in the old
    /// page's coordinates, off the new canvas's end in `row_part`.
    /// The page must stand all of it.
    #[test]
    fn browsing_the_real_shape_of_the_first_source_stands() {
        let (f, i) = (fonts(), info());
        let mut app = browsing(&f, &i);
        assert_eq!(tap(&mut app, &f, &i, Action::PackageUp), vec![Effect::ListPackages { source: 0, path: "/139YunCloud/→[包]新机型".into() }]);
        let names = ["14", "14U", "15", "15P", "15U", "17", "17P", "17PM", "K100PM", "K80", "K80P", "K80U", "K90", "K90PM", "K90U K100", "Turbo 3", "Turbo 4 Pro"];
        app.packages_listed(Ok(names.iter().map(|n| dir(n)).collect()));
        // The page stands taller than the screen: scroll it down to
        // the K90PM row, slowly, and let it settle.
        let mut screen = Canvas::new(W, H);
        app.compose(&mut screen, &f, &i, "12:00", 0);
        while app.draw_ahead(&f, &i) {}
        app.touch(Touch::Down(0, 700.0, 2400.0), &f, 500);
        app.touch(Touch::Move(0, 700.0, 1800.0), &f, 800);
        app.touch(Touch::Move(0, 700.0, 1200.0), &f, 1100);
        app.touch(Touch::Up(0), &f, 1200);
        app.compose(&mut screen, &f, &i, "12:00", 2000);
        while app.draw_ahead(&f, &i) {}
        // A real finger: down on the K90PM row, held past the moment
        // the row starts darkening, composed as the runtime composes,
        // then up.
        let (x, y) = spot(&mut app, &f, &i, Action::PackageEntry(13));
        app.touch(Touch::Down(0, x, y), &f, 3000);
        app.compose(&mut screen, &f, &i, "12:00", 3000);
        app.compose(&mut screen, &f, &i, "12:00", 3000 + ROW_PRESS_DELAY_MS);
        app.compose(&mut screen, &f, &i, "12:00", 3000 + ROW_PRESS_DELAY_MS + 30);
        let fx = app.touch(Touch::Up(0), &f, 3200);
        assert_eq!(fx, vec![Effect::ListPackages { source: 0, path: LANDING.into() }]);
        // The page while the folder is being read: its heading is the
        // folder's own path now, and it stands far shorter than the
        // page the finger held a row of. The held row is still fading
        // back over these frames — the frames that killed the
        // recovery on the phone, its held-row art being made again
        // against this shorter page from the old page's rect.
        for now in [3200, 3250, 3350, 3500] {
            app.compose(&mut screen, &f, &i, "12:00", now);
        }
        let _fr = app.frame(&f, &i);
        let files = [
            ("K90PM 3.0.4.0[1DD08].zip", 8_172_367_834u64),
            ("K90PM 3.0.23[CFAFD].zip", 8_314_718_136),
            ("K90PM 4.0.4.0[150F4].zip", 8_618_850_108),
            ("K90PM 4.0.5.0[87537].zip", 8_570_101_248),
            ("K90PM 4.0.6.0[9E992].zip", 8_599_998_503),
            ("K90PM 4.0.8.0[0244C].zip", 8_610_674_627),
            ("[7.30]K90PM 3.0.303[943BA].zip", 8_194_217_294),
            ("[8.7]K90PM 3.0.308[FB2D3].zip", 8_391_581_903),
        ];
        app.packages_listed(Ok(files.iter().map(|(n, s)| pkg(n, *s)).collect()));
        let _fr = app.frame(&f, &i);
        app.compose(&mut screen, &f, &i, "12:00", 3400);
        while app.draw_ahead(&f, &i) {}
    }

    /// The phone's own sequence of 2026-11-29, in the new flow's
    /// shape: at the drive's top folder, one plain tap on the folder
    /// under it — held the ordinary moment a tap lasts, past the
    /// row's darkening — and nothing more. The recovery died of it
    /// (signal 6, nothing in the log); it must stand.
    #[test]
    fn a_plain_tap_on_a_folder_at_the_drives_top_stands() {
        let (f, i) = (fonts(), info());
        let mut app = browsing(&f, &i);
        tap(&mut app, &f, &i, Action::PackageUp);
        app.packages_listed(Ok(vec![dir("K90PM")]));
        tap(&mut app, &f, &i, Action::PackageUp);
        app.packages_listed(Ok(vec![dir("[实用]_工具"), dir("→[包]新机型")]));
        assert_eq!(app.state.pkg_path, alist::ROOT);
        let mut screen = Canvas::new(W, H);
        app.compose(&mut screen, &f, &i, "12:00", 0);
        let (x, y) = spot(&mut app, &f, &i, Action::PackageEntry(1));
        app.touch(Touch::Down(0, x, y), &f, 1000);
        app.compose(&mut screen, &f, &i, "12:00", 1000);
        app.compose(&mut screen, &f, &i, "12:00", 1000 + ROW_PRESS_DELAY_MS);
        app.compose(&mut screen, &f, &i, "12:00", 1000 + ROW_PRESS_DELAY_MS + 30);
        let fx = app.touch(Touch::Up(0), &f, 1200);
        assert_eq!(fx, vec![Effect::ListPackages { source: 0, path: "/139YunCloud/→[包]新机型".into() }]);
        // The reading page, far shorter, while the row fades back.
        for now in [1200, 1250, 1350, 1500] {
            app.compose(&mut screen, &f, &i, "12:00", now);
        }
        let names = ["14", "14U", "15", "15P", "15U", "17", "17P", "17PM", "K100PM", "K80", "K80P", "K80U", "K90", "K90PM", "K90U K100", "Turbo 3", "Turbo 4 Pro"];
        app.packages_listed(Ok(names.iter().map(|n| dir(n)).collect()));
        app.compose(&mut screen, &f, &i, "12:00", 1600);
    }

    #[test]
    fn back_while_a_folder_is_being_read_asks_nothing_more() {
        let (f, i) = (fonts(), info());
        let mut app = browsing(&f, &i);
        // Into a folder whose answer has not come yet: back is a page
        // key here, and it must not set a second asking over the one
        // under way — the runtime holds only one.
        assert_eq!(tap(&mut app, &f, &i, Action::PackageUp), vec![Effect::ListPackages { source: 0, path: "/139YunCloud/→[包]新机型".into() }]);
        assert_eq!(app.state.pkg_listing, PkgListing::Loading);
        assert!(app.key(Key::Back, 0).is_empty(), "no second asking while one is under way");
        assert_eq!(app.screen(), Screen::Packages);
        assert_eq!(app.state.pkg_path, "/139YunCloud/→[包]新机型");
        assert_eq!(app.state.pkg_listing, PkgListing::Loading);
        // Once the answer is in, back climbs as it ever did.
        app.packages_listed(Ok(vec![dir("K90PM")]));
        assert_eq!(app.key(Key::Back, 0), vec![Effect::ListPackages { source: 0, path: alist::ROOT.into() }]);
        assert_eq!(app.state.pkg_path, alist::ROOT);
    }

    #[test]
    fn the_packages_page_lists_sources_first_and_back_returns_through_them() {
        let (f, i) = (fonts(), info());
        let mut app = App::new(Screen::Advanced, W, H, PPD);
        app.open(Screen::Packages);
        assert_eq!(app.state.pkg_source, None, "the sources are listed before one is chosen");
        assert_eq!(app.state.pkg_listing, PkgListing::Idle, "nothing is asked without a source");
        // Chosen with no network joined, the source waits: the page
        // says to join one, and asks once it is come back to joined.
        assert!(tap(&mut app, &f, &i, Action::PackageSource(0)).is_empty());
        assert_eq!(app.state.pkg_source, Some(0));
        assert_eq!(app.state.pkg_listing, PkgListing::Idle);
        app.state.wlan = Some(connected("Skyward"));
        app.packages_listed(Err("the package site answered 403: no permission".into()));
        assert_eq!(tap(&mut app, &f, &i, Action::PackageReload), vec![Effect::ListPackages { source: 0, path: LANDING.into() }]);
        assert_eq!(app.state.pkg_listing, PkgListing::Loading);
        app.packages_listed(Ok(vec![pkg("K90PM 4.0.8.0[0244C].zip", 8_610_674_627)]));
        // Back at the folder the source opens at returns to the
        // sources; back there leaves the page.
        assert!(app.key(Key::Back, 0).is_empty());
        assert_eq!(app.screen(), Screen::Packages);
        assert_eq!(app.state.pkg_source, None, "back at the landing folder lists the sources again");
        app.key(Key::Back, 0);
        assert_eq!(app.screen(), Screen::Advanced, "at the sources, back leaves");
    }

    #[test]
    fn back_from_over_the_landing_folder_leaves_the_page() {
        let (f, i) = (fonts(), info());
        let mut app = browsing(&f, &i);
        // Climbed over the landing folder to the drive's top: back
        // there leaves, as it did before the sources came.
        tap(&mut app, &f, &i, Action::PackageUp);
        app.packages_listed(Ok(vec![dir("K90PM")]));
        assert_eq!(app.key(Key::Back, 0), vec![Effect::ListPackages { source: 0, path: alist::ROOT.into() }]);
        app.packages_listed(Ok(vec![dir("→[包]新机型"), dir("[实用]_工具")]));
        app.key(Key::Back, 0);
        assert_eq!(app.screen(), Screen::Advanced);
    }

    #[test]
    fn the_second_source_opens_at_its_top_and_downloads_with_its_listings_address() {
        let (f, i) = (fonts(), info());
        let mut app = choosing(&f, &i);
        assert_eq!(
            tap(&mut app, &f, &i, Action::PackageSource(1)),
            vec![Effect::ListPackages { source: 1, path: String::new() }],
            "NeoHyperOS opens at its channel's top"
        );
        app.packages_listed(Ok(vec![dir("2.0.7.5-Enhanced"), dir("2.0.9.0")]));
        assert_eq!(tap(&mut app, &f, &i, Action::PackageEntry(1)), vec![Effect::ListPackages { source: 1, path: "2.0.9.0".into() }]);
        let url = "https://nh.nekonemo.cn/dl/1796000000.deadbeef/stable/2.0.9.0/NeoHyper-2.0.9.0-myron-ota_full-OS4.0.6.0.XPMCNXM-nemo-17.0-9ce12d70f8.zip";
        let name = "NeoHyper-2.0.9.0-myron-ota_full-OS4.0.6.0.XPMCNXM-nemo-17.0-9ce12d70f8.zip";
        app.packages_listed(Ok(vec![pkg_url(name, 9_391_242_264, url)]));
        app.state.data = Data::Open;
        tap(&mut app, &f, &i, Action::PackageEntry(0));
        assert_eq!(app.screen(), Screen::PackageFolder);
        app.set_pkg_folder("Download".into(), Ok(vec![]), LISTED);
        let download = Effect::DownloadPackage {
            source: 1,
            dir: "2.0.9.0".into(),
            name: name.into(),
            size: 9_391_242_264,
            into: "Download".into(),
            url: Some(url.into()),
        };
        assert_eq!(tap_button(&mut app, &f, &i, 0), vec![download], "the address the listing gave goes with the download");
        // Back in the version folder climbs to the channel's top, and
        // back there returns to the sources.
        let mut app = choosing(&f, &i);
        tap(&mut app, &f, &i, Action::PackageSource(1));
        app.packages_listed(Ok(vec![dir("2.0.9.0")]));
        tap(&mut app, &f, &i, Action::PackageEntry(0));
        app.packages_listed(Ok(vec![pkg_url(name, 9_391_242_264, url)]));
        assert_eq!(app.key(Key::Back, 0), vec![Effect::ListPackages { source: 1, path: String::new() }]);
        app.packages_listed(Ok(vec![dir("2.0.9.0")]));
        assert!(app.key(Key::Back, 0).is_empty());
        assert_eq!(app.state.pkg_source, None, "back at the top lists the sources again");
    }
}

/// The same browsing at the phone's own panel and density — 1200 ×
/// 2608 at 480 dpi, where the tests' fixture panel is 1440 × 3200 at
/// 560 — under which the held-row defect bit a second way: the
/// packages page of files stands 2660 tall, past the screen, and the
/// stale rect of a row held on the taller folder page over it fell
/// past even the rows the new page held drawn.
#[cfg(test)]
mod device_geometry {
    use super::*;
    use crate::app::testing::{connected, fonts, info, spot};

    const DW: u32 = 1200;
    const DH: u32 = 2608;
    const DPPD: f32 = 3.0;

    fn pkg(name: &str, size: u64) -> PkgEntry {
        PkgEntry { name: name.into(), dir: false, size, url: None }
    }
    fn dir(name: &str) -> PkgEntry {
        PkgEntry { name: name.into(), dir: true, size: 0, url: None }
    }

    #[test]
    fn browsing_at_the_phones_own_geometry_stands() {
        let (f, i) = (fonts(), info());
        let mut app = App::new(Screen::Packages, DW, DH, DPPD);
        app.state.wlan = Some(connected("Skyward"));
        app.state.pkg_source = Some(0);
        app.state.pkg_path = "/139YunCloud/→[包]新机型".into();
        app.state.pkg_listing = PkgListing::Ready(
            ["14", "14U", "15", "15P", "15U", "17", "17P", "17PM", "K100PM", "K80", "K80P", "K80U", "K90", "K90PM", "K90U K100", "Turbo 3", "Turbo 4 Pro"]
                .iter()
                .map(|n| dir(n))
                .collect(),
        );
        let mut screen = Canvas::new(DW, DH);
        app.compose(&mut screen, &f, &i, "12:00", 0);
        assert_eq!(app.frame.as_ref().map(|fr| fr.canvas.h), Some(3834), "the folder page stands taller than the screen");
        while app.draw_ahead(&f, &i) {}
        // Scroll to the bottom and back, composing as the runtime does.
        app.touch(Touch::Down(0, 600.0, 2000.0), &f, 500);
        app.touch(Touch::Move(0, 600.0, 900.0), &f, 800);
        app.touch(Touch::Move(0, 600.0, 300.0), &f, 1100);
        app.touch(Touch::Up(0), &f, 1200);
        app.compose(&mut screen, &f, &i, "12:00", 2000);
        while app.draw_ahead(&f, &i) {}
        // Hold the K90PM row down past its darkening, then lift.
        let (x, y) = spot(&mut app, &f, &i, Action::PackageEntry(13));
        app.touch(Touch::Down(0, x, y), &f, 3000);
        app.compose(&mut screen, &f, &i, "12:00", 3000);
        app.compose(&mut screen, &f, &i, "12:00", 3000 + ROW_PRESS_DELAY_MS);
        app.compose(&mut screen, &f, &i, "12:00", 3000 + ROW_PRESS_DELAY_MS + 30);
        let fx = app.touch(Touch::Up(0), &f, 3200);
        assert_eq!(fx, vec![Effect::ListPackages { source: 0, path: "/139YunCloud/→[包]新机型/K90PM".into() }]);
        for now in [3200, 3250, 3350, 3500] {
            app.compose(&mut screen, &f, &i, "12:00", now);
        }
        let files = [
            ("K90PM 3.0.4.0[1DD08].zip", 8_172_367_834u64),
            ("K90PM 3.0.23[CFAFD].zip", 8_314_718_136),
            ("K90PM 4.0.4.0[150F4].zip", 8_618_850_108),
            ("K90PM 4.0.5.0[87537].zip", 8_570_101_248),
            ("K90PM 4.0.6.0[9E992].zip", 8_599_998_503),
            ("K90PM 4.0.8.0[0244C].zip", 8_610_674_627),
            ("[7.30]K90PM 3.0.303[943BA].zip", 8_194_217_294),
            ("[8.7]K90PM 3.0.308[FB2D3].zip", 8_391_581_903),
        ];
        app.packages_listed(Ok(files.iter().map(|(n, s)| pkg(n, *s)).collect()));
        app.compose(&mut screen, &f, &i, "12:00", 3600);
        while app.draw_ahead(&f, &i) {}
    }
}
