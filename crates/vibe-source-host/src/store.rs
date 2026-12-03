//! Inhaltsadressierter Blob-Speicher (SHA-256) über `object_store` – lokal oder S3-kompatibel.
//!
//! Schlüssel: `blobs/<sha[0..2]>/<sha>`. Dateien werden vor dem Ablegen lokal gehasht (unter
//! `DATA_DIR/tmp`), dadurch ergibt sich die Deduplizierung zwischen Versionen von selbst.

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use bytes::Bytes;
use futures_util::stream::BoxStream;
use futures_util::{StreamExt, TryStreamExt};
use object_store::aws::AmazonS3Builder;
use object_store::local::LocalFileSystem;
use object_store::path::Path as ObjPath;
use object_store::{GetOptions, GetRange, ObjectStore, PutPayload, WriteMultipart};
use tokio::io::AsyncReadExt;

use crate::config::{SourceHostConfig, StorageConfig};

/// Ein gespeichertes Objekt (für GC/Statistik).
#[derive(Debug, Clone)]
pub struct StoredBlob {
    pub sha256: String,
    pub size: u64,
    pub last_modified: chrono::DateTime<chrono::Utc>,
}

#[derive(Clone)]
pub struct BlobStore {
    inner: Arc<dyn ObjectStore>,
    /// Bei lokalem Speicher: Wurzel (= `DATA_DIR`), damit Dateien per `rename` abgelegt werden können.
    local_root: Option<PathBuf>,
    pub backend: &'static str,
}

fn key(sha: &str) -> ObjPath {
    ObjPath::from(format!("blobs/{}/{}", &sha[..2], sha))
}

const MULTIPART_THRESHOLD: u64 = 16 << 20;

impl BlobStore {
    pub fn new(config: &SourceHostConfig) -> Result<Self, String> {
        match &config.storage {
            StorageConfig::Local => {
                let root = config.data_dir.clone();
                std::fs::create_dir_all(root.join("blobs"))
                    .map_err(|e| format!("blobs-Verzeichnis: {e}"))?;
                let fs = LocalFileSystem::new_with_prefix(&root).map_err(|e| e.to_string())?;
                Ok(Self {
                    inner: Arc::new(fs),
                    local_root: Some(root),
                    backend: "local",
                })
            }
            StorageConfig::S3 {
                endpoint,
                bucket,
                region,
                access_key_id,
                secret_access_key,
            } => {
                let mut b = AmazonS3Builder::new()
                    .with_bucket_name(bucket)
                    .with_region(region)
                    .with_access_key_id(access_key_id)
                    .with_secret_access_key(secret_access_key);
                if let Some(ep) = endpoint {
                    b = b
                        .with_endpoint(ep)
                        .with_allow_http(ep.starts_with("http://"));
                }
                let s3 = b.build().map_err(|e| e.to_string())?;
                Ok(Self {
                    inner: Arc::new(s3),
                    local_root: None,
                    backend: "s3",
                })
            }
        }
    }

    /// Größe eines Blobs, falls vorhanden.
    pub async fn head(&self, sha: &str) -> Result<Option<u64>, object_store::Error> {
        match self.inner.head(&key(sha)).await {
            Ok(m) => Ok(Some(m.size)),
            Err(object_store::Error::NotFound { .. }) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Legt eine lokale (bereits gehashte) Datei ab. Existiert der Blob schon, passiert nichts.
    /// Die Quelldatei wird verschoben bzw. danach gelöscht.
    pub async fn put_file(&self, sha: &str, src: &Path, size: u64) -> Result<(), String> {
        if let Ok(Some(existing)) = self.head(sha).await {
            if existing == size {
                let _ = tokio::fs::remove_file(src).await;
                return Ok(());
            }
        }
        if let Some(root) = &self.local_root {
            let dest = root.join("blobs").join(&sha[..2]).join(sha);
            tokio::fs::create_dir_all(dest.parent().expect("hat Elternordner"))
                .await
                .map_err(|e| e.to_string())?;
            if tokio::fs::rename(src, &dest).await.is_err() {
                // z. B. anderes Laufwerk: kopieren über eine temporäre Datei, dann atomar umbenennen
                let tmp = dest.with_extension("tmp");
                tokio::fs::copy(src, &tmp)
                    .await
                    .map_err(|e| e.to_string())?;
                tokio::fs::rename(&tmp, &dest)
                    .await
                    .map_err(|e| e.to_string())?;
                let _ = tokio::fs::remove_file(src).await;
            }
            return Ok(());
        }
        let path = key(sha);
        if size < MULTIPART_THRESHOLD {
            let data = tokio::fs::read(src).await.map_err(|e| e.to_string())?;
            self.inner
                .put(&path, PutPayload::from(data))
                .await
                .map_err(|e| e.to_string())?;
        } else {
            let upload = self
                .inner
                .put_multipart(&path)
                .await
                .map_err(|e| e.to_string())?;
            let mut w = WriteMultipart::new_with_chunk_size(upload, 8 << 20);
            let mut f = tokio::fs::File::open(src)
                .await
                .map_err(|e| e.to_string())?;
            let mut buf = vec![0u8; 4 << 20];
            loop {
                let n = f.read(&mut buf).await.map_err(|e| e.to_string())?;
                if n == 0 {
                    break;
                }
                w.wait_for_capacity(4).await.map_err(|e| e.to_string())?;
                w.write(&buf[..n]);
            }
            w.finish().await.map_err(|e| e.to_string())?;
        }
        let _ = tokio::fs::remove_file(src).await;
        Ok(())
    }

    /// Legt kleine Daten direkt ab (Medien).
    pub async fn put_bytes(&self, sha: &str, data: Bytes) -> Result<(), object_store::Error> {
        if let Ok(Some(_)) = self.head(sha).await {
            return Ok(());
        }
        self.inner
            .put(&key(sha), PutPayload::from(data))
            .await
            .map(|_| ())
    }

    /// Liest einen Blob (optional einen Bereich) als Stream.
    pub async fn get_stream(
        &self,
        sha: &str,
        range: Option<Range<u64>>,
    ) -> Result<BoxStream<'static, Result<Bytes, std::io::Error>>, object_store::Error> {
        let opts = GetOptions {
            range: range.map(GetRange::Bounded),
            ..Default::default()
        };
        let res = self.inner.get_opts(&key(sha), opts).await?;
        Ok(res.into_stream().map_err(std::io::Error::other).boxed())
    }

    pub async fn delete(&self, sha: &str) -> Result<(), object_store::Error> {
        match self.inner.delete(&key(sha)).await {
            Ok(()) | Err(object_store::Error::NotFound { .. }) => Ok(()),
            Err(e) => Err(e),
        }
    }

    /// Alle gespeicherten Blobs (für die Bereinigung verwaister Objekte).
    pub async fn list(&self) -> Result<Vec<StoredBlob>, object_store::Error> {
        let prefix = ObjPath::from("blobs");
        let mut out = Vec::new();
        let mut stream = self.inner.list(Some(&prefix));
        while let Some(meta) = stream.next().await {
            let meta = meta?;
            if let Some(name) = meta.location.filename() {
                if vibe_source_protocol::is_sha256_hex(name) {
                    out.push(StoredBlob {
                        sha256: name.to_string(),
                        size: meta.size,
                        last_modified: meta.last_modified,
                    });
                }
            }
        }
        Ok(out)
    }
}
