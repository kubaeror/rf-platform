use argon2::Argon2;
use argon2::password_hash::rand_core::OsRng;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};

use crate::error::ApiError;

/// Fixed Argon2id hash used only to equalize login timing.
///
/// It is not associated with any account and must never be used for
/// authentication. Verifying a supplied password against this hash keeps the
/// work performed for an unknown username comparable to a real account.
pub(crate) const DUMMY_PASSWORD_HASH: &str = "$argon2id$v=19$m=19456,t=2,p=1$5Z1kdkXj4o6kBzFMYlSVgA$NRqDTFOEVx53vwFHRceyuBAYKpF5bjc1NodI3D0amBc";

pub fn hash_password(password: &str) -> Result<String, ApiError> {
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|hash| hash.to_string())
        .map_err(|error| {
            tracing::error!(%error, "password hashing failed");
            ApiError::internal("failed to hash password")
        })
}

pub fn verify_password(hash: &str, password: &str) -> bool {
    let Ok(parsed) = PasswordHash::new(hash) else {
        return false;
    };

    Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dummy_hash_uses_default_argon2id_parameters() {
        let parsed = PasswordHash::new(DUMMY_PASSWORD_HASH).expect("dummy hash must parse");
        let argon2 = Argon2::default();
        let defaults = argon2.params();

        assert_eq!(
            parsed.algorithm.as_str(),
            "argon2id",
            "the dummy hash must use Argon2id"
        );
        assert_eq!(
            parsed.version,
            Some(0x13),
            "the dummy hash must declare Argon2 version 0x13"
        );
        assert_eq!(
            parsed.params.get_decimal("m"),
            Some(defaults.m_cost()),
            "the dummy hash memory cost must match Argon2::default()"
        );
        assert_eq!(
            parsed.params.get_decimal("t"),
            Some(defaults.t_cost()),
            "the dummy hash time cost must match Argon2::default()"
        );
        assert_eq!(
            parsed.params.get_decimal("p"),
            Some(defaults.p_cost()),
            "the dummy hash parallelism must match Argon2::default()"
        );
    }
}
