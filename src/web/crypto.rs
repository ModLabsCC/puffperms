//! Messages between the plugin and an open web editor are signed, so that nobody else can change
//! permissions. This is protocol 2 of LuckPerms: ECDSA with P-256 and SHA-256.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use p256::ecdsa::signature::{Signer, Verifier};
use p256::ecdsa::{Signature, SigningKey, VerifyingKey};
use p256::pkcs8::{DecodePublicKey, EncodePublicKey};
use serde_json::{Value, json};
use sha1::{Digest, Sha1};

use crate::core::random;

pub const PROTOCOL: u32 = 2;

/// The key of this server, which is new each time it starts
pub struct Key(SigningKey);

impl Key {
    pub fn random() -> Self {
        loop {
            // Nearly every number is a key
            if let Ok(key) = SigningKey::from_slice(&random::bytes::<32>()) {
                return Self(key);
            }
        }
    }

    #[cfg(test)]
    pub fn for_test(&self) -> Vec<u8> {
        random::hex(&self.0.to_bytes()).into_bytes()
    }

    #[cfg(test)]
    pub fn from_test(hex: &str) -> Self {
        let byte = |at: usize| u8::from_str_radix(&hex[at * 2..at * 2 + 2], 16).unwrap();
        let bytes: Vec<u8> = (0..32).map(byte).collect();
        Self(SigningKey::from_slice(&bytes).unwrap())
    }

    pub fn public(&self) -> String {
        encode(self.0.verifying_key())
    }

    /// Puts a message into a frame with its signature
    pub fn sign(&self, message: &Value) -> String {
        let message = message.to_string();
        let signature: Signature = self.0.sign(message.as_bytes());
        let signature = STANDARD.encode(signature.to_bytes());
        json!({"msg": message, "signature": signature}).to_string()
    }
}

fn encode(key: &VerifyingKey) -> String {
    p256::PublicKey::from(key)
        .to_public_key_der()
        .map(|der| STANDARD.encode(der.as_bytes()))
        .unwrap_or_default()
}

/// The key of a browser
#[derive(Clone, Debug, PartialEq)]
pub struct BrowserKey(VerifyingKey);

impl BrowserKey {
    pub fn parse(input: &str) -> Option<Self> {
        let der = STANDARD.decode(input).ok()?;
        VerifyingKey::from_public_key_der(&der).ok().map(Self)
    }

    /// What is saved about a trusted browser
    pub fn hash(&self) -> String {
        let der = STANDARD.decode(encode(&self.0)).unwrap_or_default();
        STANDARD.encode(Sha1::digest(der))
    }

    fn accepts(&self, message: &str, signature: &str) -> bool {
        STANDARD
            .decode(signature)
            .ok()
            .and_then(|bytes| Signature::from_slice(&bytes).ok())
            .is_some_and(|signature| self.0.verify(message.as_bytes(), &signature).is_ok())
    }
}

/// Takes a message out of its frame. Says whether the browser with this key signed it, too
pub fn open(frame: &str, key: Option<&BrowserKey>) -> Option<(Value, bool)> {
    let frame: Value = serde_json::from_str(frame).ok()?;
    let message = frame.get("msg")?.as_str()?;
    let signature = frame.get("signature")?.as_str()?;
    let accepted = key.is_some_and(|key| key.accepts(message, signature));
    Some((serde_json::from_str(message).ok()?, accepted))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_right_key_is_accepted() {
        let key = Key::random();
        let browser = BrowserKey::parse(&key.public()).unwrap();
        let message = json!({"type": "ping"});
        let frame = key.sign(&message);
        assert_eq!(open(&frame, Some(&browser)), Some((message.clone(), true)));
        assert_eq!(open(&frame, None), Some((message.clone(), false)));
        let other = BrowserKey::parse(&Key::random().public()).unwrap();
        assert_eq!(open(&frame, Some(&other)), Some((message, false)));
        let changed = frame.replace("ping", "pong");
        assert_eq!(open(&changed, Some(&browser)).unwrap().1, false);
        assert_eq!(open("{}", None), None);
        assert_eq!(BrowserKey::parse("AAAA"), None);
    }

    /// Made with the Web Crypto API of Node, like the website does it
    #[test]
    fn browsers_are_understood() {
        const KEY: &str = "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEqqBTxgmRM5OheAXCG+BJvxRD1d4o3hAqbY/nAEpeTkTvmLd9GmMeohAWwpa3UWbqyAgIH3/COaFa2vD/aoo5GQ==";
        const SIGNATURE: &str = "BT1cjrVEuC037gq69keqIc63jsbpQAjonsUvnIn2lc2tLs+8ZbgRbohh8CHV2Yqz3T3HjJyqf44aN9mryRP6ew==";
        let key = BrowserKey::parse(KEY).unwrap();
        assert_eq!(key.hash(), "PaebTPxndz9A2a50B+FfJ9EfhHQ=");
        assert!(key.accepts(r#"{"type":"ping"}"#, SIGNATURE));
        assert!(!key.accepts(r#"{"type":"pong"}"#, SIGNATURE));
    }
}
