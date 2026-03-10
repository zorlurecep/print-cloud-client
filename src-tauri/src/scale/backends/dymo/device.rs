use super::protocol::{parse_report, ParseError};
use crate::scale::types::{ScaleInfo, WeightReading, DYMO_VID, KNOWN_SCALE_PIDS, WEIGHING_USAGE_PAGE};
use hidapi::{DeviceInfo, HidApi, HidDevice, HidError};
use thiserror::Error;
use tracing::debug;

const READ_TIMEOUT_MS: i32 = 2_000;
const REPORT_BYTE_LEN: usize = 6;

#[derive(Debug, Error)]
pub enum ScaleError {
    #[error("HID API error: {0}")]
    Hid(#[from] HidError),
    #[error("Parse error: {0}")]
    Parse(#[from] ParseError),
    #[error(
        "No DYMO scale found (VID=0x{:04X}, usage_page=0x{:04X})",
        DYMO_VID,
        WEIGHING_USAGE_PAGE
    )]
    NotFound,
    #[error("Read timeout -- no data from scale")]
    Timeout,
}

/// Returns true for any HID interface that belongs to a DYMO scale.
///
/// Primary strategy: VID (DYMO-assigned, never changes) + HID Usage Page 0x8D
/// (Weighing Devices, USB HID Usage Tables §4).  This covers every DYMO scale
/// model without a hardcoded PID.
///
/// Fallback: when `hidapi` on macOS reports `usage_page = 0` -- which happens for
/// Full Speed devices on some hub topologies because IOHIDManager populates
/// `kIOHIDPrimaryUsagePageKey` lazily -- we check against `KNOWN_SCALE_PIDS`
/// instead so known models are still found.
fn is_dymo_scale(d: &DeviceInfo) -> bool {
    if d.vendor_id() != DYMO_VID {
        return false;
    }
    let up = d.usage_page();
    if up != 0 {
        up == WEIGHING_USAGE_PAGE
    } else {
        // usage_page unavailable -- fall back to known PID list
        KNOWN_SCALE_PIDS.contains(&d.product_id())
    }
}

pub fn discover(api: &HidApi) -> Vec<ScaleInfo> {
    api.device_list()
        .filter(|d| is_dymo_scale(d))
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
    /// Open the first DYMO scale found via VID + HID usage-page matching.
    ///
    /// Opens by device path rather than (VID, PID) so that multiple DYMO scale
    /// models connected simultaneously are handled correctly -- `hidapi::open(vid,
    /// pid)` would arbitrarily pick whichever PID it finds first and fail entirely
    /// if models differ.
    pub fn open_first(api: &HidApi) -> Result<Self, ScaleError> {
        use std::ffi::CString;

        let info = match api.device_list().find(|d| is_dymo_scale(d)) {
            Some(d) => d,
            None => {
                // Dump every DYMO-VID entry so we can see exactly what
                // hidapi reports for PID / usage_page -- essential for
                // diagnosing "device present but not matched" issues.
                let dymo_entries: Vec<_> = api
                    .device_list()
                    .filter(|d| d.vendor_id() == DYMO_VID)
                    .collect();
                if dymo_entries.is_empty() {
                    debug!(
                        "open_first: hidapi sees NO devices with VID=0x{:04X}",
                        DYMO_VID
                    );
                } else {
                    debug!(
                        "open_first: {} DYMO-VID device(s) found but none matched \
                         scale filter (usage_page=0x{:04X} required or known PID):",
                        dymo_entries.len(),
                        WEIGHING_USAGE_PAGE,
                    );
                    for d in &dymo_entries {
                        debug!(
                            "  PID=0x{:04X} usage_page=0x{:04X} usage=0x{:04X} \
                             product={:?} path={}",
                            d.product_id(),
                            d.usage_page(),
                            d.usage(),
                            d.product_string(),
                            d.path().to_string_lossy(),
                        );
                    }
                }
                return Err(ScaleError::NotFound);
            }
        };
        let cpath =
            CString::new(info.path().to_bytes()).expect("device path contains null byte");
        let device = api.open_path(&cpath)?;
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
