//! LAN Spotify Connect receiver discovery and ZeroConf wake-up ported directly from Spotifast
//! (`src/zeroconf.rs`). Discovers `_spotify-connect._tcp.local.` over mDNS, probes `getInfo`, and
//! sends encrypted Diffie-Hellman + AES-192-ECB + AES-128-CTR + HMAC-SHA1 `addUser` credentials.

use std::collections::HashMap;
use std::net::IpAddr;
use std::time::{Duration, Instant};

use aes::cipher::{BlockEncrypt, KeyInit, KeyIvInit, StreamCipher};
use anyhow::{anyhow, bail, Context, Result};
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use hmac::{Hmac, Mac};
use librespot_core::diffie_hellman::DhLocalKeys;
use serde::Deserialize;
use sha1::{Digest, Sha1};

const SERVICE: &str = "_spotify-connect._tcp.local.";
const FIXED_IV: [u8; 16] = [253, 81, 222, 19, 70, 203, 45, 89, 141, 68, 210, 240, 93, 20, 76, 30];
const HTTP_TIMEOUT: Duration = Duration::from_secs(5);

type HmacSha1 = Hmac<Sha1>;
type Aes128Ctr = ctr::Ctr128BE<aes::Aes128>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receiver {
    pub name: String,
    pub device_id: Option<String>,
    pub device_type: String,
    pub address: IpAddr,
    pub port: u16,
    pub path: String,
}

impl Receiver {
    fn url(&self, query: &str) -> String {
        let host = match self.address {
            IpAddr::V6(address) => format!("[{address}]"),
            IpAddr::V4(address) => address.to_string(),
        };
        let path =
            if self.path.starts_with('/') { self.path.clone() } else { format!("/{}", self.path) };
        format!("http://{host}:{}{path}{query}", self.port)
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct Info {
    #[serde(rename = "deviceID", default)]
    pub device_id: String,
    #[serde(rename = "remoteName", default)]
    pub remote_name: String,
    #[serde(rename = "deviceType", default)]
    pub device_type: String,
    #[serde(rename = "publicKey", default)]
    pub public_key: String,
    #[serde(rename = "tokenType", default)]
    pub token_type: String,
    #[serde(rename = "activeUser", default)]
    pub active_user: String,
    #[serde(default)]
    pub version: String,
}

#[derive(Deserialize)]
struct AddUserReply {
    #[serde(default)]
    status: i64,
    #[serde(rename = "statusString", default)]
    status_string: String,
}

#[derive(Clone)]
pub struct ZeroConfCredentials {
    pub username: String,
    pub auth_type: i64,
    pub auth_data: Vec<u8>,
}

impl ZeroConfCredentials {
    pub fn from_playback(stored: &librespot_core::authentication::Credentials) -> Result<Self> {
        use protobuf::Enum;
        Ok(Self {
            username: stored
                .username
                .clone()
                .filter(|name| !name.is_empty())
                .context("playback account username is missing")?,
            auth_type: i64::from(stored.auth_type.value()),
            auth_data: stored.auth_data.clone(),
        })
    }
}

/// Discovers LAN Spotify Connect receivers via mDNS `_spotify-connect._tcp.local.` and probes
/// their `getInfo` endpoints concurrently.
pub async fn discover_and_resolve(http: &reqwest::Client, timeout: Duration) -> Vec<Receiver> {
    let raw =
        tokio::task::spawn_blocking(move || discover_blocking(timeout)).await.unwrap_or_default();
    let mut resolved = Vec::new();
    for mut r in raw {
        if let Ok(info) = get_info(http, &r).await {
            if !info.device_id.trim().is_empty() && !info.remote_name.trim().is_empty() {
                r.name = info.remote_name;
                r.device_id = Some(info.device_id);
                if !info.device_type.trim().is_empty() {
                    r.device_type = info.device_type;
                }
                resolved.push(r);
            }
        }
    }
    resolved.sort_by(|a, b| a.name.cmp(&b.name));
    resolved
}

fn discover_blocking(timeout: Duration) -> Vec<Receiver> {
    let Ok(daemon) = mdns_sd::ServiceDaemon::new() else {
        return Vec::new();
    };
    let Ok(events) = daemon.browse(SERVICE) else {
        let _ = daemon.shutdown();
        return Vec::new();
    };
    let deadline = Instant::now() + timeout;
    let mut found: HashMap<String, Receiver> = HashMap::new();
    while let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
        match events.recv_timeout(remaining) {
            Ok(mdns_sd::ServiceEvent::ServiceResolved(service)) => {
                let mut addresses: Vec<IpAddr> = service.get_addresses().iter().copied().collect();
                addresses.sort_by_key(|addr| addr.is_ipv6());
                let Some(address) = addresses.into_iter().find(|addr| match addr {
                    IpAddr::V6(v6) => !v6.is_unicast_link_local(),
                    IpAddr::V4(_) => true,
                }) else {
                    continue;
                };
                let path = service
                    .get_property_val_str("CPath")
                    .filter(|p| !p.is_empty())
                    .unwrap_or("/")
                    .to_string();
                let raw_name = service
                    .get_fullname()
                    .strip_suffix(SERVICE)
                    .unwrap_or(service.get_fullname())
                    .trim_end_matches('.');
                let name = unescape_instance(raw_name);
                let key = format!("{address}:{}:{path}", service.get_port());
                found.insert(
                    key,
                    Receiver {
                        name,
                        device_id: None,
                        device_type: "Speaker".to_string(),
                        address,
                        port: service.get_port(),
                        path,
                    },
                );
            }
            Ok(_) => {}
            Err(_) => break,
        }
    }
    let _ = daemon.shutdown();
    found.into_values().collect()
}

pub async fn get_info(http: &reqwest::Client, receiver: &Receiver) -> Result<Info> {
    let response = http
        .get(receiver.url("?action=getInfo"))
        .timeout(HTTP_TIMEOUT)
        .send()
        .await
        .context("receiver did not answer")?;
    if !response.status().is_success() {
        bail!("receiver answered {}", response.status());
    }
    response.json::<Info>().await.context("receiver sent an unreadable reply")
}

/// Transfers reusable Spotify credentials to a sleeping LAN receiver via ZeroConf `addUser`.
pub async fn add_user(
    http: &reqwest::Client,
    receiver: &Receiver,
    credentials: &ZeroConfCredentials,
    our_name: &str,
) -> Result<()> {
    let info = get_info(http, receiver).await?;
    let (blob, client_key) = login_blob(credentials, &info.device_id, &info.public_key)?;
    let our_device_id = hex(&Sha1::digest(our_name.as_bytes()));
    let form = [
        ("action", "addUser".to_string()),
        ("version", if info.version.is_empty() { "2.9.0".into() } else { info.version }),
        ("tokenType", "default".to_string()),
        ("clientKey", client_key),
        ("loginId", credentials.username.clone()),
        ("userName", credentials.username.clone()),
        ("blob", blob),
        ("deviceName", our_name.to_string()),
        ("deviceId", our_device_id),
    ];
    let response = http
        .post(receiver.url(""))
        .timeout(HTTP_TIMEOUT)
        .form(&form)
        .send()
        .await
        .context("receiver did not accept addUser")?;
    let reply: AddUserReply =
        response.json().await.context("receiver sent an unreadable addUser reply")?;
    if reply.status == 101 {
        return Ok(());
    }
    let detail = if reply.status_string.is_empty() {
        format!("status {}", reply.status)
    } else {
        reply.status_string
    };
    Err(anyhow!("receiver refused connection ({detail})"))
}

fn login_blob(
    credentials: &ZeroConfCredentials,
    receiver_device_id: &str,
    receiver_public_key: &str,
) -> Result<(String, String)> {
    let remote_key =
        BASE64.decode(receiver_public_key).context("receiver public key is malformed")?;
    if remote_key.is_empty() {
        bail!("receiver offered no public key");
    }

    let mut blob: Vec<u8> = Vec::new();
    write_int(&mut blob, 0x49);
    write_bytes(&mut blob, credentials.username.as_bytes());
    write_int(&mut blob, 0x50);
    write_int(&mut blob, credentials.auth_type as u32);
    write_int(&mut blob, 0x51);
    write_bytes(&mut blob, &credentials.auth_data);
    let padding = 16 - (blob.len() % 16) - 1;
    blob.extend(std::iter::repeat(0u8).take(padding));
    blob.push(padding as u8 + 1);
    let length = blob.len();
    for index in (0..=length.saturating_sub(0x11)).rev() {
        blob[length - index - 1] ^= blob[length - index - 0x11];
    }

    let secret = Sha1::digest(receiver_device_id.as_bytes());
    let mut derived = [0u8; 20];
    pbkdf2::pbkdf2_hmac::<Sha1>(&secret, credentials.username.as_bytes(), 0x100, &mut derived);
    let mut blob_key = Sha1::digest(derived).to_vec();
    blob_key.extend_from_slice(&[0, 0, 0, 20]);

    let cipher = aes::Aes192::new_from_slice(&blob_key)
        .map_err(|_| anyhow!("could not prepare credential cipher"))?;
    let mut encrypted_blob = blob;
    for chunk in encrypted_blob.chunks_exact_mut(16) {
        let block: &mut [u8; 16] = chunk.try_into().expect("16-byte block");
        cipher.encrypt_block(block.into());
    }
    let encoded_blob = BASE64.encode(&encrypted_blob);

    let keys = DhLocalKeys::random(&mut rand::rng());
    let shared = keys.shared_secret(&remote_key);
    let base_key = &Sha1::digest(&shared)[..16];
    let encryption_key = {
        let mut mac = <HmacSha1 as Mac>::new_from_slice(base_key).expect("HMAC key");
        mac.update(b"encryption");
        mac.finalize().into_bytes()
    };
    let mut encrypted = encoded_blob.into_bytes();
    let mut stream = Aes128Ctr::new_from_slices(&encryption_key[..16], &FIXED_IV)
        .map_err(|_| anyhow!("could not prepare transport cipher"))?;
    stream.apply_keystream(&mut encrypted);

    let checksum = {
        let checksum_key = {
            let mut mac = <HmacSha1 as Mac>::new_from_slice(base_key).expect("HMAC key");
            mac.update(b"checksum");
            mac.finalize().into_bytes()
        };
        let mut mac = <HmacSha1 as Mac>::new_from_slice(&checksum_key).expect("HMAC key");
        mac.update(&encrypted);
        mac.finalize().into_bytes()
    };

    let mut signed = FIXED_IV.to_vec();
    signed.extend_from_slice(&encrypted);
    signed.extend_from_slice(&checksum);
    Ok((BASE64.encode(signed), BASE64.encode(keys.public_key())))
}

fn unescape_instance(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut chars = name.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        let digits: String = chars.clone().take(3).collect();
        match digits.parse::<u8>() {
            Ok(byte) if digits.len() == 3 => {
                out.push(byte as char);
                chars.nth(2);
            }
            _ => out.push(c),
        }
    }
    out
}

fn write_int(out: &mut Vec<u8>, value: u32) {
    if value < 0x80 {
        out.push(value as u8);
    } else {
        out.push(0x80 | (value & 0x7F) as u8);
        out.push((value >> 7) as u8);
    }
}

fn write_bytes(out: &mut Vec<u8>, bytes: &[u8]) {
    write_int(out, bytes.len() as u32);
    out.extend_from_slice(bytes);
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
