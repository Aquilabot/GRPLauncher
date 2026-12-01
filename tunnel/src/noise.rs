use crate::suite::{Accepted, Cipher, CipherError, CipherPair, ClientHandshake, Suite};
use blake2::{Blake2s256, Digest};
use chacha20poly1305::aead::{AeadInPlace, KeyInit};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce, Tag};
use std::sync::Arc;
use x25519_dalek::{PublicKey, StaticSecret};

const PROTOCOL_NAME: &[u8] = b"Noise_NK_25519_ChaChaPoly_BLAKE2s";
const PROLOGUE: &[u8] = b"grp-tunnel-v1";
const TAG_LEN: usize = 16;
const KEY_LEN: usize = 32;

pub fn generate_keypair() -> ([u8; KEY_LEN], [u8; KEY_LEN]) {
    let mut raw = [0u8; KEY_LEN];
    getrandom::getrandom(&mut raw).expect("os rng failed");
    let secret = StaticSecret::from(raw);
    let public = PublicKey::from(&secret);
    (secret.to_bytes(), public.to_bytes())
}

pub fn public_of(secret: &[u8; KEY_LEN]) -> [u8; KEY_LEN] {
    let s = StaticSecret::from(*secret);
    PublicKey::from(&s).to_bytes()
}

pub fn parse_key_hex(s: &str) -> Result<[u8; KEY_LEN], String> {
    let hex = s.trim();
    if hex.len() != KEY_LEN * 2 {
        return Err(format!("expected {} hex chars, got {}", KEY_LEN * 2, hex.len()));
    }
    let mut out = [0u8; KEY_LEN];
    for (i, chunk) in hex.as_bytes().chunks_exact(2).enumerate() {
        let hi = hex_nibble(chunk[0]).ok_or_else(|| "invalid hex character".to_string())?;
        let lo = hex_nibble(chunk[1]).ok_or_else(|| "invalid hex character".to_string())?;
        out[i] = (hi << 4) | lo;
    }
    Ok(out)
}

pub fn format_key_hex(key: &[u8; KEY_LEN]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(KEY_LEN * 2);
    for &b in key {
        s.push(DIGITS[(b >> 4) as usize] as char);
        s.push(DIGITS[(b & 0x0F) as usize] as char);
    }
    s
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn hash(parts: &[&[u8]]) -> [u8; 32] {
    let mut h = Blake2s256::new();
    for p in parts {
        h.update(p);
    }
    h.finalize().into()
}

fn hmac_blake2s(key: &[u8], data: &[&[u8]]) -> [u8; 32] {
    let mut k_block = [0u8; 64];
    if key.len() > 64 {
        let kh = hash(&[key]);
        k_block[..32].copy_from_slice(&kh);
    } else {
        k_block[..key.len()].copy_from_slice(key);
    }
    let mut ipad = [0x36u8; 64];
    let mut opad = [0x5Cu8; 64];
    for i in 0..64 {
        ipad[i] ^= k_block[i];
        opad[i] ^= k_block[i];
    }
    let mut inner = Blake2s256::new();
    inner.update(ipad);
    for part in data {
        inner.update(part);
    }
    let inner_hash: [u8; 32] = inner.finalize().into();
    let mut outer = Blake2s256::new();
    outer.update(opad);
    outer.update(inner_hash);
    outer.finalize().into()
}

fn hkdf2(ck: &[u8; 32], ikm: &[u8]) -> ([u8; 32], [u8; 32]) {
    let temp = hmac_blake2s(ck, &[ikm]);
    let out1 = hmac_blake2s(&temp, &[&[0x01]]);
    let out2 = hmac_blake2s(&temp, &[&out1, &[0x02]]);
    (out1, out2)
}

fn nonce_of(counter: u64) -> Nonce {
    let mut n = [0u8; 12];
    n[4..12].copy_from_slice(&counter.to_le_bytes());
    *Nonce::from_slice(&n)
}

struct SymmetricState {
    ck: [u8; 32],
    h: [u8; 32],
    k: Option<[u8; 32]>,
    n: u64,
}

impl SymmetricState {
    fn new(responder_static_pub: &[u8; 32]) -> Self {
        let h = hash(&[PROTOCOL_NAME]);
        let mut s = SymmetricState { ck: h, h, k: None, n: 0 };
        s.mix_hash(PROLOGUE);
        s.mix_hash(responder_static_pub);
        s
    }

    fn mix_hash(&mut self, data: &[u8]) {
        self.h = hash(&[&self.h, data]);
    }

    fn mix_key(&mut self, ikm: &[u8]) {
        let (ck, k) = hkdf2(&self.ck, ikm);
        self.ck = ck;
        self.k = Some(k);
        self.n = 0;
    }

    fn encrypt_and_hash(&mut self, plaintext: &[u8]) -> Vec<u8> {
        let ct = match self.k {
            Some(k) => {
                let cipher = ChaCha20Poly1305::new(Key::from_slice(&k));
                let mut buf = plaintext.to_vec();
                let tag = cipher
                    .encrypt_in_place_detached(&nonce_of(self.n), &self.h, &mut buf)
                    .expect("aead encrypt");
                self.n += 1;
                buf.extend_from_slice(&tag);
                buf
            }
            None => plaintext.to_vec(),
        };
        self.mix_hash(&ct);
        ct
    }

    fn decrypt_and_hash(&mut self, ciphertext: &[u8]) -> Result<Vec<u8>, String> {
        let pt = match self.k {
            Some(k) => {
                if ciphertext.len() < TAG_LEN {
                    return Err("noise message too short".into());
                }
                let (body, tag_bytes) = ciphertext.split_at(ciphertext.len() - TAG_LEN);
                let cipher = ChaCha20Poly1305::new(Key::from_slice(&k));
                let mut buf = body.to_vec();
                cipher
                    .decrypt_in_place_detached(&nonce_of(self.n), &self.h, &mut buf, Tag::from_slice(tag_bytes))
                    .map_err(|_| "noise authentication failed".to_string())?;
                self.n += 1;
                buf
            }
            None => ciphertext.to_vec(),
        };
        self.mix_hash(ciphertext);
        Ok(pt)
    }

    fn split(self) -> ([u8; 32], [u8; 32]) {
        hkdf2(&self.ck, &[])
    }
}

pub struct NoiseCipher {
    cipher: ChaCha20Poly1305,
}

impl NoiseCipher {
    pub fn new(key: [u8; 32]) -> Self {
        NoiseCipher { cipher: ChaCha20Poly1305::new(Key::from_slice(&key)) }
    }
}

impl Cipher for NoiseCipher {
    fn overhead(&self) -> usize {
        TAG_LEN
    }

    fn authenticates(&self) -> bool {
        true
    }

    fn seal(&self, aad: &[u8], counter: u64, plain: &[u8], out: &mut Vec<u8>) {
        let start = out.len();
        out.extend_from_slice(plain);
        let tag = self
            .cipher
            .encrypt_in_place_detached(&nonce_of(counter), aad, &mut out[start..])
            .expect("aead seal");
        out.extend_from_slice(&tag);
    }

    fn open(&self, aad: &[u8], counter: u64, sealed: &[u8], out: &mut Vec<u8>) -> Result<(), CipherError> {
        if sealed.len() < TAG_LEN {
            return Err(CipherError);
        }
        let (body, tag_bytes) = sealed.split_at(sealed.len() - TAG_LEN);
        let start = out.len();
        out.extend_from_slice(body);
        if self
            .cipher
            .decrypt_in_place_detached(&nonce_of(counter), aad, &mut out[start..], Tag::from_slice(tag_bytes))
            .is_err()
        {
            out.truncate(start);
            return Err(CipherError);
        }
        Ok(())
    }
}

pub struct NoiseNkClient {
    server_public: [u8; KEY_LEN],
    payload: Vec<u8>,
}

impl NoiseNkClient {
    pub fn new(server_public: [u8; KEY_LEN], payload: Vec<u8>) -> Self {
        NoiseNkClient { server_public, payload }
    }
}

struct PendingNoiseNk {
    state: SymmetricState,
    ephemeral: StaticSecret,
}

impl ClientHandshake for PendingNoiseNk {
    fn finish(mut self: Box<Self>, welcome: &[u8]) -> Result<CipherPair, String> {
        if welcome.len() != KEY_LEN + TAG_LEN {
            return Err(format!("bad noise welcome length {}", welcome.len()));
        }
        let mut re_bytes = [0u8; KEY_LEN];
        re_bytes.copy_from_slice(&welcome[..KEY_LEN]);
        let re_pub = PublicKey::from(re_bytes);
        self.state.mix_hash(&re_bytes);
        let dh_ee = self.ephemeral.diffie_hellman(&re_pub);
        if !dh_ee.was_contributory() {
            return Err("non-contributory server ephemeral key".into());
        }
        self.state.mix_key(dh_ee.as_bytes());
        self.state.decrypt_and_hash(&welcome[KEY_LEN..])?;
        let (k_c2s, k_s2c) = self.state.split();
        Ok(CipherPair { send: Box::new(NoiseCipher::new(k_c2s)), recv: Box::new(NoiseCipher::new(k_s2c)) })
    }
}

impl Suite for NoiseNkClient {
    fn name(&self) -> &'static str {
        "Noise_NK_25519_ChaChaPoly_BLAKE2s"
    }

    fn client_start(&self) -> Result<(Vec<u8>, Box<dyn ClientHandshake>), String> {
        let mut state = SymmetricState::new(&self.server_public);
        let mut raw = [0u8; KEY_LEN];
        getrandom::getrandom(&mut raw).map_err(|e| format!("rng failed: {}", e))?;
        let ephemeral = StaticSecret::from(raw);
        let e_pub = PublicKey::from(&ephemeral);
        let rs_pub = PublicKey::from(self.server_public);
        state.mix_hash(e_pub.as_bytes());
        let dh_es = ephemeral.diffie_hellman(&rs_pub);
        if !dh_es.was_contributory() {
            return Err("non-contributory server public key".into());
        }
        state.mix_key(dh_es.as_bytes());
        let enc_payload = state.encrypt_and_hash(&self.payload);
        let mut msg = Vec::with_capacity(KEY_LEN + enc_payload.len());
        msg.extend_from_slice(e_pub.as_bytes());
        msg.extend_from_slice(&enc_payload);
        Ok((msg, Box::new(PendingNoiseNk { state, ephemeral })))
    }

    fn server_accept(&self, _hello: &[u8]) -> Result<Accepted, String> {
        Err("client-only Noise NK suite cannot accept sessions".into())
    }
}

pub type PayloadVerifier = Arc<dyn Fn(&[u8]) -> Result<Option<String>, String> + Send + Sync>;

pub struct NoiseNkServer {
    secret: StaticSecret,
    public: [u8; KEY_LEN],
    verifier: Option<PayloadVerifier>,
}

impl NoiseNkServer {
    pub fn new(secret_bytes: [u8; KEY_LEN]) -> Self {
        let secret = StaticSecret::from(secret_bytes);
        let public = PublicKey::from(&secret).to_bytes();
        NoiseNkServer { secret, public, verifier: None }
    }

    pub fn with_verifier(mut self, verifier: PayloadVerifier) -> Self {
        self.verifier = Some(verifier);
        self
    }

    pub fn public_key(&self) -> [u8; KEY_LEN] {
        self.public
    }
}

impl Suite for NoiseNkServer {
    fn name(&self) -> &'static str {
        "Noise_NK_25519_ChaChaPoly_BLAKE2s"
    }

    fn client_start(&self) -> Result<(Vec<u8>, Box<dyn ClientHandshake>), String> {
        Err("server-only Noise NK suite cannot start client sessions".into())
    }

    fn server_accept(&self, hello: &[u8]) -> Result<Accepted, String> {
        if hello.len() < KEY_LEN + TAG_LEN {
            return Err("noise handshake missing or truncated (client may be in clear)".into());
        }
        let mut state = SymmetricState::new(&self.public);
        let mut re_bytes = [0u8; KEY_LEN];
        re_bytes.copy_from_slice(&hello[..KEY_LEN]);
        let re_pub = PublicKey::from(re_bytes);
        state.mix_hash(&re_bytes);
        let dh_es = self.secret.diffie_hellman(&re_pub);
        if !dh_es.was_contributory() {
            return Err("non-contributory client ephemeral key".into());
        }
        state.mix_key(dh_es.as_bytes());
        let payload = state.decrypt_and_hash(&hello[KEY_LEN..])?;
        let identity = match &self.verifier {
            Some(v) => v(&payload)?,
            None => None,
        };
        let mut raw = [0u8; KEY_LEN];
        getrandom::getrandom(&mut raw).map_err(|e| format!("rng failed: {}", e))?;
        let e_srv = StaticSecret::from(raw);
        let e_srv_pub = PublicKey::from(&e_srv);
        state.mix_hash(e_srv_pub.as_bytes());
        let dh_ee = e_srv.diffie_hellman(&re_pub);
        if !dh_ee.was_contributory() {
            return Err("non-contributory ee dh".into());
        }
        state.mix_key(dh_ee.as_bytes());
        let tag = state.encrypt_and_hash(&[]);
        let mut welcome = Vec::with_capacity(KEY_LEN + tag.len());
        welcome.extend_from_slice(e_srv_pub.as_bytes());
        welcome.extend_from_slice(&tag);
        let (k_c2s, k_s2c) = state.split();
        Ok(Accepted {
            welcome,
            ciphers: CipherPair { send: Box::new(NoiseCipher::new(k_s2c)), recv: Box::new(NoiseCipher::new(k_c2s)) },
            identity,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_hex_round_trip() {
        let (sec, pubk) = generate_keypair();
        assert_eq!(public_of(&sec), pubk);
        assert_eq!(parse_key_hex(&format_key_hex(&pubk)).unwrap(), pubk);
        assert!(parse_key_hex("abcd").is_err());
        assert!(parse_key_hex(&"zz".repeat(32)).is_err());
    }

    #[test]
    fn noise_nk_handshake_and_transport() {
        let (sec, pubk) = generate_keypair();
        let server = NoiseNkServer::new(sec).with_verifier(Arc::new(|p| {
            let s = std::str::from_utf8(p).map_err(|_| "bad utf8".to_string())?;
            if let Some((name, tok)) = s.split_once('.') {
                if tok == "valid-token" {
                    return Ok(Some(name.to_string()));
                }
            }
            Err("invalid token".into())
        }));
        let client = NoiseNkClient::new(pubk, b"alice.valid-token".to_vec());

        let (hello, pending) = client.client_start().unwrap();
        let accepted = server.server_accept(&hello).unwrap();
        assert_eq!(accepted.identity.as_deref(), Some("alice"));
        let client_ciphers = pending.finish(&accepted.welcome).unwrap();

        let mut sealed = Vec::new();
        client_ciphers.send.seal(b"hdr-c2s", 42, b"ping from client", &mut sealed);
        assert_eq!(sealed.len(), b"ping from client".len() + 16);
        let mut plain = Vec::new();
        accepted.ciphers.recv.open(b"hdr-c2s", 42, &sealed, &mut plain).unwrap();
        assert_eq!(plain, b"ping from client");

        let mut s_out = Vec::new();
        accepted.ciphers.send.seal(b"hdr-s2c", 7, b"pong from server", &mut s_out);
        let mut c_in = Vec::new();
        client_ciphers.recv.open(b"hdr-s2c", 7, &s_out, &mut c_in).unwrap();
        assert_eq!(c_in, b"pong from server");

        assert!(accepted.ciphers.recv.open(b"hdr-c2s", 43, &sealed, &mut Vec::new()).is_err());
        assert!(accepted.ciphers.recv.open(b"wrong!!", 42, &sealed, &mut Vec::new()).is_err());
        sealed[0] ^= 1;
        let mut partial = b"keep".to_vec();
        assert!(accepted.ciphers.recv.open(b"hdr-c2s", 42, &sealed, &mut partial).is_err());
        assert_eq!(partial, b"keep");
    }

    #[test]
    fn noise_nk_rejects_wrong_key_and_tampered_handshake() {
        let (sec, pubk) = generate_keypair();
        let (_, other_pub) = generate_keypair();
        let server = NoiseNkServer::new(sec);

        let wrong_client = NoiseNkClient::new(other_pub, Vec::new());
        let (bad_hello, _) = wrong_client.client_start().unwrap();
        assert!(server.server_accept(&bad_hello).is_err());

        let client = NoiseNkClient::new(pubk, Vec::new());
        let (hello, pending) = client.client_start().unwrap();
        let mut accepted = server.server_accept(&hello).unwrap();
        accepted.welcome[40] ^= 0xFF;
        assert!(pending.finish(&accepted.welcome).is_err());
    }

    #[test]
    fn noise_nk_rejects_bad_payload_from_verifier() {
        let (sec, pubk) = generate_keypair();
        let server = NoiseNkServer::new(sec).with_verifier(Arc::new(|_| Err("denied".into())));
        let client = NoiseNkClient::new(pubk, b"bob.bad".to_vec());
        let (hello, _) = client.client_start().unwrap();
        assert_eq!(server.server_accept(&hello).err().as_deref(), Some("denied"));
    }
}
