use crate::scale::protocol::{parse_report, ParseError};
use crate::scale::types::{ScaleInfo, WeightReading, DYMO_PID, DYMO_VID};
use hidapi::{HidApi, HidDevice, HidError};
use thiserror::Error;

const READ_TIMEOUT_MS: i32 = 2_000;
const REPORT_BYTE_LEN: usize = 6;

#[derive(Debug, Error)]
pub enum ScaleError {
    #[error("HID API error: {0}")]
    Hid(#[from] HidError),
    #[error("Parse error: {0}")]
    Parse(#[from] ParseError),
    #[error("Scale not found (VID=0x{:04X} PID=0x{:04X})", DYMO_VID, DYMO_PID)]
    NotFound,
    #[error("Read timeout — no data from scale")]
    Timeout,
}

pub fn discover(api: &HidApi) -> Vec<ScaleInfo> {
    api.device_list()
        .filter(|d| d.vendor_id() == DYMO_VID && d.product_id() == DYMO_PID)
        .map(|d| ScaleInfo {
            vendor_id: d.vendor_id(),
            product_id: d.product_id(),
            manufacturer: d.manufacturer_string().map(str::to_owned),
            product: d.product_string().map(str::to_owned),
            path: d.path().to_string_lossy().into_owned(),
        })
        .collect()
}

pub struct ScaleConnection {
    device: HidDevice,
}

impl ScaleConnection {
    pub fn open_first(api: &HidApi) -> Result<Self, ScaleError> {
        let device = api
            .open(DYMO_VID, DYMO_PID)
            .map_err(|_| ScaleError::NotFound)?;
        Ok(Self { device })
    }

    #[allow(dead_code)]
    pub fn open_by_path(api: &HidApi, path: &str) -> Result<Self, ScaleError> {
        use std::ffi::CString;
        let cpath = CString::new(path).expect("path contains null byte");
        let device = api.open_path(&cpath)?;
        Ok(Self { device })
    }

    pub fn read_weight(&self) -> Result<WeightReading, ScaleError> {
        let mut buf = [0u8; REPORT_BYTE_LEN];
        let bytes_read = self.device.read_timeout(&mut buf, READ_TIMEOUT_MS)?;
        if bytes_read == 0 {
            return Err(ScaleError::Timeout);
        }
        Ok(parse_report(&buf[..bytes_read])?)
    }
}
