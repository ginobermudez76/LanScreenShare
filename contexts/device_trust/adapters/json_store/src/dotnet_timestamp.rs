//! `System.DateTime` interop as Unix epoch milliseconds.
//!
//! System.Text.Json writes ISO-8601 (`2026-11-19T15:17:58.1234567Z` for UTC
//! values, no suffix for `Unspecified`, `+01:00` for local ones). This type
//! parses all three forms and always writes UTC with a `Z` suffix, which
//! .NET parses back to the same instant.

use serde::de::{Error, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Unix epoch milliseconds of the .NET default `DateTime` (0001-01-01).
const DOTNET_DEFAULT_MS: i64 = -62_135_596_800_000;

/// A .NET `DateTime` as Unix epoch milliseconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DotNetTimestamp(pub i64);

impl Default for DotNetTimestamp {
    fn default() -> Self {
        // Matches the .NET default DateTime instead of the 1970 epoch.
        Self(DOTNET_DEFAULT_MS)
    }
}

impl Serialize for DotNetTimestamp {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let formatted = try_format_rfc3339_utc(self.0).ok_or_else(|| {
            serde::ser::Error::custom(format!("out-of-range .NET DateTime epoch ms: {}", self.0))
        })?;
        serializer.serialize_str(&formatted)
    }
}

impl<'de> Deserialize<'de> for DotNetTimestamp {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct TimestampVisitor;

        impl Visitor<'_> for TimestampVisitor {
            type Value = DotNetTimestamp;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("a .NET ISO-8601 DateTime string")
            }

            fn visit_str<E: Error>(self, value: &str) -> Result<Self::Value, E> {
                parse_dotnet_datetime(value)
                    .map(DotNetTimestamp)
                    .ok_or_else(|| E::custom(format!("invalid .NET DateTime: {value}")))
            }
        }

        deserializer.deserialize_str(TimestampVisitor)
    }
}

/// Formats epoch milliseconds as `YYYY-MM-DDTHH:MM:SS.mmmZ`, returning `None`
/// if `ms` falls outside the representable calendar range.
#[must_use]
pub fn try_format_rfc3339_utc(ms: i64) -> Option<String> {
    let seconds = ms.div_euclid(1_000);
    let millis = ms.rem_euclid(1_000);
    let datetime = time::OffsetDateTime::from_unix_timestamp(seconds).ok()?;
    Some(format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{millis:03}Z",
        datetime.year(),
        u8::from(datetime.month()),
        datetime.day(),
        datetime.hour(),
        datetime.minute(),
        datetime.second()
    ))
}

/// Parses `.NET` ISO-8601 into epoch milliseconds.
///
/// Accepts an optional fractional part (up to 7 digits, ticks are truncated
/// to milliseconds) and an optional `Z` or `±HH:MM` offset.
#[must_use]
pub fn parse_dotnet_datetime(value: &str) -> Option<i64> {
    let (date_part, rest) = value.split_once('T')?;

    let mut date_fields = date_part.split('-');
    let year: i32 = date_fields.next()?.parse().ok()?;
    let month: u8 = date_fields.next()?.parse().ok()?;
    let day: u8 = date_fields.next()?.parse().ok()?;
    if date_fields.next().is_some() {
        return None;
    }

    let (time_part, offset_seconds) = if let Some(stripped) = rest.strip_suffix('Z') {
        (stripped, 0_i32)
    } else if let Some(index) = rest.rfind(['+', '-']) {
        let (time, offset) = rest.split_at(index);
        let sign = if offset.starts_with('-') { -1 } else { 1 };
        let mut offset_fields = offset[1..].split(':');
        let hours: i32 = offset_fields.next()?.parse().ok()?;
        let minutes: i32 = offset_fields.next().unwrap_or("0").parse().ok()?;
        (time, sign * (hours * 3600 + minutes * 60))
    } else {
        (rest, 0)
    };

    let (hms, fraction) = time_part
        .split_once('.')
        .map_or((time_part, ""), |(hms, fraction)| (hms, fraction));
    let mut time_fields = hms.split(':');
    let hour: u8 = time_fields.next()?.parse().ok()?;
    let minute: u8 = time_fields.next()?.parse().ok()?;
    let second: u8 = time_fields.next()?.parse().ok()?;
    if time_fields.next().is_some() || fraction.len() > 7 {
        return None;
    }
    let digits: String = fraction.chars().take(3).collect();
    let millis: u16 = if digits.is_empty() {
        0
    } else {
        format!("{digits:0<3}").parse().ok()?
    };

    let date =
        time::Date::from_calendar_date(year, time::Month::try_from(month).ok()?, day).ok()?;
    let time = time::Time::from_hms_milli(hour, minute, second, millis).ok()?;
    let fields_as_utc = date.with_time(time).assume_utc().unix_timestamp();

    fields_as_utc
        .checked_mul(1_000)?
        .checked_sub(i64::from(offset_seconds) * 1_000)?
        .checked_add(i64::from(millis))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn parses_utc_with_seven_fractional_digits() {
        // System.Text.Json output for DateTime.UtcNow.
        assert_eq!(
            parse_dotnet_datetime("2026-11-19T15:17:58.1234567Z"),
            Some(1_795_101_478_123)
        );
    }

    #[test]
    fn parses_no_fraction_and_offsets() {
        assert_eq!(
            parse_dotnet_datetime("2026-11-19T15:17:58Z"),
            Some(1_795_101_478_000)
        );
        assert_eq!(
            parse_dotnet_datetime("2026-11-19T16:17:58+01:00"),
            Some(1_795_101_478_000)
        );
        // Unspecified kind: no suffix, interpreted as UTC.
        assert_eq!(
            parse_dotnet_datetime("2026-11-19T15:17:58"),
            Some(1_795_101_478_000)
        );
    }

    #[test]
    fn parses_the_dotnet_default_datetime() {
        assert_eq!(
            parse_dotnet_datetime("0001-01-01T00:00:00"),
            Some(DOTNET_DEFAULT_MS)
        );
    }

    #[test]
    fn formats_utc_with_milliseconds() {
        assert_eq!(
            try_format_rfc3339_utc(1_795_101_478_123).as_deref(),
            Some("2026-11-19T15:17:58.123Z")
        );
        assert_eq!(
            try_format_rfc3339_utc(DOTNET_DEFAULT_MS).as_deref(),
            Some("0001-01-01T00:00:00.000Z")
        );
    }

    #[test]
    fn round_trips_through_json() {
        let value = DotNetTimestamp(1_795_101_478_123);
        let json = serde_json::to_string(&value).unwrap();
        assert_eq!(json, "\"2026-11-19T15:17:58.123Z\"");
        assert_eq!(
            serde_json::from_str::<DotNetTimestamp>(&json).unwrap(),
            value
        );
    }

    #[test]
    fn rejects_garbage() {
        assert_eq!(parse_dotnet_datetime(""), None);
        assert_eq!(parse_dotnet_datetime("2026-11-19"), None);
        assert_eq!(parse_dotnet_datetime("2026-13-01T00:00:00"), None);
        assert_eq!(parse_dotnet_datetime("2026-11-19T25:00:00"), None);
        assert!(serde_json::to_string(&DotNetTimestamp(i64::MAX)).is_err());
    }
}
