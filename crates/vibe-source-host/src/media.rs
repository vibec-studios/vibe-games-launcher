//! Bilder prüfen (Magic-Bytes), Abmessungen lesen, Vorschaubild erzeugen und ablegen.

use std::io::Cursor;

use axum::http::StatusCode;
use bytes::Bytes;
use image::{DynamicImage, ImageFormat, ImageReader, Limits};

use crate::error::{AppError, AppResult};
use crate::model::{MediaRow, MEDIA_COLS};
use crate::state::AppState;
use crate::util;

/// Breite des Vorschaubilds.
pub const THUMB_WIDTH: u32 = 640;

/// Erkennt ein erlaubtes Bildformat an den Magic-Bytes: `(format, ext, mime)`.
pub fn sniff_image(data: &[u8]) -> Option<(ImageFormat, &'static str, &'static str)> {
    if data.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        Some((ImageFormat::Png, "png", "image/png"))
    } else if data.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some((ImageFormat::Jpeg, "jpg", "image/jpeg"))
    } else if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        Some((ImageFormat::Gif, "gif", "image/gif"))
    } else if data.len() >= 12 && &data[0..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        Some((ImageFormat::WebP, "webp", "image/webp"))
    } else {
        None
    }
}

pub struct ProcessedImage {
    pub ext: &'static str,
    pub mime: &'static str,
    pub width: u32,
    pub height: u32,
    /// Vorschau (nur wenn das Bild breiter als [`THUMB_WIDTH`] ist): `(bytes, ext)`.
    pub thumbnail: Option<(Vec<u8>, &'static str)>,
}

/// Dekodiert das Bild (mit Speicherlimits) und erzeugt bei Bedarf eine Vorschau.
pub fn process_image(data: &[u8]) -> Result<ProcessedImage, AppError> {
    let Some((format, ext, mime)) = sniff_image(data) else {
        return Err(AppError::new(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "unsupported_media_type",
            "Nur PNG, JPEG, WebP oder GIF erlaubt",
        ));
    };
    let mut reader = ImageReader::with_format(Cursor::new(data), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(16_384);
    limits.max_image_height = Some(16_384);
    limits.max_alloc = Some(512 << 20);
    reader.limits(limits);
    let img = reader
        .decode()
        .map_err(|e| AppError::validation(format!("Bild kann nicht gelesen werden: {e}")))?;
    let (width, height) = (img.width(), img.height());
    let thumbnail = if width > THUMB_WIDTH {
        let h = ((height as u64 * THUMB_WIDTH as u64) / width as u64).max(1) as u32;
        let small = img.resize_exact(THUMB_WIDTH, h, image::imageops::FilterType::Lanczos3);
        Some(encode_thumb(&small)?)
    } else {
        None
    };
    Ok(ProcessedImage {
        ext,
        mime,
        width,
        height,
        thumbnail,
    })
}

fn encode_thumb(img: &DynamicImage) -> Result<(Vec<u8>, &'static str), AppError> {
    let mut out = Cursor::new(Vec::new());
    if img.color().has_alpha() {
        img.write_to(&mut out, ImageFormat::Png)
            .map_err(AppError::internal)?;
        Ok((out.into_inner(), "png"))
    } else {
        let rgb = DynamicImage::ImageRgb8(img.to_rgb8());
        let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 82);
        enc.encode_image(&rgb).map_err(AppError::internal)?;
        Ok((out.into_inner(), "jpg"))
    }
}

/// Registriert einen Blob in der Datenbank (bzw. aktualisiert `touched_at`).
pub async fn register_blob(state: &AppState, sha: &str, size: u64) -> Result<(), sqlx::Error> {
    let now = util::now();
    sqlx::query(
        "INSERT INTO blobs (sha256, size, created_at, touched_at) VALUES (?, ?, ?, ?) \
         ON CONFLICT(sha256) DO UPDATE SET touched_at = excluded.touched_at",
    )
    .bind(sha)
    .bind(size as i64)
    .bind(&now)
    .bind(&now)
    .execute(&state.db)
    .await?;
    Ok(())
}

/// Prüft, verarbeitet und speichert ein Bild; liefert die neue Medien-Zeile.
pub async fn store_image(state: &AppState, data: Bytes) -> AppResult<MediaRow> {
    if data.len() as u64 > state.config.max_media_bytes {
        return Err(AppError::too_large(format!(
            "Bilder dürfen höchstens {} MB groß sein",
            state.config.max_media_bytes >> 20
        )));
    }
    let d = data.clone();
    let processed = tokio::task::spawn_blocking(move || process_image(&d))
        .await
        .map_err(AppError::internal)??;
    let sha = util::sha256_hex(&data);
    state.store.put_bytes(&sha, data.clone()).await?;
    register_blob(state, &sha, data.len() as u64).await?;
    let (thumb_sha, thumb_ext) = match processed.thumbnail {
        Some((bytes, ext)) => {
            let tsha = util::sha256_hex(&bytes);
            let len = bytes.len() as u64;
            state.store.put_bytes(&tsha, Bytes::from(bytes)).await?;
            register_blob(state, &tsha, len).await?;
            (Some(tsha), Some(ext))
        }
        None => (None, None),
    };
    let id = util::new_id();
    sqlx::query(
        "INSERT INTO media (id, sha256, ext, mime, size, width, height, thumb_sha256, thumb_ext, created_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(&sha)
    .bind(processed.ext)
    .bind(processed.mime)
    .bind(data.len() as i64)
    .bind(processed.width as i64)
    .bind(processed.height as i64)
    .bind(thumb_sha)
    .bind(thumb_ext)
    .bind(util::now())
    .execute(&state.db)
    .await?;
    let row =
        sqlx::query_as::<_, MediaRow>(&format!("SELECT {MEDIA_COLS} FROM media WHERE id = ?"))
            .bind(&id)
            .fetch_one(&state.db)
            .await?;
    Ok(row)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(w: u32, h: u32) -> Vec<u8> {
        let img = DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
            w,
            h,
            image::Rgb([10, 120, 130]),
        ));
        let mut out = Cursor::new(Vec::new());
        img.write_to(&mut out, ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn sniff_and_thumbnail() {
        let big = png(1280, 720);
        let p = process_image(&big).unwrap();
        assert_eq!((p.ext, p.width, p.height), ("png", 1280, 720));
        let (thumb, ext) = p.thumbnail.unwrap();
        assert_eq!(ext, "jpg");
        let t = image::load_from_memory(&thumb).unwrap();
        assert_eq!((t.width(), t.height()), (640, 360));

        let small = process_image(&png(64, 64)).unwrap();
        assert!(small.thumbnail.is_none());

        assert!(process_image(b"<svg xmlns='http://www.w3.org/2000/svg'/>").is_err());
        assert!(sniff_image(b"RIFF\0\0\0\0WEBPVP8 ").is_some());
        // Kaputte PNG-Daten mit gültiger Signatur
        let mut broken = big[..40].to_vec();
        broken.extend_from_slice(&[0; 10]);
        assert!(process_image(&broken).is_err());
    }
}
