//! 截图模块：先用 screencapture 冻结目标显示器画面，
//! 前端 overlay 选区后，按原生像素坐标从冻结图裁切出选区。
use crate::error::{AppError, AppResult};
use image::{DynamicImage, ImageFormat, RgbaImage};
use std::path::PathBuf;
use std::process::Command;

/// 冻结指定显示器（active list 下标），存 PNG，返回 (路径, 缩放=像素/点)。
pub fn freeze_display(display_index: usize, out_dir: &PathBuf) -> AppResult<(String, f64)> {
    std::fs::create_dir_all(out_dir)?;
    let path = out_dir.join(format!("shot-{}.png", uuid::Uuid::new_v4()));
    // -x 静音 -o 不含窗口阴影 -D N 第 N 个显示器（1-based）
    let ok = Command::new("/usr/sbin/screencapture")
        .args(["-x", "-o"])
        .arg("-D")
        .arg((display_index + 1).to_string())
        .arg(&path)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !ok || !path.exists() {
        return Err(AppError::new(
            "screenshot",
            "截图失败，请检查「屏幕录制」权限",
        ));
    }
    let img = image::open(&path).map_err(|e| AppError::new("screenshot", e.to_string()))?;
    let (w, h) = img.dimensions();
    // 从 displays 拿缩放：像素/点
    let scale = crate::native::displays_json()
        .parse::<serde_json::Value>()
        .ok()
        .and_then(|v| {
            v.as_array()
                .and_then(|a| a.get(display_index))
                .and_then(|d| d.get("scale"))
                .and_then(|s| s.as_f64())
        })
        .unwrap_or(if w > 1920 * 1.4 { 2.0 } else { 1.0 });
    let _ = h;
    Ok((path.to_string_lossy().into_owned(), scale))
}

/// 从冻结图裁切选区（points + scale → 像素），保存 PNG，返回新路径。
pub fn crop_to_png(
    shot_path: &str,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    scale: f64,
    out_dir: &PathBuf,
) -> AppResult<(String, RgbaImage)> {
    std::fs::create_dir_all(out_dir)?;
    let img = image::open(shot_path).map_err(|e| AppError::new("crop", e.to_string()))?;
    let (px, py) = ((x * scale).round().max(0.0) as u32, (y * scale).round().max(0.0) as u32);
    let pw = ((w * scale).round() as u32).max(1);
    let ph = ((h * scale).round() as u32).max(1);
    let (iw, ih) = img.dimensions();
    let px = px.min(iw.saturating_sub(1));
    let py = py.min(ih.saturating_sub(1));
    let pw = pw.min(iw - px).max(1);
    let ph = ph.min(ih - py).max(1);
    let cropped: DynamicImage = img.crop_imm(px, py, pw, ph);
    let rgba = cropped.to_rgba8();
    let out = out_dir.join(format!("cap-{}.png", uuid::Uuid::new_v4()));
    cropped
        .save_with_format(&out, ImageFormat::Png)
        .map_err(|e| AppError::new("crop", e.to_string()))?;
    let _ = std::fs::remove_file(shot_path); // 冻结图用完即删
    Ok((out.to_string_lossy().into_owned(), rgba))
}

/// 直接把 RGBA 编码为 PNG 字节（供识别预览用，不落盘）。
pub fn rgba_to_png_bytes(img: &RgbaImage) -> AppResult<Vec<u8>> {
    let mut buf = std::io::Cursor::new(Vec::new());
    img.write_to(&mut buf, ImageFormat::Png)
        .map_err(|e| AppError::new("png", e.to_string()))?;
    Ok(buf.into_inner())
}
