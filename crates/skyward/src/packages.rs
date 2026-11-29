//! Browsing the package site's folders and downloading a package from
//! it into internal storage: on a thread of their own that tells the
//! screen how far they have come. The site hands a file out at a signed
//! address of the drive that holds it, which runs out within minutes;
//! once one is turned down, the site is asked for the file again.

use anyhow::Result;
use skyward_net::alist::Entry;
use skyward_net::download::{self, Failure, NoRoom, Progress, Refused};
use skyward_net::http::{self, Servers};
use skyward_net::sources;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// The most often how far a download has come is told.
const PROGRESS_EVERY: Duration = Duration::from_millis(200);

/// How long the speed shown is taken over.
const RATE_OVER: Duration = Duration::from_secs(3);

/// How many tries in a row may fail with nothing more downloaded before
/// the download gives up, and how long it waits between them.
const TRIES: u32 = 5;
const BETWEEN: Duration = Duration::from_secs(3);

pub enum Task {
    /// List the folder at `path` of the source at `source`.
    List { source: usize, path: String },
    /// Download the file `name` of `size` bytes in the folder at
    /// `dir` of the source at `source`, to `dest`; `rel` is its path
    /// from the top of internal storage, told with its end. `url` is
    /// the address the source's listing gave for the file, where it
    /// gave one.
    Download { source: usize, dir: String, name: String, size: u64, dest: PathBuf, rel: String, url: Option<String> },
}

pub enum Event {
    Listed(Result<Vec<Entry>, String>),
    /// How far the download has come, and how fast it goes, in bytes a
    /// second.
    Progress(Progress, u64),
    /// The download ended; with it, on a download that came whole, the
    /// file's path from the top of internal storage.
    Ended(End, Option<String>),
}

pub enum End {
    Downloaded,
    Stopped,
    Failed(Failure),
}

pub struct Worker {
    stop: Arc<AtomicBool>,
    /// The connection in use, which stopping cuts at once.
    agent: Arc<Mutex<Option<ureq::Agent>>>,
    /// The screen lets it go once the work has ended, or once it has been
    /// told to stop.
    worker: skyward_sys::worker::Worker<Event>,
}

impl Worker {
    pub fn start(task: Task, servers: Servers) -> Result<Worker> {
        let stop = Arc::new(AtomicBool::new(false));
        let agent: Arc<Mutex<Option<ureq::Agent>>> = Arc::new(Mutex::new(None));
        let (stopping, using) = (stop.clone(), agent.clone());
        let worker = skyward_sys::worker::Worker::start("packages", move |teller| {
            let tell = |event: Event| {
                teller.tell(event);
            };
            match task {
                Task::List { source, path } => {
                    let answer = list(&servers, source, &path, &stopping, &using).map_err(|e| format!("{e:#}"));
                    tell(Event::Listed(answer));
                }
                Task::Download { source, dir, name, size, dest, rel, url } => {
                    let end = download(&servers, source, &dir, &name, size, &dest, url, &stopping, &using, &tell);
                    let saved = match end {
                        End::Downloaded => Some(rel),
                        _ => None,
                    };
                    tell(Event::Ended(end, saved));
                }
            }
        })?;
        Ok(Worker { stop, agent, worker })
    }

    /// Readable while events wait.
    pub fn fd(&self) -> std::os::fd::RawFd {
        self.worker.fd()
    }

    /// The events since the last call.
    pub fn events(&self) -> Vec<Event> {
        self.worker.events()
    }

    /// Stop at once, cutting the connection in use.
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(a) = self.agent.lock().expect("the agent is not held by a thread that panicked").take() {
            a.shutdown();
        }
    }
}

/// List the folder at `path` of the package site, trying again while
/// the asking fails: a connection the site's edge drops before a word
/// of its answer — met as an end of file in the asking — is ridden out
/// on a fresh connection after a pause, as a download rides out its
/// own dropped connections. Only the last failure is told of, each one
/// is left in the log as it happens.
fn list(servers: &Servers, source: usize, path: &str, stop: &AtomicBool, using: &Mutex<Option<ureq::Agent>>) -> Result<Vec<Entry>> {
    let mut tried = 0;
    loop {
        let a = http::agent(servers.clone());
        *using.lock().expect("the agent is not held by a thread that panicked") = Some(a.clone());
        match sources::list(&a, source, path) {
            Ok(entries) => return Ok(entries),
            Err(e) => {
                let _ = skyward_sys::kmsg(&format!("listing {path} on {}: {e:#}", sources::source(source).name));
                tried += 1;
                if tried >= TRIES || !wait(stop) {
                    return Err(e);
                }
            }
        }
    }
}

/// Download the file `name` of `size` bytes in the folder at `dir`
/// of the source at `source`, to `dest`, trying again while the
/// connection fails and something more comes each time; a signed
/// address turned down is asked for again, as one runs out within
/// minutes of the site giving it. The address the listing gave is
/// the first one tried, where it gave one.
#[allow(clippy::too_many_arguments)]
fn download(
    servers: &Servers,
    source: usize,
    dir: &str,
    name: &str,
    size: u64,
    dest: &std::path::Path,
    url: Option<String>,
    stop: &AtomicBool,
    using: &Mutex<Option<ureq::Agent>>,
    tell: &dyn Fn(Event),
) -> End {
    let mut failed = 0;
    let mut url: Option<String> = url;
    let mut samples: Vec<(Instant, u64)> = Vec::new();
    let mut told = Instant::now() - PROGRESS_EVERY;
    loop {
        if stop.load(Ordering::Relaxed) {
            return End::Stopped;
        }
        let a = http::agent(servers.clone());
        *using.lock().expect("the agent is not held by a thread that panicked") = Some(a.clone());
        let current = match &url {
            Some(url) => url.clone(),
            None => match sources::fresh_url(&a, source, dir, name) {
                Ok(fresh) => {
                    url = Some(fresh.clone());
                    fresh
                }
                Err(e) => {
                    let _ = skyward_sys::kmsg(&format!("asking {} where {name} is: {e:#}", sources::source(source).name));
                    failed += 1;
                    if failed >= TRIES {
                        return End::Failed(Failure::Other(format!("{e:#}")));
                    }
                    if !wait(stop) {
                        return End::Stopped;
                    }
                    continue;
                }
            },
        };
        let mut came = None::<u64>;
        let mut gained = false;
        let mut last = None;
        let mut progress = |p: Progress| {
            if let Progress::Downloading { done, .. } = p {
                let now = Instant::now();
                if came.is_some_and(|before| done > before) {
                    gained = true;
                }
                came = Some(done);
                samples.push((now, done));
                samples.retain(|(at, _)| now.duration_since(*at) <= RATE_OVER);
            }
            let rate = match (samples.first(), samples.last()) {
                (Some((t0, d0)), Some((t1, d1))) if t1 > t0 => ((d1 - d0) as f64 / t1.duration_since(*t0).as_secs_f64()) as u64,
                _ => 0,
            };
            if told.elapsed() >= PROGRESS_EVERY {
                told = Instant::now();
                tell(Event::Progress(p, rate));
            }
            last = Some((p, rate));
        };
        let result = download::fetch_sized(&a, &current, dest, size, stop, &mut progress);
        // How far it came shows in the end, whatever stopped it.
        if let Some((p, rate)) = last {
            tell(Event::Progress(p, rate));
        }
        let e = match result {
            Ok(()) => return End::Downloaded,
            Err(e) => e,
        };
        if e.is::<skyward_net::Stopped>() || stop.load(Ordering::Relaxed) {
            return End::Stopped;
        }
        if let Some(room) = e.downcast_ref::<NoRoom>() {
            return End::Failed(Failure::NoRoom { needed: room.needed, free: room.free });
        }
        let _ = skyward_sys::kmsg(&format!("downloading {name} from {}: {e:#}", host(&current)));
        if e.is::<Refused>() {
            // The address has run out, or the drive no longer serves it:
            // the site is asked for the file again.
            url = None;
        }
        failed = if gained { 1 } else { failed + 1 };
        if failed >= TRIES {
            return End::Failed(Failure::Other(format!("{e:#}")));
        }
        if !wait(stop) {
            return End::Stopped;
        }
    }
}

/// Wait between tries, a slice at a time, so a stop is felt at once;
/// false where stopping was asked for as it waited.
fn wait(stop: &AtomicBool) -> bool {
    let until = Instant::now() + BETWEEN;
    while Instant::now() < until {
        if stop.load(Ordering::Relaxed) {
            return false;
        }
        thread::sleep(Duration::from_millis(100));
    }
    true
}

/// The host of a download's address, for the log; the signature after it
/// stays out.
fn host(url: &str) -> &str {
    url.split('/').nth(2).unwrap_or(url)
}
