//! Game pictures, made only as large as they are shown and only for games on screen: the library asks
//! for a card's picture when the card scrolls into view, and keeps the last few. So the memory they take
//! doesn't grow with the library (Steam's own pictures are up to 600 x 900, about 2 MB each decoded).

use slint::{Image, Rgba8Pixel, SharedPixelBuffer};
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};

/// A card shows 52 x 78; twice that for sharp screens.
pub(crate) const CARD: (u32, u32) = (104, 156);
/// The game page shows 72 x 108.
pub(crate) const PAGE: (u32, u32) = (144, 216);
/// Pictures kept for cards that were shown last (about 4 MB).
const KEPT: usize = 64;

#[derive(Default)]
struct Kept {
    /// Where each game's picture is (from the last load of the library).
    paths: HashMap<u64, PathBuf>,
    pictures: HashMap<u64, Image>,
    /// Oldest first.
    order: VecDeque<u64>,
}

thread_local! {
    static KEPT_PICTURES: RefCell<Kept> = RefCell::default();
}

/// The format comes from the contents, not the name: Steam keeps some PNG pictures as ".jpg".
/// An empty image when there is none or it can't be read.
pub(crate) fn load(path: &Path, (w, h): (u32, u32)) -> Image {
    let Ok(bytes) = std::fs::read(path) else {
        return Image::default();
    };
    let Ok(picture) = image::load_from_memory(&bytes) else {
        return Image::default();
    };
    // fills the box (cropped by the card), never larger than the picture itself
    let picture = if picture.width() > w || picture.height() > h {
        picture.resize_to_fill(w, h, image::imageops::FilterType::Triangle)
    } else {
        picture
    };
    let rgba = picture.to_rgba8();
    let buffer = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
        rgba.as_raw(),
        rgba.width(),
        rgba.height(),
    );
    Image::from_rgba8(buffer)
}

/// The library was loaded: where the pictures are now. Pictures of games that are gone are dropped.
pub(crate) fn set_paths(paths: HashMap<u64, PathBuf>) {
    KEPT_PICTURES.with_borrow_mut(|k| {
        k.pictures.retain(|id, _| paths.contains_key(id));
        k.order.retain(|id| paths.contains_key(id));
        k.paths = paths;
    });
}

pub(crate) fn has(appid: u64) -> bool {
    KEPT_PICTURES.with_borrow(|k| k.paths.contains_key(&appid))
}

/// A card's picture.
pub(crate) fn card(appid: u64) -> Image {
    let known = KEPT_PICTURES.with_borrow_mut(|k| {
        let image = k.pictures.get(&appid).cloned()?;
        k.order.retain(|id| *id != appid);
        k.order.push_back(appid);
        Some(image)
    });
    if let Some(image) = known {
        return image;
    }
    let Some(path) = KEPT_PICTURES.with_borrow(|k| k.paths.get(&appid).cloned()) else {
        return Image::default();
    };
    let image = load(&path, CARD);
    KEPT_PICTURES.with_borrow_mut(|k| {
        k.pictures.insert(appid, image.clone());
        k.order.push_back(appid);
        while k.order.len() > KEPT {
            if let Some(old) = k.order.pop_front() {
                k.pictures.remove(&old);
            }
        }
    });
    image
}

/// How many pictures are kept (tests).
pub(crate) fn kept() -> usize {
    KEPT_PICTURES.with_borrow(|k| k.pictures.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 4 x 6 pixels, PNG.
    const PNG: &[u8] = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 4, 0, 0, 0, 6, 8, 2,
        0, 0, 0, 107, 91, 168, 34, 0, 0, 0, 19, 73, 68, 65, 84, 120, 156, 99, 212, 168, 56, 193, 0,
        3, 76, 112, 22, 153, 28, 0, 108, 98, 1, 116, 123, 161, 125, 40, 0, 0, 0, 0, 73, 69, 78, 68,
        174, 66, 96, 130,
    ];

    #[test]
    fn only_a_few_are_kept() {
        let t = tempfile::tempdir().unwrap();
        let file = t.path().join("p.jpg");
        std::fs::write(&file, PNG).unwrap();
        set_paths((0..200).map(|id| (id, file.clone())).collect());
        for id in 0..200 {
            assert_eq!(card(id).size().width, 4);
        }
        assert_eq!(kept(), KEPT);
        // the newest stay, and one asked for again moves to the end
        card(150);
        card(0);
        assert_eq!(kept(), KEPT);
        let order = KEPT_PICTURES.with_borrow(|k| k.order.clone());
        assert_eq!(order.back(), Some(&0));
        assert!(order.contains(&150) && !order.contains(&100));
        // a library without them drops them
        set_paths(HashMap::new());
        assert_eq!(kept(), 0);
        assert_eq!(card(1).size().width, 0);
    }

    #[test]
    fn large_ones_are_made_smaller() {
        let t = tempfile::tempdir().unwrap();
        let file = t.path().join("big.jpg");
        image::RgbImage::new(600, 900)
            .save_with_format(&file, image::ImageFormat::Png)
            .unwrap();
        let s = load(&file, CARD).size();
        assert_eq!((s.width, s.height), CARD);
        assert_eq!(load(&t.path().join("none"), CARD).size().width, 0);
    }
}
