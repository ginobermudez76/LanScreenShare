//! .NET GUID interoperability.
//!
//! `System.Guid.ToByteArray()` does not store a GUID in canonical order: the
//! first three groups are little-endian, while the last eight bytes keep
//! their order. Protocol frames that carry GUIDs as 16 raw bytes (LSAT
//! attachment frames, LSFT chunk payloads) must convert explicitly to stay
//! interoperable with the .NET binaries.
//!
//! Supported text forms are the ones `Guid.TryParse` accepts for `N`, `D`,
//! `B` and `P`; the `X` form is not supported.

use crate::hex;

/// Parses a GUID text form into the 16 bytes written by .NET.
#[must_use]
pub fn parse(value: &str) -> Option<[u8; 16]> {
    let trimmed = value.trim();
    let inner = trimmed
        .strip_prefix('{')
        .and_then(|rest| rest.strip_suffix('}'))
        .or_else(|| {
            trimmed
                .strip_prefix('(')
                .and_then(|rest| rest.strip_suffix(')'))
        })
        .unwrap_or(trimmed);

    let joined = if inner.len() == 36 {
        let groups: Vec<&str> = inner.split('-').collect();
        let lengths: Vec<usize> = groups.iter().map(|group| group.len()).collect();
        if lengths != [8, 4, 4, 4, 12] {
            return None;
        }
        groups.concat()
    } else if inner.len() == 32 {
        inner.to_owned()
    } else {
        return None;
    };

    let canonical: [u8; 16] = hex::decode(&joined)?.try_into().ok()?;

    Some([
        canonical[3],
        canonical[2],
        canonical[1],
        canonical[0],
        canonical[5],
        canonical[4],
        canonical[7],
        canonical[6],
        canonical[8],
        canonical[9],
        canonical[10],
        canonical[11],
        canonical[12],
        canonical[13],
        canonical[14],
        canonical[15],
    ])
}

/// Formats the 16 .NET bytes as the canonical lowercase `D` form.
#[must_use]
pub fn format(wire: &[u8; 16]) -> String {
    use std::fmt::Write;

    let canonical = [
        wire[3], wire[2], wire[1], wire[0], wire[5], wire[4], wire[7], wire[6], wire[8], wire[9],
        wire[10], wire[11], wire[12], wire[13], wire[14], wire[15],
    ];

    let mut formatted = String::with_capacity(36);
    for (index, byte) in canonical.iter().enumerate() {
        if matches!(index, 4 | 6 | 8 | 10) {
            formatted.push('-');
        }
        let _ = write!(formatted, "{byte:02x}");
    }
    formatted
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    const GUID: &str = "12345678-90ab-cdef-1234-567890abcdef";

    #[test]
    fn dotnet_byte_order_is_preserved() {
        // uuid.UUID(GUID).bytes_le in Python.
        assert_eq!(
            parse(GUID),
            Some([
                0x78, 0x56, 0x34, 0x12, 0xab, 0x90, 0xef, 0xcd, 0x12, 0x34, 0x56, 0x78, 0x90, 0xab,
                0xcd, 0xef
            ])
        );
    }

    #[test]
    fn round_trips_all_supported_forms() {
        let wire = parse(GUID).unwrap();
        assert_eq!(format(&wire), GUID);
        for variant in [
            GUID.replace('-', ""),
            format!("{{{GUID}}}"),
            format!("({GUID})"),
            GUID.to_uppercase(),
        ] {
            assert_eq!(parse(&variant), Some(wire));
        }
    }

    #[test]
    fn rejects_invalid_input() {
        assert_eq!(parse(""), None);
        assert_eq!(parse("not-a-guid"), None);
        assert_eq!(parse("12345678-90ab-cdef-1234-567890abcde"), None);
        assert_eq!(parse("1234567-890ab-cdef-1234-567890abcdef"), None);
    }
}
