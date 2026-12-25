//! PNG encoding, clipboard export and quick save, plus the save-folder setting.

use crate::image::Image;
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        Graphics::{Gdi::*, Imaging::*},
        System::{Com::*, DataExchange::*, Memory::*, SystemInformation::GetLocalTime},
        UI::Shell::{Common::COMDLG_FILTERSPEC, *},
    },
};

pub fn encode_png(img: &Image) -> Result<Vec<u8>> {
    unsafe {
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let stream = SHCreateMemStream(None).ok_or_else(|| Error::from(E_OUTOFMEMORY))?;
        let encoder = factory.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        encoder.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
        let frame = frame.ok_or_else(|| Error::from(E_FAIL))?;
        frame.Initialize(None)?;
        frame.SetSize(img.w as u32, img.h as u32)?;
        let mut format = GUID_WICPixelFormat32bppBGRA;
        frame.SetPixelFormat(&mut format)?;
        if format != GUID_WICPixelFormat32bppBGRA {
            return Err(WINCODEC_ERR_UNSUPPORTEDPIXELFORMAT.into());
        }
        frame.WritePixels(img.h as u32, img.w as u32 * 4, &img.bgra)?;
        frame.Commit()?;
        encoder.Commit()?;

        let mut len = 0u64;
        stream.Seek(0, STREAM_SEEK_END, Some(&mut len))?;
        stream.Seek(0, STREAM_SEEK_SET, None)?;
        let mut png = vec![0u8; len as usize];
        let mut read = 0u32;
        stream.Read(png.as_mut_ptr() as *mut _, len as u32, Some(&mut read)).ok()?;
        png.truncate(read as usize);
        Ok(png)
    }
}

struct ClipboardGuard;
impl Drop for ClipboardGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

unsafe fn put(format: u32, parts: &[&[u8]]) -> Result<()> {
    let mem = GlobalAlloc(GMEM_MOVEABLE, parts.iter().map(|p| p.len()).sum())?;
    let mut dst = GlobalLock(mem) as *mut u8;
    if dst.is_null() {
        let _ = GlobalFree(Some(mem));
        return Err(E_OUTOFMEMORY.into());
    }
    for p in parts {
        std::ptr::copy_nonoverlapping(p.as_ptr(), dst, p.len());
        dst = dst.add(p.len());
    }
    let _ = GlobalUnlock(mem);
    // Windows owns the memory only when this succeeds.
    if let Err(e) = SetClipboardData(format, Some(HANDLE(mem.0))) {
        let _ = GlobalFree(Some(mem));
        return Err(e);
    }
    Ok(())
}

/// Copies the image as a DIB for every app, and as PNG for apps that prefer it.
pub fn copy(hwnd: HWND, img: &Image) -> Result<()> {
    let png = encode_png(img)?;
    let row = img.w as usize * 4;
    let bottom_up: Vec<u8> = img.bgra.chunks_exact(row).rev().flatten().copied().collect();
    let header = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: img.w,
        biHeight: img.h,
        biPlanes: 1,
        biBitCount: 32,
        biSizeImage: bottom_up.len() as u32,
        ..Default::default()
    };
    unsafe {
        let mut tries = 0;
        while let Err(e) = OpenClipboard(Some(hwnd)) {
            tries += 1;
            if tries == 10 {
                return Err(e);
            }
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        let _guard = ClipboardGuard;
        EmptyClipboard()?;
        let head = std::slice::from_raw_parts(&header as *const _ as *const u8, size_of::<BITMAPINFOHEADER>());
        put(8 /* CF_DIB */, &[head, &bottom_up])?;
        put(RegisterClipboardFormatW(w!("PNG")), &[&png])
    }
}

/// Opens a native Windows Save As dialog pre-filled with a timestamped PNG name.
/// Returns `Ok(None)` if the user cancels the dialog.
pub fn save_as(owner: HWND, img: &Image) -> io::Result<Option<PathBuf>> {
    let t = unsafe { GetLocalTime() };
    let default_name = format!(
        "pin-shot-{:04}-{:02}-{:02}-{:02}{:02}{:02}.png",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
    );
    let Some(path) = pick_save_path(owner, &save_dir(), &default_name) else {
        return Ok(None);
    };
    let png = encode_png(img).map_err(io::Error::other)?;
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
        let _ = set_save_dir(parent);
    }
    fs::write(&path, &png)?;
    Ok(Some(path))
}

fn pick_save_path(owner: HWND, initial_dir: &Path, default_name: &str) -> Option<PathBuf> {
    let _ = fs::create_dir_all(initial_dir);
    unsafe {
        let dialog: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let opts = dialog.GetOptions().ok()?;
        dialog
            .SetOptions(opts | FOS_OVERWRITEPROMPT | FOS_PATHMUSTEXIST | FOS_FORCEFILESYSTEM)
            .ok()?;
        let filters = [COMDLG_FILTERSPEC {
            pszName: w!("PNG Image"),
            pszSpec: w!("*.png"),
        }];
        let _ = dialog.SetFileTypes(&filters);
        let _ = dialog.SetFileTypeIndex(1);
        let _ = dialog.SetDefaultExtension(w!("png"));

        let name_wide: Vec<u16> = default_name.encode_utf16().chain(Some(0)).collect();
        let _ = dialog.SetFileName(PCWSTR(name_wide.as_ptr()));

        let dir_wide: Vec<u16> = initial_dir.to_string_lossy().encode_utf16().chain(Some(0)).collect();
        if let Ok(folder) = SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(dir_wide.as_ptr()), None) {
            let _ = dialog.SetFolder(&folder);
        }

        let owner_opt = if owner.0.is_null() { None } else { Some(owner) };
        dialog.Show(owner_opt).ok()?;
        let name = dialog.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = name.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(name.0 as *const _));
        path
    }
}

/// Saves the image under a timestamped name and returns the new path.
#[allow(dead_code)]
pub fn save(img: &Image) -> io::Result<PathBuf> {
    let png = encode_png(img).map_err(io::Error::other)?;
    let t = unsafe { GetLocalTime() };
    let stem = format!(
        "pin-shot-{:04}-{:02}-{:02}-{:02}{:02}{:02}",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
    );
    write_new(&save_dir(), &stem, &png)
}

/// Writes `<stem>.png`, or `<stem>-2.png` and so on. Never overwrites a file.
fn write_new(dir: &Path, stem: &str, data: &[u8]) -> io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let mut n = 1;
    loop {
        let name = if n == 1 { format!("{stem}.png") } else { format!("{stem}-{n}.png") };
        let path = dir.join(name);
        match fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut f) => return f.write_all(data).map(|_| path),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => n += 1,
            Err(e) => return Err(e),
        }
    }
}

fn config_path() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("data")))
        .unwrap_or_else(|| PathBuf::from("data"))
        .join("config.txt")
}

fn parse_save_dir(config: &str) -> Option<PathBuf> {
    config
        .lines()
        .find_map(|l| l.strip_prefix("save_dir="))
        .map(|v| PathBuf::from(v.trim()))
        .filter(|p| p.is_absolute())
}

pub fn save_dir() -> PathBuf {
    if let Some(dir) = fs::read_to_string(config_path()).ok().and_then(|c| parse_save_dir(&c)) {
        return dir;
    }
    unsafe {
        let pictures = SHGetKnownFolderPath(&FOLDERID_Pictures, KF_FLAG_DEFAULT, None).ok().and_then(|p| {
            let s = p.to_string().ok();
            CoTaskMemFree(Some(p.0 as *const _));
            s
        });
        PathBuf::from(pictures.unwrap_or_else(|| ".".into())).join("Pin Shot")
    }
}

pub fn set_save_dir(dir: &Path) -> io::Result<()> {
    let path = config_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, format!("save_dir={}\n", dir.display()))
}

/// Shows the Windows folder picker. `None` means the user cancelled.
pub fn pick_folder(owner: HWND) -> Option<PathBuf> {
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        dialog.SetOptions(dialog.GetOptions().ok()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM).ok()?;
        dialog.Show(Some(owner)).ok()?;
        let name = dialog.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = name.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(name.0 as *const _));
        path
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_has_signature_and_size() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let img = Image { w: 3, h: 2, bgra: vec![255; 24] };
        let png = encode_png(&img).unwrap();
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(&png[16..24], &[0, 0, 0, 3, 0, 0, 0, 2]);
        assert_eq!(&png[png.len() - 8..png.len() - 4], b"IEND");
    }

    /// Runs on a private window station, which has its own clipboard, so the user's is untouched.
    #[test]
    fn copy_offers_bottom_up_dib_and_png() {
        use windows::Win32::System::StationsAndDesktops::*;
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let station = CreateWindowStationW(None, 0, 0x37F /* WINSTA_ALL_ACCESS */, None).unwrap();
            let home = GetProcessWindowStation().unwrap();
            SetProcessWindowStation(station).unwrap();

            let mut img = Image { w: 1, h: 2, bgra: vec![255; 8] };
            img.bgra[..3].copy_from_slice(&[1, 2, 3]);
            copy(HWND::default(), &img).unwrap();

            OpenClipboard(None).unwrap();
            let read = |format: u32, len: usize| {
                let mem = HGLOBAL(GetClipboardData(format).unwrap().0);
                let bytes = std::slice::from_raw_parts(GlobalLock(mem) as *const u8, len).to_vec();
                let _ = GlobalUnlock(mem);
                bytes
            };
            let dib = read(8, 48);
            let png = read(RegisterClipboardFormatW(w!("PNG")), 8);
            CloseClipboard().unwrap();
            SetProcessWindowStation(home).unwrap();
            let _ = CloseWindowStation(station);

            assert_eq!(&dib[..12], &[40, 0, 0, 0, 1, 0, 0, 0, 2, 0, 0, 0]);
            assert_eq!(&dib[40..], &[255, 255, 255, 255, 1, 2, 3, 255], "last row comes first");
            assert_eq!(png, b"\x89PNG\r\n\x1a\n");
        }
    }

    #[test]
    fn saving_twice_keeps_both_files() {
        let dir = std::env::temp_dir().join(format!("pin-shot-test-{}", std::process::id()));
        let a = write_new(&dir, "x", b"one").unwrap();
        let b = write_new(&dir, "x", b"two").unwrap();
        assert!(a.ends_with("x.png") && b.ends_with("x-2.png"));
        assert_eq!(fs::read(&a).unwrap(), b"one");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn config_needs_an_absolute_folder() {
        assert_eq!(parse_save_dir("save_dir=C:\\Shots\r\n"), Some(PathBuf::from("C:\\Shots")));
        assert_eq!(parse_save_dir("save_dir="), None);
        assert_eq!(parse_save_dir("other=1"), None);
    }
}
