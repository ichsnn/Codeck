use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use jsonwebtoken::{DecodingKey, EncodingKey, Header, Validation};
use rand_core::OsRng;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use totp_rs::{Algorithm, Secret, TOTP};
use x25519_dalek::{PublicKey, SharedSecret, StaticSecret};

#[derive(Debug, Error)]
pub enum CryptoError {
    #[error("JWT error: {0}")]
    Jwt(#[from] jsonwebtoken::errors::Error),
    #[error("TOTP error: {0}")]
    Totp(String),
    #[error("system time error")]
    SystemTime,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Claims {
    pub device_id: String,
    pub device_name: String,
    pub iat: i64,
    pub exp: i64,
}

// ── X25519 Key Exchange ─────────────────────────────────────────

pub fn generate_keypair() -> (StaticSecret, PublicKey) {
    let secret = StaticSecret::random_from_rng(OsRng);
    let public = PublicKey::from(&secret);
    (secret, public)
}

pub fn derive_shared_secret(our_secret: &StaticSecret, their_public: &PublicKey) -> SharedSecret {
    our_secret.diffie_hellman(their_public)
}

// ── TOTP ────────────────────────────────────────────────────────

pub fn generate_totp_secret() -> String {
    let secret = Secret::generate_secret();
    secret.to_encoded().to_string()
}

fn make_totp(secret_b32: &str) -> Result<TOTP, CryptoError> {
    let secret_bytes = Secret::Encoded(secret_b32.to_string())
        .to_bytes()
        .map_err(|e| CryptoError::Totp(format!("invalid base32 secret: {e}")))?;

    TOTP::new(Algorithm::SHA1, 6, 1, 30, secret_bytes)
        .map_err(|e| CryptoError::Totp(format!("failed to create TOTP: {e}")))
}

pub fn generate_totp_code(secret_b32: &str) -> Result<String, CryptoError> {
    let totp = make_totp(secret_b32)?;
    let time = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| CryptoError::SystemTime)?
        .as_secs();
    Ok(totp.generate(time))
}

pub fn verify_totp_code(secret_b32: &str, code: &str) -> bool {
    let totp = match make_totp(secret_b32) {
        Ok(t) => t,
        Err(_) => return false,
    };
    let time = match std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
        Ok(d) => d.as_secs(),
        Err(_) => return false,
    };

    // Check current step and +-1 step (30s window each side)
    for offset in [-1i64, 0, 1] {
        let check_time = (time as i64 + offset * 30).max(0) as u64;
        if totp.generate(check_time) == code {
            return true;
        }
    }
    false
}

// ── JWT ─────────────────────────────────────────────────────────

pub fn generate_jwt_secret() -> String {
    let mut bytes = [0u8; 32];
    rand_core::OsRng.fill_bytes(&mut bytes);
    BASE64.encode(bytes)
}

// Need to bring in RngCore for fill_bytes
use rand_core::RngCore;

pub fn create_jwt(
    device_id: &str,
    device_name: &str,
    secret: &str,
) -> Result<String, CryptoError> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| CryptoError::SystemTime)?
        .as_secs() as i64;

    let claims = Claims {
        device_id: device_id.to_string(),
        device_name: device_name.to_string(),
        iat: now,
        exp: now + 30 * 24 * 60 * 60, // 30 days
    };

    let token = jsonwebtoken::encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(secret.as_bytes()),
    )?;
    Ok(token)
}

pub fn verify_jwt(token: &str, secret: &str) -> Result<Claims, CryptoError> {
    let data = jsonwebtoken::decode::<Claims>(
        token,
        &DecodingKey::from_secret(secret.as_bytes()),
        &Validation::default(),
    )?;
    Ok(data.claims)
}

/// Decode a JWT without verifying the signature — used to peek at the
/// device_id so we can look up the per-device secret from the database.
pub fn peek_jwt_device_id(token: &str) -> Result<String, CryptoError> {
    let mut validation = Validation::default();
    validation.insecure_disable_signature_validation();
    validation.validate_exp = false;

    let data = jsonwebtoken::decode::<Claims>(
        token,
        &DecodingKey::from_secret(&[]),
        &validation,
    )?;
    Ok(data.claims.device_id)
}

// ── Tests ───────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keypair_roundtrip() {
        let (secret_a, public_a) = generate_keypair();
        let (secret_b, public_b) = generate_keypair();

        let shared_a = derive_shared_secret(&secret_a, &public_b);
        let shared_b = derive_shared_secret(&secret_b, &public_a);

        assert_eq!(shared_a.as_bytes(), shared_b.as_bytes());
    }

    #[test]
    fn totp_generate_and_verify() {
        let secret = generate_totp_secret();
        let code = generate_totp_code(&secret).unwrap();
        assert_eq!(code.len(), 6);
        assert!(verify_totp_code(&secret, &code));
    }

    #[test]
    fn totp_wrong_code_rejected() {
        let secret = generate_totp_secret();
        assert!(!verify_totp_code(&secret, "000000"));
    }

    #[test]
    fn totp_invalid_secret_returns_false() {
        assert!(!verify_totp_code("not-valid-base32!!!", "123456"));
    }

    #[test]
    fn jwt_roundtrip() {
        let secret = generate_jwt_secret();
        let token = create_jwt("dev-123", "My Phone", &secret).unwrap();
        let claims = verify_jwt(&token, &secret).unwrap();

        assert_eq!(claims.device_id, "dev-123");
        assert_eq!(claims.device_name, "My Phone");
        assert!(claims.exp > claims.iat);
    }

    #[test]
    fn jwt_wrong_secret_rejected() {
        let secret = generate_jwt_secret();
        let token = create_jwt("dev-123", "My Phone", &secret).unwrap();

        let other_secret = generate_jwt_secret();
        assert!(verify_jwt(&token, &other_secret).is_err());
    }

    #[test]
    fn jwt_secret_generation_unique() {
        let s1 = generate_jwt_secret();
        let s2 = generate_jwt_secret();
        assert_ne!(s1, s2);
    }
}
