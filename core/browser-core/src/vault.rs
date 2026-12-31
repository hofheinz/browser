//! Encryption of sync files (see `docs/FORMAT.md`, section 5).
//!
//! A random 256-bit master key encrypts everything. It is stored on the server only wrapped by a key
//! derived from the user's password, or not at all if devices are joined by copying the key.

use argon2::{Algorithm, Argon2, Params, Version};
use base64::{Engine as _, prelude::BASE64_URL_SAFE_NO_PAD};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use hkdf::Hkdf;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use std::fmt;
use unicode_normalization::UnicodeNormalization;
use zeroize::Zeroizing;

pub const FORMAT_NAME: &str = "browser-vault";
pub const MAJOR: u32 = 1;

/// Name of the file that describes the vault.
pub const VAULT_FILE: &str = "vault.json";

const FILE_MAGIC: &[u8; 8] = b"brwsync\x01";
const NONCE: usize = 24;
const HEADER: usize = 8 + 16 + 4 + 8 + 8 + NONCE + 32;

/// Files are not decompressed beyond this size.
const MAX_PLAINTEXT: usize = 64 << 20;

type Key = Zeroizing<[u8; 32]>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VaultError {
    WrongPassword,
    /// The vault has no password; it can only be opened with its key.
    NoPassword,
    /// Not a vault, or damaged.
    Damaged,
    /// Belongs to another vault.
    OtherVault,
    /// Encrypted with an older or newer master key of this vault.
    OtherEpoch,
    TooNew,
    WeakPassword,
}

impl fmt::Display for VaultError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::WrongPassword => "wrong password",
            Self::NoPassword => "this vault has no password",
            Self::Damaged => "the file is damaged or was tampered with",
            Self::OtherVault => "the file belongs to another vault",
            Self::OtherEpoch => "the encryption key of the vault was changed",
            Self::TooNew => "written by a newer version; please update",
            Self::WeakPassword => "the password is too short",
        })
    }
}

impl std::error::Error for VaultError {}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Kdf {
    name: String,
    /// Memory in KiB, passes, lanes.
    m: u32,
    t: u32,
    p: u32,
    salt: String,
}

/// Contents of `vault.json`.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct VaultFile {
    format: String,
    major: u32,
    minor: u32,
    id: String,
    epoch: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    kdf: Option<Kdf>,
    /// Nonce and encrypted master key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    key: Option<String>,
}

/// Costs for new vaults. About half a second on a phone.
const COST: (u32, u32, u32) = if cfg!(test) { (19 * 1024, 1, 1) } else { (128 * 1024, 3, 1) };
/// Accepted when opening. The upper bounds keep a malicious server from exhausting memory.
const COST_RANGE: ((u32, u32), (u32, u32), (u32, u32)) = ((19 * 1024, 1024 * 1024), (1, 20), (1, 16));

/// Shortest accepted password, in characters.
pub const MIN_PASSWORD: usize = 10;

fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).expect("the system provides random numbers");
    bytes
}

fn b64(bytes: &[u8]) -> String {
    BASE64_URL_SAFE_NO_PAD.encode(bytes)
}

fn unb64<const N: usize>(text: &str) -> Option<[u8; N]> {
    BASE64_URL_SAFE_NO_PAD.decode(text).ok()?.try_into().ok()
}

fn derive(key: &[u8; 32], vault: &[u8; 16], purpose: &str) -> Key {
    let mut out = Zeroizing::new([0; 32]);
    Hkdf::<Sha256>::new(Some(vault), key)
        .expand(format!("browser-sync 1 {purpose}").as_bytes(), out.as_mut_slice())
        .expect("32 bytes is a valid length");
    out
}

fn password_key(password: &str, kdf: &Kdf) -> Result<Key, VaultError> {
    let salt: [u8; 16] = unb64(&kdf.salt).ok_or(VaultError::Damaged)?;
    let within = |v: u32, (low, high): (u32, u32)| (low..=high).contains(&v);
    let (m, t, p) = COST_RANGE;
    if kdf.name != "argon2id" || !within(kdf.m, m) || !within(kdf.t, t) || !within(kdf.p, p) {
        return Err(VaultError::TooNew);
    }
    let params = Params::new(kdf.m, kdf.t, kdf.p, Some(32)).map_err(|_| VaultError::Damaged)?;
    // The same password must work on every platform, however it composes accents.
    let password: Zeroizing<String> = Zeroizing::new(password.nfc().collect());
    let mut key = Zeroizing::new([0; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password.as_bytes(), &salt, key.as_mut_slice())
        .map_err(|_| VaultError::Damaged)?;
    Ok(key)
}

impl VaultFile {
    /// Everything but the encrypted key, so that none of it can be changed unnoticed.
    fn authenticated(&self) -> String {
        let kdf = self.kdf.as_ref().map_or(String::new(), |k| {
            format!("{} {} {} {} {}", k.name, k.m, k.t, k.p, k.salt)
        });
        format!("{} {} {} {} {kdf}", self.format, self.major, self.id, self.epoch)
    }

    fn parse(json: &str) -> Result<Self, VaultError> {
        let value: serde_json::Value = serde_json::from_str(json).map_err(|_| VaultError::Damaged)?;
        if value["format"] != FORMAT_NAME {
            return Err(VaultError::Damaged);
        }
        if value["major"].as_u64().is_none_or(|m| m > u64::from(MAJOR)) {
            return Err(VaultError::TooNew);
        }
        serde_json::from_value(value).map_err(|_| VaultError::Damaged)
    }
}

/// An opened vault: knows the master key.
#[derive(Clone)]
pub struct Vault {
    id: [u8; 16],
    epoch: u32,
    master: Key,
}

impl fmt::Debug for Vault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Vault({} epoch {})", b64(&self.id), self.epoch)
    }
}

/// What `vault.json` says without opening it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VaultInfo {
    pub id: String,
    pub epoch: u32,
    pub has_password: bool,
}

impl Vault {
    /// A new vault. Returns it and the contents of `vault.json`.
    pub fn create(password: Option<&str>) -> Result<(Self, String), VaultError> {
        let vault = Self { id: random(), epoch: 1, master: Zeroizing::new(random()) };
        let file = vault.file(password)?;
        Ok((vault, file))
    }

    pub fn info(json: &str) -> Result<VaultInfo, VaultError> {
        let f = VaultFile::parse(json)?;
        Ok(VaultInfo { id: f.id, epoch: f.epoch, has_password: f.kdf.is_some() })
    }

    pub fn open(json: &str, password: &str) -> Result<Self, VaultError> {
        let file = VaultFile::parse(json)?;
        let id: [u8; 16] = unb64(&file.id).ok_or(VaultError::Damaged)?;
        let (Some(kdf), Some(wrapped)) = (&file.kdf, &file.key) else {
            return Err(VaultError::NoPassword);
        };
        let wrapped: [u8; NONCE + 32 + 16] = unb64(wrapped).ok_or(VaultError::Damaged)?;
        let key = derive(&*password_key(password, kdf)?, &id, "wrap");
        let (nonce, sealed) = wrapped.split_at(NONCE);
        let master = Zeroizing::new(
            cipher(&key)
                .decrypt(
                    &nonce_of(nonce),
                    Payload { msg: sealed, aad: file.authenticated().as_bytes() },
                )
                .map_err(|_| VaultError::WrongPassword)?,
        );
        let master = Zeroizing::new(master.as_slice().try_into().map_err(|_| VaultError::Damaged)?);
        Ok(Self { id, epoch: file.epoch, master })
    }

    /// Contents of `vault.json` for this vault and a (new) password.
    pub fn file(&self, password: Option<&str>) -> Result<String, VaultError> {
        let mut file = VaultFile {
            format: FORMAT_NAME.into(),
            major: MAJOR,
            minor: 0,
            id: b64(&self.id),
            epoch: self.epoch,
            kdf: None,
            key: None,
        };
        if let Some(password) = password {
            if password.chars().count() < MIN_PASSWORD {
                return Err(VaultError::WeakPassword);
            }
            let (m, t, p) = COST;
            let kdf = Kdf { name: "argon2id".into(), m, t, p, salt: b64(&random::<16>()) };
            let key = derive(&*password_key(password, &kdf)?, &self.id, "wrap");
            file.kdf = Some(kdf);
            let nonce: [u8; NONCE] = random();
            let sealed = cipher(&key)
                .encrypt(
                    &nonce_of(&nonce),
                    Payload { msg: self.master.as_slice(), aad: file.authenticated().as_bytes() },
                )
                .expect("encryption of a short message");
            file.key = Some(b64(&[&nonce[..], &sealed].concat()));
        }
        let mut json = serde_json::to_string_pretty(&file).expect("plain data");
        json.push('\n');
        Ok(json)
    }

    /// The same vault with a new master key, after a device was lost. Files written before cannot
    /// be read with it.
    pub fn rotated(&self) -> Self {
        Self { id: self.id, epoch: self.epoch + 1, master: Zeroizing::new(random()) }
    }

    pub fn id(&self) -> String {
        b64(&self.id)
    }

    pub fn epoch(&self) -> u32 {
        self.epoch
    }

    /// The key as text, to join another device or to keep on this one. Secret.
    pub fn to_key(&self) -> Zeroizing<String> {
        let master = Zeroizing::new(b64(self.master.as_slice()));
        Zeroizing::new(format!("{FORMAT_NAME}-key:{MAJOR}:{}:{}:{}", b64(&self.id), self.epoch, *master))
    }

    pub fn from_key(text: &str) -> Result<Self, VaultError> {
        let parts: Vec<&str> = text.trim().split(':').collect();
        let [name, major, id, epoch, master] = parts[..] else {
            return Err(VaultError::Damaged);
        };
        if name != format!("{FORMAT_NAME}-key") {
            return Err(VaultError::Damaged);
        }
        if major != MAJOR.to_string() {
            return Err(VaultError::TooNew);
        }
        Ok(Self {
            id: unb64(id).ok_or(VaultError::Damaged)?,
            epoch: epoch.parse().map_err(|_| VaultError::Damaged)?,
            master: Zeroizing::new(unb64(master).ok_or(VaultError::Damaged)?),
        })
    }

    fn file_keys(&self, device: &[u8; 8]) -> (Key, Key) {
        let device = to_hex(device);
        (
            derive(&self.master, &self.id, &format!("file {} {device}", self.epoch)),
            derive(&self.master, &self.id, &format!("commit {} {device}", self.epoch)),
        )
    }

    /// Encrypts a snapshot as the file of `device`. `counter` must grow with every upload.
    pub fn seal(&self, device: &str, counter: u64, snapshot: &str) -> Vec<u8> {
        self.seal_with(device, counter, snapshot, random())
    }

    fn seal_with(&self, device: &str, counter: u64, snapshot: &str, nonce: [u8; NONCE]) -> Vec<u8> {
        let device = from_hex(device).expect("device IDs are 16 hexadecimal digits");
        let (key, commitment) = self.file_keys(&device);
        let mut out = Vec::new();
        out.extend(FILE_MAGIC);
        out.extend(self.id);
        out.extend(self.epoch.to_le_bytes());
        out.extend(device);
        out.extend(counter.to_le_bytes());
        out.extend(nonce);
        out.extend(*commitment);

        let compressed = miniz_oxide::deflate::compress_to_vec(snapshot.as_bytes(), 8);
        let mut plain = Zeroizing::new(Vec::with_capacity(padded(4 + compressed.len())));
        plain.extend((compressed.len() as u32).to_le_bytes());
        plain.extend(&compressed);
        plain.resize(padded(4 + compressed.len()), 0);

        let sealed = cipher(&key)
            .encrypt(&nonce_of(&nonce), Payload { msg: &plain, aad: &out })
            .expect("the message is far below the limit");
        out.extend(sealed);
        out
    }

    /// Decrypts the file of `device`. Returns its counter and the snapshot.
    pub fn unseal(&self, device: &str, file: &[u8]) -> Result<(u64, String), VaultError> {
        let device = from_hex(device).ok_or(VaultError::Damaged)?;
        let (header, sealed) = file.split_at_checked(HEADER).ok_or(VaultError::Damaged)?;
        if header[..7] != FILE_MAGIC[..7] {
            return Err(VaultError::Damaged);
        }
        if header[7] != FILE_MAGIC[7] {
            return Err(VaultError::TooNew);
        }
        if header[8..24] != self.id {
            return Err(VaultError::OtherVault);
        }
        if header[24..28] != self.epoch.to_le_bytes() {
            return Err(VaultError::OtherEpoch);
        }
        if header[28..36] != device {
            return Err(VaultError::Damaged);
        }
        let counter = u64::from_le_bytes(header[36..44].try_into().expect("8 bytes"));
        let nonce = &header[44..44 + NONCE];
        let (key, commitment) = self.file_keys(&device);
        // The commitment is not secret, it only ties the file to one key.
        if header[44 + NONCE..] != commitment[..] {
            return Err(VaultError::Damaged);
        }
        let plain = Zeroizing::new(
            cipher(&key)
                .decrypt(&nonce_of(nonce), Payload { msg: sealed, aad: header })
                .map_err(|_| VaultError::Damaged)?,
        );
        let (length, rest) = plain.split_first_chunk::<4>().ok_or(VaultError::Damaged)?;
        let compressed = rest.get(..u32::from_le_bytes(*length) as usize).ok_or(VaultError::Damaged)?;
        let text = miniz_oxide::inflate::decompress_to_vec_with_limit(compressed, MAX_PLAINTEXT)
            .map_err(|_| VaultError::Damaged)?;
        Ok((counter, String::from_utf8(text).map_err(|_| VaultError::Damaged)?))
    }
}

fn cipher(key: &Key) -> XChaCha20Poly1305 {
    XChaCha20Poly1305::new_from_slice(key.as_slice()).expect("32 bytes")
}

fn nonce_of(bytes: &[u8]) -> XNonce {
    XNonce::try_from(bytes).expect("24 bytes")
}

/// Padmé padding: hides the exact size, for at most 12% more data.
fn padded(length: usize) -> usize {
    let length = length.max(1024);
    let e = usize::BITS - 1 - length.leading_zeros();
    let s = u32::BITS - e.leading_zeros();
    let mask = (1usize << (e - s)) - 1;
    (length + mask) & !mask
}

/// A new device ID: 16 hexadecimal digits.
pub fn new_device_id() -> String {
    to_hex(&random::<8>())
}

fn to_hex(bytes: &[u8; 8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn from_hex(text: &str) -> Option<[u8; 8]> {
    if text.len() != 16 || !text.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) {
        return None;
    }
    Some(u64::from_str_radix(text, 16).ok()?.to_be_bytes())
}

/// Name of the file of a device.
pub fn file_name(device: &str) -> String {
    format!("dev-{device}.bin")
}

/// The device a file belongs to, or `None` if it is not one of ours.
pub fn device_of(file: &str) -> Option<&str> {
    file.strip_prefix("dev-")?.strip_suffix(".bin").filter(|d| from_hex(d).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEVICE: &str = "00112233aabbccdd";
    const PASSWORD: &str = "correct horse battery";

    #[test]
    fn opens_with_password_only() {
        let (vault, json) = Vault::create(Some(PASSWORD)).unwrap();
        let opened = Vault::open(&json, PASSWORD).unwrap();
        assert_eq!(*opened.to_key(), *vault.to_key());
        assert_eq!(Vault::open(&json, "correct horse batterz").unwrap_err(), VaultError::WrongPassword);
        assert_eq!(Vault::create(Some("short")).unwrap_err(), VaultError::WeakPassword);
        assert!(!json.contains(&b64(vault.master.as_slice())));
        assert!(!format!("{vault:?}").contains(&b64(vault.master.as_slice())));
    }

    #[test]
    fn composed_and_decomposed_passwords_are_equal() {
        let (_, json) = Vault::create(Some("Zu\u{308}rich am See")).unwrap();
        assert!(Vault::open(&json, "Z\u{fc}rich am See").is_ok());
    }

    #[test]
    fn header_of_the_vault_is_authenticated() {
        let (_, json) = Vault::create(Some(PASSWORD)).unwrap();
        for (from, to) in [("\"epoch\": 1", "\"epoch\": 2"), ("\"t\": 1", "\"t\": 2")] {
            assert!(json.contains(from));
            assert_eq!(Vault::open(&json.replace(from, to), PASSWORD).unwrap_err(), VaultError::WrongPassword);
        }
        // Costs outside the accepted range are refused before any work is done.
        for m in ["8", "4000000000"] {
            let changed = json.replace(&format!("\"m\": {}", COST.0), &format!("\"m\": {m}"));
            assert_eq!(Vault::open(&changed, PASSWORD).unwrap_err(), VaultError::TooNew);
        }
        assert_eq!(Vault::open("{}", PASSWORD).unwrap_err(), VaultError::Damaged);
        let newer = json.replace("\"major\": 1", "\"major\": 2");
        assert_eq!(Vault::open(&newer, PASSWORD).unwrap_err(), VaultError::TooNew);
    }

    #[test]
    fn new_password_keeps_the_key() {
        let (vault, _) = Vault::create(Some(PASSWORD)).unwrap();
        let json = vault.file(Some("another password")).unwrap();
        assert_eq!(*Vault::open(&json, "another password").unwrap().to_key(), *vault.to_key());
        assert!(Vault::open(&json, PASSWORD).is_err());
    }

    #[test]
    fn without_password() {
        let (vault, json) = Vault::create(None).unwrap();
        assert_eq!(Vault::open(&json, PASSWORD).unwrap_err(), VaultError::NoPassword);
        assert!(!Vault::info(&json).unwrap().has_password);
        let other = Vault::from_key(&vault.to_key()).unwrap();
        let file = vault.seal(DEVICE, 7, "text");
        assert_eq!(other.unseal(DEVICE, &file), Ok((7, "text".into())));
        assert!(Vault::from_key("browser-vault-key:2:a:1:b").is_err());
    }

    #[test]
    fn every_changed_byte_is_noticed() {
        let (vault, _) = Vault::create(None).unwrap();
        let file = vault.seal(DEVICE, 1, "hello");
        assert_eq!(vault.unseal(DEVICE, &file), Ok((1, "hello".into())));
        for i in 0..file.len() {
            let mut bad = file.clone();
            bad[i] ^= 1;
            assert!(vault.unseal(DEVICE, &bad).is_err(), "byte {i}");
        }
        for n in [0, 5, HEADER, file.len() - 1] {
            assert!(vault.unseal(DEVICE, &file[..n]).is_err());
        }
        // A server cannot pass off one device's file as another's.
        assert_eq!(vault.unseal("00112233aabbccde", &file), Err(VaultError::Damaged));
        let (other, _) = Vault::create(None).unwrap();
        assert_eq!(other.unseal(DEVICE, &file), Err(VaultError::OtherVault));
        assert_eq!(vault.rotated().unseal(DEVICE, &file), Err(VaultError::OtherEpoch));
    }

    #[test]
    fn size_reveals_little() {
        let (vault, _) = Vault::create(None).unwrap();
        assert_eq!(vault.seal(DEVICE, 1, "").len(), vault.seal(DEVICE, 1, &"abcdefgh".repeat(20)).len());
        for n in 1..200_000 {
            let p = padded(n);
            assert!(p >= n && (n < 1024 || p * 100 <= n * 112), "{n} -> {p}");
        }
    }

    #[test]
    fn device_names() {
        let id = new_device_id();
        assert_eq!(device_of(&file_name(&id)), Some(id.as_str()));
        for bad in ["vault.json", "dev-.bin", "dev-00112233AABBCCDD.bin", "dev-00112233aabbccdd.bin.tmp"] {
            assert_eq!(device_of(bad), None);
        }
    }

    /// `core/testdata/vault.json` is also checked by an independent implementation,
    /// `tools/dev/check_vault.py`.
    #[test]
    fn matches_the_test_vector() {
        let v: serde_json::Value = serde_json::from_str(include_str!("../../testdata/vault.json")).unwrap();
        let text = |k: &str| v[k].as_str().unwrap();
        let vault = Vault::open(&v["vault"].to_string(), text("password")).unwrap();
        assert_eq!(*vault.to_key(), text("key"));
        let file = BASE64_URL_SAFE_NO_PAD.decode(text("file")).unwrap();
        assert_eq!(vault.unseal(text("device"), &file), Ok((v["counter"].as_u64().unwrap(), text("snapshot").into())));
    }

    /// Writes a new test vector: `cargo test write_test_vector -- --ignored`
    #[test]
    #[ignore]
    fn write_test_vector() {
        let password = "Zu\u{308}rich, 10 characters";
        let (vault, json) = Vault::create(Some(password)).unwrap();
        let snapshot = crate::records::header()
            + "{\"c\":\"rule\",\"k\":\"* * 3p-frame\",\"v\":\"block\",\"t\":\"2026-12-31T18:00:00.000Z-0000\",\"d\":\"00112233aabbccdd\"}\n";
        let v = serde_json::json!({
            "password": password,
            "vault": serde_json::from_str::<serde_json::Value>(&json).unwrap(),
            "key": *vault.to_key(),
            "device": DEVICE,
            "counter": 42,
            "file": BASE64_URL_SAFE_NO_PAD.encode(vault.seal(DEVICE, 42, &snapshot)),
            "snapshot": snapshot,
        });
        std::fs::write("../testdata/vault.json", serde_json::to_string_pretty(&v).unwrap() + "\n").unwrap();
    }
}
