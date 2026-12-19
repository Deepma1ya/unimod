//! PE executable inspection: file version, product version, link timestamp,
//! size and SHA-256. Feeds the version matcher (REA §5).

use crate::error::Result;
use crate::models::ExeFingerprint;
use std::io::Read;
use std::path::Path;

/// Read `TimeDateStamp` straight out of the PE COFF header.
///
/// Pure byte scanning: `e_lfanew` at 0x3C → `PE\0\0` → timestamp at +8.
pub fn pe_timestamp(bytes: &[u8]) -> Option<u32> {
    if bytes.len() < 0x40 || &bytes[0..2] != b"MZ" {
        return None;
    }
    let lfanew = u32::from_le_bytes(bytes[0x3C..0x40].try_into().ok()?) as usize;
    if bytes.get(lfanew..lfanew + 4)? != b"PE\0\0" {
        return None;
    }
    let ts = bytes.get(lfanew + 8..lfanew + 12)?;
    Some(u32::from_le_bytes(ts.try_into().ok()?))
}

/// `dwFileVersionMS/LS` → `a.b.c.d`.
pub fn format_fixed_version(ms: u32, ls: u32) -> String {
    format!(
        "{}.{}.{}.{}",
        ms >> 16,
        ms & 0xffff,
        ls >> 16,
        ls & 0xffff
    )
}

/// Compose the numeric file version from the version resource, if it has one.
/// Returns `(file_version, product_version_string)`.
#[cfg(windows)]
pub fn version_strings(path: &Path) -> (Option<String>, Option<String>) {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
    };

    // Same layout as VS_FIXEDFILEINFO in winver.h; declared locally so the crate
    // does not depend on the bindings exporting it.
    #[repr(C)]
    struct FixedFileInfo {
        signature: u32,
        struct_version: u32,
        file_version_ms: u32,
        file_version_ls: u32,
        product_version_ms: u32,
        product_version_ls: u32,
        file_flags_mask: u32,
        file_flags: u32,
        file_os: u32,
        file_type: u32,
        file_subtype: u32,
        file_date_ms: u32,
        file_date_ls: u32,
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    unsafe fn query_sub_block(buf: &[u8], sub: &str) -> Option<(*mut c_void, u32)> {
        let sub_w = wide(sub);
        let mut ptr: *mut c_void = std::ptr::null_mut();
        let mut len: u32 = 0;
        let ok = VerQueryValueW(
            buf.as_ptr() as *const c_void,
            sub_w.as_ptr(),
            &mut ptr,
            &mut len,
        );
        if ok == 0 || ptr.is_null() || len == 0 {
            None
        } else {
            Some((ptr, len))
        }
    }

    unsafe fn query_string(buf: &[u8], key: &str) -> Option<String> {
        let (tptr, tlen) = query_sub_block(buf, "\\VarFileInfo\\Translation")?;
        if tlen < 2 {
            return None;
        }
        let words = std::slice::from_raw_parts(tptr as *const u16, (tlen as usize).min(64) / 2);
        let lang = *words.first()?;
        let codepage = *words.get(1)?;
        let sub = format!("\\StringFileInfo\\{lang:04x}{codepage:04x}\\{key}");
        let (ptr, len) = query_sub_block(buf, &sub)?;
        let chars = std::slice::from_raw_parts(ptr as *const u16, len as usize);
        let text = String::from_utf16_lossy(chars);
        let text = text.trim_end_matches('\0').trim().to_string();
        if text.is_empty() {
            None
        } else {
            Some(text)
        }
    }

    let mut wide_path: Vec<u16> = path.as_os_str().encode_wide().collect();
    wide_path.push(0);

    unsafe {
        let mut handle: u32 = 0;
        let size = GetFileVersionInfoSizeW(wide_path.as_ptr(), &mut handle);
        if size == 0 {
            return (None, None);
        }
        let mut buf = vec![0u8; size as usize];
        if GetFileVersionInfoW(
            wide_path.as_ptr(),
            0,
            size,
            buf.as_mut_ptr() as *mut c_void,
        ) == 0
        {
            return (None, None);
        }

        let file_version = query_sub_block(&buf, "\\").and_then(|(ptr, len)| {
            if (len as usize) < std::mem::size_of::<FixedFileInfo>() {
                return None;
            }
            let ffi = &*(ptr as *const FixedFileInfo);
            if ffi.signature != 0xFEEF_04BD {
                return None;
            }
            Some(format_fixed_version(ffi.file_version_ms, ffi.file_version_ls))
        });
        let product_string = query_string(&buf, "ProductVersion");
        let product_version = product_string.or_else(|| file_version.clone());
        (file_version, product_version)
    }
}

#[cfg(not(windows))]
pub fn version_strings(_path: &Path) -> (Option<String>, Option<String>) {
    (None, None)
}

/// Full fingerprint used when an `.exe` is bound.
pub fn fingerprint(path: &Path) -> Result<ExeFingerprint> {
    let meta = std::fs::metadata(path)?;
    let mut head = [0u8; 1024];
    let read = {
        let mut f = std::fs::File::open(path)?;
        f.read(&mut head).unwrap_or(0)
    };
    let sha256 = crate::security::sha256_file(path)?;
    let (file_version, product_version) = version_strings(path);
    Ok(ExeFingerprint {
        path: path.to_string_lossy().to_string(),
        file_version,
        product_version,
        pe_timestamp: pe_timestamp(&head[..read]),
        file_size: meta.len(),
        sha256,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic_pe(timestamp: u32) -> Vec<u8> {
        let mut buf = vec![0u8; 0x100];
        buf[0] = b'M';
        buf[1] = b'Z';
        buf[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        buf[0x80..0x84].copy_from_slice(b"PE\0\0");
        buf[0x88..0x8C].copy_from_slice(&timestamp.to_le_bytes());
        buf
    }

    #[test]
    fn reads_coff_timestamp_from_a_pe_header() {
        let pe = synthetic_pe(0x66A1_B2C3);
        assert_eq!(pe_timestamp(&pe), Some(0x66A1_B2C3));
    }

    #[test]
    fn rejects_non_pe_and_truncated_buffers() {
        assert_eq!(pe_timestamp(b"not a pe"), None);
        let mut bad = synthetic_pe(1);
        bad[0x80] = b'X';
        assert_eq!(pe_timestamp(&bad), None);
        assert_eq!(pe_timestamp(&[]), None);
    }

    #[test]
    fn formats_file_version_fields() {
        assert_eq!(format_fixed_version((1 << 16) | 3, 10 << 16), "1.3.10.0");
        assert_eq!(format_fixed_version(0, 0), "0.0.0.0");
    }

    #[test]
    fn fingerprint_of_this_test_binary_hashes_and_is_stable() {
        let exe = std::env::current_exe().expect("test binary path");
        let a = fingerprint(&exe).expect("fingerprint self");
        let b = fingerprint(&exe).expect("fingerprint self again");
        assert!(a.file_size > 0);
        assert_eq!(a.sha256.len(), 64);
        assert_eq!(a.sha256, b.sha256);
        if cfg!(windows) {
            assert!(a.pe_timestamp.is_some(), "a real PE on Windows has a timestamp");
        }
    }
}
