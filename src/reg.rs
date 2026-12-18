//! Minimal registry wrapper.

use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegDeleteValueW, RegEnumKeyExW, RegOpenKeyExW,
    RegQueryValueExW, RegSetValueExW, HKEY, KEY_READ, KEY_WOW64_64KEY, KEY_WRITE, REG_DWORD,
    REG_EXPAND_SZ, REG_OPTION_NON_VOLATILE, REG_SZ,
};

use crate::util::{from_wide, wide};

pub struct Key(pub HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        unsafe {
            RegCloseKey(self.0);
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Dword(u32),
    Str(String),
    Other,
}

impl Key {
    pub fn open(root: HKEY, path: &str, write: bool) -> Option<Key> {
        let p = wide(path);
        let mut h: HKEY = null_mut();
        let access = KEY_READ | KEY_WOW64_64KEY | if write { KEY_WRITE } else { 0 };
        let r = unsafe { RegOpenKeyExW(root, p.as_ptr(), 0, access, &mut h) };
        (r == ERROR_SUCCESS).then_some(Key(h))
    }

    pub fn create(root: HKEY, path: &str) -> Option<Key> {
        let p = wide(path);
        let mut h: HKEY = null_mut();
        let r = unsafe {
            RegCreateKeyExW(
                root,
                p.as_ptr(),
                0,
                null(),
                REG_OPTION_NON_VOLATILE,
                KEY_READ | KEY_WRITE | KEY_WOW64_64KEY,
                null(),
                &mut h,
                null_mut(),
            )
        };
        (r == ERROR_SUCCESS).then_some(Key(h))
    }

    pub fn get(&self, name: &str) -> Option<Value> {
        let n = wide(name);
        let mut ty = 0u32;
        let mut len = 0u32;
        let r = unsafe { RegQueryValueExW(self.0, n.as_ptr(), null(), &mut ty, null_mut(), &mut len) };
        if r != ERROR_SUCCESS {
            return None;
        }
        let mut buf = vec![0u8; len as usize + 2];
        let mut len2 = len;
        let r = unsafe {
            RegQueryValueExW(self.0, n.as_ptr(), null(), &mut ty, buf.as_mut_ptr(), &mut len2)
        };
        if r != ERROR_SUCCESS {
            return None;
        }
        Some(match ty {
            REG_DWORD if len2 >= 4 => Value::Dword(u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]])),
            REG_SZ | REG_EXPAND_SZ => {
                let words: Vec<u16> = buf[..len2 as usize]
                    .chunks_exact(2)
                    .map(|c| u16::from_le_bytes([c[0], c[1]]))
                    .collect();
                Value::Str(from_wide(&words))
            }
            _ => Value::Other,
        })
    }

    pub fn get_string(&self, name: &str) -> Option<String> {
        match self.get(name)? {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn set_dword(&self, name: &str, v: u32) -> bool {
        let n = wide(name);
        let b = v.to_le_bytes();
        unsafe { RegSetValueExW(self.0, n.as_ptr(), 0, REG_DWORD, b.as_ptr(), 4) == ERROR_SUCCESS }
    }

    pub fn set_string(&self, name: &str, v: &str) -> bool {
        let n = wide(name);
        let w = wide(v);
        unsafe {
            RegSetValueExW(
                self.0,
                n.as_ptr(),
                0,
                REG_SZ,
                w.as_ptr() as *const u8,
                (w.len() * 2) as u32,
            ) == ERROR_SUCCESS
        }
    }

    /// True if the value is gone afterwards (deleted or never existed).
    pub fn delete_value(&self, name: &str) -> bool {
        let n = wide(name);
        let r = unsafe { RegDeleteValueW(self.0, n.as_ptr()) };
        r == ERROR_SUCCESS || r == 2 /* ERROR_FILE_NOT_FOUND */
    }

    pub fn subkeys(&self) -> Vec<String> {
        let mut out = Vec::new();
        let mut i = 0u32;
        loop {
            let mut buf = [0u16; 256];
            let mut len = buf.len() as u32;
            let r = unsafe {
                RegEnumKeyExW(
                    self.0,
                    i,
                    buf.as_mut_ptr(),
                    &mut len,
                    null(),
                    null_mut(),
                    null_mut(),
                    null_mut(),
                )
            };
            if r != ERROR_SUCCESS {
                break;
            }
            out.push(from_wide(&buf[..len as usize]));
            i += 1;
        }
        out
    }
}

/// Delete a key and everything under it. True if it is gone afterwards.
pub fn delete_tree(root: HKEY, path: &str) -> bool {
    let p = wide(path);
    let r = unsafe { RegDeleteTreeW(root, p.as_ptr()) };
    if r != ERROR_SUCCESS && r != 2 {
        return false;
    }
    // RegDeleteTree leaves the key itself; remove it via its parent.
    if let Some((parent, leaf)) = path.rsplit_once('\\') {
        if let Some(k) = Key::open(root, parent, true) {
            let l = wide(leaf);
            unsafe {
                windows_sys::Win32::System::Registry::RegDeleteKeyW(k.0, l.as_ptr());
            }
        }
    }
    true
}
