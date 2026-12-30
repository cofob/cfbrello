use std::ops::Range;

use axum::body::Body;
use bytes::{Bytes, BytesMut};
use futures_util::{Stream, StreamExt, TryStreamExt};
use worker::{Bucket, Env, MultipartUpload, UploadedPart};

use super::{error, http::send_stream, local};
use crate::error::{Error, Result};

/// All parts of an upload except the last one must have the same size, and at least 5 MiB.
const PART: usize = 8 * 1024 * 1024;

/// Contents of files.
#[derive(Clone)]
pub struct Blobs(Env);

impl Blobs {
    pub fn new(env: Env) -> Self {
        Self(env)
    }

    fn bucket(&self) -> anyhow::Result<Bucket> {
        self.0.bucket("FILES").map_err(error)
    }

    /// Stores a stream and returns its size. Only one part of it is in the memory.
    pub async fn put(&self, key: &str, content: impl Stream<Item = Result<Bytes>>, limit: u64) -> Result<u64> {
        local(async {
            let bucket = self.bucket()?;
            let mut parts = Parts { upload: None, done: Vec::new() };
            match copy(&bucket, key, &mut parts, content, limit).await {
                Ok(size) => Ok(size),
                Err(error) => {
                    // The key is still in `dead_blob`, so a failure here leaves nothing behind.
                    if let Some(upload) = parts.upload {
                        let _ = upload.abort().await;
                    }
                    Err(error)
                }
            }
        })
        .await
    }

    pub async fn get(&self, key: &str, range: Option<Range<u64>>) -> Result<Body> {
        local(async {
            let bucket = self.bucket()?;
            let mut request = bucket.get(key);
            if let Some(Range { start, end }) = range {
                request = request.range(worker::Range::OffsetWithLength { offset: start, length: end - start });
            }
            let object = request.execute().await.map_err(error)?.ok_or(Error::NotFound)?;
            let Some(body) = object.body() else { return Ok(Body::empty()) };
            let content = send_stream(body.stream().map_err(error)?);
            Ok(Body::from_stream(content.map_err(|error| std::io::Error::other(error.to_string()))))
        })
        .await
    }

    pub async fn delete(&self, key: &str) -> Result<()> {
        Ok(local(async { self.bucket()?.delete(key).await.map_err(error) }).await?)
    }
}

struct Parts {
    upload: Option<MultipartUpload>,
    done: Vec<UploadedPart>,
}

async fn copy(
    bucket: &Bucket,
    key: &str,
    parts: &mut Parts,
    content: impl Stream<Item = Result<Bytes>>,
    limit: u64,
) -> Result<u64> {
    let mut content = std::pin::pin!(content);
    let mut buffer = BytesMut::new();
    let mut size = 0;
    while let Some(chunk) = content.next().await {
        let chunk = chunk?;
        size += chunk.len() as u64;
        if size > limit {
            return Err(Error::TooLarge);
        }
        buffer.extend_from_slice(&chunk);
        while buffer.len() >= PART {
            let part = buffer.split_to(PART).to_vec();
            if parts.upload.is_none() {
                parts.upload = Some(bucket.create_multipart_upload(key).execute().await.map_err(error)?);
            }
            add_part(parts, part).await?;
        }
    }
    if parts.upload.is_none() {
        // A small file needs only one request.
        bucket.put(key, buffer.to_vec()).execute().await.map_err(error)?;
        return Ok(size);
    }
    if !buffer.is_empty() {
        add_part(parts, buffer.to_vec()).await?;
    }
    if let Some(upload) = parts.upload.take() {
        upload.complete(std::mem::take(&mut parts.done)).await.map_err(error)?;
    }
    Ok(size)
}

async fn add_part(parts: &mut Parts, content: Vec<u8>) -> Result<()> {
    let number = parts.done.len() as u16 + 1;
    if let Some(upload) = &parts.upload {
        parts.done.push(upload.upload_part(number, content).await.map_err(error)?);
    }
    Ok(())
}
