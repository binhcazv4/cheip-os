//! Wi-Fi through wpa_supplicant's control socket, for systems without
//! NetworkManager (the Arch session on the LG V50S: wpa_supplicant@wlan0
//! plus systemd-networkd). The shell talks to the socket itself: no process
//! is started and the password never shows on a command line.

use crate::system::WifiNet;
use std::path::Path;
use std::time::Duration;

const CTRL_DIR: &str = "/run/wpa_supplicant";

/// The interface wpa_supplicant controls (its socket in /run/wpa_supplicant)
fn iface() -> Option<String> {
    std::fs::read_dir(CTRL_DIR).ok()?.flatten().map(|e| e.file_name().to_string_lossy().to_string()).find(|n| n.starts_with("wl"))
}

/// wpa_supplicant runs here and NetworkManager does not: use this backend
pub fn available() -> bool {
    !Path::new("/usr/bin/nmcli").exists() && iface().is_some()
}

/// One request, one reply
#[cfg(unix)]
pub fn request(cmd: &str) -> Option<String> {
    use std::os::unix::net::UnixDatagram;
    let target = Path::new(CTRL_DIR).join(iface()?);
    // our own end of the socket pair: unique per thread and call
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let local = std::env::temp_dir().join(format!(
        "cheip-wpa-{}-{}",
        std::process::id(),
        N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let _ = std::fs::remove_file(&local);
    let sock = UnixDatagram::bind(&local).ok()?;
    let out = (|| {
        sock.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
        sock.connect(&target).ok()?;
        sock.send(cmd.as_bytes()).ok()?;
        let mut buf = vec![0u8; 16384];
        // unsolicited event messages start with '<': skip them
        for _ in 0..8 {
            let n = sock.recv(&mut buf).ok()?;
            let s = String::from_utf8_lossy(&buf[..n]).to_string();
            if !s.starts_with('<') {
                return Some(s);
            }
        }
        None
    })();
    let _ = std::fs::remove_file(&local);
    out
}

#[cfg(not(unix))]
pub fn request(_cmd: &str) -> Option<String> {
    None
}

fn ok(cmd: &str) -> bool {
    request(cmd).is_some_and(|r| r.trim() == "OK")
}

/// "key=value" lines of STATUS
fn status() -> Vec<(String, String)> {
    request("STATUS")
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.split_once('=').map(|(k, v)| (k.to_string(), v.to_string())))
        .collect()
}

fn status_of(key: &str) -> Option<String> {
    status().into_iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

/// wpa_supplicant prints SSIDs with \xNN escapes for anything not plain
pub fn unescape(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' && i + 1 < b.len() {
            match b[i + 1] {
                b'x' if i + 3 < b.len() => {
                    if let Ok(v) = u8::from_str_radix(&s[i + 2..i + 4], 16) {
                        out.push(v);
                        i += 4;
                        continue;
                    }
                    out.push(b[i]);
                    i += 1;
                }
                b'\\' | b'"' => {
                    out.push(b[i + 1]);
                    i += 2;
                }
                b'n' => {
                    out.push(b'\n');
                    i += 2;
                }
                _ => {
                    out.push(b[i]);
                    i += 1;
                }
            }
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).to_string()
}

/// dBm to the 0..100 signal NetworkManager would show
fn percent(dbm: i32) -> i32 {
    (2 * (dbm + 100)).clamp(0, 100)
}

/// SCAN_RESULTS: "bssid / frequency / signal level / flags / ssid", tab
/// separated after a header line. Same network on several access points:
/// the best signal. The connected one first, then by signal.
pub fn parse_scan(results: &str, current: Option<&str>) -> Vec<WifiNet> {
    let mut v: Vec<WifiNet> = Vec::new();
    for line in results.lines().skip(1) {
        let f: Vec<&str> = line.splitn(5, '\t').collect();
        if f.len() < 5 {
            continue;
        }
        let ssid = unescape(f[4]);
        if ssid.is_empty() || ssid.chars().all(|c| c == '\0') {
            continue;
        }
        let signal = percent(f[2].trim().parse().unwrap_or(-100));
        let secure = f[3].contains("WPA") || f[3].contains("RSN") || f[3].contains("WEP") || f[3].contains("SAE");
        let active = current == Some(ssid.as_str());
        match v.iter_mut().find(|n| n.ssid == ssid) {
            Some(n) => {
                n.signal = n.signal.max(signal);
                n.active |= active;
            }
            None => v.push(WifiNet { ssid, signal, secure, active }),
        }
    }
    v.sort_by(|a, b| b.active.cmp(&a.active).then(b.signal.cmp(&a.signal)));
    v
}

fn connected_ssid() -> Option<String> {
    if status_of("wpa_state").as_deref() != Some("COMPLETED") {
        return None;
    }
    status_of("ssid").map(|s| unescape(&s))
}

/// A fresh scan (ath10k scans fine while associated), then the results
pub fn scan() -> Vec<WifiNet> {
    if ok("SCAN") {
        // results come in after a few seconds
        std::thread::sleep(Duration::from_secs(4));
    }
    let cur = connected_ssid();
    parse_scan(&request("SCAN_RESULTS").unwrap_or_default(), cur.as_deref())
}

/// The SSID as wpa_supplicant wants it: hex, so any byte is safe
fn hex(s: &str) -> String {
    s.bytes().map(|b| format!("{b:02x}")).collect()
}

/// A password as a quoted string: printable ASCII without quotes or
/// backslashes, 8..63 characters (WPA-PSK); anything else is refused
fn psk_ok(p: &str) -> bool {
    (8..=63).contains(&p.len()) && p.bytes().all(|b| (0x20..0x7f).contains(&b) && b != b'"' && b != b'\\')
}

/// The saved network ids for this SSID (LIST_NETWORKS: id / ssid / bssid / flags)
fn saved_ids(ssid: &str) -> Vec<String> {
    request("LIST_NETWORKS")
        .unwrap_or_default()
        .lines()
        .skip(1)
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            (f.len() >= 2 && unescape(f[1]) == ssid).then(|| f[0].to_string())
        })
        .collect()
}

/// Join a network. Saved ones are reused; a new one is added and kept only
/// when the connection works. On failure the previous network comes back,
/// so a wrong password never leaves the phone offline.
pub fn connect(ssid: &str, password: &str) -> Result<(), String> {
    let before = connected_ssid();
    let saved = saved_ids(ssid);
    let id = if let (Some(id), true) = (saved.first(), password.is_empty()) {
        id.clone()
    } else {
        if !password.is_empty() && !psk_ok(password) {
            return Err("Wrong password".into());
        }
        let id = request("ADD_NETWORK").map(|r| r.trim().to_string()).filter(|r| r.parse::<u32>().is_ok()).ok_or("Connection failed")?;
        let set = ok(&format!("SET_NETWORK {id} ssid {}", hex(ssid)))
            && ok(&format!("SET_NETWORK {id} scan_ssid 1"))
            && if password.is_empty() {
                ok(&format!("SET_NETWORK {id} key_mgmt NONE"))
            } else {
                ok(&format!("SET_NETWORK {id} psk \"{password}\""))
            };
        if !set {
            ok(&format!("REMOVE_NETWORK {id}"));
            return Err("Connection failed".into());
        }
        id
    };
    let fresh = !saved.contains(&id);
    ok(&format!("SELECT_NETWORK {id}"));
    // up to 30 s to associate and finish the handshake
    let mut joined = false;
    let mut wrong = false;
    for _ in 0..30 {
        std::thread::sleep(Duration::from_secs(1));
        let st = status_of("wpa_state").unwrap_or_default();
        if st == "COMPLETED" && connected_ssid().as_deref() == Some(ssid) {
            joined = true;
            break;
        }
        // stuck in the 4-way handshake means the key was refused
        if st == "4WAY_HANDSHAKE" {
            wrong = true;
        }
    }
    // SELECT_NETWORK disabled every other network: all of them back on, so
    // the phone keeps roaming between the saved ones
    ok("ENABLE_NETWORK all");
    if joined {
        // old saved copies of this SSID go: the new password wins
        if fresh {
            for old in saved {
                ok(&format!("REMOVE_NETWORK {old}"));
            }
        }
        ok("SAVE_CONFIG");
        return Ok(());
    }
    if fresh {
        ok(&format!("REMOVE_NETWORK {id}"));
    }
    if before.is_some() {
        ok("REASSOCIATE");
    }
    Err(if wrong { "Wrong password".into() } else { "Connection failed".into() })
}

/// The Wi-Fi radio is on (not blocked in rfkill)
pub fn radio_on() -> bool {
    rfkill_wlan().iter().all(|d| std::fs::read_to_string(d.join("soft")).map(|v| v.trim() == "0").unwrap_or(true))
}

/// Wi-Fi radio on or off (rfkill): off also ends any SSH session over it
pub fn set_radio(on: bool) {
    for d in rfkill_wlan() {
        let _ = std::fs::write(d.join("soft"), if on { "0" } else { "1" });
    }
    if on {
        ok("REASSOCIATE");
    }
}

fn rfkill_wlan() -> Vec<std::path::PathBuf> {
    std::fs::read_dir("/sys/class/rfkill")
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| std::fs::read_to_string(p.join("type")).map(|t| t.trim() == "wlan").unwrap_or(false))
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_parse() {
        let s = "bssid / frequency / signal level / flags / ssid\n\
                 90:9a:4a:3b:cb:31\t2462\t-79\t[WPA2-PSK-CCMP][ESS]\tTP-Link_CB32\n\
                 90:9a:4a:3b:cb:32\t5240\t-60\t[WPA2-PSK-CCMP][ESS]\tTP-Link_CB32\n\
                 aa:bb:cc:dd:ee:ff\t2412\t-50\t[ESS]\tCaf\\xc3\\xa9 free\n\
                 11:22:33:44:55:66\t2412\t-40\t[WPA2-PSK-CCMP][ESS]\t\\x00\\x00\n";
        let v = parse_scan(s, Some("TP-Link_CB32"));
        assert_eq!(v.len(), 2);
        assert_eq!(v[0], WifiNet { ssid: "TP-Link_CB32".into(), signal: 80, secure: true, active: true });
        assert_eq!(v[1], WifiNet { ssid: "Café free".into(), signal: 100, secure: false, active: false });
    }

    #[test]
    fn password_rules() {
        assert!(psk_ok("12345678"));
        assert!(!psk_ok("short"));
        assert!(!psk_ok("has\"quote"));
        assert!(!psk_ok("back\\slash"));
    }

    #[test]
    fn hex_ssid() {
        assert_eq!(hex("TP"), "5450");
    }
}
