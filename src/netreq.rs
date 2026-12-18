//! Network change requests: written by the home screen, applied by the
//! "Hearth Network" helper task (`hearth.exe --apply-network`,
//! which runs as SYSTEM). Shared by both programs (the home screen includes
//! this file), so both check requests the same way.
//!
//! Anything on the PC can write a request, so every value is checked strictly
//! and the netsh command lines are built only from checked values: numbers,
//! IPv4 addresses, and network names without quotes or control characters.

#![allow(dead_code)] // each program uses its own half

use std::net::Ipv4Addr;

#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    /// An adapter's IPv4 address and DNS servers (by interface index).
    Ip {
        index: u32,
        dhcp: bool,
        ip: Option<Ipv4Addr>,
        prefix: u8,
        gateway: Option<Ipv4Addr>,
        dns_auto: bool,
        dns: Vec<Ipv4Addr>,
    },
    /// Remove a saved Wi-Fi network.
    Forget { ssid: String },
    /// Join a saved Wi-Fi network automatically when it's in range.
    AutoConnect { ssid: String, auto: bool },
}

/// A Wi-Fi network name that is safe to hand to netsh in quotes.
pub fn valid_ssid(s: &str) -> bool {
    !s.is_empty() && s.len() <= 32 && !s.chars().any(|c| c == '"' || c.is_control())
}

/// The subnet mask for a prefix length (24 → 255.255.255.0).
pub fn mask(prefix: u8) -> Ipv4Addr {
    let p = prefix.min(32) as u32;
    Ipv4Addr::from(if p == 0 { 0 } else { u32::MAX << (32 - p) })
}

/// A prefix length from "24", "/24" or "255.255.255.0".
pub fn parse_prefix(s: &str) -> Option<u8> {
    let s = s.trim().trim_start_matches('/');
    if let Ok(p) = s.parse::<u8>() {
        return (1..=32).contains(&p).then_some(p);
    }
    let m = u32::from(s.parse::<Ipv4Addr>().ok()?);
    let p = m.leading_ones();
    (p >= 1 && m.checked_shl(p).unwrap_or(0) == 0).then_some(p as u8)
}

fn in_subnet(a: Ipv4Addr, b: Ipv4Addr, prefix: u8) -> bool {
    let m = u32::from(mask(prefix));
    u32::from(a) & m == u32::from(b) & m
}

/// An address a PC can have on a network with this prefix.
pub fn usable_host(ip: Ipv4Addr, prefix: u8) -> bool {
    if ip.is_unspecified() || ip.is_loopback() || ip.is_multicast() || ip.is_broadcast() || ip.is_link_local() {
        return false;
    }
    if prefix >= 31 {
        return true;
    }
    let host = u32::from(ip) & !u32::from(mask(prefix));
    host != 0 && host != !u32::from(mask(prefix))
}

/// A DNS server address that makes sense.
fn usable_dns(ip: Ipv4Addr) -> bool {
    !(ip.is_unspecified() || ip.is_multicast() || ip.is_broadcast())
}

/// Why a request can't be applied, in words for the screen.
pub fn check(r: &Request) -> Result<(), &'static str> {
    match r {
        Request::Ip { index, dhcp, ip, prefix, gateway, dns_auto, dns } => {
            if *index == 0 {
                return Err("No network adapter chosen");
            }
            if !dhcp {
                let ip = ip.ok_or("Enter an IP address")?;
                if !(1..=32).contains(prefix) {
                    return Err("The subnet mask isn't valid");
                }
                if !usable_host(ip, *prefix) {
                    return Err("That IP address can't be used on this network");
                }
                if let Some(g) = gateway {
                    if *g == ip || !usable_host(*g, *prefix) || !in_subnet(*g, ip, *prefix) {
                        return Err("The gateway must be another address on the same network");
                    }
                }
            }
            if !dns_auto {
                if dns.is_empty() || dns.len() > 2 {
                    return Err("Enter one or two DNS servers");
                }
                if !dns.iter().all(|d| usable_dns(*d)) {
                    return Err("A DNS server address isn't valid");
                }
            }
            Ok(())
        }
        Request::Forget { ssid } | Request::AutoConnect { ssid, .. } => {
            if valid_ssid(ssid) {
                Ok(())
            } else {
                Err("That network name can't be changed here")
            }
        }
    }
}

/// The request file: `key=value` lines.
pub fn render(id: u64, r: &Request) -> String {
    let mut v = vec![format!("id={id}")];
    match r {
        Request::Ip { index, dhcp, ip, prefix, gateway, dns_auto, dns } => {
            v.push("op=ip".into());
            v.push(format!("index={index}"));
            v.push(format!("dhcp={}", u8::from(*dhcp)));
            if let Some(ip) = ip {
                v.push(format!("ip={ip}"));
            }
            v.push(format!("prefix={prefix}"));
            if let Some(g) = gateway {
                v.push(format!("gateway={g}"));
            }
            v.push(format!("dns_auto={}", u8::from(*dns_auto)));
            for d in dns {
                v.push(format!("dns={d}"));
            }
        }
        Request::Forget { ssid } => {
            v.push("op=forget".into());
            v.push(format!("ssid={ssid}"));
        }
        Request::AutoConnect { ssid, auto } => {
            v.push("op=auto".into());
            v.push(format!("ssid={ssid}"));
            v.push(format!("auto={}", u8::from(*auto)));
        }
    }
    v.join("\n") + "\n"
}

/// Read a request file; checked as well.
pub fn parse(text: &str) -> Result<(u64, Request), &'static str> {
    const BAD: &str = "The request wasn't understood";
    let mut id = None;
    let mut op = None;
    let (mut index, mut dhcp, mut ip, mut prefix, mut gateway, mut dns_auto, mut dns, mut ssid, mut auto) = (None, None, None, None, None, None, Vec::new(), None, None);
    let flag = |v: &str| match v {
        "1" => Ok(true),
        "0" => Ok(false),
        _ => Err(BAD),
    };
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        if line.is_empty() {
            continue;
        }
        let (k, v) = line.split_once('=').ok_or(BAD)?;
        match k {
            "id" => id = Some(v.parse::<u64>().map_err(|_| BAD)?),
            "op" => op = Some(v.to_string()),
            "index" => index = Some(v.parse::<u32>().map_err(|_| BAD)?),
            "dhcp" => dhcp = Some(flag(v)?),
            "ip" => ip = Some(v.parse::<Ipv4Addr>().map_err(|_| BAD)?),
            "prefix" => prefix = Some(v.parse::<u8>().map_err(|_| BAD)?),
            "gateway" => gateway = Some(v.parse::<Ipv4Addr>().map_err(|_| BAD)?),
            "dns_auto" => dns_auto = Some(flag(v)?),
            "dns" => dns.push(v.parse::<Ipv4Addr>().map_err(|_| BAD)?),
            "ssid" => ssid = Some(v.to_string()),
            "auto" => auto = Some(flag(v)?),
            _ => return Err(BAD),
        }
    }
    let id = id.ok_or(BAD)?;
    let r = match op.as_deref() {
        Some("ip") => Request::Ip {
            index: index.ok_or(BAD)?,
            dhcp: dhcp.ok_or(BAD)?,
            ip,
            prefix: prefix.ok_or(BAD)?,
            gateway,
            dns_auto: dns_auto.ok_or(BAD)?,
            dns,
        },
        Some("forget") => Request::Forget { ssid: ssid.ok_or(BAD)? },
        Some("auto") => Request::AutoConnect { ssid: ssid.ok_or(BAD)?, auto: auto.ok_or(BAD)? },
        _ => return Err(BAD),
    };
    check(&r)?;
    Ok((id, r))
}

/// The netsh command lines (everything after `netsh`) for a checked request.
pub fn netsh_lines(r: &Request) -> Vec<String> {
    match r {
        Request::Ip { index, dhcp, ip, prefix, gateway, dns_auto, dns } => {
            let mut v = Vec::new();
            match (dhcp, ip) {
                (false, Some(ip)) => v.push(format!(
                    "interface ipv4 set address name={index} source=static address={ip} mask={} gateway={}",
                    mask(*prefix),
                    gateway.map_or("none".to_string(), |g| g.to_string())
                )),
                _ => v.push(format!("interface ipv4 set address name={index} source=dhcp")),
            }
            if *dns_auto {
                v.push(format!("interface ipv4 set dnsservers name={index} source=dhcp"));
            } else {
                for (i, d) in dns.iter().enumerate() {
                    if i == 0 {
                        v.push(format!("interface ipv4 set dnsservers name={index} source=static address={d} register=primary validate=no"));
                    } else {
                        v.push(format!("interface ipv4 add dnsservers name={index} address={d} index={} validate=no", i + 1));
                    }
                }
            }
            v
        }
        Request::Forget { ssid } => vec![format!("wlan delete profile name=\"{ssid}\"")],
        Request::AutoConnect { ssid, auto } => {
            vec![format!("wlan set profileparameter name=\"{ssid}\" connectionmode={}", if *auto { "auto" } else { "manual" })]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> Ipv4Addr {
        s.parse().unwrap()
    }

    #[test]
    fn masks_and_prefixes() {
        assert_eq!(mask(24), ip("255.255.255.0"));
        assert_eq!(parse_prefix("255.255.255.0"), Some(24));
        assert_eq!(parse_prefix("/16"), Some(16));
        assert_eq!(parse_prefix("255.0.255.0"), None);
        assert_eq!(parse_prefix("33"), None);
    }

    #[test]
    fn round_trip_and_commands() {
        let r = Request::Ip { index: 12, dhcp: false, ip: Some(ip("192.168.1.50")), prefix: 24, gateway: Some(ip("192.168.1.1")), dns_auto: false, dns: vec![ip("1.1.1.1"), ip("8.8.8.8")] };
        let (id, back) = parse(&render(7, &r)).unwrap();
        assert_eq!((id, &back), (7, &r));
        let l = netsh_lines(&r);
        assert_eq!(l[0], "interface ipv4 set address name=12 source=static address=192.168.1.50 mask=255.255.255.0 gateway=192.168.1.1");
        assert!(l[2].contains("address=8.8.8.8 index=2"));
    }

    #[test]
    fn rejects_bad_requests() {
        // Gateway on another network, broadcast address, unknown keys, quotes in names.
        let req = |addr: &str, gw: Option<&str>| Request::Ip { index: 3, dhcp: false, ip: Some(ip(addr)), prefix: 24, gateway: gw.map(ip), dns_auto: true, dns: vec![] };
        assert!(check(&req("10.0.0.5", Some("10.0.1.1"))).is_err());
        assert!(check(&req("10.0.0.255", None)).is_err());
        assert!(check(&req("10.0.0.5", None)).is_ok());
        assert!(parse("id=1\nop=ip\nindex=3\ndhcp=1\nprefix=24\ndns_auto=1\nextra=x\n").is_err());
        assert!(parse("id=1\nop=forget\nssid=a\" & calc\n").is_err());
        assert!(parse("id=1\nop=forget\nssid=Home WiFi\n").is_ok());
    }
}
