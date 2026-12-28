pub mod cache;
pub mod registry;
pub mod resolve;

pub use cache::{Bucket, EvictionPolicy, NotEmpty, NotFound, PrefixedBucket};
pub(crate) use resolve::Storage;
pub use resolve::{FileResolver, NoBucket};

use s3::creds::Credentials;
use s3::region::Region;

pub fn is_plain_path(path: &str) -> bool {
    path.trim_end_matches('/')
        .split('/')
        .all(|segment| !segment.is_empty() && segment != "..")
}

pub fn with_trailing_slash(path: &str) -> String {
    if path.ends_with('/') {
        path.to_string()
    } else {
        format!("{path}/")
    }
}

pub fn init_from_env() -> Option<PrefixedBucket> {
    let endpoint = std::env::var("BUCKET_ENDPOINT").ok()?;
    let access_key_id = std::env::var("BUCKET_ACCESS_KEY_ID").ok()?;
    let secret_access_key = std::env::var("BUCKET_SECRET_ACCESS_KEY").ok()?;
    let bucket_name = std::env::var("BUCKET_NAME").ok()?;

    let prefix = std::env::var("BUCKET_PREFIX")
        .ok()
        .filter(|prefix| !prefix.is_empty())
        .map(|prefix| with_trailing_slash(&prefix))
        .unwrap_or_default();

    let region = Region::Custom {
        region: "auto".to_string(),
        endpoint,
    };

    let credentials = Credentials::new(
        Some(&access_key_id),
        Some(&secret_access_key),
        None,
        None,
        None,
    )
    .map_err(|e| tracing::warn!("Failed to create bucket credentials: {e:#}"))
    .ok()?;

    s3::Bucket::new(&bucket_name, region, credentials)
        .map(|b| PrefixedBucket {
            bucket: b.with_path_style(),
            prefix,
        })
        .map_err(|e| tracing::warn!("Failed to create bucket: {e:#}"))
        .ok()
}
