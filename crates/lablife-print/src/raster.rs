//! Pure-Rust PNG encoder (`png` crate) and SVG-to-PNG print rasterizer.

use crate::error::{PrintError, PrintResult};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Encodes an RGBA8 buffer (`width * height * 4` bytes) into a compressed PNG byte vector.
pub fn encode_rgba_png(width: u32, height: u32, rgba: &[u8]) -> PrintResult<Vec<u8>> {
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| PrintError::Raster("image dimensions overflow".to_owned()))?;
    if rgba.len() != expected {
        return Err(PrintError::Raster(format!(
            "RGBA buffer length mismatch: expected {expected}, got {}",
            rgba.len()
        )));
    }
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::High);
        let mut writer = encoder
            .write_header()
            .map_err(|e| PrintError::Raster(format!("PNG header error: {e}")))?;
        writer
            .write_image_data(rgba)
            .map_err(|e| PrintError::Raster(format!("PNG write error: {e}")))?;
    }
    Ok(out)
}

fn fallback_temp_png_path(svg_path: &Path) -> PathBuf {
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let stem = svg_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("card");
    let file_name = format!("lablife-raster-{}-{seq}-{stem}.png", std::process::id());
    std::env::temp_dir().join(file_name)
}

/// Rasterizes an SVG file to a `width x height` PNG byte buffer via `rsvg-convert` or `resvg`
/// on PATH (ensuring crisp 300-DPI Avenir typography with zero C-FFI build bloat).
pub fn rasterize_svg_file_to_png(svg_path: &Path, width: u32, height: u32) -> PrintResult<Vec<u8>> {
    if !svg_path.exists() {
        return Err(PrintError::Raster(format!(
            "SVG file does not exist: {}",
            svg_path.display()
        )));
    }

    // Prefer `rsvg-convert` when available
    if let Ok(output) = Command::new("rsvg-convert")
        .args([
            "-w",
            &width.to_string(),
            "-h",
            &height.to_string(),
            "-f",
            "png",
        ])
        .arg(svg_path)
        .output()
        && output.status.success()
        && !output.stdout.is_empty()
    {
        return Ok(output.stdout);
    }

    // Fallback to `resvg` CLI when installed (collision-safe temp path cleaned up on all paths)
    let tmp_png = fallback_temp_png_path(svg_path);
    let resvg_bytes = Command::new("resvg")
        .args(["-w", &width.to_string(), "-h", &height.to_string()])
        .arg(svg_path)
        .arg(&tmp_png)
        .status()
        .ok()
        .filter(std::process::ExitStatus::success)
        .and_then(|_| std::fs::read(&tmp_png).ok())
        .filter(|bytes| !bytes.is_empty());
    let _ = std::fs::remove_file(&tmp_png);
    if let Some(bytes) = resvg_bytes {
        return Ok(bytes);
    }

    Err(PrintError::Raster(
        "SVG-to-PNG rasterizer (`rsvg-convert` or `resvg`) not found on PATH; install `librsvg` or `resvg` to ship print PNGs".to_owned(),
    ))
}

/// Async wrapper over [`rasterize_svg_file_to_png`] offloading blocking subprocess I/O onto
/// Tokio's blocking thread pool via `tokio::task::spawn_blocking`.
pub async fn rasterize_svg_file_to_png_async(
    svg_path: PathBuf,
    width: u32,
    height: u32,
) -> PrintResult<Vec<u8>> {
    tokio::task::spawn_blocking(move || rasterize_svg_file_to_png(&svg_path, width, height))
        .await
        .map_err(|e| PrintError::Raster(format!("rasterizer task failed: {e}")))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fallback_temp_png_paths_are_unique_for_identical_stems() {
        let p = Path::new("/tmp/game-001.svg");
        let a = fallback_temp_png_path(p);
        let b = fallback_temp_png_path(p);
        assert_ne!(a, b);
        let pid = std::process::id().to_string();
        assert!(a.to_string_lossy().contains(&pid));
        assert!(b.to_string_lossy().contains(&pid));
        assert!(a.to_string_lossy().contains("game-001"));
    }
}
