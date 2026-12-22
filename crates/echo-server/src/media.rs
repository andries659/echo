//! Profile pictures and banners.
//!
//! Uploads are never stored as sent. Each one is decoded, with limits so a
//! small file can't expand into gigabytes of pixels. It is then rotated
//! upright, cropped to the target size and re-encoded. That throws away EXIF
//! (including GPS location), comments and anything else hidden in the file,
//! and a file that only pretends to be an image fails to decode.
//!
//! The one exception is an animated GIF used as a community emoji, sticker
//! or banner: re-encoding would flatten it, so it is kept as a GIF after the
//! same decode checks, with its metadata blocks stripped (see `keep_gif`).
//!
//! Stored files are named by the SHA-256 of their bytes, so names can't be
//! guessed, identical images are stored once, and a name always means the
//! same bytes (safe to cache forever).

use crate::error::AppError;
use image::{codecs::jpeg::JpegEncoder, codecs::webp::WebPEncoder, DynamicImage, ImageFormat};
use image::{imageops::FilterType, ImageDecoder, ImageReader, Limits};
use sha2::{Digest, Sha256};
use std::io::Cursor;
use std::path::{Path, PathBuf};

/// Largest upload accepted, in bytes.
pub const MAX_UPLOAD: usize = 8 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Avatar,
    Banner,
    /// A community's icon: square like an avatar.
    Icon,
    /// A community emoji: fits in 128 px, keeps its shape and transparency.
    Emoji,
    /// A community sticker: fits in 320 px, keeps its shape and transparency.
    Sticker,
    /// A role's icon: shown small beside names, fits in 128 px, keeps transparency.
    RoleIcon,
}

impl Kind {
    /// Output size in pixels. Banners are 5:2, like the profile card.
    fn size(self) -> (u32, u32) {
        match self {
            Kind::Avatar | Kind::Icon => (256, 256),
            Kind::Banner => (960, 384),
            Kind::Emoji | Kind::RoleIcon => (128, 128),
            Kind::Sticker => (320, 320),
        }
    }
    fn field(self) -> &'static str {
        match self {
            Kind::Avatar => "avatar",
            Kind::Banner => "banner",
            Kind::Icon => "icon",
            Kind::Emoji => "emoji",
            Kind::Sticker => "sticker",
            Kind::RoleIcon => "icon",
        }
    }
}

/// An encoded image ready to store.
pub struct Processed {
    pub bytes: Vec<u8>,
    pub ext: &'static str,
}

/// Most frames a GIF may have. More would only make it slow to draw.
const MAX_GIF_FRAMES: usize = 300;

/// GIF block markers.
const GIF_EXT: u8 = 0x21;
const GIF_IMAGE: u8 = 0x2C;
const GIF_END: u8 = 0x3B;

/// A GIF kept as sent, because browsers animate it and re-encoding would
/// flatten it. Metadata is dropped: comments, XMP/ICC and other extension
/// blocks that aren't frame timing or the loop count. Returns the cleaned
/// bytes and how many frames there are.
fn keep_gif(input: &[u8]) -> Result<(Vec<u8>, usize), String> {
    let bad = || "That GIF is damaged.".to_string();
    if input.len() < 13 || !(input.starts_with(b"GIF87a") || input.starts_with(b"GIF89a")) {
        return Err("That file isn't a real GIF.".into());
    }
    let packed = input[10];
    let table = if packed & 0x80 != 0 { 3 * (1usize << ((packed & 7) + 1)) } else { 0 };
    let mut pos = 13 + table;
    if input.len() < pos {
        return Err(bad());
    }
    let mut out = input[..pos].to_vec();
    let mut frames = 0;
    loop {
        match *input.get(pos).ok_or_else(bad)? {
            GIF_EXT => {
                let start = pos;
                let label = *input.get(pos + 1).ok_or_else(bad)?;
                pos += 2;
                let mut data: Vec<u8> = Vec::new();
                loop {
                    let len = *input.get(pos).ok_or_else(bad)? as usize;
                    pos += 1;
                    if len == 0 {
                        break;
                    }
                    let chunk = input.get(pos..pos + len).ok_or_else(bad)?;
                    data.extend_from_slice(chunk);
                    pos += len;
                }
                // Frame timing, and how often to loop; the rest is metadata.
                if label == 0xF9 || (label == 0xFF && data.starts_with(b"NETSCAPE2.0")) {
                    out.extend_from_slice(&input[start..pos]);
                }
            }
            GIF_IMAGE => {
                let start = pos;
                let desc = input.get(pos + 1..pos + 10).ok_or_else(bad)?;
                let local = if desc[8] & 0x80 != 0 { 3 * (1usize << ((desc[8] & 7) + 1)) } else { 0 };
                pos += 10; // the marker and the image descriptor
                pos += local;
                input.get(pos).ok_or_else(bad)?; // LZW minimum code size
                pos += 1;
                loop {
                    let len = *input.get(pos).ok_or_else(bad)? as usize;
                    pos += 1;
                    if len == 0 {
                        break;
                    }
                    if pos + len > input.len() {
                        return Err(bad());
                    }
                    pos += len;
                }
                frames += 1;
                if frames > MAX_GIF_FRAMES {
                    return Err(format!("A GIF can have up to {MAX_GIF_FRAMES} frames."));
                }
                out.extend_from_slice(&input[start..pos]);
            }
            GIF_END => {
                if frames == 0 {
                    return Err("That GIF has no picture.".into());
                }
                out.push(GIF_END);
                return Ok((out, frames));
            }
            _ => return Err(bad()),
        }
    }
}

fn invalid(kind: Kind, message: &str) -> AppError {
    AppError::Validation {
        field: kind.field(),
        message: message.into(),
    }
}

/// Decode, orient, crop and re-encode. CPU-heavy: call from `spawn_blocking`.
pub fn process(kind: Kind, input: &[u8]) -> Result<Processed, AppError> {
    if input.is_empty() {
        return Err(invalid(kind, "That file is empty."));
    }
    if input.len() > MAX_UPLOAD {
        return Err(invalid(kind, "Images can be up to 8 MB."));
    }
    let reader = ImageReader::new(Cursor::new(input))
        .with_guessed_format()
        .map_err(|_| invalid(kind, "That file couldn't be read."))?;
    let format = reader.format();
    match format {
        Some(ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP | ImageFormat::Gif) => {}
        _ => return Err(invalid(kind, "Use a PNG, JPEG, WebP or GIF image.")),
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(8000);
    limits.max_image_height = Some(8000);
    limits.max_alloc = Some(320 * 1024 * 1024);
    let mut reader = reader;
    reader.limits(limits);
    let mut decoder = reader
        .into_decoder()
        .map_err(|e| decode_error(kind, &e))?;
    let orientation = decoder.orientation().ok();
    let mut img = DynamicImage::from_decoder(decoder).map_err(|e| decode_error(kind, &e))?;
    if let Some(o) = orientation {
        img.apply_orientation(o);
    }
    if img.width() < 16 || img.height() < 16 {
        return Err(invalid(kind, "That image is too small. Use one at least 16×16 pixels."));
    }

    // An animated emoji or sticker stays animated: its frames are kept as
    // they are (only metadata is dropped), because re-encoding would flatten
    // it. A still GIF takes the normal path below and is shrunk like any
    // picture.
    if format == Some(ImageFormat::Gif) && matches!(kind, Kind::Emoji | Kind::Sticker | Kind::Banner) {
        let (gif, frames) = keep_gif(input).map_err(|m| invalid(kind, &m))?;
        if frames > 1 {
            let max = match kind {
                Kind::Emoji => 256,
                Kind::Sticker => 512,
                _ => 960,
            };
            if img.width() > max || img.height() > max {
                return Err(invalid(
                    kind,
                    &format!("Animated pictures can be at most {max}×{max} pixels."),
                ));
            }
            return Ok(Processed { bytes: gif, ext: "gif" });
        }
    }

    let (w, h) = kind.size();
    let img = if matches!(kind, Kind::Emoji | Kind::Sticker | Kind::RoleIcon) {
        // Keep the whole picture; only shrink it to fit.
        img.resize(w, h, FilterType::Lanczos3)
    } else {
        img.resize_to_fill(w, h, FilterType::Lanczos3)
    };
    let mut bytes = Vec::new();
    // Profile pictures and icons keep transparency (lossless WebP); photos
    // without any become JPEG, which is far smaller. Banners are always JPEG.
    let transparent = matches!(kind, Kind::Avatar | Kind::Icon | Kind::Emoji | Kind::Sticker | Kind::RoleIcon)
        && img.color().has_alpha()
        && img.to_rgba8().pixels().any(|p| p.0[3] < 255);
    let ext = if transparent {
        img.to_rgba8()
            .write_with_encoder(WebPEncoder::new_lossless(&mut bytes))
            .map_err(|e| AppError::Internal(anyhow::anyhow!("webp encode: {e}")))?;
        "webp"
    } else {
        img.to_rgb8()
            .write_with_encoder(JpegEncoder::new_with_quality(&mut bytes, 86))
            .map_err(|e| AppError::Internal(anyhow::anyhow!("jpeg encode: {e}")))?;
        "jpg"
    };
    Ok(Processed { bytes, ext })
}

fn decode_error(kind: Kind, e: &image::ImageError) -> AppError {
    match e {
        image::ImageError::Limits(_) => invalid(kind, "That image is too large. Use one up to 8000×8000 pixels."),
        _ => invalid(kind, "That file isn't a valid image."),
    }
}

/// Is `name` a key this store could have produced? Anything else is refused
/// before it gets near the filesystem.
pub fn valid_key(name: &str) -> bool {
    let Some((hash, ext)) = name.split_once('.') else {
        return false;
    };
    hash.len() == 64
        && hash.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        && matches!(ext, "jpg" | "webp" | "gif" | "bin")
}

pub fn content_type(key: &str) -> &'static str {
    if key.ends_with(".webp") {
        "image/webp"
    } else if key.ends_with(".gif") {
        "image/gif"
    } else {
        "image/jpeg"
    }
}

/// Path clients use to fetch a stored file.
pub fn url(key: &str) -> String {
    format!("/media/{key}")
}

#[derive(Debug, Clone)]
pub struct MediaStore {
    dir: PathBuf,
}

impl MediaStore {
    pub fn new(dir: impl Into<PathBuf>) -> std::io::Result<Self> {
        let dir = dir.into();
        std::fs::create_dir_all(&dir)?;
        Ok(Self { dir })
    }

    /// Files are spread over 256 subfolders by the first two hex digits.
    fn path(&self, key: &str) -> PathBuf {
        self.dir.join(&key[..2]).join(key)
    }

    /// Store the bytes and return their key. Writing to a temporary file and
    /// renaming means a reader never sees half a file.
    pub async fn put(&self, p: &Processed) -> std::io::Result<String> {
        let key = format!("{}.{}", hex(&Sha256::digest(&p.bytes)), p.ext);
        let path = self.path(&key);
        if tokio::fs::try_exists(&path).await? {
            return Ok(key);
        }
        let parent = path.parent().expect("sharded path has a parent");
        tokio::fs::create_dir_all(parent).await?;
        let tmp = parent.join(format!(".{key}.{}.tmp", std::process::id()));
        tokio::fs::write(&tmp, &p.bytes).await?;
        tokio::fs::rename(&tmp, &path).await?;
        Ok(key)
    }

    /// The stored bytes, or `None` if there's no such file.
    pub async fn get(&self, key: &str) -> std::io::Result<Option<Vec<u8>>> {
        if !valid_key(key) {
            return Ok(None);
        }
        match tokio::fs::read(self.path(key)).await {
            Ok(b) => Ok(Some(b)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Delete a file. Callers check first that no user still points at it.
    pub async fn remove(&self, key: &str) {
        if !valid_key(key) {
            return;
        }
        if let Err(e) = tokio::fs::remove_file(self.path(key)).await {
            if e.kind() != std::io::ErrorKind::NotFound {
                tracing::warn!(error = %e, key, "couldn't delete unused media file");
            }
        }
    }

    /// Keys of files last written more than `age` ago (for clean-up).
    pub async fn keys_older_than(&self, age: std::time::Duration) -> std::io::Result<Vec<String>> {
        let mut out = Vec::new();
        let Ok(mut shards) = tokio::fs::read_dir(&self.dir).await else {
            return Ok(out);
        };
        while let Some(shard) = shards.next_entry().await? {
            if !shard.file_type().await?.is_dir() {
                continue;
            }
            let mut files = tokio::fs::read_dir(shard.path()).await?;
            while let Some(f) = files.next_entry().await? {
                let name = f.file_name().to_string_lossy().into_owned();
                let old = f
                    .metadata()
                    .await?
                    .modified()
                    .ok()
                    .and_then(|m| m.elapsed().ok())
                    .is_some_and(|e| e > age);
                if old && valid_key(&name) {
                    out.push(name);
                }
            }
        }
        Ok(out)
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage, Rgba, RgbaImage};

    fn png(img: DynamicImage) -> Vec<u8> {
        let mut out = Vec::new();
        img.write_to(&mut Cursor::new(&mut out), ImageFormat::Png).unwrap();
        out
    }

    #[test]
    fn crops_and_reencodes() {
        let photo = png(RgbImage::from_pixel(1000, 300, Rgb([200, 30, 30])).into());
        let a = process(Kind::Avatar, &photo).unwrap();
        assert_eq!(a.ext, "jpg");
        let back = image::load_from_memory(&a.bytes).unwrap();
        assert_eq!((back.width(), back.height()), (256, 256));

        let b = process(Kind::Banner, &photo).unwrap();
        let back = image::load_from_memory(&b.bytes).unwrap();
        assert_eq!((back.width(), back.height()), (960, 384));
    }

    #[test]
    fn keeps_transparency_for_avatars() {
        let mut img = RgbaImage::from_pixel(64, 64, Rgba([0, 0, 255, 255]));
        img.put_pixel(0, 0, Rgba([0, 0, 0, 0]));
        assert_eq!(process(Kind::Avatar, &png(img.into())).unwrap().ext, "webp");
    }

    #[test]
    fn rejects_non_images_and_tiny_ones() {
        assert!(process(Kind::Avatar, b"<svg xmlns='http://www.w3.org/2000/svg'/>").is_err());
        assert!(process(Kind::Avatar, b"GIF89a not really").is_err());
        assert!(process(Kind::Avatar, &[]).is_err());
        let tiny = png(RgbImage::new(8, 8).into());
        assert!(process(Kind::Avatar, &tiny).is_err());
    }

    /// A minimal structurally valid GIF: `frames` pictures, a comment and a
    /// NETSCAPE loop block. Its pixel data isn't meant to decode.
    fn toy_gif(frames: usize) -> Vec<u8> {
        let mut g = Vec::new();
        g.extend_from_slice(b"GIF89a");
        g.extend_from_slice(&[16, 0, 16, 0, 0, 0, 0]);
        g.extend_from_slice(&[0x21, 0xFF, 0x0B]);
        g.extend_from_slice(b"NETSCAPE2.0");
        g.extend_from_slice(&[0x03, 0x01, 0x00, 0x00, 0x00]);
        g.extend_from_slice(&[0x21, 0xFE, 0x05]);
        g.extend_from_slice(b"hello");
        g.push(0);
        for _ in 0..frames {
            g.extend_from_slice(&[0x21, 0xF9, 0x04, 0x00, 0x0A, 0x00, 0x00, 0x00]);
            g.extend_from_slice(&[0x2C, 0, 0, 0, 0, 16, 0, 16, 0, 0]);
            g.extend_from_slice(&[0x02, 0x02, 0x44, 0x01, 0x00]);
        }
        g.push(0x3B);
        g
    }

    #[test]
    fn gif_metadata_is_dropped_but_animation_kept() {
        let (out, frames) = keep_gif(&toy_gif(2)).unwrap();
        assert_eq!(frames, 2);
        assert!(!out.windows(5).any(|w| w == b"hello"), "comments are dropped");
        assert!(out.windows(11).any(|w| w == b"NETSCAPE2.0"), "looping is kept");
        assert_eq!(out.iter().filter(|b| **b == 0xF9).count(), 2, "frame timing is kept");
        assert!(out.ends_with(&[0x3B]));
    }

    #[test]
    fn animated_gifs_survive_for_emoji_and_stickers() {
        use image::codecs::gif::GifEncoder;
        use image::{Delay, Frame};
        let encode = |side: u32, frames: usize| {
            let mut gif = Vec::new();
            {
                let mut enc = GifEncoder::new(&mut gif);
                for i in 0..frames {
                    let c = if i % 2 == 0 { [255, 0, 0, 255] } else { [0, 0, 255, 255] };
                    let frame = Frame::from_parts(
                        RgbaImage::from_pixel(side, side, Rgba(c)),
                        0,
                        0,
                        Delay::from_numer_denom_ms(100, 1),
                    );
                    enc.encode_frame(frame).unwrap();
                }
            }
            gif
        };

        let animated = encode(32, 2);
        assert_eq!(process(Kind::Emoji, &animated).unwrap().ext, "gif");
        assert_eq!(process(Kind::Sticker, &animated).unwrap().ext, "gif");
        // A GIF that isn't an emoji or sticker is still shrunk to a still picture.
        assert_ne!(process(Kind::Avatar, &animated).unwrap().ext, "gif");
        // So is a GIF with a single frame.
        assert_ne!(process(Kind::Emoji, &encode(32, 1)).unwrap().ext, "gif");
        // Animated emoji are small; a big one is refused rather than stored huge.
        assert!(process(Kind::Emoji, &encode(300, 2)).is_err());
    }

    #[test]
    fn keys_are_strict() {
        let k = format!("{}.jpg", "a".repeat(64));
        assert!(valid_key(&k));
        assert!(valid_key(&format!("{}.gif", "a".repeat(64))));
        assert!(!valid_key("../../etc/passwd"));
        assert!(!valid_key(&format!("{}.png", "a".repeat(64))));
        assert!(!valid_key(&format!("{}.jpg", "A".repeat(64))));
        assert!(!valid_key(&format!("{}/x.jpg", "a".repeat(62))));
    }
}
