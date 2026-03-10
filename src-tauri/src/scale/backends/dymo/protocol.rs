use crate::scale::types::{ScaleStatus, WeightReading, WeightUnit};
use chrono::Utc;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ParseError {
    #[error("Report too short: expected ≥6 bytes, got {0}")]
    TooShort(usize),
}

/// Parse a raw 6-byte HID report from the Dymo MS10 / M25 scale.
///
/// Report layout (USB HID Weighing Devices, Usage Page 0x8D):
///   byte[0] = Report ID   (0x03 for this device)
///   byte[1] = Status
///   byte[2] = Unit
///   byte[3] = Scale exponent (signed i8)
///   byte[4] = Weight LSB
///   byte[5] = Weight MSB
pub fn parse_report(data: &[u8]) -> Result<WeightReading, ParseError> {
    if data.len() < 6 {
        return Err(ParseError::TooShort(data.len()));
    }

    let status = parse_status(data[1]);
    let unit = parse_unit(data[2]);
    let exponent = data[3] as i8;
    let raw: u16 = u16::from_le_bytes([data[4], data[5]]);

    let value = if exponent >= 0 {
        (raw as f64) * 10f64.powi(exponent as i32)
    } else {
        (raw as f64) / 10f64.powi((-exponent) as i32)
    };

    Ok(WeightReading {
        status,
        unit,
        value,
        timestamp: Utc::now(),
    })
}

fn parse_status(byte: u8) -> ScaleStatus {
    match byte {
        0x01 => ScaleStatus::Fault,
        0x02 => ScaleStatus::Zero,
        0x03 => ScaleStatus::InMotion,
        0x04 => ScaleStatus::Stable,
        0x05 => ScaleStatus::UnderZero,
        0x06 => ScaleStatus::OverLimit,
        b => ScaleStatus::Unknown(b),
    }
}

fn parse_unit(byte: u8) -> WeightUnit {
    match byte {
        0x02 => WeightUnit::Grams,
        0x0B => WeightUnit::Ounces,
        0x0C => WeightUnit::Pounds,
        b => WeightUnit::Unknown(b),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_zero_reading() {
        // Raw: 03 02 02 00 00 00 -- Status: Zero, 0g
        let data = [0x03, 0x02, 0x02, 0x00, 0x00, 0x00];
        let r = parse_report(&data).unwrap();
        assert_eq!(r.status, ScaleStatus::Zero);
        assert_eq!(r.unit, WeightUnit::Grams);
        assert_eq!(r.value, 0.0);
    }

    #[test]
    fn test_stable_270g() {
        // Raw: 03 04 02 00 0E 01 -- Status: Stable, 270g
        let data = [0x03, 0x04, 0x02, 0x00, 0x0E, 0x01];
        let r = parse_report(&data).unwrap();
        assert_eq!(r.status, ScaleStatus::Stable);
        assert_eq!(r.unit, WeightUnit::Grams);
        assert_eq!(r.value, 270.0);
        assert!(r.is_stable_positive());
    }

    #[test]
    fn test_stable_114g() {
        // Raw: 03 04 02 00 72 00 -- Status: Stable, 114g
        let data = [0x03, 0x04, 0x02, 0x00, 0x72, 0x00];
        let r = parse_report(&data).unwrap();
        assert_eq!(r.status, ScaleStatus::Stable);
        assert_eq!(r.value, 114.0);
    }

    #[test]
    fn test_negative_exponent() {
        // Hypothetical ounces reading: exponent = 0xFF = -1 as i8, raw = 100 -> 10.0 oz
        let data = [0x03, 0x04, 0x0B, 0xFF, 0x64, 0x00];
        let r = parse_report(&data).unwrap();
        assert_eq!(r.unit, WeightUnit::Ounces);
        assert!((r.value - 10.0).abs() < f64::EPSILON);
    }

    #[test]
    fn test_too_short() {
        let data = [0x03, 0x04];
        assert!(matches!(parse_report(&data), Err(ParseError::TooShort(2))));
    }

    #[test]
    fn test_over_limit_status() {
        let data = [0x03, 0x06, 0x02, 0x00, 0x00, 0x00];
        let r = parse_report(&data).unwrap();
        assert_eq!(r.status, ScaleStatus::OverLimit);
        assert!(!r.is_stable_positive());
    }

    #[test]
    fn test_stable_9_4oz() {
        // Real capture: 03 04 0B FF 5E 00 -> 9.400 oz
        let data = [0x03, 0x04, 0x0B, 0xFF, 0x5E, 0x00];
        let r = parse_report(&data).unwrap();
        assert_eq!(r.status, ScaleStatus::Stable);
        assert_eq!(r.unit, WeightUnit::Ounces);
        assert!((r.value - 9.4).abs() < f64::EPSILON);
        assert!(r.is_stable_positive());
    }
}
