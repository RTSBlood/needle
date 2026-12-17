//! Carries out the plans: downloads with resume and verification, removals, updates.
//!
//! Nothing here starts on its own: every function is called because the user asked.

use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{self, Seek, SeekFrom, Write};
use std::sync::atomic::{AtomicBool, Ordering};

use sha2::{Digest, Sha256};

use super::manifest::{FileEntry, Manifest, ManifestError};
use super::plan::{
    Download, InstallPlan, Installed, InstalledArea, UpdatePlan, limits_plan, removal_plan,
};
use super::store::Store;
use crate::source;

/// Free space that must remain after a download.
const SPACE_MARGIN_BYTES: u64 = 16 << 20;
/// HTTP status of a server asked for bytes beyond the end of its file.
const RANGE_NOT_SATISFIABLE: u16 = 416;
/// A manifest larger than this is refused.
const MAX_MANIFEST_BYTES: usize = 64 << 20;

/// Why a transfer failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetError {
    /// No connection could be made.
    Offline,
    /// The server stopped answering.
    Timeout,
    /// The file does not exist on the server.
    NotFound,
    /// The server answered with an unexpected status.
    Status(u16),
    /// The secure connection could not be established.
    Tls,
    /// The server redirected to an address that is not allowed.
    Redirect,
    /// The transfer was interrupted.
    Interrupted,
}

/// What a transport hands to the receiver of a transfer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Piece<'a> {
    /// The body is about to arrive. `resumed` tells whether it begins at the requested offset
    /// (true) or at the first byte of the file (false: the server ignored the offset).
    Start {
        /// The body begins at the requested offset.
        resumed: bool,
    },
    /// The next bytes of the body.
    Data(&'a [u8]),
}

/// Something able to fetch a file: HTTPS in the app, an in-memory fake in tests.
pub trait Transport {
    /// Fetches `url` from byte `offset`, feeding `sink`. The transfer stops as soon as `sink`
    /// returns `false`, which is not an error.
    fn get(
        &self,
        url: &str,
        offset: u64,
        sink: &mut dyn FnMut(Piece<'_>) -> bool,
    ) -> Result<(), NetError>;
}

/// Why a data operation failed.
#[derive(Debug)]
pub enum DataError {
    /// The transfer failed; an unfinished download is kept and resumes next time.
    Net(NetError),
    /// The list of areas cannot be used.
    Manifest(ManifestError),
    /// A downloaded file does not match its checksum; it was discarded.
    Integrity {
        /// The file concerned.
        file_name: String,
    },
    /// There is not enough free space; nothing was downloaded.
    NoSpace {
        /// Bytes needed, margin included.
        needed: u64,
        /// Bytes available.
        free: u64,
    },
    /// The user cancelled; an unfinished download is kept and resumes next time.
    Cancelled,
    /// The storage could not be read or written.
    Io(io::Error),
}

impl fmt::Display for DataError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Net(error) => write!(formatter, "the transfer failed ({error:?})"),
            Self::Manifest(error) => error.fmt(formatter),
            Self::Integrity { file_name } => write!(formatter, "{file_name} arrived damaged"),
            Self::NoSpace { needed, free } => {
                write!(formatter, "{needed} bytes are needed, {free} are free")
            }
            Self::Cancelled => write!(formatter, "cancelled"),
            Self::Io(error) => write!(formatter, "storage error: {error}"),
        }
    }
}

impl std::error::Error for DataError {}

impl From<io::Error> for DataError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// How far a download is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    /// Bytes received so far, over all files.
    pub done_bytes: u64,
    /// Bytes to receive in total.
    pub total_bytes: u64,
}

/// Everything a data operation needs besides its plan.
pub struct Job<'a> {
    /// Where files come from.
    pub transport: &'a dyn Transport,
    /// Where files go.
    pub store: &'a Store,
    /// Free space in the storage, when the platform can tell.
    pub free_bytes: Option<u64>,
    /// Called as bytes arrive.
    pub progress: &'a mut dyn FnMut(Progress),
    /// Set by the user interface to stop the operation.
    pub cancel: &'a AtomicBool,
}

/// Fetches the manifest and stores it — only if it parses, so a broken one never replaces a
/// good one.
pub fn fetch_manifest(
    transport: &dyn Transport,
    store: &Store,
    cancel: &AtomicBool,
) -> Result<Manifest, DataError> {
    let mut body = Vec::new();
    let mut oversized = false;
    transport
        .get(&source::manifest_url(), 0, &mut |piece| {
            if let Piece::Data(bytes) = piece {
                oversized = body.len() + bytes.len() > MAX_MANIFEST_BYTES;
                if !oversized {
                    body.extend_from_slice(bytes);
                }
            }
            !oversized && !cancel.load(Ordering::Relaxed)
        })
        .map_err(DataError::Net)?;
    if cancel.load(Ordering::Relaxed) {
        return Err(DataError::Cancelled);
    }
    if oversized {
        return Err(DataError::Manifest(ManifestError::Invalid("too large")));
    }
    let manifest = Manifest::parse(&body).map_err(DataError::Manifest)?;
    store.save_manifest(&body)?;
    Ok(manifest)
}

/// Installs an area: downloads what its plan lists, then records the area.
pub fn install(
    job: &mut Job<'_>,
    plan: &InstallPlan,
    dataset: &str,
) -> Result<Installed, DataError> {
    let mut installed = job.store.load_installed();
    download_files(job, &plan.downloads, &mut installed)?;
    installed.areas.insert(
        plan.area_id.clone(),
        InstalledArea {
            name: plan.area_name.clone(),
            dataset: dataset.to_owned(),
            blocks: plan.blocks.clone(),
        },
    );
    job.store.save_installed(&installed)?;
    Ok(installed)
}

/// Removes an area, installed itself or as part of a larger one; blocks still listed by another
/// installed area are kept. `manifest` is the list of areas, when there is one: it tells which
/// areas contain which.
pub fn remove(
    store: &Store,
    manifest: Option<&Manifest>,
    area_id: &str,
) -> Result<Installed, DataError> {
    let mut installed = store.load_installed();
    let plan = removal_plan(manifest, &installed, area_id);
    store.delete_files(&plan.delete_files)?;
    for file_name in &plan.delete_files {
        installed.files.remove(file_name);
    }
    installed.areas = plan.areas;
    store.save_installed(&installed)?;
    Ok(installed)
}

/// Brings the installed areas up to date: downloads what changed, then drops what is obsolete.
pub fn update(job: &mut Job<'_>, plan: &UpdatePlan, dataset: &str) -> Result<Installed, DataError> {
    let mut installed = job.store.load_installed();
    download_files(job, &plan.downloads, &mut installed)?;
    for (area_id, blocks) in &plan.areas {
        if let Some(area) = installed.areas.get_mut(area_id) {
            area.blocks.clone_from(blocks);
            dataset.clone_into(&mut area.dataset);
        }
    }
    job.store.delete_files(&plan.delete_files)?;
    for file_name in &plan.delete_files {
        installed.files.remove(file_name);
    }
    job.store.save_installed(&installed)?;
    Ok(installed)
}

/// Downloads the speed-limit files that the installed areas lack.
pub fn install_limits(job: &mut Job<'_>, manifest: &Manifest) -> Result<Installed, DataError> {
    let mut installed = job.store.load_installed();
    let downloads = limits_plan(manifest, &installed);
    download_files(job, &downloads, &mut installed)?;
    Ok(installed)
}

/// Deletes every speed-limit file: the module is optional.
pub fn remove_limits(store: &Store) -> Result<Installed, DataError> {
    let mut installed = store.load_installed();
    let limits: Vec<String> = installed
        .files
        .keys()
        .filter(|name| name.ends_with(".limits"))
        .cloned()
        .collect();
    store.delete_files(&limits)?;
    for file_name in &limits {
        installed.files.remove(file_name);
    }
    store.save_installed(&installed)?;
    Ok(installed)
}

/// Downloads files one after the other. Each verified file is recorded at once, so an
/// interruption never loses what already arrived.
fn download_files(
    job: &mut Job<'_>,
    downloads: &[Download],
    installed: &mut Installed,
) -> Result<(), DataError> {
    let total_bytes: u64 = downloads.iter().map(|download| download.size).sum();
    if let Some(free) = job.free_bytes
        && !downloads.is_empty()
        && total_bytes + SPACE_MARGIN_BYTES > free
    {
        return Err(DataError::NoSpace {
            needed: total_bytes + SPACE_MARGIN_BYTES,
            free,
        });
    }
    let mut done_bytes = 0;
    for download in downloads {
        fetch_file(job, download, done_bytes, total_bytes)?;
        done_bytes += download.size;
        installed.files.insert(
            download.file_name.clone(),
            FileEntry {
                size: download.size,
                sha256: download.sha256.clone(),
            },
        );
        job.store.save_installed(installed)?;
    }
    Ok(())
}

/// Downloads one file into the unfinished-downloads directory, resuming where a previous
/// attempt stopped, verifies it and moves it among the block files.
fn fetch_file(
    job: &mut Job<'_>,
    download: &Download,
    done_before: u64,
    total_bytes: u64,
) -> Result<(), DataError> {
    let part = job.store.partial_path(&download.sha256);
    let mut hasher = Sha256::new();
    let mut received: u64 = 0;
    if fs::metadata(&part).is_ok_and(|metadata| metadata.len() <= download.size) {
        let existing = fs::read(&part)?;
        hasher.update(&existing);
        received = existing.len() as u64;
    } else {
        // Nothing usable from a previous attempt.
        let _ = fs::remove_file(&part);
    }
    // Opened for writing rather than appending: the file may have to be emptied to start over.
    let mut file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&part)?;
    file.seek(SeekFrom::End(0))?;

    if received < download.size {
        let mut failure: Option<DataError> = None;
        let outcome = job.transport.get(&download.url, received, &mut |piece| {
            let step = if job.cancel.load(Ordering::Relaxed) {
                Err(DataError::Cancelled)
            } else {
                match piece {
                    // The server sent the whole file again: start over.
                    Piece::Start { resumed: false } if received > 0 => {
                        hasher = Sha256::new();
                        received = 0;
                        file.set_len(0)
                            .and_then(|()| file.rewind())
                            .map_err(DataError::Io)
                    }
                    Piece::Start { .. } => Ok(()),
                    Piece::Data(bytes) => {
                        received += bytes.len() as u64;
                        hasher.update(bytes);
                        (job.progress)(Progress {
                            done_bytes: done_before + received.min(download.size),
                            total_bytes,
                        });
                        file.write_all(bytes).map_err(DataError::Io)
                    }
                }
            };
            failure = step.err();
            // More bytes than announced cannot be the right file: stop, verification will fail.
            failure.is_none() && received <= download.size
        });
        if let Some(failure) = failure {
            return Err(failure);
        }
        if outcome == Err(NetError::Status(RANGE_NOT_SATISFIABLE)) {
            // The server's file ends before what is already here: this is not its beginning.
            drop(file);
            fs::remove_file(&part)?;
            return Err(DataError::Integrity {
                file_name: download.file_name.clone(),
            });
        }
        outcome.map_err(DataError::Net)?;
    }
    file.sync_all()?;
    drop(file);

    if received != download.size || hex(&hasher.finalize()) != download.sha256 {
        fs::remove_file(&part)?;
        return Err(DataError::Integrity {
            file_name: download.file_name.clone(),
        });
    }
    fs::rename(&part, job.store.blocks_dir().join(&download.file_name))?;
    Ok(())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
