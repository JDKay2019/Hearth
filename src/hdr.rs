//! HDR: make sure it is on for every display that supports it. Never turns it off.

use windows_sys::Win32::Devices::Display::{
    DisplayConfigGetDeviceInfo, DisplayConfigSetDeviceInfo, GetDisplayConfigBufferSizes,
    QueryDisplayConfig, DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_MODE_INFO,
    DISPLAYCONFIG_PATH_INFO, QDC_ONLY_ACTIVE_PATHS,
};
use windows_sys::Win32::Foundation::LUID;

// DISPLAYCONFIG_DEVICE_INFO_TYPE values (wingdi.h).
const GET_ADVANCED_COLOR_INFO: u32 = 9;
const SET_ADVANCED_COLOR_STATE: u32 = 10;
const GET_ADVANCED_COLOR_INFO_2: u32 = 15; // Windows 11 24H2+
const SET_HDR_STATE: u32 = 16; // Windows 11 24H2+

#[repr(C)]
struct Header {
    ty: u32,
    size: u32,
    adapter: LUID,
    id: u32,
}

#[repr(C)]
struct GetInfo {
    h: Header,
    value: u32,
    color_encoding: u32,
    bits_per_channel: u32,
}

#[repr(C)]
struct GetInfo2 {
    h: Header,
    value: u32,
    color_encoding: u32,
    bits_per_channel: u32,
    active_color_mode: u32,
}

#[repr(C)]
struct SetState {
    h: Header,
    value: u32,
}

fn header(ty: u32, size: usize, adapter: LUID, id: u32) -> Header {
    Header { ty, size: size as u32, adapter, id }
}

fn get_paths() -> Vec<DISPLAYCONFIG_PATH_INFO> {
    unsafe {
        for _ in 0..3 {
            let (mut np, mut nm) = (0u32, 0u32);
            if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut np, &mut nm) != 0 {
                return Vec::new();
            }
            let mut paths: Vec<DISPLAYCONFIG_PATH_INFO> = vec![std::mem::zeroed(); np as usize];
            let mut modes: Vec<DISPLAYCONFIG_MODE_INFO> = vec![std::mem::zeroed(); nm as usize];
            let r = QueryDisplayConfig(
                QDC_ONLY_ACTIVE_PATHS,
                &mut np,
                paths.as_mut_ptr(),
                &mut nm,
                modes.as_mut_ptr(),
                std::ptr::null_mut(),
            );
            if r == 0 {
                paths.truncate(np as usize);
                return paths;
            }
            if r != 122 {
                // Anything but ERROR_INSUFFICIENT_BUFFER (topology changed): give up.
                return Vec::new();
            }
        }
        Vec::new()
    }
}

/// Returns the number of displays HDR was switched on for.
pub fn ensure_on() -> u32 {
    let mut enabled = 0;
    for p in get_paths() {
        let adapter = p.targetInfo.adapterId;
        let id = p.targetInfo.id;
        match ensure_target(adapter, id) {
            Ok(true) => enabled += 1,
            Ok(false) => {}
            Err(e) => crate::log!("hdr: target {id}: {e}"),
        }
    }
    enabled
}

fn ensure_target(adapter: LUID, id: u32) -> Result<bool, String> {
    unsafe {
        // Newer API first (separates HDR from Auto Color Management on 24H2+).
        let mut i2 = GetInfo2 {
            h: header(GET_ADVANCED_COLOR_INFO_2, std::mem::size_of::<GetInfo2>(), adapter, id),
            value: 0,
            color_encoding: 0,
            bits_per_channel: 0,
            active_color_mode: 0,
        };
        if DisplayConfigGetDeviceInfo(&mut i2 as *mut _ as *mut DISPLAYCONFIG_DEVICE_INFO_HEADER) == 0 {
            let hdr_supported = i2.value & (1 << 4) != 0;
            let hdr_enabled = i2.value & (1 << 5) != 0;
            let limited_by_policy = i2.value & (1 << 3) != 0;
            if !hdr_supported || hdr_enabled || limited_by_policy {
                return Ok(false);
            }
            let s = SetState {
                h: header(SET_HDR_STATE, std::mem::size_of::<SetState>(), adapter, id),
                value: 1,
            };
            let r = DisplayConfigSetDeviceInfo(&s as *const _ as *const DISPLAYCONFIG_DEVICE_INFO_HEADER);
            if r != 0 {
                return Err(format!("SET_HDR_STATE failed ({r})"));
            }
            crate::log!("hdr: enabled on target {id}");
            return Ok(true);
        }

        // Older API.
        let mut i = GetInfo {
            h: header(GET_ADVANCED_COLOR_INFO, std::mem::size_of::<GetInfo>(), adapter, id),
            value: 0,
            color_encoding: 0,
            bits_per_channel: 0,
        };
        let r = DisplayConfigGetDeviceInfo(&mut i as *mut _ as *mut DISPLAYCONFIG_DEVICE_INFO_HEADER);
        if r != 0 {
            return Err(format!("GET_ADVANCED_COLOR_INFO failed ({r})"));
        }
        let supported = i.value & 1 != 0;
        let enabled = i.value & 2 != 0;
        let force_disabled = i.value & 8 != 0;
        if !supported || enabled || force_disabled {
            return Ok(false);
        }
        let s = SetState {
            h: header(SET_ADVANCED_COLOR_STATE, std::mem::size_of::<SetState>(), adapter, id),
            value: 1,
        };
        let r = DisplayConfigSetDeviceInfo(&s as *const _ as *const DISPLAYCONFIG_DEVICE_INFO_HEADER);
        if r != 0 {
            return Err(format!("SET_ADVANCED_COLOR_STATE failed ({r})"));
        }
        crate::log!("hdr: enabled on target {id} (legacy API)");
        Ok(true)
    }
}
