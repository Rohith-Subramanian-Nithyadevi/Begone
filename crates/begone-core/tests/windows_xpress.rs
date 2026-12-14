//! Checks the Xpress Huffman decoder against Windows' own compressor, the one
//! Windows uses for Prefetch files. Runs only on Windows.
#![cfg(windows)]

use begone_core::{prefetch, xpress};

const COMPRESSION_FORMAT_XPRESS_HUFF: u16 = 4;
const COMPRESSION_ENGINE_MAXIMUM: u16 = 0x100;

#[link(name = "ntdll")]
extern "system" {
    fn RtlGetCompressionWorkSpaceSize(
        format: u16,
        buffer_ws: *mut u32,
        fragment_ws: *mut u32,
    ) -> i32;
    fn RtlCompressBuffer(
        format: u16,
        src: *const u8,
        src_len: u32,
        dst: *mut u8,
        dst_len: u32,
        chunk_size: u32,
        final_size: *mut u32,
        workspace: *mut u8,
    ) -> i32;
}

fn windows_compress(data: &[u8], engine: u16) -> Vec<u8> {
    let format = COMPRESSION_FORMAT_XPRESS_HUFF | engine;
    let (mut ws, mut frag) = (0u32, 0u32);
    let status = unsafe { RtlGetCompressionWorkSpaceSize(format, &mut ws, &mut frag) };
    assert!(status >= 0, "workspace size status {status:#x}");
    let mut workspace = vec![0u8; ws as usize];
    let mut out = vec![0u8; data.len() + data.len() / 8 + 4096];
    let mut size = 0u32;
    let status = unsafe {
        RtlCompressBuffer(
            format,
            data.as_ptr(),
            data.len() as u32,
            out.as_mut_ptr(),
            out.len() as u32,
            4096,
            &mut size,
            workspace.as_mut_ptr(),
        )
    };
    assert!(status >= 0, "compress status {status:#x}");
    out.truncate(size as usize);
    out
}

fn samples() -> Vec<(String, Vec<u8>)> {
    let mut seed = 0x1234_5678u32;
    let mut noise = |n: usize| -> Vec<u8> {
        (0..n)
            .map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (seed >> 24) as u8
            })
            .collect()
    };
    let text: Vec<u8> = "\\VOLUME{01d9}\\USERS\\R\\APPDATA\\ROAMING\\DISCORD\\LOCAL STORAGE\\"
        .encode_utf16()
        .flat_map(|u| u.to_le_bytes())
        .cycle()
        .take(250_000)
        .collect();
    let mut mixed = Vec::new();
    for i in 0..40 {
        mixed.extend(noise(3000 + i * 37));
        mixed.extend(std::iter::repeat_n(b'A' + (i % 26) as u8, 500 + i * 11));
        mixed.extend_from_slice(&text[..2000 + i * 100]);
    }
    vec![
        ("one byte".into(), vec![42]),
        ("short text".into(), b"hello hello hello begone".to_vec()),
        ("one block".into(), noise(65_536)),
        ("block plus one".into(), noise(65_537)),
        ("zeros across blocks".into(), vec![0u8; 200_000]),
        ("repeated paths".into(), text),
        ("mixed".into(), mixed),
        ("noise".into(), noise(300_000)),
    ]
}

#[test]
fn decodes_what_windows_compresses() {
    for engine in [0, COMPRESSION_ENGINE_MAXIMUM] {
        for (name, data) in samples() {
            let packed = windows_compress(&data, engine);
            let back = xpress::decompress(&packed, data.len())
                .unwrap_or_else(|e| panic!("{name} (engine {engine:#x}): {e}"));
            assert!(back == data, "{name} (engine {engine:#x}) differs");
        }
    }
}

#[test]
fn reads_a_compressed_prefetch_file() {
    // A minimal version-30 Prefetch body, packed the way Windows packs it.
    let utf16 = |s: &str| -> Vec<u8> { s.encode_utf16().flat_map(|u| u.to_le_bytes()).collect() };
    let mut d = vec![0u8; 304];
    d[0..4].copy_from_slice(&30u32.to_le_bytes());
    d[4..8].copy_from_slice(b"SCCA");
    let name = utf16("GAME.EXE");
    d[16..16 + name.len()].copy_from_slice(&name);
    d[84..88].copy_from_slice(&0x130u32.to_le_bytes());
    let ft = ((1_700_000_000i64 + 11_644_473_600) as u64) * 10_000_000;
    d[128..136].copy_from_slice(&ft.to_le_bytes());
    d[208..212].copy_from_slice(&7u32.to_le_bytes());
    let mut strings = Vec::new();
    for f in [
        "\\VOLUME{x}\\GAMES\\GAME\\GAME.EXE",
        "\\VOLUME{x}\\USERS\\R\\SAVED GAMES\\STUDIO\\SAVE1.DAT",
    ] {
        strings.extend(utf16(f));
        strings.extend([0, 0]);
    }
    let off = d.len() as u32;
    d[100..104].copy_from_slice(&off.to_le_bytes());
    d[104..108].copy_from_slice(&(strings.len() as u32).to_le_bytes());
    d.extend(strings);

    let mut file = b"MAM\x04".to_vec();
    file.extend((d.len() as u32).to_le_bytes());
    file.extend(windows_compress(&d, 0));
    let p = prefetch::parse(&file).expect("parse");
    assert_eq!(p.run_count, 7);
    assert_eq!(p.exe_path().as_deref(), Some("\\games\\game\\game.exe"));
    assert!(p
        .touched_dirs()
        .iter()
        .any(|d| d == "\\users\\r\\saved games\\studio"));
}
