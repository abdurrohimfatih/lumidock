//! Pictures of minimized windows, kept for the restore animation. A window cannot be
//! pictured while minimized, and raw pixels would take megabytes each, so they are
//! kept compressed (with Windows' own XPRESS) within a budget.

use ui::warp::{Frame, Picture};
use windows::Win32::Storage::Compression::*;
use windows::core::Result;

/// Compressed bytes kept at most; the oldest pictures make room.
const BUDGET: usize = 12 << 20;
/// A picture compressing to more than this is kept at half size instead. A restore that
/// ends on a blurred picture visibly snaps sharp, so half size is the exception.
const SHARP_UP_TO: usize = 3 << 20;

struct Compressor(COMPRESSOR_HANDLE);

impl Drop for Compressor {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseCompressor(self.0);
        }
    }
}

struct Decompressor(DECOMPRESSOR_HANDLE);

impl Drop for Decompressor {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseDecompressor(self.0);
        }
    }
}

fn compress(data: &[u8]) -> Result<Vec<u8>> {
    unsafe {
        let mut handle = COMPRESSOR_HANDLE::default();
        CreateCompressor(COMPRESS_ALGORITHM_XPRESS, None, &mut handle)?;
        let compressor = Compressor(handle);
        // The first call only reports how much room is needed.
        let mut size = 0;
        let _ = Compress(
            compressor.0,
            Some(data.as_ptr().cast()),
            data.len(),
            None,
            0,
            &mut size,
        );
        let mut out = vec![0u8; size];
        Compress(
            compressor.0,
            Some(data.as_ptr().cast()),
            data.len(),
            Some(out.as_mut_ptr().cast()),
            out.len(),
            &mut size,
        )?;
        out.truncate(size);
        out.shrink_to_fit();
        Ok(out)
    }
}

fn decompress(data: &[u8], out: &mut [u8]) -> Result<()> {
    unsafe {
        let mut handle = DECOMPRESSOR_HANDLE::default();
        CreateDecompressor(COMPRESS_ALGORITHM_XPRESS, None, &mut handle)?;
        let decompressor = Decompressor(handle);
        let mut size = 0;
        Decompress(
            decompressor.0,
            Some(data.as_ptr().cast()),
            data.len(),
            Some(out.as_mut_ptr().cast()),
            out.len(),
            Some(&mut size),
        )
    }
}

struct Entry {
    window: isize,
    width: usize,
    height: usize,
    place: Frame,
    data: Vec<u8>,
}

/// Oldest first.
#[derive(Default)]
pub struct Store(Vec<Entry>);

impl Store {
    pub fn put(&mut self, window: isize, picture: &Picture, place: Frame) {
        self.forget(window);
        let packed = |pixels: &[u32]| {
            let bytes: Vec<u8> = pixels.iter().flat_map(|p| p.to_le_bytes()).collect();
            compress(&bytes)
        };
        let (mut width, mut height) = picture.size();
        let mut kept = packed(picture.pixels());
        if kept.as_ref().is_ok_and(|data| data.len() > SHARP_UP_TO) {
            let (w, h, pixels) = picture.compact();
            (width, height) = (w, h);
            kept = packed(pixels);
        }
        match kept {
            Ok(data) if data.len() <= BUDGET => self.0.push(Entry {
                window,
                width,
                height,
                place,
                data,
            }),
            Ok(_) => {}
            Err(e) => log::warn!("cannot keep a window picture: {e}"),
        }
        while self.0.iter().map(|e| e.data.len()).sum::<usize>() > BUDGET {
            self.0.remove(0);
        }
    }

    pub fn forget(&mut self, window: isize) {
        self.0.retain(|e| e.window != window);
    }

    /// The picture of `window`, which is then forgotten.
    pub fn take(&mut self, window: isize) -> Option<(Picture, Frame)> {
        let at = self.0.iter().position(|e| e.window == window)?;
        let entry = self.0.remove(at);
        let mut bytes = vec![0u8; entry.width * entry.height * 4];
        decompress(&entry.data, &mut bytes)
            .inspect_err(|e| log::warn!("cannot read a window picture: {e}"))
            .ok()?;
        let pixels = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&b| u32::from_le_bytes(b))
            .collect();
        Some((
            Picture::new(entry.width, entry.height, pixels)?,
            entry.place,
        ))
    }

    /// Drops the pictures of windows that no longer exist.
    pub fn retain(&mut self, alive: impl Fn(isize) -> bool) {
        self.0.retain(|e| alive(e.window));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_come_back_as_they_were() {
        let pixels: Vec<u32> = (0..200 * 100).map(|i| 0xFF00_0000 | (i / 37)).collect();
        let picture = Picture::new(200, 100, pixels.clone()).unwrap();
        let place = Frame {
            left: 1.0,
            top: 2.0,
            right: 201.0,
            bottom: 102.0,
        };
        let mut store = Store::default();
        store.put(7, &picture, place);
        assert!(store.0[0].data.len() < pixels.len() * 4 / 2);
        assert!(store.take(8).is_none());
        let (back, at) = store.take(7).unwrap();
        assert_eq!((back.pixels(), at), (&pixels[..], place));
        assert!(store.take(7).is_none());
    }
}
