//! The offline data screens: lists the areas that can be downloaded and, when the user asks,
//! downloads, updates or deletes them.
//!
//! Transfers run on a worker thread and report to the UI thread; everything else happens on the
//! UI thread. Nothing here starts a transfer on its own.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use needle_core::collate::sort_key;
use needle_core::packages::{
    AreaStatus, DataError, InstallPlan, Installed, Job, Manifest, ManifestError, NetError,
    Progress, Store, Transport, UpdatePlan, area_bytes, area_status, fetch_manifest, install,
    install_plan, missing_bytes, removable, removal_plan, remove, remove_limits, update,
    update_plan, within_installed,
};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel, Weak};

use crate::platform::Platform;
use crate::{AppWindow, AreaRow, AreaState, Data, DataActivity, DataConfirm, DataProblem};

/// A search shows at most this many areas.
const MAX_SEARCH_RESULTS: usize = 60;
/// The progress of a transfer reaches the screen at most this often.
const REPORT_INTERVAL: Duration = Duration::from_millis(100);

/// Only one transfer runs in the process, whichever window started it.
static WORKER: Mutex<()> = Mutex::new(());
/// Numbers the operations, so that the report of an abandoned one is recognised.
static OPERATIONS: AtomicU64 = AtomicU64::new(0);

/// Receives the reports of the worker thread.
pub type Receiver = Rc<dyn Fn(Report)>;

thread_local! {
    /// Where the reports of the worker thread are delivered; it lives on the UI thread.
    static RECEIVER: RefCell<Option<Receiver>> = const { RefCell::new(None) };
}

/// What a worker thread tells the UI thread.
pub struct Report {
    operation: u64,
    event: Event,
}

enum Event {
    Progress(Progress),
    List(Result<Manifest, DataError>),
    Finished(Result<Installed, DataError>),
}

/// Sets the receiver of the worker's reports. Call it on the UI thread.
pub fn set_receiver(receiver: Receiver) {
    RECEIVER.set(Some(receiver));
}

/// Hands a report over from the worker thread to the UI thread.
fn post(operation: u64, event: Event) {
    let report = Report { operation, event };
    // Posting only fails while the event loop shuts down, when the report no longer matters.
    let _ = slint::invoke_from_event_loop(move || {
        let receiver = RECEIVER.with_borrow(Clone::clone);
        if let Some(receiver) = receiver {
            receiver(report);
        }
    });
}

/// What a worker thread has to work with.
struct Worker<'a> {
    transport: &'a dyn Transport,
    store: &'a Store,
    free_bytes: Option<u64>,
    cancel: &'a AtomicBool,
    operation: u64,
}

impl Worker<'_> {
    /// Runs a transfer, reporting its progress a few times per second.
    fn transfer(&self, work: impl FnOnce(&mut Job<'_>) -> Result<Installed, DataError>) -> Event {
        let operation = self.operation;
        let mut last_report: Option<Instant> = None;
        let mut progress = |progress: Progress| {
            let due = last_report.is_none_or(|last| last.elapsed() >= REPORT_INTERVAL);
            if due || progress.done_bytes >= progress.total_bytes {
                last_report = Some(Instant::now());
                post(operation, Event::Progress(progress));
            }
        };
        let mut job = Job {
            transport: self.transport,
            store: self.store,
            free_bytes: self.free_bytes,
            progress: &mut progress,
            cancel: self.cancel,
        };
        Event::Finished(work(&mut job))
    }
}

/// What the confirmation dialog is about.
enum Question {
    Install(InstallPlan),
    Update(UpdatePlan),
    Remove(String),
    RemoveAll,
    LimitsOff,
}

/// The operation in progress.
struct Running {
    operation: u64,
    activity: DataActivity,
    /// Set to stop the operation.
    cancel: Arc<AtomicBool>,
}

/// What accepting the confirmation dialog did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Accepted {
    /// Nothing happened.
    Nothing,
    /// A transfer started; a report will tell how it ended.
    Started,
    /// Files were deleted.
    FilesChanged,
    /// The speed limits were deleted: the module is to be turned off.
    LimitsOff,
}

/// What a report of the worker thread changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reported {
    /// Nothing outside these screens.
    Nothing,
    /// The files on the device changed.
    FilesChanged,
    /// The files changed, and one more area is on the device.
    AreaAdded,
}

struct State {
    manifest: Option<Manifest>,
    installed: Installed,
    /// Space taken on the device, measured whenever files change.
    used_bytes: u64,
    with_limits: bool,
    /// Language of the area names.
    language: String,
    rtl: bool,
    /// The open area and those above it, outermost first.
    path: Vec<usize>,
    query: String,
    question: Option<Question>,
    running: Option<Running>,
    progress: Progress,
    problem: DataProblem,
}

/// Keeps the offline data screens in sync with the data on the device.
pub struct DataManager {
    window: Weak<AppWindow>,
    platform: Rc<dyn Platform>,
    /// `None` when the app has no storage; the screens then stay empty.
    store: Option<Store>,
    can_download: bool,
    state: RefCell<State>,
}

impl DataManager {
    /// Loads what is known about the data in `directory`; `None` means there is no storage.
    pub fn new(window: &AppWindow, platform: &Rc<dyn Platform>, directory: Option<&Path>) -> Self {
        let store = directory.and_then(|directory| Store::open(directory).ok());
        // A stored list that this version cannot read is as good as none.
        let manifest = store
            .as_ref()
            .and_then(Store::load_manifest)
            .and_then(Result::ok);
        let installed = store
            .as_ref()
            .map(Store::load_installed)
            .unwrap_or_default();
        let manager = Self {
            window: window.as_weak(),
            platform: Rc::clone(platform),
            can_download: store.is_some() && platform.transport().is_some(),
            store,
            state: RefCell::new(State {
                manifest,
                installed,
                used_bytes: 0,
                with_limits: false,
                language: String::new(),
                rtl: false,
                path: Vec::new(),
                query: String::new(),
                question: None,
                running: None,
                progress: Progress {
                    done_bytes: 0,
                    total_bytes: 0,
                },
                problem: DataProblem::None,
            }),
        };
        manager.measure();
        manager.sync();
        manager
    }

    /// Follows the settings: the speed-limit module and the language of the area names.
    pub fn configure(&self, with_limits: bool, language: &str, rtl: bool) {
        let mut state = self.state.borrow_mut();
        if (state.with_limits, state.language.as_str(), state.rtl) == (with_limits, language, rtl) {
            return;
        }
        state.with_limits = with_limits;
        language.clone_into(&mut state.language);
        state.rtl = rtl;
        drop(state);
        self.sync();
    }

    /// Whether the user downloaded at least one area.
    pub fn has_areas(&self) -> bool {
        !self.state.borrow().installed.areas.is_empty()
    }

    /// Downloads the list of areas.
    pub fn refresh_list(&self) {
        self.start(DataActivity::List, |worker| {
            let list = fetch_manifest(worker.transport, worker.store, worker.cancel);
            if let Ok(manifest) = &list {
                // Unfinished downloads of files that left the list can never be completed.
                let files = manifest
                    .blocks
                    .iter()
                    .flat_map(|block| std::iter::once(&block.streets).chain(&block.limits));
                let wanted: Vec<String> = files.map(|file| file.sha256.clone()).collect();
                let _ = worker.store.discard_partials(&wanted);
            }
            Event::List(list)
        });
        self.sync();
    }

    /// Opens an area, to show the smaller areas it contains.
    pub fn open(&self, id: &str) {
        let mut state = self.state.borrow_mut();
        let Some(manifest) = &state.manifest else {
            return;
        };
        let Some(area) = manifest.area_index(id) else {
            return;
        };
        let mut path = ancestors(manifest, area);
        path.push(area);
        state.path = path;
        state.query.clear();
        drop(state);
        self.sync();
    }

    /// Goes back to the area that contains the open one.
    pub fn up(&self) {
        self.state.borrow_mut().path.pop();
        self.sync();
    }

    /// Shows the areas whose name contains `query`; an empty query returns to browsing.
    pub fn search(&self, query: &str) {
        let mut state = self.state.borrow_mut();
        if state.query == query.trim() {
            return;
        }
        state.query = query.trim().to_owned();
        drop(state);
        self.sync();
    }

    /// Asks whether to download an area.
    pub fn ask_install(&self, id: &str) {
        let mut state = self.state.borrow_mut();
        let plan = state.manifest.as_ref().and_then(|manifest| {
            let area = manifest.area_index(id)?;
            Some(install_plan(
                manifest,
                &state.installed,
                area,
                state.with_limits,
            ))
        });
        if let Some(plan) = plan.filter(|_| self.can_download) {
            state.question = Some(Question::Install(plan));
        }
        drop(state);
        self.sync();
    }

    /// Asks whether to bring the downloaded areas up to date, when there is something to fetch.
    pub fn ask_update(&self) {
        let mut state = self.state.borrow_mut();
        let plan = state
            .manifest
            .as_ref()
            .map(|manifest| update_plan(manifest, &state.installed, state.with_limits));
        if let Some(plan) = plan.filter(|plan| self.can_download && plan.download_bytes > 0) {
            state.question = Some(Question::Update(plan));
        }
        drop(state);
        self.sync();
    }

    /// Asks whether to delete an area that is on the device, downloaded on its own or as part
    /// of a larger one.
    pub fn ask_remove(&self, id: &str) {
        let mut state = self.state.borrow_mut();
        if state.can_remove(id) {
            state.question = Some(Question::Remove(id.to_owned()));
        }
        drop(state);
        self.sync();
    }

    /// Asks whether to delete everything.
    pub fn ask_remove_all(&self) {
        self.state.borrow_mut().question = Some(Question::RemoveAll);
        self.sync();
    }

    /// Asks whether to delete the speed limits. Returns `false` when there are none on the
    /// device, in which case nothing is asked.
    pub fn ask_limits_off(&self) -> bool {
        let mut state = self.state.borrow_mut();
        let present = limit_bytes(&state.installed) > 0;
        if present {
            state.question = Some(Question::LimitsOff);
        }
        drop(state);
        self.sync();
        present
    }

    /// Closes the confirmation dialog without doing anything.
    pub fn dismiss(&self) {
        self.state.borrow_mut().question = None;
        self.sync();
    }

    /// Hides the message about the last failure.
    pub fn clear_problem(&self) {
        self.state.borrow_mut().problem = DataProblem::None;
        self.sync();
    }

    /// Stops the running operation; what a download already received is kept.
    pub fn cancel(&self) {
        if let Some(running) = &self.state.borrow().running {
            running.cancel.store(true, Ordering::Relaxed);
        }
        self.sync();
    }

    /// Whether accepting the confirmation dialog replaces or deletes files on the device.
    pub fn replaces_files(&self) -> bool {
        let state = self.state.borrow();
        match &state.question {
            Some(Question::Install(plan)) => {
                let present = |name: &String| state.installed.files.contains_key(name);
                plan.downloads.iter().any(|file| present(&file.file_name))
            }
            Some(_) => true,
            None => false,
        }
    }

    /// Carries out what the confirmation dialog asked.
    pub fn accept(&self) -> Accepted {
        let mut state = self.state.borrow_mut();
        let question = state.question.take();
        let dataset = state.manifest.as_ref().map(|manifest| &manifest.dataset);
        let dataset = dataset.cloned().unwrap_or_default();
        drop(state);
        let accepted = match question {
            None => Accepted::Nothing,
            Some(Question::Install(plan)) => self.start(DataActivity::Download, move |worker| {
                worker.transfer(|job| install(job, &plan, &dataset))
            }),
            Some(Question::Update(plan)) => self.start(DataActivity::Download, move |worker| {
                worker.transfer(|job| update(job, &plan, &dataset))
            }),
            Some(Question::Remove(id)) => {
                self.change_files(|store, manifest| remove(store, manifest, &id))
            }
            Some(Question::RemoveAll) => self.change_files(|store, _| {
                store.delete_all()?;
                Ok(Installed::default())
            }),
            Some(Question::LimitsOff) => match self.change_files(|store, _| remove_limits(store)) {
                Accepted::FilesChanged => Accepted::LimitsOff,
                failed => failed,
            },
        };
        self.sync();
        accepted
    }

    /// Takes a report of the worker thread into account.
    pub fn on_report(&self, report: Report) -> Reported {
        let mut state = self.state.borrow_mut();
        let Some(running) = &state.running else {
            return Reported::Nothing;
        };
        if running.operation != report.operation {
            return Reported::Nothing;
        }
        let stopped = running.cancel.load(Ordering::Relaxed);
        let reported = match report.event {
            Event::Progress(progress) => {
                state.progress = progress;
                drop(state);
                self.show_progress(progress);
                return Reported::Nothing;
            }
            Event::List(list) => {
                match list {
                    Ok(manifest) => {
                        state.manifest = Some(manifest);
                        // The positions in the old list mean nothing in the new one.
                        state.path.clear();
                    }
                    Err(error) => state.problem = problem(&error, stopped),
                }
                Reported::Nothing
            }
            Event::Finished(outcome) => {
                let areas_before = state.installed.areas.len();
                match outcome {
                    Ok(installed) => state.installed = installed,
                    Err(error) => {
                        // The files that arrived before the failure are recorded.
                        if let Some(store) = &self.store {
                            state.installed = store.load_installed();
                        }
                        state.problem = problem(&error, stopped);
                    }
                }
                if state.installed.areas.len() > areas_before {
                    Reported::AreaAdded
                } else {
                    Reported::FilesChanged
                }
            }
        };
        state.running = None;
        drop(state);
        self.measure();
        self.sync();
        reported
    }

    /// Stops the running operation for good: the window is closing.
    pub fn shutdown(&self) {
        if let Some(running) = self.state.borrow_mut().running.take() {
            running.cancel.store(true, Ordering::Relaxed);
        }
    }

    /// Runs `work` on the worker thread, unless something already runs there.
    fn start(
        &self,
        activity: DataActivity,
        work: impl FnOnce(&Worker<'_>) -> Event + Send + 'static,
    ) -> Accepted {
        let mut state = self.state.borrow_mut();
        let (Some(store), None) = (self.store.clone(), &state.running) else {
            return Accepted::Nothing;
        };
        let Some(transport) = self.platform.transport() else {
            return Accepted::Nothing;
        };
        let operation = OPERATIONS.fetch_add(1, Ordering::Relaxed) + 1;
        let cancel = Arc::new(AtomicBool::new(false));
        let (stop, free_bytes) = (Arc::clone(&cancel), self.platform.free_bytes());
        let thread = thread::Builder::new().name("needle-data".to_owned());
        let spawned = thread.spawn(move || {
            // A transfer left behind by a closed window ends before the next one begins.
            let _turn = WORKER.lock().unwrap_or_else(PoisonError::into_inner);
            let worker = Worker {
                transport: &*transport,
                store: &store,
                free_bytes,
                cancel: &stop,
                operation,
            };
            post(operation, work(&worker));
        });
        if spawned.is_err() {
            state.problem = DataProblem::Storage;
            return Accepted::Nothing;
        }
        state.running = Some(Running {
            operation,
            activity,
            cancel,
        });
        state.progress = Progress {
            done_bytes: 0,
            total_bytes: 0,
        };
        state.problem = DataProblem::None;
        Accepted::Started
    }

    /// Deletes files right away and records the result. The action is given the list of areas,
    /// when there is one.
    fn change_files(
        &self,
        action: impl FnOnce(&Store, Option<&Manifest>) -> Result<Installed, DataError>,
    ) -> Accepted {
        let mut state = self.state.borrow_mut();
        let (Some(store), None) = (&self.store, &state.running) else {
            return Accepted::Nothing;
        };
        let outcome = action(store, state.manifest.as_ref());
        let accepted = match outcome {
            Ok(installed) => {
                state.installed = installed;
                Accepted::FilesChanged
            }
            Err(error) => {
                state.installed = store.load_installed();
                state.problem = problem(&error, false);
                Accepted::Nothing
            }
        };
        drop(state);
        self.measure();
        accepted
    }

    /// Measures the space taken on the device.
    fn measure(&self) {
        let used = self.store.as_ref().map_or(0, Store::used_bytes);
        self.state.borrow_mut().used_bytes = used;
    }

    /// Moves the progress bar; the lists do not change while a transfer runs.
    fn show_progress(&self, progress: Progress) {
        if let Some(window) = self.window.upgrade() {
            let data = window.global::<Data>();
            data.set_done(megabytes(progress.done_bytes));
            data.set_total(megabytes(progress.total_bytes));
        }
    }

    /// Pushes everything to the screens.
    fn sync(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let data = window.global::<Data>();
        let state = self.state.borrow();
        let manifest = state.manifest.as_ref();

        data.set_can_download(self.can_download);
        data.set_limits(state.with_limits);
        data.set_dataset(
            manifest
                .map_or("", |manifest| manifest.dataset.as_str())
                .into(),
        );
        data.set_depth(i32::try_from(state.path.len()).unwrap_or(i32::MAX));
        data.set_trail(manifest.map_or_else(SharedString::default, |manifest| {
            state.trail(manifest, &state.path)
        }));
        data.set_searching(!state.query.is_empty());
        data.set_rows(model(
            manifest.map_or_else(Vec::new, |manifest| state.rows(manifest)),
        ));
        data.set_installed(model(state.installed_rows()));
        data.set_used(megabytes(state.used_bytes));
        let update = manifest
            .map(|manifest| update_plan(manifest, &state.installed, state.with_limits))
            .map_or(0, |plan| plan.download_bytes);
        data.set_update_size(if update > 0 { megabytes(update) } else { -1.0 });

        data.set_activity(match &state.running {
            None => DataActivity::Idle,
            Some(running) if running.cancel.load(Ordering::Relaxed) => DataActivity::Stopping,
            Some(running) => running.activity,
        });
        data.set_done(megabytes(state.progress.done_bytes));
        data.set_total(megabytes(state.progress.total_bytes));
        data.set_problem(state.problem);

        let (confirm, name, bytes) = match &state.question {
            None => (DataConfirm::None, SharedString::default(), 0),
            Some(Question::Install(plan)) => (
                DataConfirm::Download,
                state.area_name(&plan.area_id, &plan.area_name),
                plan.download_bytes,
            ),
            Some(Question::Update(plan)) => (
                DataConfirm::Update,
                SharedString::default(),
                plan.download_bytes,
            ),
            Some(Question::Remove(id)) => {
                let stored = state.installed.areas.get(id);
                let name = stored.map_or("", |area| area.name.as_str());
                let freed = removal_plan(manifest, &state.installed, id).freed_bytes;
                (DataConfirm::Remove, state.area_name(id, name), freed)
            }
            Some(Question::RemoveAll) => (
                DataConfirm::RemoveAll,
                SharedString::default(),
                state.used_bytes,
            ),
            Some(Question::LimitsOff) => (
                DataConfirm::LimitsOff,
                SharedString::default(),
                limit_bytes(&state.installed),
            ),
        };
        data.set_confirm(confirm);
        data.set_confirm_name(name);
        data.set_confirm_size(megabytes(bytes));
    }
}

impl State {
    /// The areas to show: the search results, or the content of the open area, in the
    /// alphabetical order of the user's language.
    fn rows(&self, manifest: &Manifest) -> Vec<AreaRow> {
        let searching = !self.query.is_empty();
        let areas = if searching {
            let mut found = manifest.search(&self.query);
            found.truncate(MAX_SEARCH_RESULTS);
            found
        } else {
            match self.path.last() {
                Some(area) => manifest.children(*area).to_vec(),
                None => manifest.roots().to_vec(),
            }
        };
        let mut rows: Vec<AreaRow> = areas
            .into_iter()
            .map(|area| self.row(manifest, area, searching))
            .collect();
        rows.sort_by_cached_key(|row| sort_key(&row.name, &self.language));
        rows
    }

    /// The areas on the device, including those that left the list of areas. An area inside a
    /// larger one of them is not repeated.
    fn installed_rows(&self) -> Vec<AreaRow> {
        let manifest = self.manifest.as_ref();
        let areas = self.installed.areas.iter();
        let mut rows: Vec<AreaRow> = areas
            .filter_map(|(id, stored)| {
                let listed =
                    manifest.and_then(|manifest| Some((manifest, manifest.area_index(id)?)));
                match listed {
                    Some((manifest, area)) if within_installed(manifest, &self.installed, area) => {
                        None
                    }
                    Some((manifest, area)) => Some(AreaRow {
                        has_children: false,
                        ..self.row(manifest, area, true)
                    }),
                    None => Some(AreaRow {
                        id: id.into(),
                        name: stored.name.as_str().into(),
                        location: SharedString::default(),
                        state: AreaState::Complete,
                        size: megabytes(block_bytes(&self.installed, &stored.blocks)),
                        missing: 0.0,
                        installed: true,
                        has_children: false,
                    }),
                }
            })
            .collect();
        rows.sort_by_cached_key(|row| sort_key(&row.name, &self.language));
        rows
    }

    fn row(&self, manifest: &Manifest, area: usize, with_location: bool) -> AreaRow {
        let entry = &manifest.areas[area];
        let limits = self.with_limits;
        let state = match area_status(manifest, &self.installed, area, limits) {
            AreaStatus::NotInstalled => AreaState::Absent,
            AreaStatus::Partial => AreaState::Partial,
            AreaStatus::Complete => AreaState::Complete,
            AreaStatus::UpdateAvailable => AreaState::Outdated,
        };
        let location = if with_location {
            self.trail(manifest, &ancestors(manifest, area))
        } else {
            SharedString::default()
        };
        AreaRow {
            id: entry.id.as_str().into(),
            name: manifest.display_name(area, &self.language).into(),
            location,
            state,
            size: megabytes(area_bytes(manifest, area, limits)),
            missing: megabytes(missing_bytes(manifest, &self.installed, area, limits)),
            installed: removable(manifest, &self.installed, area),
            has_children: !manifest.children(area).is_empty(),
        }
    }

    /// The names of a chain of areas, in reading order.
    fn trail(&self, manifest: &Manifest, areas: &[usize]) -> SharedString {
        let names: Vec<&str> = areas
            .iter()
            .map(|area| manifest.display_name(*area, &self.language))
            .collect();
        names.join(if self.rtl { " ‹ " } else { " › " }).into()
    }

    /// Whether an area can be deleted. The list of areas tells; an area that left it can be
    /// deleted when it was downloaded on its own.
    fn can_remove(&self, id: &str) -> bool {
        let listed = self
            .manifest
            .as_ref()
            .and_then(|manifest| Some((manifest, manifest.area_index(id)?)));
        match listed {
            Some((manifest, area)) => removable(manifest, &self.installed, area),
            None => self.installed.areas.contains_key(id),
        }
    }

    /// The name of an area in the user's language, or `fallback` when the list lacks it.
    fn area_name(&self, id: &str, fallback: &str) -> SharedString {
        let listed = self.manifest.as_ref().and_then(|manifest| {
            let area = manifest.area_index(id)?;
            Some(manifest.display_name(area, &self.language))
        });
        listed.unwrap_or(fallback).into()
    }
}

/// The areas that contain `area`, outermost first.
fn ancestors(manifest: &Manifest, area: usize) -> Vec<usize> {
    let mut chain: Vec<usize> = manifest.ancestors(area).collect();
    chain.reverse();
    chain
}

/// Megabytes are what the screens show.
fn megabytes(bytes: u64) -> f32 {
    bytes as f32 / 1_000_000.0
}

/// Size on the device of the files of some blocks.
fn block_bytes(installed: &Installed, blocks: &[String]) -> u64 {
    let files = blocks
        .iter()
        .flat_map(|block| [format!("{block}.streets"), format!("{block}.limits")]);
    files
        .filter_map(|name| installed.files.get(&name))
        .map(|file| file.size)
        .sum()
}

/// Size on the device of the speed-limit files.
fn limit_bytes(installed: &Installed) -> u64 {
    let limits = installed
        .files
        .iter()
        .filter(|(name, _)| name.ends_with(".limits"));
    limits.map(|(_, file)| file.size).sum()
}

fn model(rows: Vec<AreaRow>) -> ModelRc<AreaRow> {
    ModelRc::new(VecModel::from(rows))
}

/// What to tell the user about a failure. An operation the user stopped is not a failure.
fn problem(error: &DataError, stopped: bool) -> DataProblem {
    match error {
        _ if stopped => DataProblem::None,
        DataError::Cancelled => DataProblem::None,
        DataError::Net(NetError::Offline) => DataProblem::Offline,
        DataError::Net(NetError::Timeout | NetError::Interrupted) => DataProblem::ConnectionLost,
        DataError::Net(NetError::Tls) => DataProblem::Secure,
        DataError::Net(NetError::NotFound | NetError::Status(_) | NetError::Redirect) => {
            DataProblem::Unavailable
        }
        DataError::Manifest(
            ManifestError::UnsupportedManifestVersion(_) | ManifestError::UnsupportedDataFormat(_),
        ) => DataProblem::ListTooNew,
        DataError::Manifest(_) => DataProblem::ListInvalid,
        DataError::Integrity { .. } => DataProblem::Damaged,
        DataError::NoSpace { .. } => DataProblem::NoSpace,
        DataError::Io(_) => DataProblem::Storage,
    }
}
