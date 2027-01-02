//! Makes downloaded textures and models small enough for a browser game.

use image::codecs::jpeg::JpegEncoder;
use image::imageops::{FilterType, resize};
use std::fs;
use std::path::{Path, PathBuf};

const QUALITY: u8 = 84;

fn files(folder: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(folder).unwrap_or_else(|error| {
        panic!("{}: {error}. Run tools/fetch_assets.py first", folder.display());
    });
    let mut files: Vec<PathBuf> = entries.map(|entry| entry.unwrap().path()).collect();
    files.sort();
    files
}

fn shrink(from: &Path, to: &Path, size: u32) {
    let picture = image::open(from).unwrap().into_rgb8();
    let (w, h) = picture.dimensions();
    let scale = (size as f32 / w.max(h) as f32).min(1.0);
    let (w, h) = ((w as f32 * scale) as u32, (h as f32 * scale) as u32);
    let picture = resize(&picture, w, h, FilterType::Triangle);
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, QUALITY).encode_image(&picture).unwrap();
    fs::write(to, out).unwrap();
}

pub fn import(originals: &Path, assets: &Path) {
    let textures = assets.join("textures");
    fs::create_dir_all(&textures).unwrap();
    std::thread::scope(|scope| {
        for file in files(&originals.join("textures")) {
            let to = textures.join(file.file_name().unwrap());
            scope.spawn(move || shrink(&file, &to, 1024));
        }
    });
    for model in files(&originals.join("models")) {
        let to = assets.join("models").join(model.file_name().unwrap());
        fs::create_dir_all(to.join("textures")).unwrap();
        for file in files(&model).iter().filter(|file| file.is_file()) {
            fs::copy(file, to.join(file.file_name().unwrap())).unwrap();
        }
        for file in files(&model.join("textures")) {
            shrink(&file, &to.join("textures").join(file.file_name().unwrap()), 512);
        }
    }
}
