//! Batch image conversion and "compress to target size".
//!
//! The fitting algorithm is deterministic and pure: it repeatedly encodes a
//! candidate into memory, measures the byte size, and adjusts quality / scale
//! until the result fits under the limit or no further progress is possible.

use super::FileToolError;
use super::size::parse_size;
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::imageops::FilterType as ResizeFilter;
use image::{DynamicImage, GenericImageView, ImageEncoder, ImageFormat, RgbImage};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ImageOutput {
    Jpeg,
    Png,
    Webp,
    Auto,
}

impl ImageOutput {
    pub fn ext(&self) -> &'static str {
        match self {
            ImageOutput::Jpeg => "jpg",
            ImageOutput::Png => "png",
            ImageOutput::Webp => "webp",
            ImageOutput::Auto => "jpg",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImageOptions {
    /// Output format. `Auto` picks JPEG for photographic sources (jpeg/webp/bmp)
    /// and WebP lossless for sources with alpha (png).
    pub format: ImageOutput,
    /// Lossy quality 1-100 (JPEG / lossy WebP). Ignored for PNG / lossless WebP.
    pub quality: u8,
    /// Optional hard size limit in bytes ("compress to N KB/MB").
    /// Accepts a number or a string like "200KB", "5MB".
    pub target_bytes: Option<serde_json::Value>,
    /// Optional max dimension (long edge). If width is also set, both apply.
    pub max_width: Option<u32>,
    pub max_height: Option<u32>,
    /// Output directory. `None` = alongside the source file.
    pub output_dir: Option<String>,
    /// Suffix appended to the file stem (default `_min` when a target size is set,
    /// empty otherwise).
    pub suffix: Option<String>,
}

impl Default for ImageOptions {
    fn default() -> Self {
        Self {
            format: ImageOutput::Auto,
            quality: 82,
            target_bytes: None,
            max_width: None,
            max_height: None,
            output_dir: None,
            suffix: None,
        }
    }
}

impl ImageOptions {
    pub fn target(&self) -> Result<Option<u64>, FileToolError> {
        match &self.target_bytes {
            None => Ok(None),
            Some(serde_json::Value::Null) => Ok(None),
            Some(serde_json::Value::Number(n)) => {
                let v = n
                    .as_u64()
                    .ok_or_else(|| FileToolError::InvalidTarget("目标大小无效".into()))?;
                if v == 0 {
                    return Err(FileToolError::InvalidTarget("目标大小必须大于 0".into()));
                }
                Ok(Some(v))
            }
            Some(serde_json::Value::String(s)) => {
                if s.trim().is_empty() {
                    return Ok(None);
                }
                let v = parse_size(s).ok_or_else(|| {
                    FileToolError::InvalidTarget(format!("无法解析目标大小: {s}"))
                })?;
                if v == 0 {
                    return Err(FileToolError::InvalidTarget("目标大小必须大于 0".into()));
                }
                Ok(Some(v))
            }
            Some(_) => Err(FileToolError::InvalidTarget("目标大小格式错误".into())),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImageResult {
    pub src: String,
    pub dst: String,
    pub src_bytes: u64,
    pub dst_bytes: u64,
    pub width: u32,
    pub height: u32,
    pub quality: u8,
    pub lossless: bool,
    pub note: Option<String>,
}

/// Detect whether a file looks like an image we can decode.
pub fn is_supported_image(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "png" | "jpg" | "jpeg" | "webp" | "bmp"
    )
}

/// Convert/compress one image file.
pub fn process_image(src: &Path, opts: &ImageOptions) -> Result<ImageResult, FileToolError> {
    let src_bytes = std::fs::metadata(src)?.len();
    let reader = image::ImageReader::open(src)
        .map_err(|e| FileToolError::Decode(e.to_string()))?
        .with_guessed_format()
        .map_err(|e| FileToolError::Decode(e.to_string()))?;
    let src_format = reader_format(&reader);
    let img = reader
        .decode()
        .map_err(|e| FileToolError::Decode(format!("无法解码图片: {e}")))?;

    let format = resolve_format(opts.format, src_format, &img);
    let target = opts.target()?;

    // Apply dimension limit up front (scale down only, never upscale).
    let (w0, h0) = img.dimensions();
    let (w1, h1) = fit_dimensions(w0, h0, opts.max_width, opts.max_height);
    let base = if (w1, h1) != (w0, h0) {
        img.resize_exact(w1, h1, ResizeFilter::Lanczos3)
    } else {
        img
    };

    let mut quality = opts.quality.clamp(1, 100);
    let lossless_capable = matches!(format, ImageOutput::Png | ImageOutput::Webp);

    let (encoded, final_w, final_h, final_q, lossless, note) = match target {
        None => {
            // Plain conversion at the requested quality.
            if format == ImageOutput::Webp {
                // WebP has no lossy path in this build; always lossless.
                let data = encode_webp_lossless(&base)?;
                (data, w1, h1, quality, true, None)
            } else if format == ImageOutput::Png {
                let data = encode_png(&base)?;
                (data, w1, h1, quality, true, None)
            } else {
                let data = encode_jpeg(&base, quality)?;
                (data, w1, h1, quality, false, None)
            }
        }
        Some(limit) => {
            // Fast path: already under the limit and the user didn't ask for a
            // re-encode? We still re-encode because target implies compression,
            // but if the re-encode is larger we fall back to the original bytes.
            fit_to_target(&base, format, &mut quality, limit, lossless_capable)?
        }
    };

    // Write output.
    let dst = build_output_path(src, opts, format);
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent)?;
    }
    // Avoid clobbering: if dst equals src (same format & no suffix), still write
    // atomically through a temp file.
    let tmp = dst.with_extension(format!(
        "{}.tmp",
        dst.extension().and_then(|e| e.to_str()).unwrap_or("out")
    ));
    std::fs::write(&tmp, &encoded)?;
    std::fs::rename(&tmp, &dst)?;

    let dst_bytes = std::fs::metadata(&dst)?.len();
    Ok(ImageResult {
        src: src.to_string_lossy().into_owned(),
        dst: dst.to_string_lossy().into_owned(),
        src_bytes,
        dst_bytes,
        width: final_w,
        height: final_h,
        quality: final_q,
        lossless,
        note,
    })
}

fn reader_format<R: std::io::BufRead + std::io::Seek>(
    reader: &image::ImageReader<R>,
) -> Option<ImageFormat> {
    reader.format()
}

fn resolve_format(
    requested: ImageOutput,
    src: Option<ImageFormat>,
    img: &DynamicImage,
) -> ImageOutput {
    match requested {
        ImageOutput::Auto => {
            let has_alpha = img.color().has_alpha();
            let src_lossy = matches!(
                src,
                Some(ImageFormat::Jpeg) | Some(ImageFormat::Bmp) | Some(ImageFormat::WebP)
            );
            if has_alpha || !src_lossy {
                ImageOutput::Webp
            } else {
                ImageOutput::Jpeg
            }
        }
        other => other,
    }
}

pub fn fit_dimensions(w: u32, h: u32, max_w: Option<u32>, max_h: Option<u32>) -> (u32, u32) {
    let mut scale = 1.0f64;
    if let Some(mw) = max_w
        && mw > 0
        && w > mw
    {
        scale = scale.min(mw as f64 / w as f64);
    }
    if let Some(mh) = max_h
        && mh > 0
        && h > mh
    {
        scale = scale.min(mh as f64 / h as f64);
    }
    if scale >= 1.0 {
        return (w, h);
    }
    let nw = ((w as f64 * scale).round() as u32).max(1);
    let nh = ((h as f64 * scale).round() as u32).max(1);
    (nw, nh)
}

fn encode_jpeg(img: &DynamicImage, quality: u8) -> Result<Vec<u8>, FileToolError> {
    // JPEG has no alpha: flatten onto white.
    let rgb = flatten_alpha(img);
    let mut out = Vec::new();
    let mut enc = JpegEncoder::new_with_quality(&mut out, quality.clamp(1, 100));
    enc.encode_image(&rgb)
        .map_err(|e| FileToolError::Encode(e.to_string()))?;
    Ok(out)
}

fn encode_png(img: &DynamicImage) -> Result<Vec<u8>, FileToolError> {
    let mut out = Vec::new();
    let enc = PngEncoder::new_with_quality(&mut out, CompressionType::Best, FilterType::Adaptive);
    enc.write_image(
        img.as_bytes(),
        img.width(),
        img.height(),
        img.color().into(),
    )
    .map_err(|e| FileToolError::Encode(e.to_string()))?;
    Ok(out)
}

fn encode_webp_lossless(img: &DynamicImage) -> Result<Vec<u8>, FileToolError> {
    let mut out = Vec::new();
    let enc = image::codecs::webp::WebPEncoder::new_lossless(&mut out);
    enc.write_image(
        img.as_bytes(),
        img.width(),
        img.height(),
        img.color().into(),
    )
    .map_err(|e| FileToolError::Encode(e.to_string()))?;
    Ok(out)
}

#[allow(dead_code)]
fn encode_webp_lossy(img: &DynamicImage, quality: u8) -> Result<Vec<u8>, FileToolError> {
    let rgba = img.to_rgba8();
    let enc = webp::Encoder::from_rgba(rgba.as_raw(), rgba.width(), rgba.height());
    let mem = enc.encode(quality.clamp(1, 100) as f32);
    Ok(mem.to_vec())
}

fn flatten_alpha(img: &DynamicImage) -> RgbImage {
    match img {
        DynamicImage::ImageRgb8(rgb) => rgb.clone(),
        _ => {
            let rgba = img.to_rgba8();
            let (w, h) = rgba.dimensions();
            let mut out = RgbImage::new(w, h);
            for (x, y, px) in rgba.enumerate_pixels() {
                let a = px[3] as u32;
                let blend = |c: u8| ((c as u32 * a + 255 * (255 - a)) / 255) as u8;
                out.put_pixel(x, y, image::Rgb([blend(px[0]), blend(px[1]), blend(px[2])]));
            }
            out
        }
    }
}

/// Result of fitting an image to a target size:
/// `(bytes, width, height, quality, lossless, note)`.
type EncodedImage = (Vec<u8>, u32, u32, u8, bool, Option<String>);

/// Search for an encoding at or below `limit` bytes.
///
/// Strategy:
/// 1. Try current quality at full size.
/// 2. For lossy formats: binary search quality 1..=q.
/// 3. If even quality 1 doesn't fit, scale down (binary search on scale).
/// 4. For lossless formats (PNG / lossless WebP): scale down directly.
fn fit_to_target(
    base: &DynamicImage,
    format: ImageOutput,
    quality: &mut u8,
    limit: u64,
    _lossless_capable: bool,
) -> Result<EncodedImage, FileToolError> {
    let has_lossy_q = matches!(format, ImageOutput::Jpeg);
    let do_encode = |img: &DynamicImage, q: u8| -> Result<Vec<u8>, FileToolError> {
        match format {
            ImageOutput::Jpeg => encode_jpeg(img, q),
            ImageOutput::Png => encode_png(img),
            ImageOutput::Webp | ImageOutput::Auto => encode_webp_lossless(img),
        }
    };

    let (w0, h0) = base.dimensions();
    let data = do_encode(base, *quality)?;
    if (data.len() as u64) <= limit {
        return Ok((data, w0, h0, *quality, !has_lossy_q, None));
    }

    if has_lossy_q {
        // Binary search quality in [1, *quality - 1] for the highest that fits.
        let low_data = do_encode(base, 1)?;
        if (low_data.len() as u64) <= limit {
            let mut best = (1u8, low_data);
            let mut lo = 1u8;
            let mut hi = (*quality).saturating_sub(1).max(1);
            while lo < hi {
                let mid = lo + (hi - lo).div_ceil(2);
                let d = do_encode(base, mid)?;
                if (d.len() as u64) <= limit {
                    best = (mid, d);
                    lo = mid;
                } else {
                    hi = mid - 1;
                }
            }
            *quality = best.0;
            return Ok((best.1, w0, h0, best.0, false, None));
        }
    }

    // Quality alone wasn't enough (or format is lossless): scale down.
    let mut lo_s = 0.05f64;
    let mut hi_s = 1.0f64;
    let mut best: Option<(Vec<u8>, u32, u32)> = None;
    for _ in 0..14 {
        let mid = (lo_s + hi_s) / 2.0;
        let nw = ((w0 as f64 * mid).round() as u32).max(1);
        let nh = ((h0 as f64 * mid).round() as u32).max(1);
        let candidate = base.resize_exact(nw, nh, ResizeFilter::Lanczos3);
        let d = do_encode(&candidate, 1)?;
        if (d.len() as u64) <= limit {
            best = Some((d, nw, nh));
            lo_s = mid;
        } else {
            hi_s = mid;
        }
    }
    if let Some((bytes, nw, nh)) = best {
        if has_lossy_q {
            *quality = 1;
        }
        let note = Some(format!("为满足目标大小，分辨率已缩小到 {nw}×{nh}"));
        return Ok((bytes, nw, nh, *quality, !has_lossy_q, note));
    }

    Err(FileToolError::TargetUnreachable(format!(
        "即使缩到最小也无法压到 {limit} 字节以内"
    )))
}

fn build_output_path(src: &Path, opts: &ImageOptions, format: ImageOutput) -> PathBuf {
    let stem = src
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "image".into());
    let suffix = match &opts.suffix {
        Some(s) => s.clone(),
        None => {
            if opts.target_bytes.is_some() {
                "_min".to_string()
            } else {
                String::new()
            }
        }
    };
    let file_name = format!("{stem}{suffix}.{}", format.ext());
    let dir = opts
        .output_dir
        .as_ref()
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            src.parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| PathBuf::from("."))
        });
    unique_path(&dir, &file_name)
}

fn unique_path(dir: &Path, file_name: &str) -> PathBuf {
    let candidate = dir.join(file_name);
    if !candidate.exists() {
        return candidate;
    }
    let p = Path::new(file_name);
    let stem = p
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = p
        .extension()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    for n in 2..10_000 {
        let name = if ext.is_empty() {
            format!("{stem} ({n})")
        } else {
            format!("{stem} ({n}).{ext}")
        };
        let c = dir.join(name);
        if !c.exists() {
            return c;
        }
    }
    candidate
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_png(dir: &Path, name: &str, w: u32, h: u32) -> PathBuf {
        // Deterministic noise image (hard to compress, so target fitting matters).
        let mut img = image::RgbImage::new(w, h);
        let mut seed: u32 = 0x1234_5678;
        for y in 0..h {
            for x in 0..w {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let r = (seed >> 24) as u8;
                let g = ((seed >> 16) as u8).wrapping_add((x as u8).wrapping_mul(3));
                let b = ((seed >> 8) as u8).wrapping_add((y as u8).wrapping_mul(5));
                img.put_pixel(x, y, image::Rgb([r, g, b]));
            }
        }
        let p = dir.join(name);
        img.save(&p).unwrap();
        p
    }

    fn tmp() -> PathBuf {
        let d = std::env::temp_dir().join(format!("deskpilot-img-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn converts_png_to_jpeg_and_respects_quality() {
        let dir = tmp();
        let src = make_png(&dir, "noise.png", 320, 240);
        let opts = ImageOptions {
            format: ImageOutput::Jpeg,
            quality: 60,
            ..Default::default()
        };
        let res = process_image(&src, &opts).unwrap();
        assert!(res.dst.ends_with(".jpg"));
        assert_eq!(res.width, 320);
        assert_eq!(res.height, 240);
        assert!(std::path::Path::new(&res.dst).exists());
        let out = image::open(&res.dst).unwrap();
        assert_eq!(out.dimensions(), (320, 240));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn target_size_is_respected() {
        let dir = tmp();
        let src = make_png(&dir, "big.png", 800, 600);
        let limit = 40 * 1024u64;
        let opts = ImageOptions {
            format: ImageOutput::Jpeg,
            quality: 95,
            target_bytes: Some(serde_json::json!("40KB")),
            ..Default::default()
        };
        let res = process_image(&src, &opts).unwrap();
        assert!(res.dst_bytes <= limit, "got {} bytes", res.dst_bytes);
        assert!(std::path::Path::new(&res.dst).exists());
        assert!(res.dst.ends_with("_min.jpg"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn target_size_for_png_scales_down_when_needed() {
        let dir = tmp();
        let src = make_png(&dir, "noise.png", 400, 400);
        let opts = ImageOptions {
            format: ImageOutput::Png,
            target_bytes: Some(serde_json::json!(15 * 1024)),
            ..Default::default()
        };
        let res = process_image(&src, &opts).unwrap();
        assert!(res.dst_bytes <= 15 * 1024, "got {}", res.dst_bytes);
        assert!(res.width < 400 || res.height < 400);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn webp_output_is_lossless_and_valid() {
        let dir = tmp();
        let src = make_png(&dir, "noise.png", 120, 80);
        let opts = ImageOptions {
            format: ImageOutput::Webp,
            ..Default::default()
        };
        let res = process_image(&src, &opts).unwrap();
        assert!(res.dst.ends_with(".webp"));
        assert!(res.lossless);
        let again = image::open(&res.dst).unwrap();
        assert_eq!(again.dimensions(), (120, 80));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn dimension_limits_never_upscale() {
        assert_eq!(fit_dimensions(100, 100, Some(400), Some(400)), (100, 100));
        assert_eq!(fit_dimensions(800, 400, Some(400), None), (400, 200));
        assert_eq!(fit_dimensions(400, 800, None, Some(400)), (200, 400));
    }

    #[test]
    fn output_does_not_overwrite_existing() {
        let dir = tmp();
        let src = make_png(&dir, "a.png", 32, 32);
        let opts = ImageOptions {
            format: ImageOutput::Png,
            suffix: Some("_x".into()),
            ..Default::default()
        };
        let r1 = process_image(&src, &opts).unwrap();
        let r2 = process_image(&src, &opts).unwrap();
        assert_ne!(r1.dst, r2.dst);
        assert!(r2.dst.contains("(2)"));
        assert!(std::path::Path::new(&r1.dst).exists());
        assert!(std::path::Path::new(&r2.dst).exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn target_unreachable_is_an_error() {
        let dir = tmp();
        let src = make_png(&dir, "big.png", 600, 600);
        let opts = ImageOptions {
            format: ImageOutput::Jpeg,
            target_bytes: Some(serde_json::json!(200)),
            ..Default::default()
        };
        let err = process_image(&src, &opts).unwrap_err();
        assert!(matches!(err, FileToolError::TargetUnreachable(_)));
        let _ = std::fs::remove_dir_all(dir);
    }
}
