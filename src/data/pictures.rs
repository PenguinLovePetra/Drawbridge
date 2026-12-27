//! ボードに貼る画像を、データのフォルダへ写す。
//!
//! どれも時間がかかるので、画面のスレッドでは呼ばない。

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use anyhow::{Context as _, Result};
use image::{ImageFormat, ImageReader, RgbaImage};

use crate::domain::Picture;

/// ファイル名の頭。フォルダに置かれたほかのファイルと見分ける。
const PREFIX: &str = "pin-";
/// 小さくした画像の、長いほうの辺。拡大したボードでも粗く見えない大きさ。
const SMALL: u32 = 960;

/// 元の画像が消えても見られるように、そのまま写し、小さくしたものも作る。
pub fn keep(dir: &Path, bytes: &[u8]) -> Result<Picture> {
    let (picture, format) = decode(bytes)?;
    // クリップボードからは圧縮されていない画像が来るので、PNGにする。
    let (extension, bytes) = match format {
        ImageFormat::Jpeg => ("jpg", bytes.to_vec()),
        ImageFormat::WebP => ("webp", bytes.to_vec()),
        ImageFormat::Png => ("png", bytes.to_vec()),
        _ => {
            let mut png = Cursor::new(Vec::new());
            picture.write_to(&mut png, ImageFormat::Png)?;
            ("png", png.into_inner())
        }
    };
    // 何枚も同時に写すことがある。
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let stamp = chrono::Utc::now().timestamp_micros();
    let number = NEXT.fetch_add(1, Ordering::Relaxed);
    let file = dir.join(format!("{PREFIX}{stamp}-{number}.{extension}"));
    let small = small_path(&file);
    picture.thumbnail(SMALL, SMALL).into_rgb8().save(&small)?;
    std::fs::write(&file, bytes).with_context(|| format!("{} に書けません", file.display()))?;
    Ok(Picture {
        file,
        small,
        ratio: picture.height() as f32 / picture.width() as f32,
    })
}

pub fn keep_file(dir: &Path, source: &Path) -> Result<Picture> {
    let bytes =
        std::fs::read(source).with_context(|| format!("{} を開けません", source.display()))?;
    keep(dir, &bytes).with_context(|| source.display().to_string())
}

fn decode(bytes: &[u8]) -> Result<(image::DynamicImage, ImageFormat)> {
    let reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    let format = reader.format().context("画像として読めません")?;
    let picture = reader.decode().context("画像として読めません")?;
    Ok((picture, format))
}

/// 写した画像に対する、小さくした画像の場所。
pub fn small_path(file: &Path) -> PathBuf {
    file.with_extension("small.jpg")
}

/// このアプリが作ったファイルか。
pub fn is_ours(path: &Path) -> bool {
    let name = path.file_name().map(|name| name.to_string_lossy());
    name.is_some_and(|name| name.starts_with(PREFIX))
}

/// 一覧に並べるための、小さな見本。
pub fn sample(path: &Path, width: u32, height: u32) -> Result<RgbaImage> {
    let bytes = std::fs::read(path)?;
    let (picture, _) = decode(&bytes)?;
    Ok(picture.thumbnail(width, height).into_rgba8())
}
