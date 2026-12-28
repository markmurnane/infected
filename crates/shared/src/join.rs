//! What a client needs before it can open a WebTransport connection.
//!
//! The server hands this out over plain HTTP, on the same port number, once it
//! has checked the room code. The netcode private key never leaves the server.

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct JoinTicket {
    /// Hex SHA-256 of the server's current self-signed certificate.
    pub cert_digest: String,
    /// Hex netcode connect token, valid for a short time.
    pub token: String,
}

/// Room codes are typed by hand, so compare them forgivingly.
pub fn normalize_room(code: &str) -> String {
    code.trim().to_ascii_uppercase()
}

pub fn to_hex(bytes: &[u8]) -> String {
    use core::fmt::Write;
    bytes.iter().fold(String::with_capacity(bytes.len() * 2), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

pub fn from_hex(hex: &str) -> Option<Vec<u8>> {
    if !hex.is_ascii() || hex.len() % 2 != 0 {
        return None;
    }
    (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).ok()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_round_trips() {
        let bytes: Vec<u8> = (0..=255).collect();
        assert_eq!(from_hex(&to_hex(&bytes)), Some(bytes));
    }

    #[test]
    fn bad_hex_is_rejected() {
        assert_eq!(from_hex("abc"), None);
        assert_eq!(from_hex("zz"), None);
        assert_eq!(from_hex("é"), None);
    }

    #[test]
    fn room_codes_ignore_case_and_spaces() {
        assert_eq!(normalize_room(" abcd "), "ABCD");
    }
}
