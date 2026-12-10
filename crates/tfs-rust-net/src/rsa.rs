//! RSA helpers for the game login block.
// C++ reference: `src/rsa.cpp` — **raw** RSA (`Integer` → `CalculateInverse` → 128-byte encode), not PKCS#1 unpadding.
// The `rsa` crate’s `Pkcs1v15Encrypt` decrypt strips padding and often fails against OTClient/TFS ciphertext.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use num_bigint_dig::BigUint;
use rsa::BoxedUint;
use rsa::PrivateKey;
use rsa::hazmat::rsa_decrypt_and_check;
use rsa::pkcs1::der::Decode;
use rsa::traits::PublicKeyParts;
use tfs_rust_common::error::{Result, TfsRustError};

/// Raw 1024-bit RSA block decrypt, matching `RSA::decrypt` in `src/rsa.cpp`.
///
/// CryptoPP `CalculateInverse` is raw modular exponentiation: `m^d mod n`, no PKCS#1 unpadding.
/// The `rsa` crate's hazmat primitive computes the same value in constant time, with fresh
/// base, exponent and modulus blinding per call and a CRT fault check, so the login
/// handshake leaks no timing about the private key (RUSTSEC-2023-0071).
pub fn decrypt(block: &[u8; 128], private_key: &PrivateKey) -> Result<Vec<u8>> {
    let n = private_key.n();
    let precision = n.as_ref().bits_precision();

    // OTClient sends the ciphertext as a big-endian 128-byte integer (CryptoPP Integer convention).
    let c = BoxedUint::from_be_slice(block.as_slice(), precision)
        .map_err(|_| TfsRustError::Protocol("RSA ciphertext does not fit the modulus".into()))?;
    if c >= *n.as_ref() {
        return Err(TfsRustError::Protocol("RSA ciphertext >= modulus".into()));
    }

    let m = rsa_decrypt_and_check(private_key, Some(&mut rand::rng()), &c)
        .map_err(|_| TfsRustError::Protocol("RSA decrypt failed".into()))?;

    let out = fixed_128_be(&m.to_be_bytes())
        .ok_or_else(|| TfsRustError::Protocol("RSA plaintext > 128 bytes".into()))?;

    if out[0] != 0 {
        return Err(TfsRustError::Protocol(
            "RSA plaintext does not start with 0x00 (wrong key?)".into(),
        ));
    }

    Ok(out.to_vec())
}

/// Raw 1024-bit RSA block encrypt: `m^e mod n`. Client side of [`decrypt`].
///
/// CryptoPP `Integer` encryption is raw modular exponentiation, not PKCS#1 padding.
pub fn encrypt(block: &[u8; 128], n: &BigUint, e: &BigUint) -> Result<[u8; 128]> {
    let m = BigUint::from_bytes_be(block.as_slice());
    if m >= *n {
        return Err(TfsRustError::Protocol("RSA plaintext >= modulus".into()));
    }
    let c = m.modpow(e, n);
    integer_to_fixed_128_be(&c)
        .ok_or_else(|| TfsRustError::Protocol("RSA ciphertext > 128 bytes".into()))
}

/// Modulus and public exponent from a PKCS#1 private key (`n`, `e`).
pub fn public_parts(key: &PrivateKey) -> (BigUint, BigUint) {
    let n = BigUint::from_bytes_be(&key.n().as_ref().to_be_bytes());
    let e = BigUint::from_bytes_be(&key.e().to_be_bytes());
    (n, e)
}

/// `Integer::Encode` to 128 bytes: fixed-width big-endian with leading zero bytes (`src/rsa.cpp`).
fn integer_to_fixed_128_be(m: &BigUint) -> Option<[u8; 128]> {
    fixed_128_be(&m.to_bytes_be())
}

/// Left-pads big-endian bytes to 128, after dropping leading zero bytes.
fn fixed_128_be(bytes: &[u8]) -> Option<[u8; 128]> {
    let first = bytes.iter().position(|&b| b != 0).unwrap_or(bytes.len());
    let bytes = &bytes[first..];
    if bytes.len() > 128 {
        return None;
    }
    let mut out = [0u8; 128];
    out[128 - bytes.len()..].copy_from_slice(bytes);
    Some(out)
}

/// PKCS#1 `BEGIN RSA PRIVATE KEY` PEM (same as TFS `key.pem`).
///
/// The stock OT key has unbalanced primes (513 and 511 bits), which the `rsa` crate's
/// encoded-key decoder refuses, so the components are decoded here and imported with
/// [`PrivateKey::from_components_with_wide_primes`]. The key is still fully validated.
pub fn private_key_from_pkcs1_pem(pem: &str) -> Result<PrivateKey> {
    let der = pem_body_der(pem)?;
    let key = rsa::pkcs1::RsaPrivateKeyRef::from_der(&der)
        .map_err(|_| TfsRustError::Protocol("RSA PKCS#1 DER parse failed".into()))?;
    if key.version() != rsa::pkcs1::Version::TwoPrime {
        return Err(TfsRustError::Protocol(
            "RSA key must have exactly two primes".into(),
        ));
    }

    let n_bytes = key.modulus.as_bytes();
    let bits = u32::try_from(n_bytes.len() * 8)
        .map_err(|_| TfsRustError::Protocol("RSA modulus too large".into()))?;
    let uint = |bytes: &[u8], bits: u32| {
        BoxedUint::from_be_slice(bytes, bits)
            .map_err(|_| TfsRustError::Protocol("RSA key component malformed".into()))
    };
    let e_bytes = key.public_exponent.as_bytes();
    let e_bits = u32::try_from(e_bytes.len() * 8)
        .map_err(|_| TfsRustError::Protocol("RSA exponent too large".into()))?;

    PrivateKey::from_components_with_wide_primes(
        uint(n_bytes, bits)?,
        uint(e_bytes, e_bits)?,
        uint(key.private_exponent.as_bytes(), bits)?,
        vec![
            uint(key.prime1.as_bytes(), bits)?,
            uint(key.prime2.as_bytes(), bits)?,
        ],
    )
    .map_err(|e| TfsRustError::Protocol(format!("RSA key rejected: {e}")))
}

/// Base64 body of a `BEGIN RSA PRIVATE KEY` block, tolerant of stray whitespace and CRLF.
fn pem_body_der(pem: &str) -> Result<Vec<u8>> {
    let mut b64 = String::new();
    let mut in_body = false;
    for line in pem.lines() {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        if t.starts_with("-----BEGIN RSA PRIVATE KEY") {
            in_body = true;
            continue;
        }
        if t.starts_with("-----END RSA PRIVATE KEY") {
            break;
        }
        if in_body {
            b64.push_str(t);
        }
    }
    STANDARD
        .decode(b64.as_bytes())
        .map_err(|_| TfsRustError::Protocol("PEM base64 decode failed".into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tfs_rust_common::{ProtocolCaps, ProtocolVersion};

    use crate::game_first_packet::{FirstClientPacket, LoginIdentity, parse_first_client_packet};

    fn workspace_key() -> PrivateKey {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../key.pem");
        let pem = std::fs::read_to_string(&path).expect("read key.pem");
        private_key_from_pkcs1_pem(&pem).expect("relaxed PEM load")
    }

    fn put_string(buf: &mut Vec<u8>, s: &str) {
        buf.extend_from_slice(&(s.len() as u16).to_le_bytes());
        buf.extend_from_slice(s.as_bytes());
    }

    fn rsa_plain_with_creds(xtea: [u32; 4], creds: &[u8]) -> [u8; 128] {
        let mut plain = [0xFFu8; 128];
        plain[0] = 0x00;
        for (i, w) in xtea.iter().enumerate() {
            let off = 1 + i * 4;
            plain[off..off + 4].copy_from_slice(&w.to_le_bytes());
        }
        assert!(creds.len() <= 111, "test creds must fit in RSA block");
        plain[17..17 + creds.len()].copy_from_slice(creds);
        plain
    }

    #[test]
    fn encrypt_decrypt_roundtrip() {
        let key = workspace_key();
        let (n, e) = public_parts(&key);
        let mut plain = [0xFFu8; 128];
        plain[0] = 0x00;
        for (i, b) in (1u8..=16).enumerate() {
            plain[1 + i] = b;
        }
        let cipher = encrypt(&plain, &n, &e).expect("encrypt");
        assert_ne!(cipher, plain);
        let back = decrypt(&cipher, &key).expect("decrypt");
        assert_eq!(back.as_slice(), plain.as_slice());
    }

    #[test]
    fn encrypt_login_body_parses_772() {
        let key = workspace_key();
        let (n, e) = public_parts(&key);
        let xtea = [0x1111_1111, 0x2222_2222, 0x3333_3333, 0x4444_4444];
        let mut creds = Vec::new();
        creds.extend_from_slice(&1u32.to_le_bytes());
        put_string(&mut creds, "1");
        let rsa_plain = rsa_plain_with_creds(xtea, &creds);
        let cipher = encrypt(&rsa_plain, &n, &e).expect("encrypt");

        let mut body = Vec::with_capacity(17 + 128);
        body.push(0x01);
        body.extend_from_slice(&1u16.to_le_bytes());
        body.extend_from_slice(&772u16.to_le_bytes());
        body.extend_from_slice(&[0u8; 12]);
        body.extend_from_slice(&cipher);

        let caps = ProtocolCaps::for_version(ProtocolVersion::V772);
        match parse_first_client_packet(&body, &key, &caps).expect("parse login") {
            FirstClientPacket::Login {
                xtea_key,
                identity,
                password,
                operating_system,
                ..
            } => {
                assert_eq!(xtea_key, xtea);
                assert_eq!(identity, LoginIdentity::AccountNumber(1));
                assert_eq!(password, "1");
                assert_eq!(operating_system, 1);
            }
            other @ FirstClientPacket::Game(_) => panic!("expected Login, got {other:?}"),
        }
    }

    #[test]
    fn encrypt_game_body_parses_772() {
        let key = workspace_key();
        let (n, e) = public_parts(&key);
        let xtea = [9u32, 8, 7, 6];
        let mut creds = Vec::new();
        creds.push(0);
        creds.extend_from_slice(&1u32.to_le_bytes());
        put_string(&mut creds, "Test");
        put_string(&mut creds, "1");
        let rsa_plain = rsa_plain_with_creds(xtea, &creds);
        let cipher = encrypt(&rsa_plain, &n, &e).expect("encrypt");

        let mut body = Vec::with_capacity(5 + 128);
        body.push(0x0A);
        body.extend_from_slice(&1u16.to_le_bytes());
        body.extend_from_slice(&772u16.to_le_bytes());
        body.extend_from_slice(&cipher);

        let caps = ProtocolCaps::for_version(ProtocolVersion::V772);
        match parse_first_client_packet(&body, &key, &caps).expect("parse game") {
            FirstClientPacket::Game(g) => {
                assert_eq!(g.xtea_key, xtea);
                assert_eq!(g.identity, LoginIdentity::AccountNumber(1));
                assert_eq!(g.character_name, "Test");
                assert_eq!(g.password, "1");
                assert_eq!(g.operating_system, 1);
            }
            other @ FirstClientPacket::Login { .. } => panic!("expected Game, got {other:?}"),
        }
    }

    /// The blinded constant-time decrypt must equal the raw `c^d mod n` that TFS and the
    /// 7.72 client use (CryptoPP `CalculateInverse`), for every ciphertext below the modulus.
    #[test]
    fn decrypt_matches_raw_modpow() {
        use rsa::traits::PrivateKeyParts;

        let key = workspace_key();
        let (n, e) = public_parts(&key);
        let d = BigUint::from_bytes_be(&key.d().to_be_bytes());
        let mut seed = 0x1234_5678_9abc_def0_u64;
        for round in 0..100 {
            let mut plain = [0u8; 128];
            for b in plain.iter_mut().skip(1) {
                seed = seed
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1_442_695_040_888_963_407);
                *b = (seed >> 56) as u8;
            }
            if round % 3 == 0 {
                // Short plaintexts exercise the leading-zero padding of the output.
                plain[1..40].fill(0);
            }
            let cipher = encrypt(&plain, &n, &e).expect("encrypt");
            let raw = BigUint::from_bytes_be(&cipher).modpow(&d, &n);
            let expected = integer_to_fixed_128_be(&raw).expect("fits");
            assert_eq!(expected, plain, "raw modpow round {round}");
            assert_eq!(
                decrypt(&cipher, &key).expect("decrypt"),
                plain.to_vec(),
                "round {round}"
            );
        }
    }

    #[test]
    fn decrypt_refuses_ciphertext_at_or_above_modulus() {
        let key = workspace_key();
        let (n, _) = public_parts(&key);
        let n_block = integer_to_fixed_128_be(&n).expect("1024-bit modulus");
        assert!(decrypt(&n_block, &key).is_err());
        assert!(decrypt(&[0xFF; 128], &key).is_err());
    }

    #[test]
    fn decrypt_of_tampered_block_never_returns_the_plaintext() {
        let key = workspace_key();
        let (n, e) = public_parts(&key);
        let mut plain = [0x42u8; 128];
        plain[0] = 0;
        let mut cipher = encrypt(&plain, &n, &e).expect("encrypt");
        cipher[127] ^= 1;
        if let Ok(out) = decrypt(&cipher, &key) {
            assert_ne!(out, plain.to_vec());
        }
    }
}
