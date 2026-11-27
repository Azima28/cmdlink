use std::fmt::Write as _;
use std::net::IpAddr;

use iroh::endpoint::Connection;
use iroh::TransportAddr;

pub const DISCONNECTED_JSON: &str = r#"{"connected":false}"#;

pub fn is_lan_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_private() || v4.is_loopback() || v4.is_link_local(),
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return v4.is_private() || v4.is_loopback() || v4.is_link_local();
            }
            let seg0 = v6.segments()[0];
            let is_link_local = (seg0 & 0xffc0) == 0xfe80;
            let is_unique_local = (seg0 & 0xfe00) == 0xfc00;
            v6.is_loopback() || is_link_local || is_unique_local
        }
    }
}

pub fn json_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out
}

pub fn format_path_json(kind: &str, rtt_ms: u64, addr: &str) -> String {
    format!(
        r#"{{"connected":true,"kind":"{}","rtt_ms":{},"addr":"{}"}}"#,
        json_escape(kind),
        rtt_ms,
        json_escape(addr)
    )
}

pub fn format_connection_path_info(conn: &Connection) -> String {
    if conn.close_reason().is_some() {
        return DISCONNECTED_JSON.to_string();
    }

    let paths = conn.paths();
    let chosen = paths
        .iter()
        .find(|p| p.is_selected())
        .or_else(|| paths.iter().find(|p| p.is_ip()))
        .or_else(|| paths.iter().next());

    let Some(path) = chosen else {
        return DISCONNECTED_JSON.to_string();
    };

    let rtt_ms = path.rtt().as_millis().min(u64::MAX as u128) as u64;
    let (kind, addr) = match path.remote_addr() {
        TransportAddr::Ip(sock_addr) => {
            let kind = if is_lan_ip(sock_addr.ip()) {
                "lan"
            } else {
                "direct"
            };
            (kind, sock_addr.to_string())
        }
        TransportAddr::Relay(url) => ("relay", url.to_string()),
        TransportAddr::Custom(custom) => ("direct", custom.to_string()),
        other => ("direct", other.to_string()),
    };

    format_path_json(kind, rtt_ms, &addr)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, Ipv6Addr};

    #[test]
    fn classifies_lan_and_direct_ips() {
        assert!(is_lan_ip(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 10))));
        assert!(is_lan_ip(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 5))));
        assert!(is_lan_ip(IpAddr::V4(Ipv4Addr::new(172, 16, 4, 2))));
        assert!(is_lan_ip(IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1))));
        assert!(is_lan_ip(IpAddr::V4(Ipv4Addr::new(169, 254, 1, 2))));

        assert!(!is_lan_ip(IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8))));
        assert!(!is_lan_ip(IpAddr::V4(Ipv4Addr::new(100, 64, 0, 1))));

        assert!(is_lan_ip(IpAddr::V6(Ipv6Addr::LOCALHOST)));
        assert!(is_lan_ip(IpAddr::V6("fe80::1".parse().unwrap())));
        assert!(is_lan_ip(IpAddr::V6("fd12:3456:789a::1".parse().unwrap())));
        assert!(is_lan_ip(IpAddr::V6("::ffff:192.168.1.42".parse().unwrap())));
        assert!(!is_lan_ip(IpAddr::V6("2001:4860:4860::8888".parse().unwrap())));
    }

    #[test]
    fn formats_and_escapes_path_json() {
        assert_eq!(
            format_path_json("lan", 3, "192.168.1.20:51234"),
            r#"{"connected":true,"kind":"lan","rtt_ms":3,"addr":"192.168.1.20:51234"}"#
        );
        assert_eq!(
            json_escape("a\"b\\c\nd"),
            "a\\\"b\\\\c\\nd"
        );
    }
}
