use crate::bucket::cache::ObjectBackend;
use crate::bucket::{Bucket, is_plain_path, with_trailing_slash};
use anyhow::Context;
use std::collections::HashSet;
use std::sync::Arc;

/// Marks a failure as caused by no object storage bucket being configured.
#[derive(Debug, thiserror::Error)]
#[error("object storage is not configured")]
pub struct NoBucket;

/// Resolves a playlist entry's `filename` to a local filesystem path.
///
/// A `s3://`-prefixed filename is an object storage key: the prefix is stripped
/// and the remainder is fetched into the file cache if not already cached.
/// Anything else is joined with the content path directly.
#[derive(Clone)]
pub struct FileResolver {
    content_path: String,
    storage: Option<Storage>,
}

#[derive(Clone)]
pub(crate) struct Storage {
    pub cache: Bucket,
    pub backend: Arc<dyn ObjectBackend>,
}

impl FileResolver {
    pub(crate) fn new(content_path: String, storage: Option<Storage>) -> Self {
        Self {
            content_path,
            storage,
        }
    }

    pub fn content_path(&self) -> &str {
        &self.content_path
    }

    pub fn bucket(&self) -> anyhow::Result<&Bucket> {
        Ok(&self.storage()?.cache)
    }

    pub(crate) fn backend(&self) -> anyhow::Result<&dyn ObjectBackend> {
        Ok(self.storage()?.backend.as_ref())
    }

    fn storage(&self) -> anyhow::Result<&Storage> {
        self.storage.as_ref().ok_or_else(|| NoBucket.into())
    }

    pub async fn resolve(&self, filename: &str) -> anyhow::Result<String> {
        let location = filename.strip_prefix("s3://").unwrap_or(filename);
        anyhow::ensure!(
            is_plain_path(location),
            "invalid filename {filename:?}; it must not contain empty or .. segments"
        );
        if let Some(key) = filename.strip_prefix("s3://") {
            Ok(self
                .bucket()?
                .ensure_cached(key)
                .await?
                .to_string_lossy()
                .to_string())
        } else {
            Ok(format!("{}/{filename}", self.content_path))
        }
    }

    /// Filenames starting with `prefix`, from the content path and from object
    /// storage when configured. Folders end in `/`; object storage entries
    /// carry the `s3://` prefix.
    pub async fn list(&self, prefix: &str) -> Vec<String> {
        let (dir_part, name_part) = match prefix.rfind('/') {
            Some(pos) => prefix.split_at(pos + 1),
            None => ("", prefix),
        };

        let mut filenames = Vec::new();
        if let Ok(entries) = std::fs::read_dir(format!("{}/{dir_part}", self.content_path)) {
            for entry in entries.flatten() {
                let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                    continue;
                };
                if !name.starts_with(name_part) {
                    continue;
                }
                if entry.path().is_dir() {
                    filenames.push(format!("{dir_part}{name}/"));
                } else {
                    filenames.push(format!("{dir_part}{name}"));
                }
            }
        }

        if let Ok(backend) = self.backend() {
            let key_prefix = prefix.strip_prefix("s3://").unwrap_or(prefix);
            let (key_dir, key_name) = match key_prefix.rfind('/') {
                Some(pos) => key_prefix.split_at(pos + 1),
                None => ("", key_prefix),
            };
            match backend.list_dir(key_dir).await {
                Ok(listing) => {
                    let folders = listing
                        .folders
                        .into_iter()
                        .filter(|folder| {
                            folder
                                .strip_prefix(key_dir)
                                .is_some_and(|name| name.starts_with(key_name))
                        })
                        .map(|folder| format!("s3://{}", with_trailing_slash(&folder)));
                    let files = listing
                        .files
                        .into_iter()
                        .map(|file| file.key)
                        .filter(|key| {
                            key.strip_prefix(key_dir)
                                .is_some_and(|name| name.starts_with(key_name))
                        })
                        .map(|key| format!("s3://{key}"));
                    filenames.extend(folders.chain(files));
                }
                Err(e) => {
                    tracing::warn!("Failed to list object storage under {key_dir:?}: {e:#}");
                }
            }
        }
        filenames
    }

    pub async fn list_files(&self, folder: &str) -> anyhow::Result<HashSet<String>> {
        if let Some(prefix) = folder.strip_prefix("s3://") {
            let listing = self.backend()?.list_dir(prefix).await?;
            return Ok(listing
                .files
                .into_iter()
                .filter_map(|file| file.key.strip_prefix(prefix).map(str::to_owned))
                .collect());
        }
        let path = format!("{}/{folder}", self.content_path);
        let mut entries = match tokio::fs::read_dir(&path).await {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(HashSet::new()),
            Err(e) => return Err(e).with_context(|| format!("reading {path}")),
        };
        let mut names = HashSet::new();
        while let Some(entry) = entries
            .next_entry()
            .await
            .with_context(|| format!("reading {path}"))?
        {
            if let Some(name) = entry.file_name().to_str() {
                names.insert(name.to_owned());
            }
        }
        Ok(names)
    }

    pub async fn resolve_contents(&self, filename: &str) -> anyhow::Result<Vec<u8>> {
        if let Some(key) = filename.strip_prefix("s3://") {
            self.backend()?.download_bytes(key).await
        } else {
            let path = format!("{}/{filename}", self.content_path);
            tokio::fs::read(&path)
                .await
                .with_context(|| format!("reading {path}"))
        }
    }
}

#[cfg(test)]
mod tests;
