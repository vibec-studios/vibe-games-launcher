//! Inhaltsadressierter Blob-Speicher (SHA-256) über `object_store` – lokal oder S3-kompatibel.
//!
//! Schlüssel: `blobs/<sha[0..2]>/<sha>`. Dateien werden vor dem Ablegen lokal gehasht (unter
//! `DATA_DIR/tmp`), dadurch ergibt sich die Deduplizierung zwischen Versionen von selbst.

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use futures_util::stream::BoxStream;
use futures_util::{StreamExt, TryStreamExt};
use object_store::aws::{AmazonS3, AmazonS3Builder};
use object_store::local::LocalFileSystem;
use object_store::path::Path as ObjPath;
use object_store::signer::Signer;
use object_store::{ClientOptions, GetOptions, GetRange, ObjectStore, PutPayload, WriteMultipart};
use tokio::io::AsyncReadExt;

use crate::config::{CdnConfig, SourceHostConfig, StorageConfig};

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
    /// Ordner im Speicher. Der Download-Speicher nutzt einen eigenen, damit er nie Dateien des Hauptspeichers
    /// anfasst, selbst wenn beide auf denselben Bucket zeigen.
    prefix: &'static str,
    pub backend: &'static str,
}

fn s3(
    endpoint: Option<&str>,
    bucket: &str,
    region: &str,
    access_key_id: &str,
    secret_access_key: &str,
) -> AmazonS3Builder {
    let b = AmazonS3Builder::new()
        .with_bucket_name(bucket)
        .with_region(region)
        .with_access_key_id(access_key_id)
        .with_secret_access_key(secret_access_key);
    match endpoint {
        Some(ep) => b
            .with_endpoint(ep)
            .with_allow_http(ep.starts_with("http://")),
        None => b,
    }
}

/// Erzeugt kurz gültige Links auf Dateien im Download-Speicher.
pub struct LinkSigner(Arc<AmazonS3>);

impl LinkSigner {
    pub async fn link(
        &self,
        store: &BlobStore,
        sha: &str,
        valid: Duration,
    ) -> Result<String, object_store::Error> {
        self.0
            .signed_url(http::Method::GET, &store.key(sha), valid)
            .await
            .map(String::from)
    }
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
                    prefix: "blobs",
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
                let s3 = s3(
                    endpoint.as_deref(),
                    bucket,
                    region,
                    access_key_id,
                    secret_access_key,
                )
                .build()
                .map_err(|e| e.to_string())?;
                Ok(Self {
                    inner: Arc::new(s3),
                    local_root: None,
                    prefix: "blobs",
                    backend: "s3",
                })
            }
        }
    }

    /// Download-Speicher (siehe [`crate::cdn`]).
    pub fn cdn(c: &CdnConfig) -> Result<(Self, LinkSigner), String> {
        let s3 = s3(
            c.endpoint.as_deref(),
            &c.bucket,
            &c.region,
            &c.access_key_id,
            &c.secret_access_key,
        )
        // Teile laufen über eine vielleicht volle Leitung; der Standard (30 s) wäre knapp.
        .with_client_options(
            ClientOptions::new()
                .with_timeout(Duration::from_secs(300))
                .with_allow_http(
                    c.endpoint
                        .as_deref()
                        .is_some_and(|e| e.starts_with("http://")),
                ),
        )
        .build()
        .map_err(|e| e.to_string())?;
        let s3 = Arc::new(s3);
        Ok((
            Self {
                inner: s3.clone(),
                local_root: None,
                prefix: "downloads",
                backend: "s3",
            },
            LinkSigner(s3),
        ))
    }

    fn key(&self, sha: &str) -> ObjPath {
        ObjPath::from(format!("{}/{}/{}", self.prefix, &sha[..2], sha))
    }

    /// Größe eines Blobs, falls vorhanden.
    pub async fn head(&self, sha: &str) -> Result<Option<u64>, object_store::Error> {
        match self.inner.head(&self.key(sha)).await {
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
        let path = self.key(sha);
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

    /// Legt einen Datenstrom ab (nur S3). `on_bytes` bekommt die bisher gelesenen Bytes.
    pub async fn put_stream(
        &self,
        sha: &str,
        size: u64,
        mut data: BoxStream<'static, Result<Bytes, std::io::Error>>,
        on_bytes: impl Fn(u64),
    ) -> Result<(), String> {
        let path = self.key(sha);
        let wrong_size = |n: u64| format!("{n} statt {size} Bytes gelesen");
        if size < MULTIPART_THRESHOLD {
            let mut buf = Vec::with_capacity(size as usize);
            while let Some(chunk) = data.next().await {
                buf.extend_from_slice(&chunk.map_err(|e| e.to_string())?);
            }
            if buf.len() as u64 != size {
                return Err(wrong_size(buf.len() as u64));
            }
            self.inner
                .put(&path, PutPayload::from(buf))
                .await
                .map_err(|e| e.to_string())?;
            return Ok(());
        }
        let upload = self
            .inner
            .put_multipart(&path)
            .await
            .map_err(|e| e.to_string())?;
        let mut w = WriteMultipart::new_with_chunk_size(upload, 8 << 20);
        let mut read = 0u64;
        let copied = async {
            while let Some(chunk) = data.next().await {
                let chunk = chunk.map_err(|e| e.to_string())?;
                w.wait_for_capacity(3).await.map_err(|e| e.to_string())?;
                w.write(&chunk);
                read += chunk.len() as u64;
                on_bytes(read);
            }
            if read != size {
                return Err(wrong_size(read));
            }
            Ok(())
        }
        .await;
        if let Err(e) = copied {
            let _ = w.abort().await;
            return Err(e);
        }
        w.finish().await.map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Legt kleine Daten direkt ab (Medien).
    pub async fn put_bytes(&self, sha: &str, data: Bytes) -> Result<(), object_store::Error> {
        if let Ok(Some(_)) = self.head(sha).await {
            return Ok(());
        }
        self.inner
            .put(&self.key(sha), PutPayload::from(data))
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
        let res = self.inner.get_opts(&self.key(sha), opts).await?;
        Ok(res.into_stream().map_err(std::io::Error::other).boxed())
    }

    pub async fn delete(&self, sha: &str) -> Result<(), object_store::Error> {
        match self.inner.delete(&self.key(sha)).await {
            Ok(()) | Err(object_store::Error::NotFound { .. }) => Ok(()),
            Err(e) => Err(e),
        }
    }

    /// Alle gespeicherten Blobs (für die Bereinigung verwaister Objekte).
    pub async fn list(&self) -> Result<Vec<StoredBlob>, object_store::Error> {
        let prefix = ObjPath::from(self.prefix);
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
