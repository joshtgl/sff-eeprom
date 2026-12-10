#![doc = include_str!("../README.md")]

// Every multi-byte field is big-endian. Units are the same in both standards:
// temperature 1/256 °C (signed), supply voltage 100 µV, laser bias 2 µA, optical power
// 0.1 µW.

mod identity;
mod read;
mod sff8472;
mod sff8636;

use std::fmt;

pub use identity::{
    Compliance, Connector, DateCode, Encoding, ExtendedCompliance, Identity, Lengths, ModuleType,
    PowerClass,
};
pub use read::{AsyncReadPage, Decoder, HALF_PAGE, PageAddr, ReadPage, read, read_async};

/// The management standard that lays out a module's memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize),
    serde(rename_all = "camelCase")
)]
pub enum Layout {
    /// SFF-8472: SFP and SFP+, identity at A0h (i2c 0x50) and diagnostics at A2h (0x51).
    Sff8472,
    /// SFF-8636: QSFP, QSFP+ and QSFP28, paged memory at i2c 0x50.
    Sff8636,
}

/// A decoded module: what it is, its signal status and its diagnostics.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize),
    serde(rename_all = "camelCase")
)]
pub struct Module {
    /// The module type, from byte 0.
    pub module_type: ModuleType,
    /// Vendor, part, compliance and the rest; `None` when the page holding them could
    /// not be read or the module type is not decoded ([`Module::dom_missing`] says
    /// which).
    pub identity: Option<Identity>,
    /// Signal status by lane (one for SFP, four for QSFP), as far as the module reports
    /// it. QSFP's latch: set if the condition occurred at any point since the previous
    /// read, by any reader.
    pub signals: Vec<Signals>,
    /// Digital diagnostics, when the module has them and they could be read.
    pub dom: Option<Dom>,
    /// Why `dom` is missing.
    pub dom_missing: Option<DomMissing>,
}

impl Module {
    /// A module of a type no decoder here handles, e.g. CMIS (QSFP-DD, OSFP).
    pub(crate) fn unsupported(module_type: ModuleType) -> Self {
        Self::new(module_type, None)
    }

    pub(crate) fn new(module_type: ModuleType, identity: Option<Identity>) -> Self {
        Self {
            module_type,
            identity,
            signals: Vec::new(),
            dom: None,
            dom_missing: Some(DomMissing::Unsupported),
        }
    }
}

/// Why a module has no diagnostics.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize),
    serde(tag = "reason", rename_all = "camelCase")
)]
pub enum DomMissing {
    /// The module does not implement diagnostics.
    NotImplemented,
    /// A copper cable: there are no optics to monitor.
    CopperCable,
    /// The module says its data is not ready yet (SFF-8636, shortly after insertion).
    NotReady,
    /// A page the diagnostics are in could not be read.
    Unreadable {
        /// The page.
        page: PageAddr,
        /// Why, as the reader reported it.
        error: String,
    },
    /// No decoder here handles the module type.
    Unsupported,
}

impl fmt::Display for DomMissing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotImplemented => f.write_str("no diagnostics"),
            Self::CopperCable => f.write_str("copper cable"),
            Self::NotReady => f.write_str("not ready"),
            Self::Unreadable { page, error } => write!(f, "read {page}: {error}"),
            Self::Unsupported => f.write_str("unsupported module type"),
        }
    }
}

/// One lane's signal status. `None` where the module does not report that signal.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize),
    serde(rename_all = "camelCase")
)]
pub struct Signals {
    /// Receiver loss of signal.
    pub rx_los: Option<bool>,
    /// Transmitter input loss of signal (QSFP).
    pub tx_los: Option<bool>,
    /// Transmitter fault.
    pub tx_fault: Option<bool>,
    /// Receive clock and data recovery loss of lock (QSFP).
    pub rx_cdr_lol: Option<bool>,
    /// Transmit clock and data recovery loss of lock (QSFP).
    pub tx_cdr_lol: Option<bool>,
}

/// Digital diagnostics.
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize),
    serde(rename_all = "camelCase")
)]
pub struct Dom {
    /// Module temperature.
    pub temperature_celsius: Option<f64>,
    /// Supply voltage.
    pub voltage_volts: Option<f64>,
    /// One for SFP, four for QSFP.
    pub lanes: Vec<Lane>,
    /// The module's thresholds, per sensor; QSFP's apply to every lane. Empty when the
    /// module sets none (or, on QSFP, has no page 03h).
    pub thresholds: Vec<Thresholds>,
    /// Values beyond an alarm threshold.
    pub alarms: Vec<Flag>,
    /// Values beyond a warning threshold but not an alarm one.
    pub warnings: Vec<Flag>,
    /// SFF-8472 modules that report raw values with calibration constants, converted
    /// here; `false` for internally calibrated ones and QSFP.
    pub externally_calibrated: bool,
}

/// One optical lane's live values.
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize),
    serde(rename_all = "camelCase")
)]
pub struct Lane {
    /// Laser bias current.
    pub bias_amperes: Option<f64>,
    /// Transmitted optical power.
    pub tx_power_mw: Option<f64>,
    /// `None` at 0 mW, where dBm is minus infinity.
    pub tx_power_dbm: Option<f64>,
    /// Received optical power.
    pub rx_power_mw: Option<f64>,
    /// Received optical power in dBm; `None` at 0 mW.
    pub rx_power_dbm: Option<f64>,
}

impl Lane {
    fn new(bias_amperes: Option<f64>, tx_power_mw: Option<f64>, rx_power_mw: Option<f64>) -> Self {
        Self {
            bias_amperes,
            tx_power_mw,
            tx_power_dbm: tx_power_mw.and_then(dbm),
            rx_power_mw,
            rx_power_dbm: rx_power_mw.and_then(dbm),
        }
    }

    /// The lane's value of a per-lane sensor.
    fn value(&self, sensor: Sensor) -> Option<f64> {
        match sensor {
            Sensor::Bias => self.bias_amperes,
            Sensor::TxPower => self.tx_power_mw,
            Sensor::RxPower => self.rx_power_mw,
            Sensor::Temperature | Sensor::Voltage => None,
        }
    }
}

/// A monitored quantity with thresholds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize),
    serde(rename_all = "camelCase")
)]
pub enum Sensor {
    /// Module temperature, °C.
    Temperature,
    /// Supply voltage, V.
    Voltage,
    /// Laser bias current, A.
    Bias,
    /// Transmitted optical power, mW.
    TxPower,
    /// Received optical power, mW.
    RxPower,
}

impl Sensor {
    /// The camel-case name, for labels and messages (and serde's, with the `serde`
    /// feature).
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Temperature => "temperature",
            Self::Voltage => "voltage",
            Self::Bias => "bias",
            Self::TxPower => "txPower",
            Self::RxPower => "rxPower",
        }
    }

    /// Whether the sensor has a value per lane, rather than one for the module.
    #[must_use]
    pub fn per_lane(self) -> bool {
        matches!(self, Self::Bias | Self::TxPower | Self::RxPower)
    }
}

/// A value outside one of the module's thresholds.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize),
    serde(rename_all = "camelCase")
)]
pub struct Flag {
    /// What crossed a threshold.
    pub sensor: Sensor,
    /// 1-based; `None` for the module-wide temperature and voltage.
    pub lane: Option<u8>,
    /// Above the high threshold, rather than below the low one.
    pub high: bool,
}

/// One sensor's four thresholds, in the sensor's unit.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize),
    serde(rename_all = "camelCase")
)]
pub struct Thresholds {
    /// The sensor they apply to.
    pub sensor: Sensor,
    /// Alarm above this.
    pub high_alarm: f64,
    /// Alarm below this.
    pub low_alarm: f64,
    /// Warning above this.
    pub high_warning: f64,
    /// Warning below this.
    pub low_warning: f64,
}

impl Thresholds {
    /// Eight bytes at `offset`: high alarm, low alarm, high warning, low warning, each
    /// a raw value that `convert` reads at an offset. All zero means the module sets
    /// none.
    fn read(
        sensor: Sensor,
        bytes: &[u8],
        offset: usize,
        convert: impl Fn(&[u8], usize) -> Option<f64>,
    ) -> Option<Self> {
        let raw = bytes.get(offset..offset.checked_add(8)?)?;
        if raw.iter().all(|b| *b == 0) {
            return None;
        }
        Some(Self {
            sensor,
            high_alarm: convert(bytes, offset)?,
            low_alarm: convert(bytes, offset.checked_add(2)?)?,
            high_warning: convert(bytes, offset.checked_add(4)?)?,
            low_warning: convert(bytes, offset.checked_add(6)?)?,
        })
    }

    /// Adds `value`'s alarm or warning, if any; an alarm replaces the warning.
    fn check(&self, dom: &mut Dom, lane: Option<u8>, value: Option<f64>) {
        let Some(v) = value else { return };
        let sensor = self.sensor;
        if v > self.high_alarm || v < self.low_alarm {
            dom.alarms.push(Flag {
                sensor,
                lane,
                high: v > self.high_alarm,
            });
        } else if v > self.high_warning || v < self.low_warning {
            dom.warnings.push(Flag {
                sensor,
                lane,
                high: v > self.high_warning,
            });
        }
    }
}

impl Dom {
    /// Compares every live value with [`Dom::thresholds`].
    fn check_thresholds(&mut self) {
        for t in self.thresholds.clone() {
            match t.sensor {
                Sensor::Temperature => t.check(self, None, self.temperature_celsius),
                Sensor::Voltage => t.check(self, None, self.voltage_volts),
                sensor => {
                    let values: Vec<Option<f64>> =
                        self.lanes.iter().map(|l| l.value(sensor)).collect();
                    for (lane, value) in (1..=u8::MAX).zip(values) {
                        t.check(self, Some(lane), value);
                    }
                }
            }
        }
    }
}

/// Adds the flags set in a module's flag bits: `high`/`low` alarm and warning masks.
fn flags(dom: &mut Dom, sensor: Sensor, lane: Option<u8>, [ha, la, hw, lw]: [bool; 4]) {
    for (set, high) in [(ha, true), (la, false)] {
        if set {
            dom.alarms.push(Flag { sensor, lane, high });
        }
    }
    for (set, high) in [(hw, true), (lw, false)] {
        if set {
            dom.warnings.push(Flag { sensor, lane, high });
        }
    }
}

fn u16_at(bytes: &[u8], offset: usize) -> Option<u16> {
    bytes
        .get(offset..)?
        .first_chunk()
        .map(|b| u16::from_be_bytes(*b))
}

fn i16_at(bytes: &[u8], offset: usize) -> Option<i16> {
    bytes
        .get(offset..)?
        .first_chunk()
        .map(|b| i16::from_be_bytes(*b))
}

fn bit(bytes: &[u8], offset: usize, mask: u8) -> bool {
    bytes.get(offset).is_some_and(|b| b & mask != 0)
}

fn bit_field(bytes: &[u8], offset: usize) -> Option<u8> {
    bytes.get(offset).copied()
}

/// An ASCII field, without the space padding.
fn text(bytes: &[u8], offset: usize, len: usize) -> String {
    offset
        .checked_add(len)
        .and_then(|end| bytes.get(offset..end))
        .map(|b| {
            String::from_utf8_lossy(b)
                .trim_matches(|c: char| c == ' ' || c == '\0')
                .to_string()
        })
        .unwrap_or_default()
}

/// Raw units to the sensor's: 1/256 °C, 100 µV, 2 µA, 0.1 µW.
fn scale(sensor: Sensor, raw: f64) -> f64 {
    match sensor {
        Sensor::Temperature => raw / 256.0,
        Sensor::Voltage | Sensor::TxPower | Sensor::RxPower => raw * 1e-4,
        Sensor::Bias => raw * 2e-6,
    }
}

/// An internally calibrated value at `offset`, in the sensor's unit.
fn value_at(sensor: Sensor, bytes: &[u8], offset: usize) -> Option<f64> {
    let raw = match sensor {
        Sensor::Temperature => f64::from(i16_at(bytes, offset)?),
        _ => f64::from(u16_at(bytes, offset)?),
    };
    Some(scale(sensor, raw))
}

/// Milliwatts in dBm; `None` at or below 0 mW, where dBm is minus infinity.
#[must_use]
pub fn dbm(mw: f64) -> Option<f64> {
    (mw > 0.0).then(|| 10.0 * mw.log10())
}

/// Writes `bytes` at `offset`, for building EEPROM images in tests.
#[cfg(test)]
#[allow(clippy::arithmetic_side_effects)]
fn put(buf: &mut [u8], offset: usize, bytes: &[u8]) {
    buf[offset..offset + bytes.len()].copy_from_slice(bytes);
}

/// The bytes of an `ethtool -m <if> hex on` dump in `testdata/`.
#[cfg(test)]
fn hex_dump(text: &str) -> Vec<u8> {
    text.lines()
        .filter_map(|l| l.strip_prefix("0x")?.split_once(':'))
        .flat_map(|(_, bytes)| bytes.split_whitespace())
        .map(|b| u8::from_str_radix(b, 16).unwrap())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "serde")]
    #[test]
    fn serializes_in_camel_case() {
        let mut module = Module::unsupported(ModuleType::QsfpDd);
        module.dom = Some(Dom {
            temperature_celsius: Some(40.0),
            alarms: vec![Flag {
                sensor: Sensor::TxPower,
                lane: Some(1),
                high: true,
            }],
            ..Dom::default()
        });
        let json = serde_json::to_value(&module).unwrap();
        assert_eq!(json["moduleType"], "QSFP-DD");
        assert_eq!(json["domMissing"]["reason"], "unsupported");
        assert_eq!(json["dom"]["temperatureCelsius"], 40.0);
        assert_eq!(json["dom"]["alarms"][0]["sensor"], Sensor::TxPower.as_str());
        assert_eq!(serde_json::to_value(Layout::Sff8636).unwrap(), "sff8636");

        let unreadable = DomMissing::Unreadable {
            page: PageAddr::new(0x51, 0, 0, 0),
            error: "EIO".into(),
        };
        let json = serde_json::to_value(&unreadable).unwrap();
        assert_eq!(json["reason"], "unreadable");
        assert_eq!(json["page"]["i2cAddress"], 0x51);
    }

    #[test]
    fn converts_units() {
        assert_eq!(value_at(Sensor::Temperature, &[0x1f, 0x80], 0), Some(31.5));
        assert_eq!(value_at(Sensor::Temperature, &[0xff, 0x00], 0), Some(-1.0));
        assert_eq!(
            value_at(Sensor::Voltage, &[0x80, 0xe8], 0).map(|v| (v * 1e4).round()),
            Some(33000.0)
        );
        assert_eq!(dbm(1.0), Some(0.0));
        assert_eq!(dbm(0.0), None);
        assert_eq!(u16_at(&[1], 0), None);
        assert_eq!(text(b"FS              ", 0, 16), "FS");
        assert_eq!(text(b"FS", 0, 16), "");
    }

    #[test]
    fn thresholds_prefer_alarms() {
        let mut dom = Dom {
            thresholds: vec![Thresholds {
                sensor: Sensor::Temperature,
                high_alarm: 80.0,
                low_alarm: -10.0,
                high_warning: 70.0,
                low_warning: 0.0,
            }],
            ..Dom::default()
        };
        for value in [85.0, -5.0, 40.0] {
            dom.temperature_celsius = Some(value);
            dom.check_thresholds();
        }
        let flag = |high| Flag {
            sensor: Sensor::Temperature,
            lane: None,
            high,
        };
        assert_eq!(dom.alarms, [flag(true)]);
        assert_eq!(dom.warnings, [flag(false)]);
    }

    #[test]
    fn describes_missing_dom() {
        let page = PageAddr::new(0x51, 0, 0, 0);
        let missing = DomMissing::Unreadable {
            page,
            error: "Input/output error".into(),
        };
        assert_eq!(missing.to_string(), "read A2h: Input/output error");
        assert_eq!(
            DomMissing::Unsupported.to_string(),
            "unsupported module type"
        );
    }
}
