use axum::http::StatusCode;
use serde::Serialize;
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use uuid::Uuid;

use crate::error::AppError;

pub const MAX_IMAGE_BYTES: usize = 2 * 1024 * 1024;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageMeta {
    pub sha256: String,
    pub mime_type: String,
}

pub async fn validate_and_store_image(
    pool: &PgPool,
    component_id: Uuid,
    bytes: &[u8],
) -> Result<ImageMeta, AppError> {
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err(AppError::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "IMAGE_TOO_LARGE",
            "Image must be 2 MB or smaller",
        ));
    }
    let mime_type = sniff_and_validate(bytes).ok_or_else(|| {
        AppError::new(
            StatusCode::BAD_REQUEST,
            "INVALID_IMAGE",
            "Upload a complete PNG, JPEG, or WebP image",
        )
    })?;
    let sha256 = hex::encode(Sha256::digest(bytes));
    let inserted: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO component_images (component_id, mime_type, bytes, sha256) \
         SELECT id, $2, $3, $4 FROM components WHERE id = $1 \
         ON CONFLICT (component_id) DO UPDATE SET mime_type = EXCLUDED.mime_type, \
             bytes = EXCLUDED.bytes, sha256 = EXCLUDED.sha256, updated_at = now() \
         RETURNING component_id",
    )
    .bind(component_id)
    .bind(mime_type)
    .bind(bytes)
    .bind(&sha256)
    .fetch_optional(pool)
    .await
    .map_err(|_| AppError::internal("Image could not be stored"))?;
    if inserted.is_none() {
        return Err(AppError::new(
            StatusCode::NOT_FOUND,
            "NOT_FOUND",
            "Component not found",
        ));
    }
    Ok(ImageMeta {
        sha256,
        mime_type: mime_type.to_owned(),
    })
}

fn sniff_and_validate(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") && valid_png(bytes).unwrap_or(false) {
        Some("image/png")
    } else if bytes.starts_with(&[0xff, 0xd8]) && valid_jpeg(bytes).unwrap_or(false) {
        Some("image/jpeg")
    } else if bytes.starts_with(b"RIFF")
        && bytes.get(8..12) == Some(&b"WEBP"[..])
        && valid_webp(bytes).unwrap_or(false)
    {
        Some("image/webp")
    } else {
        None
    }
}

fn valid_png(bytes: &[u8]) -> Option<bool> {
    if bytes.len() < 8 + 12 + 13 {
        return Some(false);
    }
    let mut cursor = 8usize;
    let mut chunk_index = 0usize;
    let mut saw_ihdr = false;
    let mut saw_idat = false;
    let mut idat_closed = false;
    let mut saw_plte = false;
    while cursor < bytes.len() {
        let Some(length_bytes) = bytes.get(cursor..cursor + 4) else {
            return Some(false);
        };
        let length = u32::from_be_bytes(length_bytes.try_into().ok()?) as usize;
        let Some(end) = cursor.checked_add(12)?.checked_add(length) else {
            return Some(false);
        };
        if end > bytes.len() {
            return Some(false);
        }
        let kind = bytes.get(cursor + 4..cursor + 8)?;
        let data = bytes.get(cursor + 8..cursor + 8 + length)?;
        let expected_crc =
            u32::from_be_bytes(bytes.get(cursor + 8 + length..end)?.try_into().ok()?);
        if png_crc32(&bytes[cursor + 4..cursor + 8 + length]) != expected_crc {
            return Some(false);
        }
        if !kind.iter().all(u8::is_ascii_alphabetic) {
            return Some(false);
        }
        match kind {
            b"IHDR" => {
                if chunk_index != 0 || saw_ihdr || length != 13 {
                    return Some(false);
                }
                let width = u32::from_be_bytes(data[0..4].try_into().ok()?);
                let height = u32::from_be_bytes(data[4..8].try_into().ok()?);
                let depth = data[8];
                let color = data[9];
                let depth_valid = match color {
                    0 => matches!(depth, 1 | 2 | 4 | 8 | 16),
                    2 => matches!(depth, 8 | 16),
                    3 => matches!(depth, 1 | 2 | 4 | 8),
                    4 | 6 => matches!(depth, 8 | 16),
                    _ => false,
                };
                if width == 0
                    || height == 0
                    || width > 16_384
                    || height > 16_384
                    || (width as u64) * (height as u64) > 100_000_000
                    || !depth_valid
                    || data[10] != 0
                    || data[11] != 0
                    || data[12] > 1
                {
                    return Some(false);
                }
                saw_ihdr = true;
            }
            b"PLTE" => {
                if !saw_ihdr
                    || saw_idat
                    || saw_plte
                    || length == 0
                    || length > 768
                    || length % 3 != 0
                {
                    return Some(false);
                }
                saw_plte = true;
            }
            b"IDAT" => {
                if !saw_ihdr || idat_closed {
                    return Some(false);
                }
                saw_idat = true;
            }
            b"IEND" => {
                if !saw_ihdr || !saw_idat || length != 0 || end != bytes.len() {
                    return Some(false);
                }
                return Some(true);
            }
            _ => {
                if kind[0].is_ascii_uppercase() {
                    return Some(false);
                }
                if saw_idat {
                    idat_closed = true;
                }
            }
        }
        if saw_idat && kind != b"IDAT" {
            idat_closed = true;
        }
        cursor = end;
        chunk_index += 1;
    }
    Some(false)
}

fn png_crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn valid_jpeg(bytes: &[u8]) -> Option<bool> {
    let mut cursor = 2usize;
    let mut saw_frame = false;
    let mut saw_scan = false;
    while cursor < bytes.len() {
        if bytes[cursor] != 0xff {
            return Some(false);
        }
        while cursor < bytes.len() && bytes[cursor] == 0xff {
            cursor += 1;
        }
        let Some(&marker) = bytes.get(cursor) else {
            return Some(false);
        };
        cursor += 1;
        if marker == 0xd9 {
            return Some(saw_frame && saw_scan && cursor == bytes.len());
        }
        if marker == 0xd8 || marker == 0x00 || (0xd0..=0xd7).contains(&marker) {
            return Some(false);
        }
        if marker == 0x01 {
            continue;
        }
        let Some(length_bytes) = bytes.get(cursor..cursor + 2) else {
            return Some(false);
        };
        let segment_length = u16::from_be_bytes(length_bytes.try_into().ok()?) as usize;
        if segment_length < 2 || cursor.checked_add(segment_length)? > bytes.len() {
            return Some(false);
        }
        let segment = &bytes[cursor + 2..cursor + segment_length];
        if is_jpeg_frame_marker(marker) {
            if segment.len() < 6 {
                return Some(false);
            }
            let height = u16::from_be_bytes([segment[1], segment[2]]);
            let width = u16::from_be_bytes([segment[3], segment[4]]);
            if width == 0 || height == 0 || segment[5] == 0 {
                return Some(false);
            }
            saw_frame = true;
        }
        cursor += segment_length;
        if marker == 0xda {
            if !saw_frame || segment.len() < 4 {
                return Some(false);
            }
            saw_scan = true;
            loop {
                let Some(&byte) = bytes.get(cursor) else {
                    return Some(false);
                };
                if byte != 0xff {
                    cursor += 1;
                    continue;
                }
                let marker_start = cursor;
                cursor += 1;
                while bytes.get(cursor) == Some(&0xff) {
                    cursor += 1;
                }
                let Some(&scan_marker) = bytes.get(cursor) else {
                    return Some(false);
                };
                cursor += 1;
                if scan_marker == 0x00 || (0xd0..=0xd7).contains(&scan_marker) {
                    continue;
                }
                if scan_marker == 0xd9 {
                    return Some(cursor == bytes.len());
                }
                cursor = marker_start;
                break;
            }
        }
    }
    Some(false)
}

fn is_jpeg_frame_marker(marker: u8) -> bool {
    matches!(marker, 0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf)
}

fn valid_webp(bytes: &[u8]) -> Option<bool> {
    if bytes.len() < 20 {
        return Some(false);
    }
    let riff_size = u32::from_le_bytes(bytes[4..8].try_into().ok()?) as usize;
    if riff_size.checked_add(8)? != bytes.len() {
        return Some(false);
    }
    let mut cursor = 12usize;
    let mut saw_image = false;
    while cursor < bytes.len() {
        let header_end = cursor.checked_add(8)?;
        if header_end > bytes.len() {
            return Some(false);
        }
        let kind = &bytes[cursor..cursor + 4];
        let length = u32::from_le_bytes(bytes[cursor + 4..header_end].try_into().ok()?) as usize;
        let data_start = header_end;
        let data_end = data_start.checked_add(length)?;
        let chunk_end = data_end.checked_add(length % 2)?;
        if chunk_end > bytes.len() {
            return Some(false);
        }
        let data = &bytes[data_start..data_end];
        if kind == b"VP8 " {
            if data.len() < 10 || data.get(3..6) != Some(&[0x9d, 0x01, 0x2a]) {
                return Some(false);
            }
            let width = u16::from_le_bytes([data[6], data[7]]) & 0x3fff;
            let height = u16::from_le_bytes([data[8], data[9]]) & 0x3fff;
            if width == 0 || height == 0 {
                return Some(false);
            }
            saw_image = true;
        } else if kind == b"VP8L" {
            if data.len() < 5 || data[0] != 0x2f {
                return Some(false);
            }
            let width = 1 + u16::from(data[1]) + (u16::from(data[2] & 0x3f) << 8);
            let height = 1
                + u16::from(data[2] >> 6)
                + (u16::from(data[3]) << 2)
                + (u16::from(data[4] & 0x0f) << 10);
            if width > 16_384 || height > 16_384 {
                return Some(false);
            }
            saw_image = true;
        } else if kind == b"VP8X" && data.len() != 10 {
            return Some(false);
        }
        cursor = chunk_end;
    }
    Some(cursor == bytes.len() && saw_image)
}
