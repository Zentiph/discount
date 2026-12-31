//! Makes the private links to a user's wrapped.
//!
//! The site is static, so instead of a login, each user's data is encrypted
//! with a token that's only in their link. Whatever builds the site makes the
//! same tokens from the same secret:
//!
//! - token: HMAC-SHA256 of `discount-wrapped:<guild ID>:<year>:<user ID>`, with
//!   the secret (as UTF-8 text) as the key, in lowercase hex
//! - link: `<site URL>/<year>#<token>`
//!
//! Browsers don't send what's after the `#` to the site's host. Since it
//! depends on the token alone, the site should find the user's file with a hash
//! of the token, and never put the token itself in a file name.

use std::fmt::Write;

use hmac::{Hmac, KeyInit, Mac};
use secrecy::{ExposeSecret, SecretString};
use serenity::all::{GuildId, UserId};
use sha2::Sha256;

/// The shortest secret to accept, since a guessed one gives access to everyone's
/// wrapped.
const MIN_SECRET_LENGTH: usize = 32;

/// Makes links to users' wrapped.
#[derive(Debug)]
pub struct WrappedLinks {
    site_url: String,
    secret: SecretString,
}
impl WrappedLinks {
    /// Create a new `WrappedLinks`.
    ///
    /// # Arguments
    ///
    /// - `site_url` (`&str`) - The address of the site.
    /// - `secret` (`SecretString`) - The secret to make tokens with.
    ///
    /// # Returns
    ///
    /// - `Result<Self, String>` - The link maker.
    ///
    /// # Errors
    ///
    /// * If the address doesn't start with `https://`, or has a `?` or `#`.
    /// * If the secret is too short.
    pub fn new(site_url: &str, secret: SecretString) -> Result<Self, String> {
        let is_valid = site_url
            .strip_prefix("https://")
            .is_some_and(|rest| !rest.is_empty())
            && !site_url.contains(['?', '#', ' ', '<', '>']);
        if !is_valid {
            return Err(format!(
                "site_url '{site_url}' must look like 'https://example.com'"
            ));
        }
        if secret.expose_secret().len() < MIN_SECRET_LENGTH {
            return Err(format!(
                "WRAPPED_SECRET must have at least {MIN_SECRET_LENGTH} characters"
            ));
        }
        Ok(Self {
            site_url: site_url.trim_end_matches('/').to_owned(),
            secret,
        })
    }

    /// Get the link to a user's wrapped. It's always the same for the same user.
    ///
    /// # Arguments
    ///
    /// - `guild` (`GuildId`) - The guild the wrapped is about.
    /// - `year` (`i32`) - The year the wrapped is about.
    /// - `user` (`UserId`) - The user.
    ///
    /// # Returns
    ///
    /// - `String` - The link. Anyone who has it can see the user's wrapped.
    pub fn link(&self, guild: GuildId, year: i32, user: UserId) -> String {
        let token = self.token(guild, year, user);
        format!("{}/{year}#{token}", self.site_url)
    }

    /// Get the token that a user's wrapped is encrypted with.
    fn token(&self, guild: GuildId, year: i32, user: UserId) -> String {
        let key = self.secret.expose_secret().as_bytes();
        let mut mac = Hmac::<Sha256>::new_from_slice(key)
            .expect("HMAC keys can have any length");
        mac.update(
            format!("discount-wrapped:{guild}:{year}:{user}").as_bytes(),
        );

        let mut token = String::new();
        for byte in mac.finalize().into_bytes() {
            write!(token, "{byte:02x}")
                .expect("writing to a string can't fail");
        }
        token
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &str = "0123456789abcdef0123456789abcdef";

    fn links(site_url: &str, secret: &str) -> Result<WrappedLinks, String> {
        WrappedLinks::new(site_url, secret.into())
    }

    // if this changes, every link that was given out stops working
    #[test]
    fn links_match_other_implementations() {
        for url in ["https://example.com", "https://example.com/"] {
            let link = links(url, SECRET).unwrap().link(
                GuildId::new(1),
                2026,
                UserId::new(3),
            );
            // made with Python's hmac module
            let token = "41b1e8f605cede8f1538b527b69970a5e211dbb0059ff19bf089a7734611e85f";
            assert_eq!(link, format!("https://example.com/2026#{token}"));
        }
    }

    #[test]
    fn tokens_are_unique() {
        let links = links("https://example.com", SECRET).unwrap();
        let other =
            self::links("https://example.com", &SECRET.replace('0', "1"))
                .unwrap();
        let token = |links: &WrappedLinks, guild, year, user| {
            links.token(GuildId::new(guild), year, UserId::new(user))
        };
        let base = token(&links, 1, 2026, 3);
        for different in [
            token(&links, 2, 2026, 3),
            token(&links, 1, 2025, 3),
            token(&links, 1, 2026, 4),
            token(&other, 1, 2026, 3),
        ] {
            assert_ne!(base, different);
        }
    }

    #[test]
    fn invalid_settings_are_rejected() {
        for url in [
            "",
            "example.com",
            "http://example.com",
            "https://",
            "https://a.b/#c",
        ] {
            assert!(links(url, SECRET).is_err(), "{url}");
        }
        assert!(links("https://example.com", "short").is_err());
    }

    #[test]
    fn secret_is_not_in_debug_output() {
        let links = links("https://example.com", SECRET).unwrap();
        assert!(!format!("{links:?}").contains(SECRET));
    }
}
