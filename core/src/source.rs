//! Where the project lives online: the single place to change for a fork.

/// GitHub repository ("owner/name") hosting the source code and the data releases.
/// Forks only need to change this constant.
pub const REPOSITORY: &str = "RTSBlood/needle";

/// Address of the repository's home page.
pub fn repository_url() -> String {
    format!("https://github.com/{REPOSITORY}")
}

/// Release tag that always carries the current list of areas (`index.json`).
pub const INDEX_TAG: &str = "data-index";

/// Address of the list of downloadable areas.
pub fn manifest_url() -> String {
    asset_url(INDEX_TAG, "index.json")
}

/// Address of a file attached to a release of the repository.
pub fn asset_url(release_tag: &str, file_name: &str) -> String {
    format!(
        "{}/releases/download/{release_tag}/{file_name}",
        repository_url()
    )
}
