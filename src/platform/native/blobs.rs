use std::{ops::Range, path::Path, sync::Arc};

use axum::body::Body;
use bytes::Bytes;
use futures_util::{Stream, StreamExt};
use object_store::{
    GetOptions, GetRange, ObjectStore, ObjectStoreExt, aws::AmazonS3Builder, buffered::BufWriter,
    local::LocalFileSystem,
};
use tokio::io::AsyncWriteExt;

use crate::error::{Error, Result};

pub struct S3 {
    pub bucket: String,
    pub endpoint: Option<String>,
    pub region: String,
    pub access_key_id: String,
    pub secret_access_key: String,
}

/// Contents of files.
#[derive(Clone)]
pub struct Blobs(Arc<dyn ObjectStore>);

impl Blobs {
    pub fn in_directory(dir: &Path) -> anyhow::Result<Self> {
        std::fs::create_dir_all(dir)?;
        Ok(Self(Arc::new(LocalFileSystem::new_with_prefix(dir)?)))
    }

    pub fn in_bucket(s3: S3) -> anyhow::Result<Self> {
        let mut builder = AmazonS3Builder::new()
            .with_bucket_name(s3.bucket)
            .with_region(s3.region)
            .with_access_key_id(s3.access_key_id)
            .with_secret_access_key(s3.secret_access_key);
        if let Some(endpoint) = &s3.endpoint {
            builder = builder.with_endpoint(endpoint).with_allow_http(endpoint.starts_with("http://"));
        }
        Ok(Self(Arc::new(builder.build()?)))
    }

    /// Stores a stream and returns its size.
    pub async fn put(&self, key: &str, content: impl Stream<Item = Result<Bytes>>, limit: u64) -> Result<u64> {
        let mut writer = BufWriter::new(self.0.clone(), key.into());
        match copy(&mut writer, content, limit).await {
            Ok(size) => Ok(size),
            Err(error) => {
                // The key is still in `dead_blob`, so a failure here leaves nothing behind.
                let _ = writer.abort().await;
                Err(error)
            }
        }
    }

    pub async fn get(&self, key: &str, range: Option<Range<u64>>) -> Result<Body> {
        let options = GetOptions { range: range.map(GetRange::Bounded), ..Default::default() };
        Ok(Body::from_stream(self.0.get_opts(&key.into(), options).await?.into_stream()))
    }

    pub async fn delete(&self, key: &str) -> Result<()> {
        match self.0.delete(&key.into()).await {
            Ok(()) | Err(object_store::Error::NotFound { .. }) => Ok(()),
            Err(error) => Err(error.into()),
        }
    }
}

async fn copy(writer: &mut BufWriter, content: impl Stream<Item = Result<Bytes>>, limit: u64) -> Result<u64> {
    let mut content = std::pin::pin!(content);
    let mut size = 0;
    while let Some(chunk) = content.next().await {
        let chunk = chunk?;
        size += chunk.len() as u64;
        if size > limit {
            return Err(Error::TooLarge);
        }
        writer.put(chunk).await?;
    }
    writer.shutdown().await?;
    Ok(size)
}
