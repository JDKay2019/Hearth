//! Network for Quick Settings: what the PC is connected by, and Wi-Fi
//! networks (list, connect to a saved one, or join a new one with a password).
//! All of it is blocking; quick.rs calls it from its worker thread.

use std::ptr::{null, null_mut};

use windows_sys::core::GUID;
use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::NetworkManagement::WiFi::*;

#[derive(Clone, Debug, PartialEq)]
pub enum Link {
    Ethernet,
    Wifi(String),
    None,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Network {
    pub ssid: String,
    /// Windows' saved profile for it, if any.
    pub profile: Option<String>,
    pub secured: bool,
    /// WPA3 only (SAE) rather than WPA2 / WPA3 transition.
    pub sae: bool,
    pub signal: u32,
    pub connected: bool,
}

/// How the PC is connected right now (adapters that are up and have a gateway).
pub fn link() -> Link {
    use windows_sys::Win32::NetworkManagement::IpHelper::{GetAdaptersAddresses, GAA_FLAG_INCLUDE_GATEWAYS, IP_ADAPTER_ADDRESSES_LH};
    use windows_sys::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    use windows_sys::Win32::Networking::WinSock::AF_UNSPEC;
    let mut size: u32 = 32 * 1024;
    let mut buf: Vec<u64> = vec![0; size as usize / 8];
    let mut r = unsafe { GetAdaptersAddresses(AF_UNSPEC as u32, GAA_FLAG_INCLUDE_GATEWAYS, null(), buf.as_mut_ptr() as *mut _, &mut size) };
    if r == 111 {
        // ERROR_BUFFER_OVERFLOW
        buf = vec![0; size as usize / 8 + 1];
        r = unsafe { GetAdaptersAddresses(AF_UNSPEC as u32, GAA_FLAG_INCLUDE_GATEWAYS, null(), buf.as_mut_ptr() as *mut _, &mut size) };
    }
    if r != 0 {
        return Link::None;
    }
    let (mut eth, mut wifi) = (false, false);
    let mut p = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
    while !p.is_null() {
        let a = unsafe { &*p };
        if a.OperStatus == IfOperStatusUp && !a.FirstGatewayAddress.is_null() {
            match a.IfType {
                6 => eth = true,   // IF_TYPE_ETHERNET_CSMACD
                71 => wifi = true, // IF_TYPE_IEEE80211
                _ => {}
            }
        }
        p = a.Next;
    }
    if eth {
        Link::Ethernet
    } else if wifi {
        Link::Wifi(wifi_networks(false).into_iter().find(|n| n.connected).map(|n| n.ssid).unwrap_or_default())
    } else {
        Link::None
    }
}

struct Client(HANDLE);

impl Client {
    fn open() -> Option<Client> {
        let mut ver = 0;
        let mut h: HANDLE = null_mut();
        (unsafe { WlanOpenHandle(2, null(), &mut ver, &mut h) } == 0).then_some(Client(h))
    }

    fn interfaces(&self) -> Vec<GUID> {
        let mut list: *mut WLAN_INTERFACE_INFO_LIST = null_mut();
        if unsafe { WlanEnumInterfaces(self.0, null(), &mut list) } != 0 || list.is_null() {
            return Vec::new();
        }
        let v = unsafe {
            let l = &*list;
            std::slice::from_raw_parts(l.InterfaceInfo.as_ptr(), l.dwNumberOfItems as usize).iter().map(|i| i.InterfaceGuid).collect()
        };
        unsafe { WlanFreeMemory(list as _) };
        v
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        unsafe { WlanCloseHandle(self.0, null()) };
    }
}

/// Does this PC have Wi-Fi at all?
pub fn has_wifi() -> bool {
    Client::open().is_some_and(|c| !c.interfaces().is_empty())
}

/// Ask the adapter to look for networks (results arrive within ~4 s).
pub fn scan() {
    if let Some(c) = Client::open() {
        for g in c.interfaces() {
            unsafe { WlanScan(c.0, &g, null(), null(), null()) };
        }
    }
}

fn ssid_text(s: &DOT11_SSID) -> String {
    String::from_utf8_lossy(&s.ucSSID[..(s.uSSIDLength as usize).min(32)]).to_string()
}

fn wide_text(w: &[u16]) -> String {
    let n = w.iter().position(|&c| c == 0).unwrap_or(w.len());
    String::from_utf16_lossy(&w[..n])
}

/// Visible networks, strongest first, one row per name (hidden ones left out).
pub fn wifi_networks(_rescan: bool) -> Vec<Network> {
    let Some(c) = Client::open() else { return Vec::new() };
    let mut out: Vec<Network> = Vec::new();
    for g in c.interfaces() {
        let mut list: *mut WLAN_AVAILABLE_NETWORK_LIST = null_mut();
        if unsafe { WlanGetAvailableNetworkList(c.0, &g, 0, null(), &mut list) } != 0 || list.is_null() {
            continue;
        }
        let nets = unsafe { std::slice::from_raw_parts((*list).Network.as_ptr(), (*list).dwNumberOfItems as usize) };
        for n in nets {
            let ssid = ssid_text(&n.dot11Ssid);
            if ssid.is_empty() {
                continue;
            }
            let profile = wide_text(&n.strProfileName);
            let item = Network {
                ssid: ssid.clone(),
                profile: (n.dwFlags & WLAN_AVAILABLE_NETWORK_HAS_PROFILE != 0 && !profile.is_empty()).then_some(profile),
                secured: n.bSecurityEnabled != 0,
                sae: n.dot11DefaultAuthAlgorithm == DOT11_AUTH_ALGO_WPA3_SAE,
                signal: n.wlanSignalQuality,
                connected: n.dwFlags & WLAN_AVAILABLE_NETWORK_CONNECTED != 0,
            };
            // Windows lists a network once per profile as well: merge them.
            match out.iter_mut().find(|o| o.ssid == ssid) {
                Some(o) => {
                    o.connected |= item.connected;
                    o.signal = o.signal.max(item.signal);
                    if o.profile.is_none() {
                        o.profile = item.profile;
                    }
                }
                None => out.push(item),
            }
        }
        unsafe { WlanFreeMemory(list as _) };
    }
    out.sort_by(|a, b| b.connected.cmp(&a.connected).then(b.signal.cmp(&a.signal)));
    out
}

/// Connect: with its saved profile, or (open network or `password` given) a new one.
pub fn connect(net: &Network, password: Option<&str>) -> Result<(), String> {
    let c = Client::open().ok_or("Wi-Fi isn't available")?;
    let g = *c.interfaces().first().ok_or("no Wi-Fi adapter")?;
    let profile = match (&net.profile, password) {
        (Some(p), None) => p.clone(),
        _ => {
            if net.secured && password.is_none() {
                return Err("needs a password".into());
            }
            let xml: Vec<u16> = profile_xml(&net.ssid, net.secured, net.sae, password.unwrap_or("")).encode_utf16().chain(Some(0)).collect();
            let mut reason = 0u32;
            let r = unsafe { WlanSetProfile(c.0, &g, 0, xml.as_ptr(), null(), 1, null(), &mut reason) };
            if r != 0 {
                return Err(format!("Windows didn't accept the network (error {r}, reason {reason})"));
            }
            net.ssid.clone()
        }
    };
    let name: Vec<u16> = profile.encode_utf16().chain(Some(0)).collect();
    let params = WLAN_CONNECTION_PARAMETERS {
        wlanConnectionMode: wlan_connection_mode_profile,
        strProfile: name.as_ptr(),
        pDot11Ssid: null_mut(),
        pDesiredBssidList: null_mut(),
        dot11BssType: dot11_BSS_type_any,
        dwFlags: 0,
    };
    match unsafe { WlanConnect(c.0, &g, &params, null()) } {
        0 => Ok(()),
        r => Err(format!("couldn't connect (error {r})")),
    }
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&apos;")
}

/// A Windows WLAN profile: open, WPA2-Personal (AES) or WPA3-Personal (SAE).
pub fn profile_xml(ssid: &str, secured: bool, sae: bool, key: &str) -> String {
    let name = xml_escape(ssid);
    let security = if !secured {
        "<authEncryption><authentication>open</authentication><encryption>none</encryption><useOneX>false</useOneX></authEncryption>".to_string()
    } else {
        format!(
            "<authEncryption><authentication>{}</authentication><encryption>AES</encryption><useOneX>false</useOneX></authEncryption>\
             <sharedKey><keyType>passPhrase</keyType><protected>false</protected><keyMaterial>{}</keyMaterial></sharedKey>",
            if sae { "WPA3SAE" } else { "WPA2PSK" },
            xml_escape(key)
        )
    };
    format!(
        "<?xml version=\"1.0\"?>\
         <WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\">\
         <name>{name}</name><SSIDConfig><SSID><name>{name}</name></SSID></SSIDConfig>\
         <connectionType>ESS</connectionType><connectionMode>auto</connectionMode>\
         <MSM><security>{security}</security></MSM></WLANProfile>"
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn profile_escapes_names_and_keys() {
        let x = super::profile_xml("Tom & Jo's", true, false, "p<w>d");
        assert!(x.contains("<name>Tom &amp; Jo&apos;s</name>"));
        assert!(x.contains("<keyMaterial>p&lt;w&gt;d</keyMaterial>"));
        assert!(x.contains("WPA2PSK"));
        assert!(super::profile_xml("x", false, false, "").contains("<authentication>open</authentication>"));
    }
}

// ----- details for Settings › Network (all readable without admin) -----

use std::net::{Ipv4Addr, Ipv6Addr};

/// A network adapter (Ethernet or Wi-Fi) and its IPv4 / IPv6 setup.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Adapter {
    pub index: u32,
    pub name: String,
    pub description: String,
    pub wifi: bool,
    pub up: bool,
    pub mac: String,
    /// Bits per second (0: unknown).
    pub speed: u64,
    pub ipv4: Option<(Ipv4Addr, u8)>,
    pub gateway: Option<Ipv4Addr>,
    pub dns: Vec<String>,
    pub dhcp: bool,
    pub dhcp_server: Option<Ipv4Addr>,
    /// When the DHCP lease runs out (Unix time).
    pub lease_expires: Option<i64>,
    pub dns_manual: bool,
    pub ipv6: Vec<Ipv6Addr>,
}

/// The Wi-Fi connection now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WifiLink {
    pub ssid: String,
    pub signal: u32,
    pub rx_mbps: u32,
    pub tx_mbps: u32,
    pub standard: String,
    pub security: String,
    /// Centre frequency in MHz (0: unknown).
    pub mhz: u32,
}

/// A saved Wi-Fi network.
#[derive(Clone, Debug, PartialEq)]
pub struct Saved {
    pub name: String,
    pub auto: bool,
}

/// Address bytes of a SOCKADDR (IPv4 or IPv6).
unsafe fn sockaddr(p: *const u8) -> Option<std::net::IpAddr> {
    if p.is_null() {
        return None;
    }
    let family = u16::from_le_bytes([*p, *p.add(1)]);
    match family {
        2 => Some(Ipv4Addr::new(*p.add(4), *p.add(5), *p.add(6), *p.add(7)).into()),
        23 => {
            let mut b = [0u8; 16];
            std::ptr::copy_nonoverlapping(p.add(8), b.as_mut_ptr(), 16);
            Some(Ipv6Addr::from(b).into())
        }
        _ => None,
    }
}

unsafe fn wide_ptr(p: *const u16) -> String {
    if p.is_null() {
        return String::new();
    }
    let mut n = 0;
    while *p.add(n) != 0 {
        n += 1;
    }
    String::from_utf16_lossy(std::slice::from_raw_parts(p, n))
}

/// Set by hand in Windows: the adapter's DNS servers (registry, readable by users).
fn dns_is_manual(guid: &str) -> bool {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
    let key: Vec<u16> = format!("SYSTEM\\CurrentControlSet\\Services\\Tcpip\\Parameters\\Interfaces\\{guid}\0").encode_utf16().collect();
    let val: Vec<u16> = "NameServer\0".encode_utf16().collect();
    let mut buf = [0u16; 512];
    let mut len = (buf.len() * 2) as u32;
    let r = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, key.as_ptr(), val.as_ptr(), RRF_RT_REG_SZ, null_mut(), buf.as_mut_ptr() as _, &mut len) };
    r == 0 && buf[0] != 0
}

/// DHCP lease end per interface index (the older API is the one that has it).
fn leases() -> Vec<(u32, i64)> {
    use windows_sys::Win32::NetworkManagement::IpHelper::{GetAdaptersInfo, IP_ADAPTER_INFO};
    let mut size: u32 = 16 * 1024;
    let mut buf: Vec<u64> = vec![0; size as usize / 8];
    let mut r = unsafe { GetAdaptersInfo(buf.as_mut_ptr() as *mut _, &mut size) };
    if r == 111 {
        buf = vec![0; size as usize / 8 + 1];
        r = unsafe { GetAdaptersInfo(buf.as_mut_ptr() as *mut _, &mut size) };
    }
    let mut v = Vec::new();
    if r != 0 {
        return v;
    }
    let mut p = buf.as_ptr() as *const IP_ADAPTER_INFO;
    while !p.is_null() {
        let a = unsafe { &*p };
        if a.DhcpEnabled != 0 && a.LeaseExpires > 0 {
            v.push((a.Index, a.LeaseExpires as i64));
        }
        p = a.Next;
    }
    v
}

/// Ethernet and Wi-Fi adapters: connected ones first (Ethernet before Wi-Fi);
/// virtual ones (Hyper-V, VPNs, Bluetooth) left out.
pub fn adapters() -> Vec<Adapter> {
    use windows_sys::Win32::NetworkManagement::IpHelper::{GetAdaptersAddresses, GAA_FLAG_INCLUDE_GATEWAYS, IP_ADAPTER_ADDRESSES_LH};
    use windows_sys::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    use windows_sys::Win32::Networking::WinSock::AF_UNSPEC;
    let mut size: u32 = 32 * 1024;
    let mut buf: Vec<u64> = vec![0; size as usize / 8];
    let mut r = unsafe { GetAdaptersAddresses(AF_UNSPEC as u32, GAA_FLAG_INCLUDE_GATEWAYS, null(), buf.as_mut_ptr() as *mut _, &mut size) };
    if r == 111 {
        buf = vec![0; size as usize / 8 + 1];
        r = unsafe { GetAdaptersAddresses(AF_UNSPEC as u32, GAA_FLAG_INCLUDE_GATEWAYS, null(), buf.as_mut_ptr() as *mut _, &mut size) };
    }
    if r != 0 {
        return Vec::new();
    }
    let leases = leases();
    let mut out = Vec::new();
    let mut p = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
    while !p.is_null() {
        let a = unsafe { &*p };
        p = a.Next;
        if a.IfType != 6 && a.IfType != 71 {
            continue;
        }
        let description = unsafe { wide_ptr(a.Description) };
        let low = description.to_lowercase();
        if ["virtual", "hyper-v", "vmware", "bluetooth", "vpn", "tap-", "wan miniport", "loopback"].iter().any(|w| low.contains(w)) {
            continue;
        }
        let index = unsafe { a.Anonymous1.Anonymous.IfIndex };
        let guid = if a.AdapterName.is_null() { String::new() } else { unsafe { std::ffi::CStr::from_ptr(a.AdapterName as _) }.to_string_lossy().to_string() };
        let mut ad = Adapter {
            index,
            name: unsafe { wide_ptr(a.FriendlyName) },
            description,
            wifi: a.IfType == 71,
            up: a.OperStatus == IfOperStatusUp,
            mac: a.PhysicalAddress[..(a.PhysicalAddressLength as usize).min(8)].iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(":"),
            speed: a.TransmitLinkSpeed.max(a.ReceiveLinkSpeed),
            dhcp: unsafe { a.Anonymous2.Flags } & 0x4 != 0,
            dns_manual: dns_is_manual(&guid),
            ..Default::default()
        };
        if ad.speed == u64::MAX {
            ad.speed = 0;
        }
        let mut u = a.FirstUnicastAddress;
        while !u.is_null() {
            let ua = unsafe { &*u };
            match unsafe { sockaddr(ua.Address.lpSockaddr as *const u8) } {
                Some(std::net::IpAddr::V4(v4)) if ad.ipv4.is_none() => ad.ipv4 = Some((v4, ua.OnLinkPrefixLength)),
                Some(std::net::IpAddr::V6(v6)) if (v6.segments()[0] & 0xe000) == 0x2000 => ad.ipv6.push(v6),
                _ => {}
            }
            u = ua.Next;
        }
        let mut g = a.FirstGatewayAddress;
        while !g.is_null() {
            let ga = unsafe { &*g };
            if let Some(std::net::IpAddr::V4(v4)) = unsafe { sockaddr(ga.Address.lpSockaddr as *const u8) } {
                ad.gateway.get_or_insert(v4);
            }
            g = ga.Next;
        }
        let mut d = a.FirstDnsServerAddress;
        while !d.is_null() {
            let da = unsafe { &*d };
            if let Some(ip) = unsafe { sockaddr(da.Address.lpSockaddr as *const u8) } {
                // Leave out IPv6 site-local placeholders Windows lists (fec0::).
                if !matches!(ip, std::net::IpAddr::V6(v6) if v6.segments()[0] == 0xfec0) {
                    ad.dns.push(ip.to_string());
                }
            }
            d = da.Next;
        }
        if ad.dhcp {
            if let Some(std::net::IpAddr::V4(v4)) = unsafe { sockaddr(a.Dhcpv4Server.lpSockaddr as *const u8) } {
                ad.dhcp_server = Some(v4);
            }
            ad.lease_expires = leases.iter().find(|(i, _)| *i == index).map(|(_, t)| *t);
        }
        out.push(ad);
    }
    out.sort_by_key(|a| (!(a.up && a.gateway.is_some()), !a.up, a.wifi));
    out
}

fn standard_name(phy: i32, mhz: u32) -> &'static str {
    match phy {
        11 => "Wi-Fi 7",
        10 if mhz >= 5925 => "Wi-Fi 6E",
        10 => "Wi-Fi 6",
        8 => "Wi-Fi 5",
        7 => "Wi-Fi 4",
        6 => "802.11g",
        5 => "802.11b",
        4 => "802.11a",
        _ => "",
    }
}

fn security_name(auth: i32) -> &'static str {
    match auth {
        1 => "Open",
        2 => "WEP",
        3 => "WPA-Enterprise",
        4 => "WPA-Personal",
        6 => "WPA2-Enterprise",
        7 => "WPA2-Personal",
        8 | 11 => "WPA3-Enterprise",
        9 => "WPA3-Personal",
        10 => "Enhanced Open",
        _ => "",
    }
}

/// Band and channel for a centre frequency.
pub fn band(mhz: u32) -> Option<(&'static str, u32)> {
    match mhz {
        2412..=2472 => Some(("2.4 GHz", (mhz - 2407) / 5)),
        2484 => Some(("2.4 GHz", 14)),
        5150..=5895 => Some(("5 GHz", (mhz - 5000) / 5)),
        5925..=7125 => Some(("6 GHz", (mhz - 5950) / 5)),
        _ => None,
    }
}

/// The Wi-Fi connection, if there is one.
pub fn wifi_link() -> Option<WifiLink> {
    let c = Client::open()?;
    for g in c.interfaces() {
        let mut size = 0u32;
        let mut data: *mut std::ffi::c_void = null_mut();
        let r = unsafe { WlanQueryInterface(c.0, &g, wlan_intf_opcode_current_connection, null(), &mut size, &mut data, null_mut()) };
        if r != 0 || data.is_null() {
            continue;
        }
        let ca = unsafe { &*(data as *const WLAN_CONNECTION_ATTRIBUTES) };
        let mut link = None;
        if ca.isState == wlan_interface_state_connected {
            let aa = &ca.wlanAssociationAttributes;
            let mut l = WifiLink {
                ssid: ssid_text(&aa.dot11Ssid),
                signal: aa.wlanSignalQuality,
                rx_mbps: aa.ulRxRate / 1000,
                tx_mbps: aa.ulTxRate / 1000,
                security: security_name(ca.wlanSecurityAttributes.dot11AuthAlgorithm as i32).to_string(),
                ..Default::default()
            };
            // The access point's frequency, from the scan list.
            let mut bss: *mut WLAN_BSS_LIST = null_mut();
            if unsafe { WlanGetNetworkBssList(c.0, &g, &aa.dot11Ssid, aa.dot11BssType, ca.wlanSecurityAttributes.bSecurityEnabled, null(), &mut bss) } == 0 && !bss.is_null() {
                let list = unsafe { std::slice::from_raw_parts((*bss).wlanBssEntries.as_ptr(), (*bss).dwNumberOfItems as usize) };
                if let Some(e) = list.iter().find(|e| e.dot11Bssid == aa.dot11Bssid) {
                    l.mhz = e.ulChCenterFrequency / 1000;
                }
                unsafe { WlanFreeMemory(bss as _) };
            }
            l.standard = standard_name(aa.dot11PhyType as i32, l.mhz).to_string();
            link = Some(l);
        }
        unsafe { WlanFreeMemory(data) };
        if link.is_some() {
            return link;
        }
    }
    None
}

/// Saved Wi-Fi networks and whether each joins by itself.
pub fn saved_networks() -> Vec<Saved> {
    let Some(c) = Client::open() else { return Vec::new() };
    let mut out: Vec<Saved> = Vec::new();
    for g in c.interfaces() {
        let mut list: *mut WLAN_PROFILE_INFO_LIST = null_mut();
        if unsafe { WlanGetProfileList(c.0, &g, null(), &mut list) } != 0 || list.is_null() {
            continue;
        }
        let items = unsafe { std::slice::from_raw_parts((*list).ProfileInfo.as_ptr(), (*list).dwNumberOfItems as usize) };
        for i in items {
            let name = wide_text(&i.strProfileName);
            if name.is_empty() || out.iter().any(|o| o.name == name) {
                continue;
            }
            let wname: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
            let mut xml: windows_sys::core::PWSTR = null_mut();
            let (mut flags, mut access) = (0u32, 0u32);
            let mut auto = true;
            if unsafe { WlanGetProfile(c.0, &g, wname.as_ptr(), null(), &mut xml, &mut flags, &mut access) } == 0 && !xml.is_null() {
                auto = !unsafe { wide_ptr(xml) }.contains("<connectionMode>manual</connectionMode>");
                unsafe { WlanFreeMemory(xml as _) };
            }
            out.push(Saved { name, auto });
        }
        unsafe { WlanFreeMemory(list as _) };
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

#[cfg(test)]
mod detail_tests {
    #[test]
    fn bands_and_channels() {
        assert_eq!(super::band(2437), Some(("2.4 GHz", 6)));
        assert_eq!(super::band(5180), Some(("5 GHz", 36)));
        assert_eq!(super::band(5955), Some(("6 GHz", 1)));
        assert_eq!(super::standard_name(10, 6000), "Wi-Fi 6E");
    }
}

// ----- changes that need administrator rights: the installed helper task -----

use crate::netreq::Request;

fn request_dir() -> std::path::PathBuf {
    let base = std::env::var_os("ProgramData").unwrap_or_else(|| "C:\\ProgramData".into());
    std::path::PathBuf::from(base).join("Hearth").join("network")
}

/// The installer set up the helper (not in the portable version).
pub fn helper_ready() -> bool {
    !crate::system::portable() && request_dir().is_dir()
}

/// Apply a change through the "Hearth Network" task (runs as SYSTEM) and
/// wait for its answer.
pub fn apply(req: &Request) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    crate::netreq::check(req)?;
    if !helper_ready() {
        return Err("needs the installed version of Hearth".into());
    }
    let id = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64);
    std::fs::write(request_dir().join("request.txt"), crate::netreq::render(id, req)).map_err(|e| format!("couldn't ask the helper ({e})"))?;
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    let ran = std::process::Command::new(std::path::PathBuf::from(root).join("System32").join("schtasks.exe"))
        .args(["/Run", "/TN", "Hearth Network"])
        .creation_flags(0x0800_0000)
        .output()
        .map_err(|e| e.to_string())?;
    if !ran.status.success() {
        return Err("the network helper isn't installed (reinstall Hearth)".into());
    }
    let result = request_dir().with_file_name("network-result").join("result.txt");
    let start = std::time::Instant::now();
    while start.elapsed() < std::time::Duration::from_secs(25) {
        std::thread::sleep(std::time::Duration::from_millis(300));
        let Ok(text) = std::fs::read_to_string(&result) else { continue };
        let mut lines = text.lines();
        if lines.next() != Some(&format!("id={id}")) {
            continue;
        }
        return match lines.next() {
            Some("ok") => Ok(()),
            Some(l) => Err(l.strip_prefix("error=").unwrap_or(l).to_string()),
            None => continue,
        };
    }
    Err("the network helper didn't answer".into())
}

/// Forget a saved Wi-Fi network: directly if Windows lets us, else through the helper.
pub fn forget(name: &str) -> Result<(), String> {
    if let Some(c) = Client::open() {
        let w: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
        let mut any = false;
        for g in c.interfaces() {
            any |= unsafe { WlanDeleteProfile(c.0, &g, w.as_ptr(), null()) } == 0;
        }
        if any {
            return Ok(());
        }
    }
    apply(&Request::Forget { ssid: name.to_string() })
}
