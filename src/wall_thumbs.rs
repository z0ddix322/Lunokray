//! Load only the chosen local wallpaper and the visible rows. Nothing on
//! the panel thread invokes Explorer's thumbnail handlers or touches a file.
use crate::{ui::Image, video::wallpaper_source};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, Sender},
};
use windows::{
    Win32::{
        Foundation::SIZE,
        Graphics::Gdi::DeleteObject,
        System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
        UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_THUMBNAILONLY},
    },
    core::HSTRING,
};
type Reply = (PathBuf, Option<Image>);

fn wide(img: Image) -> Option<Image> {
    let (w, h) = (img.w as usize, img.h as usize);
    let cw = w.min(h * 16 / 9);
    let ch = h.min(w * 9 / 16);
    if cw == 0 || ch == 0 {
        return None;
    }
    if (cw, ch) == (w, h) {
        return Some(img);
    }
    let start = (w - cw) / 2;
    let mut pixels = Vec::with_capacity(cw * ch * 4);
    for row in (h - ch) / 2..(h - ch) / 2 + ch {
        let i = (row * w + start) * 4;
        pixels.extend_from_slice(img.bgra.get(i..i + cw * 4)?);
    }
    Some(Image::new(cw as u32, ch as u32, pixels))
}

fn read(path: &Path) -> Option<Image> {
    let local = wallpaper_source(path)?;
    let shell: IShellItemImageFactory =
        unsafe { SHCreateItemFromParsingName(&HSTRING::from(local.as_os_str()), None) }.ok()?;
    let handle = unsafe { shell.GetImage(SIZE { cx: 224, cy: 224 }, SIIGBF_THUMBNAILONLY) }.ok()?;
    let pixels = crate::apps::shell_bitmap(handle);
    unsafe {
        let _ = DeleteObject(handle.into());
    }
    wide(pixels?)
}

struct Loader {
    tx: Sender<Vec<PathBuf>>,
    rx: Receiver<Reply>,
}
impl Loader {
    fn start() -> Option<Self> {
        let (tx, requests) = mpsc::channel::<Vec<PathBuf>>();
        let (reply, rx) = mpsc::channel::<Reply>();
        std::thread::Builder::new()
            .name("wall-thumbnails".into())
            .spawn(move || {
                if unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_err() {
                    return;
                }
                'batch: while let Ok(mut pending) = requests.recv() {
                    loop {
                        while let Ok(newer) = requests.try_recv() {
                            pending = newer;
                        }
                        let Some(file) = pending.pop() else {
                            break;
                        };
                        let image = read(&file);
                        if reply.send((file, image)).is_err() {
                            break 'batch;
                        }
                    }
                }
                unsafe {
                    CoUninitialize();
                }
            })
            .ok()?;
        Some(Self { tx, rx })
    }
}
#[derive(Default)]
pub(crate) struct Book {
    loader: Option<Loader>,
    visible: Vec<PathBuf>,
    cache: HashMap<PathBuf, Option<Image>>,
}
impl Book {
    pub(crate) fn get(&self, file: &Path) -> Option<&Image> {
        self.cache.get(file)?.as_ref()
    }
    pub(crate) fn clear(&mut self) {
        self.visible.clear();
        self.cache.clear();
        self.loader = None;
    }
    pub(crate) fn update<'a>(&mut self, files: impl Iterator<Item = &'a Path>) -> bool {
        let mut next = Vec::<PathBuf>::new();
        for path in files {
            if !next.iter().any(|f| f == path) {
                next.push(path.to_owned());
            }
        }
        if next != self.visible {
            self.visible = next;
            self.cache.retain(|p, _| self.visible.contains(p));
            let queue: Vec<_> = self
                .visible
                .iter()
                .rev()
                .filter(|p| !self.cache.contains_key(*p))
                .cloned()
                .collect();
            if !queue.is_empty() {
                if self.loader.is_none() {
                    self.loader = Loader::start();
                }
                if let Some(loader) = &self.loader {
                    let _ = loader.tx.send(queue);
                }
            }
        }
        let mut changed = false;
        if let Some(loader) = &self.loader {
            while let Ok((file, image)) = loader.rx.try_recv() {
                if self.visible.contains(&file) {
                    changed |= image.is_some();
                    self.cache.insert(file, image);
                }
            }
        }
        changed
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strip_is_centered_and_never_stretched() {
        let mut b = vec![0; 16 * 21 * 4];
        b[16 * 6 * 4] = 94;
        let img = wide(Image::new(16, 21, b)).unwrap();
        assert_eq!((img.w, img.h, img.bgra[0]), (16, 9, 94));
        assert!(wide(Image::new(0, 0, vec![])).is_none());
    }
    #[test]
    #[ignore = "Uses a local test picture and a synthetic video"]
    fn shell_previews_selected_files() {
        let dir = PathBuf::from(std::env::var_os("ORBITA_WALL_FIXTURE").unwrap());
        let img = dir.join("aurora.png");
        let video = dir.join("aurora-12s.mp4");
        let mut book = Book::default();
        for _ in 0..200 {
            book.update([img.as_path(), video.as_path()].into_iter());
            if book.cache.len() == 2 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(40));
        }
        let ok = |i: &Image| {
            i.w >= 80 && i.h >= 45 && i.bgra.as_chunks::<4>().0.iter().any(|p| p[3] != 0)
        };
        println!(
            "image_thumbnail={} video_thumbnail={}",
            book.get(&img).is_some_and(ok),
            book.get(&video).is_some_and(ok)
        );
        assert!(book.get(&img).is_some_and(ok));
        book.update(std::iter::once(img.as_path()));
        assert_eq!(book.cache.len(), 1);
        book.clear();
        assert!(book.cache.is_empty());
    }
}
