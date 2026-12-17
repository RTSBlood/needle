//! Offline data packages: the manifest of downloadable areas, the plans for installing,
//! updating and removing them, the local store and the download engine.
//!
//! A package (district, region, country, continent) is a list of blocks, and packages overlap.
//! Only missing blocks are ever downloaded, and a block is deleted only when no installed
//! package needs it any more.

mod download;
#[cfg(feature = "net")]
mod http;
mod manifest;
mod plan;
mod store;

#[cfg(test)]
mod tests;

pub use download::{
    DataError, Job, NetError, Piece, Progress, Transport, fetch_manifest, install, install_limits,
    remove, remove_limits, update,
};
#[cfg(feature = "net")]
pub use http::HttpTransport;
pub use manifest::{
    AreaEntry, AreaKind, BlockEntry, FileEntry, MANIFEST_VERSION, Manifest, ManifestError,
    write_manifest,
};
pub use plan::{
    AreaStatus, Download, InstallPlan, Installed, InstalledArea, RemovalPlan, UpdatePlan,
    area_bytes, area_status, install_plan, limits_plan, missing_bytes, removable, removal_plan,
    update_plan, within_installed,
};
pub use store::Store;
