//! Hexadecimal encoding helpers used by wire protocols.

/// Decodes a hexadecimal string (upper or lower case) into bytes.
///
/// Returns `None` for odd lengths or non-hex characters.
#[must_use]
pub fn decode(value: &str) -> Option<Vec<u8>> {
    if value.len() % 2 != 0 {
        return None;
    }
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.chunks_exact(2) {
        let high = char::from(pair[0]).to_digit(16)?;
        let low = char::from(pair[1]).to_digit(16)?;
        let Ok(byte) = u8::try_from((high << 4) | low) else {
            return None;
        };
        decoded.push(byte);
    }
    Some(decoded)
}

/// Encodes bytes as a lowercase hexadecimal string.
#[must_use]
pub fn encode_lower(bytes: &[u8]) -> String {
    use std::fmt::Write;

    let mut encoded = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(encoded, "{byte:02x}");
    }
    encoded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        let bytes = [0x00, 0x0F, 0xA1, 0xFF];
        assert_eq!(encode_lower(&bytes), "000fa1ff");
        assert_eq!(decode("000FA1ff"), Some(bytes.to_vec()));
    }

    #[test]
    fn rejects_malformed_input() {
        assert_eq!(decode("abc"), None);
        assert_eq!(decode("zz"), None);
    }
}
