//! Files attached to messages.
//!
//! Pictures are decoded, checked and re-encoded, so a file that only claims to
//! be an image fails, and location data (EXIF) is dropped. Animated GIFs and
//! animated WebPs are kept as they are (re-encoding would flatten them), after
//! being checked to decode. Everything else is kept byte for byte but is only
//! ever handed back as a download (`application/octet-stream`, never opened by
//! the app or the webview), so a web page, script or SVG can't run from here.
//!
//! The kind of file is decided from its contents, never from its name or the
//! type the sender claimed.

use crate::error::AppError;
use crate::media::Processed;
use image::{codecs::jpeg::JpegEncoder, codecs::png::PngEncoder, codecs::webp::WebPEncoder};
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits};
use std::io::Cursor;

pub const OCTET: &str = "application/octet-stream";

/// A file ready to store.
pub struct Prepared {
    pub file: Processed,
    pub content_type: &'static str,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

fn bad(message: &str) -> AppError {
    AppError::Validation {
        field: "file",
        message: message.into(),
    }
}

/// Decode and re-encode pictures; keep other files as they are.
/// CPU-heavy: call from `spawn_blocking`.
pub fn prepare(input: &[u8]) -> Result<Prepared, AppError> {
    if input.is_empty() {
        return Err(bad("That file is empty."));
    }
    let Some(format) = sniff(input) else {
        return Ok(Prepared {
            file: Processed {
                bytes: input.to_vec(),
                ext: "bin",
            },
            content_type: OCTET,
            width: None,
            height: None,
        });
    };

    let mut limits = Limits::default();
    limits.max_image_width = Some(8000);
    limits.max_image_height = Some(8000);
    limits.max_alloc = Some(320 * 1024 * 1024);
    let mut reader = ImageReader::with_format(Cursor::new(input), format);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(decode_error)?;
    let orientation = decoder.orientation().ok();
    let (w0, h0) = decoder.dimensions();
    let mut img = DynamicImage::from_decoder(decoder).map_err(decode_error)?;

    // Animations stay as sent (they decoded, so they're real pictures).
    if format == ImageFormat::Gif || (format == ImageFormat::WebP && webp_animated(input)) {
        let ct = if format == ImageFormat::Gif { "image/gif" } else { "image/webp" };
        return Ok(Prepared {
            file: Processed {
                bytes: input.to_vec(),
                ext: "bin",
            },
            content_type: ct,
            width: Some(w0),
            height: Some(h0),
        });
    }

    if let Some(o) = orientation {
        img.apply_orientation(o);
    }
    let (w, h) = (img.width(), img.height());
    let transparent = img.color().has_alpha() && img.to_rgba8().pixels().any(|p| p.0[3] < 255);
    let mut bytes = Vec::new();
    let content_type = if format == ImageFormat::Png {
        // Screenshots and graphics stay lossless.
        if transparent {
            img.to_rgba8().write_with_encoder(PngEncoder::new(&mut bytes)).map_err(encode_error)?;
        } else {
            img.to_rgb8().write_with_encoder(PngEncoder::new(&mut bytes)).map_err(encode_error)?;
        }
        "image/png"
    } else if transparent {
        img.to_rgba8().write_with_encoder(WebPEncoder::new_lossless(&mut bytes)).map_err(encode_error)?;
        "image/webp"
    } else {
        img.to_rgb8()
            .write_with_encoder(JpegEncoder::new_with_quality(&mut bytes, 90))
            .map_err(encode_error)?;
        "image/jpeg"
    };
    Ok(Prepared {
        file: Processed { bytes, ext: "bin" },
        content_type,
        width: Some(w),
        height: Some(h),
    })
}

/// Picture type from the file's first bytes, or `None` for anything else.
fn sniff(b: &[u8]) -> Option<ImageFormat> {
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(ImageFormat::Png)
    } else if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(ImageFormat::Jpeg)
    } else if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        Some(ImageFormat::Gif)
    } else if b.len() > 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        Some(ImageFormat::WebP)
    } else {
        None
    }
}

/// Does this WebP carry an animation? (VP8X header, animation flag.)
fn webp_animated(b: &[u8]) -> bool {
    b.len() > 21 && &b[12..16] == b"VP8X" && b[20] & 0x02 != 0
}

fn decode_error(e: image::ImageError) -> AppError {
    match e {
        image::ImageError::Limits(_) => bad("That picture is too large. Use one up to 8000×8000 pixels."),
        _ => bad("That file looks like a picture but couldn't be read as one."),
    }
}

fn encode_error(e: image::ImageError) -> AppError {
    AppError::Internal(anyhow::anyhow!("encoding attachment: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage, Rgba, RgbaImage};

    fn encode(img: DynamicImage, f: ImageFormat) -> Vec<u8> {
        let mut out = Vec::new();
        img.write_to(&mut Cursor::new(&mut out), f).unwrap();
        out
    }

    #[test]
    fn photos_are_reencoded_with_their_size() {
        let jpg = encode(RgbImage::from_pixel(300, 200, Rgb([10, 200, 30])).into(), ImageFormat::Jpeg);
        let p = prepare(&jpg).unwrap();
        assert_eq!((p.content_type, p.width, p.height), ("image/jpeg", Some(300), Some(200)));
        // Screenshots stay PNG; transparency survives.
        let png = encode(RgbaImage::from_pixel(40, 40, Rgba([1, 2, 3, 0])).into(), ImageFormat::Png);
        assert_eq!(prepare(&png).unwrap().content_type, "image/png");
    }

    #[test]
    fn other_files_are_kept_and_never_inline() {
        for body in [&b"<html><script>alert(1)</script>"[..], b"<svg xmlns='http://www.w3.org/2000/svg'/>", b"MZ\x90\x00", b"plain text"] {
            let p = prepare(body).unwrap();
            assert_eq!((p.content_type, p.file.bytes.as_slice()), (OCTET, body));
        }
    }

    #[test]
    fn fake_pictures_are_refused() {
        assert!(prepare(b"\x89PNG\r\n\x1a\nnot a png").is_err());
        assert!(prepare(b"GIF89a garbage").is_err());
        assert!(prepare(&[0xFF, 0xD8, 0xFF, 0x00]).is_err());
        assert!(prepare(&[]).is_err());
    }

    #[test]
    fn gifs_keep_their_bytes() {
        let gif = encode(RgbaImage::from_pixel(20, 20, Rgba([5, 5, 5, 255])).into(), ImageFormat::Gif);
        let p = prepare(&gif).unwrap();
        assert_eq!((p.content_type, p.file.bytes), ("image/gif", gif));
    }
}
