//! Settings › Network pages: what they show (adapter details, the Wi-Fi link)
//! and the IP settings being edited before Apply. main.rs draws the rows.

use std::net::Ipv4Addr;

use crate::net::{self, Adapter};
use crate::netreq::{self, Request};
use crate::quick;

/// Which adapter / saved network the pages are about, and the IP settings draft.
#[derive(Default)]
pub struct NetUi {
    /// Interface index of the adapter on the details and IP pages.
    pub adapter: u32,
    /// The saved Wi-Fi network on its own page.
    pub saved: String,
    pub draft: Option<Draft>,
}

/// IP settings as typed; checked on Apply.
#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    pub index: u32,
    pub name: String,
    pub dhcp: bool,
    pub ip: String,
    pub mask: String,
    pub gateway: String,
    pub dns_auto: bool,
    pub dns1: String,
    pub dns2: String,
}

/// The editable fields on the IP settings page (index into `Draft`).
pub const F_MODE: u8 = 0;
pub const F_IP: u8 = 1;
pub const F_MASK: u8 = 2;
pub const F_GATEWAY: u8 = 3;
pub const F_DNS_MODE: u8 = 4;
pub const F_DNS1: u8 = 5;
pub const F_DNS2: u8 = 6;

impl Draft {
    pub fn from(a: &Adapter) -> Draft {
        let v4: Vec<String> = a.dns.iter().filter(|d| d.parse::<Ipv4Addr>().is_ok()).cloned().collect();
        Draft {
            index: a.index,
            name: a.name.clone(),
            dhcp: a.dhcp,
            ip: a.ipv4.map(|(ip, _)| ip.to_string()).unwrap_or_default(),
            mask: a.ipv4.map(|(_, p)| netreq::mask(p).to_string()).unwrap_or_else(|| "255.255.255.0".into()),
            gateway: a.gateway.map(|g| g.to_string()).unwrap_or_default(),
            dns_auto: !a.dns_manual,
            dns1: v4.first().cloned().unwrap_or_default(),
            dns2: v4.get(1).cloned().unwrap_or_default(),
        }
    }

    pub fn field(&self, f: u8) -> &str {
        match f {
            F_IP => &self.ip,
            F_MASK => &self.mask,
            F_GATEWAY => &self.gateway,
            F_DNS1 => &self.dns1,
            F_DNS2 => &self.dns2,
            _ => "",
        }
    }

    /// Store a typed value; Err says why it can't be used.
    pub fn set_field(&mut self, f: u8, text: &str) -> Result<(), &'static str> {
        let t = text.trim();
        let optional = f == F_GATEWAY || f == F_DNS2;
        if t.is_empty() && optional {
            *self.slot(f) = String::new();
            return Ok(());
        }
        if f == F_MASK {
            let p = netreq::parse_prefix(t).ok_or("Enter a subnet mask like 255.255.255.0 (or 24)")?;
            self.mask = netreq::mask(p).to_string();
            return Ok(());
        }
        let ip: Ipv4Addr = t.parse().map_err(|_| "Enter an address like 192.168.1.20")?;
        *self.slot(f) = ip.to_string();
        Ok(())
    }

    fn slot(&mut self, f: u8) -> &mut String {
        match f {
            F_IP => &mut self.ip,
            F_MASK => &mut self.mask,
            F_GATEWAY => &mut self.gateway,
            F_DNS1 => &mut self.dns1,
            _ => &mut self.dns2,
        }
    }

    /// The request for the helper, checked.
    pub fn request(&self) -> Result<Request, &'static str> {
        let opt = |s: &str| s.parse::<Ipv4Addr>().ok();
        let r = Request::Ip {
            index: self.index,
            dhcp: self.dhcp,
            ip: if self.dhcp { None } else { Some(opt(&self.ip).ok_or("Enter an IP address")?) },
            prefix: netreq::parse_prefix(&self.mask).unwrap_or(24),
            gateway: if self.dhcp { None } else { opt(&self.gateway) },
            dns_auto: self.dns_auto,
            dns: if self.dns_auto { Vec::new() } else { [&self.dns1, &self.dns2].iter().filter_map(|s| opt(s)).collect() },
        };
        netreq::check(&r)?;
        Ok(r)
    }

    /// What Apply will do, in words for the toast.
    pub fn describe(&self) -> String {
        let ip = if self.dhcp { "automatic IP".to_string() } else { format!("IP {}", self.ip) };
        let dns = if self.dns_auto { "automatic DNS".to_string() } else { format!("DNS {}", [&self.dns1, &self.dns2].iter().filter(|s| !s.is_empty()).map(|s| s.as_str()).collect::<Vec<_>>().join(", ")) };
        format!("set {ip} and {dns} on {}", self.name)
    }
}

/// "1 Gbps", "866.7 Mbps".
pub fn speed(bps: u64) -> String {
    if bps == 0 {
        return "\u{2013}".into();
    }
    let mbps = bps as f64 / 1e6;
    if mbps >= 1000.0 {
        format!("{} Gbps", trim(mbps / 1000.0))
    } else {
        format!("{} Mbps", trim(mbps))
    }
}

fn trim(x: f64) -> String {
    let s = format!("{x:.1}");
    s.strip_suffix(".0").map(str::to_string).unwrap_or(s)
}

/// "in 23 h 5 min" until a Unix time.
fn until(t: i64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    let left = (t - now).max(0);
    let (d, h, m) = (left / 86400, left % 86400 / 3600, left % 3600 / 60);
    if d > 0 {
        format!("in {d} d {h} h")
    } else if h > 0 {
        format!("in {h} h {m} min")
    } else {
        format!("in {m} min")
    }
}

/// An adapter's kind, for the list and its page title.
pub fn kind(a: &Adapter) -> &'static str {
    if a.wifi {
        "Wi-Fi"
    } else {
        "Ethernet"
    }
}

/// The adapter list row's value: "Connected · 1 Gbps".
pub fn summary(a: &Adapter, q: &quick::State) -> String {
    if !a.up {
        return "Not connected".into();
    }
    match (&q.wifi_link, a.wifi) {
        (Some(w), true) => format!("{} \u{00B7} {}%", w.ssid, w.signal),
        _ if a.gateway.is_none() => "No internet".into(),
        _ => format!("Connected \u{00B7} {}", speed(a.speed)),
    }
}

pub fn adapter<'a>(q: &'a quick::State, index: u32) -> Option<&'a Adapter> {
    q.adapters.iter().find(|a| a.index == index)
}

/// Details rows for an adapter: (label, value). Blank values are left out.
pub fn details(a: &Adapter, q: &quick::State) -> Vec<(&'static str, String)> {
    let mut v: Vec<(&'static str, String)> = Vec::new();
    let status = if !a.up {
        "Not connected"
    } else if a.gateway.is_none() {
        "Connected, no internet"
    } else {
        "Connected"
    };
    v.push(("Status", status.into()));
    if a.wifi {
        if let Some(w) = q.wifi_link.as_ref().filter(|_| a.up) {
            v.push(("Network", w.ssid.clone()));
            v.push(("Signal", format!("{}%", w.signal)));
            if let Some((band, ch)) = net::band(w.mhz) {
                v.push(("Band", format!("{band} \u{00B7} channel {ch}")));
            }
            v.push(("Standard", w.standard.clone()));
            v.push(("Security", w.security.clone()));
            if w.rx_mbps > 0 {
                v.push(("Link rate (down / up)", format!("{} / {} Mbps", w.rx_mbps, w.tx_mbps)));
            }
        }
    } else if a.up {
        v.push(("Link speed", speed(a.speed)));
    }
    if let Some((ip, p)) = a.ipv4.filter(|_| a.up) {
        v.push(("IP address", ip.to_string()));
        v.push(("Subnet mask", format!("{} (/{p})", netreq::mask(p))));
    }
    v.push(("Gateway", a.gateway.map(|g| g.to_string()).unwrap_or_default()));
    let dns: Vec<&str> = a.dns.iter().map(String::as_str).filter(|d| !d.contains(':')).collect();
    v.push(("DNS servers", dns.join(", ")));
    v.push(("DNS assigned", if a.dns_manual { "Manually" } else { "Automatically" }.into()));
    v.push(("IP assigned", if a.dhcp { "Automatically (DHCP)" } else { "Manually" }.into()));
    if a.dhcp {
        v.push(("DHCP server", a.dhcp_server.map(|d| d.to_string()).unwrap_or_default()));
        v.push(("Lease ends", a.lease_expires.map(until).unwrap_or_default()));
    }
    if let Some(v6) = a.ipv6.first() {
        v.push(("IPv6 address", v6.to_string()));
    }
    v.push(("MAC address", a.mac.clone()));
    v.push(("Adapter", a.description.clone()));
    v.retain(|(_, x)| !x.is_empty());
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draft_fields_and_request() {
        let a = Adapter { index: 7, name: "Ethernet".into(), dhcp: true, ipv4: Some(("192.168.1.20".parse().unwrap(), 24)), gateway: Some("192.168.1.1".parse().unwrap()), dns: vec!["192.168.1.1".into(), "fe80::1".into()], ..Default::default() };
        let mut d = Draft::from(&a);
        assert_eq!((d.mask.as_str(), d.dns1.as_str(), d.dns2.as_str()), ("255.255.255.0", "192.168.1.1", ""));
        d.dhcp = false;
        assert!(d.set_field(F_MASK, "16").is_ok());
        assert_eq!(d.mask, "255.255.0.0");
        assert!(d.set_field(F_IP, "300.1.1.1").is_err());
        assert!(d.set_field(F_GATEWAY, "").is_ok());
        let Request::Ip { ip, prefix, gateway, .. } = d.request().unwrap() else { panic!() };
        assert_eq!((ip, prefix, gateway), (Some("192.168.1.20".parse().unwrap()), 16, None));
        assert_eq!(speed(2_500_000_000), "2.5 Gbps");
        assert_eq!(speed(866_700_000), "866.7 Mbps");
    }
}
