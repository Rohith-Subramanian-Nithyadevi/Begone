//! Icons for Fetch's results and the storage tree: each app's own icon, and
//! the icon Windows shows for each kind of file, as small PNG data URLs.
//!
//! An id is a Start menu app's id, `type:.pdf` (any file of that type),
//! `type:folder`, or `path:C:\\...` for things with an icon of their own.
//!
//! Windows draws the icon (the same one the Start menu shows) for any Start
//! menu app, Store apps included, through the app's `shell:AppsFolder` entry.
//! One background thread does the drawing, so a search never waits for it,
//! and the answers are kept in memory, so each app is drawn once.

use std::collections::HashMap;
use std::sync::{mpsc, Mutex, OnceLock};

/// Pixels per side. The tile is 32 CSS pixels, so this stays sharp up to 150%
/// display scaling.
pub const SIDE: u32 = 48;
/// Most icons kept; about 12 KB each.
const KEEP: usize = 300;

type Reply = mpsc::Sender<Vec<(String, Option<String>)>>;
type Job = (Vec<String>, Reply);

static CACHE: OnceLock<Mutex<HashMap<String, Option<String>>>> = OnceLock::new();
static WORKER: OnceLock<Mutex<mpsc::Sender<Job>>> = OnceLock::new();

fn cache() -> &'static Mutex<HashMap<String, Option<String>>> {
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Icons for these Start menu app ids (`AppID` from the app list), as
/// `data:image/png` URLs. `None` for an app without one. Blocks until drawn,
/// so call it off the main thread.
pub fn get(ids: Vec<String>) -> HashMap<String, Option<String>> {
    let mut out = HashMap::new();
    let mut todo = Vec::new();
    {
        let c = cache().lock().unwrap_or_else(|e| e.into_inner());
        for id in ids.into_iter().take(64) {
            match c.get(&id) {
                Some(v) => {
                    out.insert(id, v.clone());
                }
                None if !todo.contains(&id) => todo.push(id),
                None => {}
            }
        }
    }
    if todo.is_empty() {
        return out;
    }
    let worker = WORKER.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Job>();
        let _ = std::thread::Builder::new()
            .name("app-icons".into())
            .spawn(move || work(rx));
        Mutex::new(tx)
    });
    let (rtx, rrx) = mpsc::channel();
    let sent = worker
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .send((todo, rtx))
        .is_ok();
    if sent {
        if let Ok(drawn) = rrx.recv() {
            let mut c = cache().lock().unwrap_or_else(|e| e.into_inner());
            if c.len() + drawn.len() > KEEP {
                c.clear();
            }
            for (id, url) in drawn {
                c.insert(id.clone(), url.clone());
                out.insert(id, url);
            }
        }
    }
    out
}

fn work(rx: mpsc::Receiver<Job>) {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    for (ids, reply) in rx {
        let drawn = ids
            .into_iter()
            .map(|id| {
                let url = draw(&id).map(|rgba| {
                    format!(
                        "data:image/png;base64,{}",
                        crate::bar::base64(&png(SIDE, SIDE, &rgba))
                    )
                });
                (id, url)
            })
            .collect();
        let _ = reply.send(drawn);
    }
}

/// May the window ask for this file icon? A type, or a full path.
pub fn file_id(id: &str) -> bool {
    if let Some(t) = id.strip_prefix(TYPE) {
        return t.len() <= 24 && !t.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|']);
    }
    id.strip_prefix(PATH)
        .is_some_and(|p| p.len() <= 1024 && std::path::Path::new(p).is_absolute())
}

const TYPE: &str = "type:";
const PATH: &str = "path:";

/// Any picture Windows hands over, as RGBA at its own size.
#[cfg(windows)]
unsafe fn read_bitmap(hbm: windows::Win32::Graphics::Gdi::HBITMAP) -> Option<(Vec<u8>, u32, u32)> {
    use windows::Win32::Graphics::Gdi::{
        GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
        DIB_RGB_COLORS,
    };
    let mut bm = BITMAP::default();
    let got = GetObjectW(
        hbm.into(),
        std::mem::size_of::<BITMAP>() as i32,
        Some(&mut bm as *mut _ as *mut _),
    );
    let (w, h) = (bm.bmWidth, bm.bmHeight.abs());
    if got == 0 || w <= 0 || h <= 0 || w > 512 || h > 512 {
        return None;
    }
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut pixels = vec![0u8; (w * h * 4) as usize];
    let dc = GetDC(None);
    let lines = GetDIBits(
        dc,
        hbm,
        0,
        h as u32,
        Some(pixels.as_mut_ptr().cast()),
        &mut info,
        DIB_RGB_COLORS,
    );
    ReleaseDC(None, dc);
    (lines == h).then(|| (bgra_to_rgba(pixels), w as u32, h as u32))
}

/// The icon Windows shows for a kind of file, without needing such a file.
#[cfg(windows)]
fn draw_type(kind: &str) -> Option<Vec<u8>> {
    use windows::core::HSTRING;
    use windows::Win32::Graphics::Gdi::DeleteObject;
    use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL};
    use windows::Win32::UI::Controls::{IImageList, ILD_TRANSPARENT};
    use windows::Win32::UI::Shell::{
        SHGetFileInfoW, SHGetImageList, SHFILEINFOW, SHGFI_SYSICONINDEX, SHGFI_USEFILEATTRIBUTES,
        SHIL_EXTRALARGE,
    };
    use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, ICONINFO};
    let folder = kind == "folder";
    let name = HSTRING::from(if folder {
        "folder".to_string()
    } else {
        format!("file{kind}")
    });
    let attributes = if folder {
        FILE_ATTRIBUTE_DIRECTORY
    } else {
        FILE_ATTRIBUTE_NORMAL
    };
    // SAFETY: sized structs and strings of ours; the icon and its two bitmaps
    // are released once each.
    unsafe {
        let mut info = SHFILEINFOW::default();
        let ok = SHGetFileInfoW(
            &name,
            attributes,
            Some(&mut info),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_SYSICONINDEX | SHGFI_USEFILEATTRIBUTES,
        );
        if ok == 0 {
            return None;
        }
        let list: IImageList = SHGetImageList(SHIL_EXTRALARGE as i32).ok()?;
        let icon = list.GetIcon(info.iIcon, ILD_TRANSPARENT.0).ok()?;
        let mut parts = ICONINFO::default();
        let mut out = None;
        if GetIconInfo(icon, &mut parts).is_ok() {
            if let Some((mut px, w, h)) = read_bitmap(parts.hbmColor) {
                // An icon from before icons had transparency: its mask says
                // which parts to leave out.
                if px.chunks_exact(4).all(|p| p[3] == 0) {
                    if let Some((mask, mw, mh)) = read_bitmap(parts.hbmMask) {
                        if (mw, mh) == (w, h) {
                            for (p, m) in px.chunks_exact_mut(4).zip(mask.chunks_exact(4)) {
                                p[3] = if m[0] == 0 { 255 } else { 0 };
                            }
                        }
                    }
                }
                out = Some(fit(&straight(px), w, h, SIDE));
            }
            let _ = DeleteObject(parts.hbmColor.into());
            let _ = DeleteObject(parts.hbmMask.into());
        }
        let _ = DestroyIcon(icon);
        out.filter(|o| o.chunks_exact(4).any(|p| p[3] > 0))
    }
}

/// The app's icon as straight (not premultiplied) RGBA, SIDE x SIDE.
#[cfg(windows)]
fn draw(id: &str) -> Option<Vec<u8>> {
    use windows::core::HSTRING;
    use windows::Win32::Foundation::SIZE;
    use windows::Win32::Graphics::Gdi::DeleteObject;
    use windows::Win32::UI::Shell::{
        IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_ICONONLY,
    };
    if id.is_empty() || id.len() > 1100 {
        return None;
    }
    if let Some(kind) = id.strip_prefix(TYPE) {
        return draw_type(kind);
    }
    let side = SIDE as i32;
    // SAFETY: a string and a size of ours; the bitmap is released once.
    unsafe {
        let path = HSTRING::from(
            if let Some(file) = id
                .strip_prefix(PATH)
                .or_else(|| id.strip_prefix(crate::system::SHORTCUT_ID))
            {
                file.to_string()
            } else if let Some((exe, _)) = crate::system::profile_parts(id) {
                exe.to_string()
            } else {
                format!("shell:AppsFolder\\{id}")
            },
        );
        let item: IShellItemImageFactory = SHCreateItemFromParsingName(&path, None).ok()?;
        let hbm = item
            .GetImage(SIZE { cx: side, cy: side }, SIIGBF_ICONONLY)
            .ok()?;
        let picture = read_bitmap(hbm);
        let _ = DeleteObject(hbm.into());
        let (pixels, w, h) = picture?;
        let out = fit(&straight(pixels), w, h, SIDE);
        // A fully clear picture is no icon.
        out.chunks_exact(4).any(|p| p[3] > 0).then_some(out)
    }
}

#[cfg(not(windows))]
fn draw(_id: &str) -> Option<Vec<u8>> {
    None
}

fn bgra_to_rgba(mut px: Vec<u8>) -> Vec<u8> {
    for p in px.chunks_exact_mut(4) {
        p.swap(0, 2);
    }
    px
}

/// Windows hands icons back with colour premultiplied by alpha, except when it
/// doesn't. If no colour is brighter than its alpha it's premultiplied: undo
/// that. A picture with no alpha at all is opaque.
fn straight(mut px: Vec<u8>) -> Vec<u8> {
    if px.chunks_exact(4).all(|p| p[3] == 0) {
        for p in px.chunks_exact_mut(4) {
            p[3] = 255;
        }
        return px;
    }
    let pre = px
        .chunks_exact(4)
        .all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3]);
    if pre {
        for p in px.chunks_exact_mut(4) {
            let a = p[3] as u32;
            if a > 0 && a < 255 {
                for c in &mut p[..3] {
                    *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
                }
            }
        }
    }
    px
}

/// Scales an RGBA picture to side x side, averaging (alpha-weighted) when
/// shrinking and centring it when it's smaller.
fn fit(px: &[u8], w: u32, h: u32, side: u32) -> Vec<u8> {
    if w == side && h == side {
        return px.to_vec();
    }
    let mut out = vec![0u8; (side * side * 4) as usize];
    if w <= side && h <= side {
        let (ox, oy) = ((side - w) / 2, (side - h) / 2);
        for y in 0..h {
            let from = (y * w * 4) as usize;
            let to = (((y + oy) * side + ox) * 4) as usize;
            out[to..to + (w * 4) as usize].copy_from_slice(&px[from..from + (w * 4) as usize]);
        }
        return out;
    }
    let scale = (w.max(h) as f64) / side as f64;
    let (nw, nh) = (
        ((w as f64 / scale).round() as u32).clamp(1, side),
        ((h as f64 / scale).round() as u32).clamp(1, side),
    );
    let (ox, oy) = ((side - nw) / 2, (side - nh) / 2);
    for y in 0..nh {
        for x in 0..nw {
            let (x0, x1) = (
                (x as f64 * scale) as u32,
                (((x + 1) as f64 * scale) as u32).clamp(1, w),
            );
            let (y0, y1) = (
                (y as f64 * scale) as u32,
                (((y + 1) as f64 * scale) as u32).clamp(1, h),
            );
            let (mut r, mut g, mut b, mut a, mut n) = (0u64, 0u64, 0u64, 0u64, 0u64);
            for sy in y0..y1.max(y0 + 1) {
                for sx in x0..x1.max(x0 + 1) {
                    let i = ((sy.min(h - 1) * w + sx.min(w - 1)) * 4) as usize;
                    let pa = px[i + 3] as u64;
                    r += px[i] as u64 * pa;
                    g += px[i + 1] as u64 * pa;
                    b += px[i + 2] as u64 * pa;
                    a += pa;
                    n += 1;
                }
            }
            let o = (((y + oy) * side + x + ox) * 4) as usize;
            if let (Some(r), Some(g), Some(b)) =
                (r.checked_div(a), g.checked_div(a), b.checked_div(a))
            {
                out[o] = r as u8;
                out[o + 1] = g as u8;
                out[o + 2] = b as u8;
            }
            out[o + 3] = (a / n) as u8;
        }
    }
    out
}

/// A PNG of an RGBA picture. Stored without compression (a 48 px icon is
/// about 9 KB), which keeps it simple and needs no extra library.
pub fn png(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
    let mut raw = Vec::with_capacity(((w * 4 + 1) * h) as usize);
    for row in rgba.chunks_exact((w * 4) as usize).take(h as usize) {
        raw.push(0);
        raw.extend_from_slice(row);
    }
    let mut z = vec![0x78, 0x01];
    let mut blocks = raw.chunks(65535).peekable();
    if blocks.peek().is_none() {
        z.extend_from_slice(&[1, 0, 0, 0xff, 0xff]);
    }
    while let Some(b) = blocks.next() {
        z.push(u8::from(blocks.peek().is_none()));
        let len = b.len() as u16;
        z.extend_from_slice(&len.to_le_bytes());
        z.extend_from_slice(&(!len).to_le_bytes());
        z.extend_from_slice(b);
    }
    z.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut out = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let crc = crc32(&out[start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

fn crc32(bytes: &[u8]) -> u32 {
    static TABLE: OnceLock<[u32; 256]> = OnceLock::new();
    let t = TABLE.get_or_init(|| {
        let mut t = [0u32; 256];
        for (n, slot) in t.iter_mut().enumerate() {
            let mut c = n as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 {
                    0xedb8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                };
            }
            *slot = c;
        }
        t
    });
    !bytes.iter().fold(!0u32, |c, &b| {
        t[((c ^ b as u32) & 0xff) as usize] ^ (c >> 8)
    })
}

fn adler32(bytes: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for chunk in bytes.chunks(5552) {
        for &x in chunk {
            a += x as u32;
            b += a;
        }
        a %= 65521;
        b %= 65521;
    }
    (b << 16) | a
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checksums_match_the_standard() {
        assert_eq!(crc32(b"IEND"), 0xae42_6082);
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
        assert_eq!(adler32(b"Wikipedia"), 0x11e6_0398);
    }

    #[test]
    fn only_types_and_full_paths_can_be_asked_for() {
        assert!(file_id("type:.pdf") && file_id("type:folder") && file_id("type:"));
        assert!(!file_id("type:..\\x") && !file_id("Contoso.App!App"));
        assert!(!file_id("path:x.exe"));
    }

    #[cfg(windows)]
    #[test]
    fn windows_draws_file_type_icons() {
        let got = get(vec![
            "type:folder".into(),
            "type:.txt".into(),
            "type:.begone-none".into(),
            format!(
                "path:{}",
                std::env::var("WINDIR").unwrap() + r"\explorer.exe"
            ),
        ]);
        assert_eq!(got.len(), 4);
        for (id, url) in &got {
            assert!(url.is_some(), "no icon for {id}");
        }
        assert_ne!(got["type:folder"], got["type:.txt"]);
    }

    #[test]
    fn png_has_the_right_shape() {
        let px = vec![200u8; 48 * 48 * 4];
        let p = png(48, 48, &px);
        assert_eq!(&p[..8], &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
        assert_eq!(&p[12..16], b"IHDR");
        assert_eq!(u32::from_be_bytes([p[16], p[17], p[18], p[19]]), 48);
        assert!(p.ends_with(&[0, 0, 0, 0, b'I', b'E', b'N', b'D', 0xae, 0x42, 0x60, 0x82]));
        // Raw rows, one filter byte each, plus a little framing.
        assert!(p.len() > 48 * (48 * 4 + 1) && p.len() < 48 * (48 * 4 + 1) + 80);
    }

    #[test]
    fn premultiplied_colour_is_undone() {
        let px = straight(vec![64, 0, 0, 128, 0, 0, 0, 0]);
        assert_eq!(&px[..4], &[128, 0, 0, 128]);
        // No alpha at all: opaque.
        assert_eq!(straight(vec![10, 20, 30, 0])[3], 255);
        // A colour brighter than its alpha: already straight.
        assert_eq!(straight(vec![200, 0, 0, 100]), vec![200, 0, 0, 100]);
    }

    #[test]
    fn fit_shrinks_and_centres() {
        let big = vec![255u8; 96 * 96 * 4];
        let out = fit(&big, 96, 96, 48);
        assert_eq!(out.len(), 48 * 48 * 4);
        assert!(out.iter().all(|&v| v == 255));
        let small = vec![255u8; 16 * 16 * 4];
        let out = fit(&small, 16, 16, 48);
        assert_eq!(out[3], 0);
        assert_eq!(out[((24 * 48 + 24) * 4 + 3) as usize], 255);
    }
}
