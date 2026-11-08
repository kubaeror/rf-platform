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

pub const MIN_PASSWORD_CHARS: usize = 12;
pub const MAX_PASSWORD_CHARS: usize = 128;

/// Enforce the password policy shared by every create/change/reset path.
///
/// Length is measured in characters, not bytes, so a 12-character non-ASCII
/// password is accepted. The username comparison is Unicode-aware and
/// case-insensitive. Passwords are never trimmed or logged.
pub fn validate_password(username: &str, password: &str) -> Result<(), ApiError> {
    if password.trim().is_empty() {
        return Err(ApiError::bad_request("password must not be blank"));
    }

    let length = password.chars().count();
    if !(MIN_PASSWORD_CHARS..=MAX_PASSWORD_CHARS).contains(&length) {
        return Err(ApiError::bad_request(format!(
            "password must be {MIN_PASSWORD_CHARS} to {MAX_PASSWORD_CHARS} characters"
        )));
    }

    if password.to_lowercase() == username.to_lowercase() {
        return Err(ApiError::bad_request(
            "password must not equal the username",
        ));
    }

    Ok(())
}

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
    use axum::response::IntoResponse;

    use super::*;

    #[test]
    fn password_policy_accepts_valid_password() {
        assert!(validate_password("alice", "correct horse battery").is_ok());
        assert!(
            validate_password("alice", "twelve chars").is_ok(),
            "exactly 12 characters must be accepted"
        );
        assert!(
            validate_password("alice", &"a".repeat(MAX_PASSWORD_CHARS)).is_ok(),
            "exactly 128 characters must be accepted"
        );
        assert!(
            validate_password("alice", " leading and trailing ").is_ok(),
            "whitespace inside a password is allowed as long as it is not blank"
        );
    }

    #[test]
    fn password_policy_rejects_short_password() {
        let error = validate_password("alice", "elevenchars").expect_err("11 chars must fail");
        assert_eq!(
            error.to_string(),
            format!("password must be {MIN_PASSWORD_CHARS} to {MAX_PASSWORD_CHARS} characters")
        );
        assert_eq!(error.into_response().status(), 400);
    }

    #[test]
    fn password_policy_rejects_long_password() {
        let error = validate_password("alice", &"a".repeat(MAX_PASSWORD_CHARS + 1))
            .expect_err("129 chars must fail");
        assert_eq!(
            error.to_string(),
            format!("password must be {MIN_PASSWORD_CHARS} to {MAX_PASSWORD_CHARS} characters")
        );
        assert_eq!(error.into_response().status(), 400);
    }

    #[test]
    fn password_policy_counts_length_in_characters_not_bytes() {
        let twelve_non_ascii = "ż".repeat(MIN_PASSWORD_CHARS);
        assert!(
            validate_password("alice", &twelve_non_ascii).is_ok(),
            "12 non-ASCII characters must be accepted even though they are more than 12 bytes"
        );

        let long_non_ascii = "ż".repeat(MAX_PASSWORD_CHARS + 1);
        let error = validate_password("alice", &long_non_ascii)
            .expect_err("129 non-ASCII characters must be rejected");
        assert_eq!(
            error.to_string(),
            format!("password must be {MIN_PASSWORD_CHARS} to {MAX_PASSWORD_CHARS} characters")
        );
    }

    #[test]
    fn password_policy_rejects_username() {
        let username = "longusername123";
        let error = validate_password(username, username)
            .expect_err("password equal to username must fail");
        assert_eq!(error.to_string(), "password must not equal the username");
        assert_eq!(error.into_response().status(), 400);

        let error = validate_password(username, "LONGUSERNAME123")
            .expect_err("username comparison must be case-insensitive");
        assert_eq!(error.to_string(), "password must not equal the username");
    }

    #[test]
    fn password_policy_rejects_username_case_insensitively_for_non_ascii() {
        let username = "zażółćgęśląjaźń";
        let uppercase = "ZAŻÓŁĆGĘŚLĄJAŹŃ";

        let error = validate_password(username, uppercase)
            .expect_err("a non-ASCII case variant of the username must fail");
        assert_eq!(error.to_string(), "password must not equal the username");
    }

    #[test]
    fn password_policy_rejects_blank() {
        let error = validate_password("alice", "").expect_err("empty password must fail");
        assert_eq!(error.to_string(), "password must not be blank");
        assert_eq!(error.into_response().status(), 400);

        let error = validate_password("alice", "            ")
            .expect_err("whitespace-only password must fail");
        assert_eq!(error.to_string(), "password must not be blank");
    }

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
