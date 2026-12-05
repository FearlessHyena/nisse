//! Game pictures, made only as large as they are shown and only for games on screen: the library asks
//! for a card's picture when the card scrolls into view, and keeps the last few. So the memory they take
//! doesn't grow with the library (Steam's own pictures are up to 600 x 900, about 2 MB each decoded).

use slint::{Image, Rgba8Pixel, SharedPixelBuffer};
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};

/// A card shows 52 x 78; twice that for sharp screens.
pub(crate) const CARD: (u32, u32) = (104, 156);
/// A grid tile's poster is about 120 x 180 (it grows with the window); one and a half times that.
pub(crate) const TILE: (u32, u32) = (180, 270);
/// The game page shows 72 x 108.
pub(crate) const PAGE: (u32, u32) = (144, 216);
/// Pictures kept for what was shown last (at most about 64 x 190 KB, when they are all grid posters).
const KEPT: usize = 64;

type Size = (u32, u32);

#[derive(Default)]
struct Kept {
    /// Where each game's picture is: the library's games (from its last load), and others that a screen
    /// listed (games on a Windows drive).
    library: HashMap<u64, PathBuf>,
    others: HashMap<u64, PathBuf>,
    pictures: HashMap<(u64, Size), Image>,
    /// Oldest first.
    order: VecDeque<(u64, Size)>,
}

impl Kept {
    fn path(&self, appid: u64) -> Option<&PathBuf> {
        self.library.get(&appid).or_else(|| self.others.get(&appid))
    }

    /// Pictures of games without a path any more are dropped.
    fn tidy(&mut self) {
        let (library, others) = (&self.library, &self.others);
        let known = |id: &u64| library.contains_key(id) || others.contains_key(id);
        self.pictures.retain(|(id, _), _| known(id));
        self.order.retain(|(id, _)| known(id));
    }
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
        k.library = paths;
        k.tidy();
    });
}

/// Pictures of games that aren't (all) in the library, for one screen's list: they replace that
/// screen's earlier ones.
pub(crate) fn set_other_paths(paths: HashMap<u64, PathBuf>) {
    KEPT_PICTURES.with_borrow_mut(|k| {
        k.others = paths;
        k.tidy();
    });
}

pub(crate) fn has(appid: u64) -> bool {
    KEPT_PICTURES.with_borrow(|k| k.path(appid).is_some())
}

/// A card's picture.
pub(crate) fn card(appid: u64) -> Image {
    picture(appid, CARD)
}

/// A grid tile's picture.
pub(crate) fn tile(appid: u64) -> Image {
    picture(appid, TILE)
}

fn picture(appid: u64, size: Size) -> Image {
    let key = (appid, size);
    let known = KEPT_PICTURES.with_borrow_mut(|k| {
        let image = k.pictures.get(&key).cloned()?;
        k.order.retain(|x| *x != key);
        k.order.push_back(key);
        Some(image)
    });
    if let Some(image) = known {
        return image;
    }
    let Some(path) = KEPT_PICTURES.with_borrow(|k| k.path(appid).cloned()) else {
        return Image::default();
    };
    let image = load(&path, size);
    KEPT_PICTURES.with_borrow_mut(|k| {
        k.pictures.insert(key, image.clone());
        k.order.push_back(key);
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
        assert_eq!(order.back(), Some(&(0, CARD)));
        assert!(order.contains(&(150, CARD)) && !order.contains(&(100, CARD)));
        // the same game as a tile is another picture
        assert_eq!(tile(0).size().width, 4);
        assert!(KEPT_PICTURES.with_borrow(|k| k.order.back() == Some(&(0, TILE))));
        // a library without them drops them, unless another screen lists them
        set_other_paths([(7, file.clone())].into());
        set_paths(HashMap::new());
        assert_eq!(kept(), 0);
        assert_eq!(card(1).size().width, 0);
        assert!(has(7) && tile(7).size().width == 4);
        set_other_paths(HashMap::new());
        assert!(!has(7) && kept() == 0);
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
