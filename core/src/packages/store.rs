//! The data directory in the app's private storage.
//!
//! ```text
//! <root>/index.json             the last manifest that parsed correctly
//! <root>/installed.json         what is installed
//! <root>/blocks/<id>.streets    verified block files
//! <root>/blocks/<id>.limits
//! <root>/partial/<sha256>.part  unfinished downloads, kept so they can resume
//! ```

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::manifest::{Manifest, ManifestError};
use super::plan::Installed;
use crate::settings::write_atomically;

/// The data directory.
#[derive(Debug, Clone)]
pub struct Store {
    root: PathBuf,
}

impl Store {
    /// Opens the data directory, creating it if needed.
    pub fn open(root: &Path) -> io::Result<Self> {
        let store = Self {
            root: root.to_owned(),
        };
        fs::create_dir_all(store.blocks_dir())?;
        fs::create_dir_all(store.partial_dir())?;
        Ok(store)
    }

    /// Where the verified block files live.
    pub fn blocks_dir(&self) -> PathBuf {
        self.root.join("blocks")
    }

    fn partial_dir(&self) -> PathBuf {
        self.root.join("partial")
    }

    /// Where the unfinished download of a file with the given checksum is kept.
    pub(super) fn partial_path(&self, sha256: &str) -> PathBuf {
        self.partial_dir().join(format!("{sha256}.part"))
    }

    /// The last manifest that was fetched; `None` when there never was one.
    pub fn load_manifest(&self) -> Option<Result<Manifest, ManifestError>> {
        let bytes = fs::read(self.root.join("index.json")).ok()?;
        Some(Manifest::parse(&bytes))
    }

    /// Stores a manifest that parsed correctly.
    pub fn save_manifest(&self, bytes: &[u8]) -> io::Result<()> {
        write_atomically(&self.root.join("index.json"), bytes)
    }

    /// What is installed; a missing or unreadable record means nothing is.
    pub fn load_installed(&self) -> Installed {
        fs::read(self.root.join("installed.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    /// Records what is installed.
    pub fn save_installed(&self, installed: &Installed) -> io::Result<()> {
        // Serialising plain data into a string cannot fail.
        let text = serde_json::to_string_pretty(installed).unwrap_or_default();
        write_atomically(&self.root.join("installed.json"), text.as_bytes())
    }

    /// Disk space taken by block files and unfinished downloads.
    pub fn used_bytes(&self) -> u64 {
        [self.blocks_dir(), self.partial_dir()]
            .iter()
            .filter_map(|directory| fs::read_dir(directory).ok())
            .flatten()
            .filter_map(|entry| entry.ok()?.metadata().ok())
            .map(|metadata| metadata.len())
            .sum()
    }

    /// Removes the unfinished downloads whose checksum is not in `wanted`: their files left
    /// the list of areas, so they can never be completed. Block files are never touched.
    pub fn discard_partials(&self, wanted: &[String]) -> io::Result<()> {
        for entry in fs::read_dir(self.partial_dir())? {
            let path = entry?.path();
            let keep = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .is_some_and(|stem| wanted.iter().any(|sha256| sha256 == stem));
            if !keep {
                fs::remove_file(path)?;
            }
        }
        Ok(())
    }

    /// Deletes block files by name; a file that is already gone is not an error.
    pub fn delete_files(&self, file_names: &[String]) -> io::Result<()> {
        for name in file_names {
            // A name is never a path: nothing outside the blocks directory can be reached.
            if Path::new(name).file_name().and_then(|file| file.to_str()) != Some(name.as_str()) {
                continue;
            }
            match fs::remove_file(self.blocks_dir().join(name)) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
                _ => {}
            }
        }
        Ok(())
    }

    /// Deletes every block file, every unfinished download and the installation record.
    pub fn delete_all(&self) -> io::Result<()> {
        fs::remove_dir_all(self.blocks_dir())?;
        fs::remove_dir_all(self.partial_dir())?;
        fs::create_dir_all(self.blocks_dir())?;
        fs::create_dir_all(self.partial_dir())?;
        self.save_installed(&Installed::default())
    }
}
