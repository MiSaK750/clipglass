use std::{
    collections::hash_map::DefaultHasher,
    fs,
    hash::{Hash, Hasher},
    io::Cursor,
    path::{Path, PathBuf},
    thread,
    time::{Duration, SystemTime},
};

use arboard::ImageData;
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use image::{DynamicImage, ImageFormat, RgbaImage};
use tauri::{AppHandle, Emitter, Manager};

use crate::store::{KIND_IMAGE, Store};

const THUMB_W: u32 = 512;
const THUMB_H: u32 = 256;
const IMAGE_EXTS: [&str; 6] = ["png", "jpg", "jpeg", "bmp", "gif", "webp"];
/// Jak dlouho po zkopírování bitmapy hledáme uložený soubor (16 × 400 ms).
const POLL_TRIES: u32 = 16;
const POLL_EVERY: Duration = Duration::from_millis(400);

pub fn is_image_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| IMAGE_EXTS.contains(&e.to_lowercase().as_str()))
}

fn encode_png(img: &ImageData) -> Result<Vec<u8>, String> {
    let rgba = RgbaImage::from_raw(img.width as u32, img.height as u32, img.bytes.to_vec())
        .ok_or("Neplatná data obrázku")?;
    let mut out = Vec::new();
    DynamicImage::ImageRgba8(rgba)
        .write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(out)
}

/// Stejný obrázek = stejný token (kvůli posunu duplicit nahoru).
fn bitmap_token(img: &ImageData) -> String {
    let mut h = DefaultHasher::new();
    img.width.hash(&mut h);
    img.height.hash(&mut h);
    img.bytes.hash(&mut h);
    format!("ram:{:016x}", h.finish())
}

pub fn thumbnail_data_url(img: &DynamicImage) -> Result<String, String> {
    let rgb = DynamicImage::ImageRgb8(img.thumbnail(THUMB_W, THUMB_H).to_rgb8());
    let mut buf = Vec::new();
    rgb.write_to(&mut Cursor::new(&mut buf), ImageFormat::Jpeg)
        .map_err(|e| e.to_string())?;
    Ok(format!("data:image/jpeg;base64,{}", B64.encode(buf)))
}

pub fn to_clipboard_image(img: &DynamicImage) -> ImageData<'static> {
    let rgba = img.to_rgba8();
    ImageData {
        width: rgba.width() as usize,
        height: rgba.height() as usize,
        bytes: rgba.into_raw().into(),
    }
}

/// Najde ve složce čerstvě uložený obrázek se stejnými rozměry jako bitmapa ve schránce.
fn find_screenshot(
    store: &Store,
    dir: &Path,
    since: SystemTime,
    w: usize,
    h: usize,
) -> Option<PathBuf> {
    let mut candidates: Vec<(SystemTime, PathBuf)> = fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            if !is_image_file(&path) {
                return None;
            }
            let modified = e.metadata().ok()?.modified().ok()?;
            (modified >= since).then_some((modified, path))
        })
        .collect();
    candidates.sort_by(|a, b| b.0.cmp(&a.0));
    candidates.into_iter().map(|(_, p)| p).find(|p| {
        image::image_dimensions(p).is_ok_and(|(iw, ih)| iw as usize == w && ih as usize == h)
            && store.claim_path(&p.to_string_lossy())
    })
}

/// Bitmapa ve schránce: hned ji uloží do RAM a zkusí k ní dohledat soubor
/// ve složce screenshotů. Když se najde, záznam v RAM nahradí cesta k souboru.
pub fn handle_bitmap(app: AppHandle, img: ImageData<'static>) {
    thread::spawn(move || {
        let started = SystemTime::now();
        let store = app.state::<Store>();

        let token = bitmap_token(&img);
        let png = if store.has_ram(&token) {
            None
        } else {
            match encode_png(&img) {
                Ok(p) => Some(p),
                Err(e) => return eprintln!("kódování obrázku selhalo: {e}"),
            }
        };
        let in_ram = match store.add_ram_image(&token, png) {
            Ok(()) => {
                let _ = app.emit("history-changed", ());
                true
            }
            Err(e) => {
                eprintln!("obrázek nelze uložit do paměti: {e}");
                false
            }
        };

        let Some(dir) = store.screenshot_dir() else {
            return;
        };
        let since = started
            .checked_sub(Duration::from_secs(3))
            .unwrap_or(started);
        for _ in 0..POLL_TRIES {
            thread::sleep(POLL_EVERY);
            let Some(path) = find_screenshot(&store, &dir, since, img.width, img.height) else {
                continue;
            };
            let path = path.to_string_lossy().into_owned();
            let saved = if in_ram {
                store.promote_ram_image(&token, &path)
            } else {
                store.add(KIND_IMAGE, &path)
            };
            match saved {
                Ok(()) => {
                    let _ = app.emit("history-changed", ());
                }
                Err(e) => eprintln!("uložení cesty k obrázku selhalo: {e}"),
            }
            return;
        }
    });
}
