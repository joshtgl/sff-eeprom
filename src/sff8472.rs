//! SFP and SFP+ (SFF-8472): identity at A0h (i2c 0x50), diagnostics at A2h (i2c 0x51).
//! A2h only exists when A0h says the module has diagnostics.

use crate::identity::{self, Compliance, Encoding, ExtendedCompliance, Lengths};
use crate::{
    Dom, DomMissing, Lane, Layout, Module, ModuleType, PageAddr, Sensor, Signals, Thresholds, bit,
    bit_field, flags, i16_at, scale, u16_at,
};

/// A2h: the diagnostics.
pub(crate) const A2: PageAddr = PageAddr::new(0x51, 0, 0, 0);

/// A0h.
const TRANSCEIVER_CODES: [usize; 9] = [3, 4, 5, 6, 7, 8, 9, 10, 36];
const ENCODING: usize = 11;
const NOMINAL_RATE: usize = 12;
/// When [`NOMINAL_RATE`] is `0xff`: the rate in units of 250 megabaud.
const NOMINAL_RATE_HIGH: usize = 66;
/// Byte 8: SFP+ cable technology.
const CABLE_TECHNOLOGY: usize = 8;
const PASSIVE_CABLE: u8 = 0x04;
const ACTIVE_CABLE: u8 = 0x08;
const EXTENDED_COMPLIANCE: usize = 36;
const WAVELENGTH: usize = 60;
const MONITORING_TYPE: usize = 92;
const DDM_IMPLEMENTED: u8 = 0x40;
const EXTERNALLY_CALIBRATED: u8 = 0x10;
const ENHANCED_OPTIONS: usize = 93;
const FLAGS_IMPLEMENTED: u8 = 0x80;
const SOFT_TX_FAULT_IMPLEMENTED: u8 = 0x20;
const SOFT_RX_LOS_IMPLEMENTED: u8 = 0x10;
const COMPLIANCE_REVISION: usize = 94;

/// A0h bit-flag compliance codes, in the order SFF-8472 lists them.
const COMPLIANCE: [(usize, u8, Compliance); 14] = [
    (3, 0x80, Compliance::TenGBaseEr),
    (3, 0x40, Compliance::TenGBaseLrm),
    (3, 0x20, Compliance::TenGBaseLr),
    (3, 0x10, Compliance::TenGBaseSr),
    (6, 0x80, Compliance::BasePx),
    (6, 0x40, Compliance::BaseBx10),
    (6, 0x20, Compliance::FastBaseFx),
    (6, 0x10, Compliance::FastBaseLx),
    (6, 0x08, Compliance::GigBaseT),
    (6, 0x04, Compliance::GigBaseCx),
    (6, 0x02, Compliance::GigBaseLx),
    (6, 0x01, Compliance::GigBaseSx),
    (CABLE_TECHNOLOGY, ACTIVE_CABLE, Compliance::ActiveCable),
    (CABLE_TECHNOLOGY, PASSIVE_CABLE, Compliance::PassiveCable),
];

/// A2h thresholds: sensor and the offset of its eight bytes.
const THRESHOLDS: [(Sensor, usize); 5] = [
    (Sensor::Temperature, 0),
    (Sensor::Voltage, 8),
    (Sensor::Bias, 16),
    (Sensor::TxPower, 24),
    (Sensor::RxPower, 32),
];
/// A2h live values.
const LIVE: [(Sensor, usize); 5] = [
    (Sensor::Temperature, 96),
    (Sensor::Voltage, 98),
    (Sensor::Bias, 100),
    (Sensor::TxPower, 102),
    (Sensor::RxPower, 104),
];
/// A2h byte 110, real time.
const STATUS: usize = 110;
const TX_FAULT: u8 = 0x04;
const RX_LOS: u8 = 0x02;
/// A2h bytes 112–113 alarms and 116–117 warnings, real time.
const ALARM_FLAGS: usize = 112;
const WARNING_FLAGS: usize = 116;

/// A2h calibration constants, for externally calibrated modules.
const CAL_RX_POWER: usize = 56;
const CAL_SLOPE_OFFSET: [(Sensor, usize); 4] = [
    (Sensor::Bias, 76),
    (Sensor::TxPower, 80),
    (Sensor::Temperature, 84),
    (Sensor::Voltage, 88),
];

/// The pages to read after A0h.
pub(crate) fn pages(a0: &[u8]) -> Vec<PageAddr> {
    if bit(a0, MONITORING_TYPE, DDM_IMPLEMENTED) {
        vec![A2]
    } else {
        Vec::new()
    }
}

/// `a0` is the first 128 bytes of A0h; `a2` the first 128 of A2h, or why it could not
/// be read.
pub(crate) fn decode(a0: &[u8], a2: Result<&[u8], &str>) -> Module {
    let module_type = ModuleType::from(a0.first().copied().unwrap_or_default());
    let identity = identity(a0);
    let copper = identity.copper;
    let mut module = Module::new(module_type, Some(identity));
    module.dom_missing = None;

    if !bit(a0, MONITORING_TYPE, DDM_IMPLEMENTED) {
        module.dom_missing = Some(if copper {
            DomMissing::CopperCable
        } else {
            DomMissing::NotImplemented
        });
        return module;
    }
    let a2 = match a2 {
        Ok(a2) => a2,
        Err(err) => {
            module.dom_missing = Some(DomMissing::Unreadable {
                page: A2,
                error: err.to_string(),
            });
            return module;
        }
    };
    // Only the soft (register) copies of the pins: the pins themselves are the host's.
    let soft =
        |implemented, state| bit(a0, ENHANCED_OPTIONS, implemented).then(|| bit(a2, STATUS, state));
    module.signals = vec![Signals {
        rx_los: soft(SOFT_RX_LOS_IMPLEMENTED, RX_LOS),
        tx_fault: soft(SOFT_TX_FAULT_IMPLEMENTED, TX_FAULT),
        ..Signals::default()
    }];

    let calibration = if bit(a0, MONITORING_TYPE, EXTERNALLY_CALIBRATED) {
        Calibration::read(a2)
    } else {
        Calibration::INTERNAL
    };
    let live = |sensor| {
        LIVE.iter()
            .find(|(s, _)| *s == sensor)
            .and_then(|(_, offset)| calibration.value(sensor, a2, *offset))
    };
    let mut dom = Dom {
        temperature_celsius: live(Sensor::Temperature),
        voltage_volts: live(Sensor::Voltage),
        lanes: vec![Lane::new(
            live(Sensor::Bias),
            live(Sensor::TxPower),
            live(Sensor::RxPower),
        )],
        thresholds: THRESHOLDS
            .iter()
            .filter_map(|(sensor, offset)| {
                Thresholds::read(*sensor, a2, *offset, |b, o| {
                    calibration.value(*sensor, b, o)
                })
            })
            .collect(),
        externally_calibrated: calibration != Calibration::INTERNAL,
        ..Dom::default()
    };
    if bit(a0, ENHANCED_OPTIONS, FLAGS_IMPLEMENTED) {
        module_flags(&mut dom, a2);
    } else {
        dom.check_thresholds();
    }
    module.dom = Some(dom);
    module
}

fn identity(a0: &[u8]) -> identity::Identity {
    let mut id = identity::common(a0, 4);
    let cable = bit_field(a0, CABLE_TECHNOLOGY).unwrap_or_default();
    id.copper = cable & (PASSIVE_CABLE | ACTIVE_CABLE) != 0;
    id.compliance = identity::flags(a0, &COMPLIANCE);
    if let Some(code) = bit_field(a0, EXTENDED_COMPLIANCE).filter(|c| *c != 0) {
        id.compliance
            .push(Compliance::Extended(ExtendedCompliance(code)));
    }
    id.transceiver_codes = TRANSCEIVER_CODES
        .iter()
        .map(|at| bit_field(a0, *at).unwrap_or_default())
        .collect();
    id.encoding = bit_field(a0, ENCODING).and_then(|c| Encoding::decode(c, Layout::Sff8472));
    id.nominal_rate_mbd = match bit_field(a0, NOMINAL_RATE) {
        None | Some(0) => None,
        Some(0xff) => bit_field(a0, NOMINAL_RATE_HIGH).and_then(|r| u32::from(r).checked_mul(250)),
        Some(rate) => u32::from(rate).checked_mul(100),
    }
    .filter(|r| *r != 0);
    // For copper cables these bytes hold cable compliance instead.
    id.wavelength_nm = u16_at(a0, WAVELENGTH)
        .filter(|w| !id.copper && *w != 0)
        .map(f64::from);
    let len = |at: usize, unit: u32| {
        bit_field(a0, at)
            .filter(|l| *l != 0)
            .and_then(|l| u32::from(l).checked_mul(unit))
    };
    id.lengths = Lengths {
        smf_m: len(14, 1000).or_else(|| len(15, 100)),
        om2_m: len(16, 10),
        om1_m: len(17, 10),
        // Byte 18: copper or active cable in metres, or OM4 in units of 10 m.
        copper_m: len(18, 1).filter(|_| id.copper),
        om4_m: len(18, 10).filter(|_| !id.copper),
        om3_m: len(19, 10),
    };
    id.spec_revision = bit_field(a0, COMPLIANCE_REVISION).unwrap_or_default();
    id
}

/// Bytes 112–113 (alarms) and 116–117 (warnings) share a layout: high then low, for
/// temperature, voltage, bias and Tx power in the first byte, Rx power in the second.
fn module_flags(dom: &mut Dom, a2: &[u8]) {
    let sensors = [
        (Sensor::Temperature, 0, 0x80, 0x40, None),
        (Sensor::Voltage, 0, 0x20, 0x10, None),
        (Sensor::Bias, 0, 0x08, 0x04, Some(1)),
        (Sensor::TxPower, 0, 0x02, 0x01, Some(1)),
        (Sensor::RxPower, 1, 0x80, 0x40, Some(1)),
    ];
    for (sensor, byte, high, low, lane) in sensors {
        let (Some(alarm), Some(warning)) = (
            ALARM_FLAGS.checked_add(byte),
            WARNING_FLAGS.checked_add(byte),
        ) else {
            continue;
        };
        flags(
            dom,
            sensor,
            lane,
            [
                bit(a2, alarm, high),
                bit(a2, alarm, low),
                bit(a2, warning, high),
                bit(a2, warning, low),
            ],
        );
    }
}

/// SFF-8472 §9.3: how raw readings (live values and thresholds alike) convert.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Calibration {
    /// Slope and offset for temperature, voltage, bias and Tx power, in that order.
    linear: [(f64, f64); 4],
    /// Rx power polynomial coefficients, constant term first.
    rx_power: [f64; 5],
}

impl Calibration {
    /// Values that are already calibrated.
    const INTERNAL: Self = Self {
        linear: [(1.0, 0.0); 4],
        rx_power: [0.0, 1.0, 0.0, 0.0, 0.0],
    };

    /// The constants in A2h bytes 56–91. Slopes are unsigned 8.8 fixed point, offsets
    /// signed, in raw units; Rx power's are IEEE 754 singles, `Rx_PWR(4)` first.
    fn read(a2: &[u8]) -> Self {
        let mut cal = Self::INTERNAL;
        for (slot, (_, at)) in cal.linear.iter_mut().zip(CAL_SLOPE_OFFSET) {
            let slope = u16_at(a2, at).map_or(1.0, |s| f64::from(s) / 256.0);
            let offset = at
                .checked_add(2)
                .and_then(|o| i16_at(a2, o))
                .map_or(0.0, f64::from);
            *slot = (slope, offset);
        }
        for (power, coefficient) in cal.rx_power.iter_mut().enumerate() {
            // Rx_PWR(n) is at 56 + 4 * (4 - n).
            let at = 4usize
                .checked_sub(power)
                .and_then(|i| i.checked_mul(4))
                .and_then(|o| CAL_RX_POWER.checked_add(o));
            if let Some(bytes) = at.and_then(|at| a2.get(at..)?.first_chunk::<4>()) {
                *coefficient = f64::from(f32::from_be_bytes(*bytes));
            }
        }
        cal
    }

    /// The raw reading at `offset`, calibrated, in the sensor's unit.
    fn value(&self, sensor: Sensor, bytes: &[u8], offset: usize) -> Option<f64> {
        let raw = match sensor {
            Sensor::Temperature => f64::from(i16_at(bytes, offset)?),
            _ => f64::from(u16_at(bytes, offset)?),
        };
        let calibrated = if sensor == Sensor::RxPower {
            self.rx_power.iter().rev().fold(0.0, |acc, c| acc * raw + c)
        } else {
            let (slope, offset) = CAL_SLOPE_OFFSET
                .iter()
                .position(|(s, _)| *s == sensor)
                .and_then(|i| self.linear.get(i))
                .copied()
                .unwrap_or((1.0, 0.0));
            slope * raw + offset
        };
        Some(scale(sensor, calibrated))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Connector, Flag, put};

    /// An internally calibrated 10G SR optic with real-time flags.
    fn a0(monitoring: u8, options: u8) -> Vec<u8> {
        let mut a0 = vec![0u8; 128];
        a0[0] = 0x03;
        put(&mut a0, 20, b"FS              ");
        put(&mut a0, 40, b"SFP-10GSR-85    ");
        put(&mut a0, 68, b"F2030123456     ");
        a0[MONITORING_TYPE] = monitoring;
        a0[ENHANCED_OPTIONS] = options;
        a0
    }

    fn a2() -> Vec<u8> {
        let mut a2 = vec![0u8; 128];
        // Thresholds: temperature 75/-5/70/0 °C, Rx power 1.0/0.0316/0.7943/0.0398 mW.
        put(&mut a2, 0, &[75, 0, 0xfb, 0, 70, 0, 0, 0]);
        put(
            &mut a2,
            32,
            &[0x27, 0x10, 0x01, 0x3c, 0x1f, 0x07, 0x01, 0x8e],
        );
        put(&mut a2, 96, &[31, 0x40]);
        put(&mut a2, 98, &[0x80, 0xe8]);
        put(&mut a2, 100, &[0x0f, 0xa0]);
        put(&mut a2, 102, &[0x17, 0x70]);
        // 0.0300 mW: below the low alarm.
        put(&mut a2, 104, &[0x01, 0x2c]);
        a2
    }

    fn dom(m: &Module) -> &Dom {
        m.dom.as_ref().unwrap()
    }

    #[test]
    fn decodes_internally_calibrated_dom() {
        let mut a2 = a2();
        a2[STATUS] = RX_LOS;
        // Rx power low alarm and warning.
        a2[ALARM_FLAGS + 1] = 0x40;
        a2[WARNING_FLAGS + 1] = 0x40;
        let m = decode(&a0(0x68, 0xb0), Ok(&a2));
        let id = m.identity.as_ref().unwrap();
        assert_eq!(m.module_type, ModuleType::Sfp);
        assert_eq!(
            (id.vendor.as_str(), id.part.as_str()),
            ("FS", "SFP-10GSR-85")
        );
        assert_eq!(id.serial, "F2030123456");
        assert_eq!(m.signals[0].rx_los, Some(true));
        assert_eq!(m.signals[0].tx_fault, Some(false));
        assert_eq!(m.signals[0].tx_los, None);
        let dom = dom(&m);
        assert!(!dom.externally_calibrated);
        assert_eq!(dom.temperature_celsius, Some(31.25));
        assert!((dom.voltage_volts.unwrap() - 3.3).abs() < 1e-9);
        let lane = &dom.lanes[0];
        assert!((lane.bias_amperes.unwrap() - 0.008).abs() < 1e-9);
        assert!((lane.tx_power_dbm.unwrap() - (-2.218)).abs() < 1e-3);
        let low_rx = Flag {
            sensor: Sensor::RxPower,
            lane: Some(1),
            high: false,
        };
        assert_eq!(dom.alarms, std::slice::from_ref(&low_rx));
        assert_eq!(dom.warnings, [low_rx]);
        assert_eq!(
            dom.thresholds.iter().map(|t| t.sensor).collect::<Vec<_>>(),
            [Sensor::Temperature, Sensor::RxPower]
        );
    }

    /// A real module: values as `ethtool -m` decodes the same dump (bias 6.040 mA,
    /// Tx 0.5541 mW / -2.56 dBm, Rx 0.5241 mW / -2.81 dBm, 30.39 °C, 3.2735 V).
    #[test]
    fn decodes_real_10gbase_sr() {
        let dump = crate::hex_dump(include_str!("../testdata/sfp-10gbase-sr.hex"));
        assert_eq!(dump.len(), 512);
        let (a0, a2) = (&dump[..128], &dump[256..384]);
        assert_eq!(pages(a0), [A2]);
        let m = decode(a0, Ok(a2));
        let id = m.identity.as_ref().unwrap();
        assert_eq!(
            (
                id.vendor.as_str(),
                id.part.as_str(),
                id.serial.as_str(),
                id.revision.as_str()
            ),
            ("ACME", "SFP-10G-SR", "SN0000000000001", "1")
        );
        // As ethtool decodes the module's own fields: LC, 64B/66B, 10300 MBd, 850 nm,
        // OM2 80 m, OM1 30 m, OM3 300 m, SFF-8472 rev 10.4 (0x03). The OUI and date code
        // are the dump's replacements.
        assert_eq!(id.vendor_oui, Some([0xac, 0xde, 0x48]));
        assert_eq!(id.connector, Some(Connector::Lc));
        assert_eq!(id.compliance, [Compliance::TenGBaseSr]);
        assert_eq!(id.encoding, Some(Encoding::B64B66));
        assert_eq!(id.nominal_rate_mbd, Some(10_300));
        assert_eq!(id.wavelength_nm, Some(850.0));
        assert_eq!(
            (id.lengths.om2_m, id.lengths.om1_m, id.lengths.om3_m),
            (Some(80), Some(30), Some(300))
        );
        assert_eq!(id.lengths.smf_m, None);
        let date = id.date_code.as_ref().unwrap();
        assert_eq!((date.year, date.month, date.day), (2020, 1, 1));
        assert_eq!(id.spec_revision, 0x03);
        assert!(!id.copper);
        assert_eq!(m.signals[0].rx_los, Some(false));
        let dom = dom(&m);
        assert!((dom.temperature_celsius.unwrap() - 30.39).abs() < 0.01);
        assert!((dom.voltage_volts.unwrap() - 3.2735).abs() < 1e-6);
        let lane = &dom.lanes[0];
        assert!((lane.bias_amperes.unwrap() - 0.006_04).abs() < 1e-9);
        assert!((lane.tx_power_mw.unwrap() - 0.5541).abs() < 1e-9);
        assert!((lane.tx_power_dbm.unwrap() - (-2.56)).abs() < 0.01);
        assert!((lane.rx_power_dbm.unwrap() - (-2.81)).abs() < 0.01);
        assert_eq!((dom.alarms.len(), dom.warnings.len()), (0, 0));
    }

    /// The same module's thresholds, which `ethtool -m` prints, and the comparison used
    /// for modules without flags: everything is within them.
    #[test]
    fn real_thresholds_match_ethtool() {
        let dump = crate::hex_dump(include_str!("../testdata/sfp-10gbase-sr.hex"));
        let a2 = &dump[256..384];
        let m = decode(&dump[..128], Ok(a2));
        let t = |sensor| {
            *dom(&m)
                .thresholds
                .iter()
                .find(|t| t.sensor == sensor)
                .unwrap()
        };
        let temp = t(Sensor::Temperature);
        assert_eq!(
            (
                temp.high_alarm,
                temp.low_alarm,
                temp.high_warning,
                temp.low_warning
            ),
            (90.0, -5.0, 85.0, 0.0)
        );
        let bias = t(Sensor::Bias);
        assert!((bias.high_alarm - 0.0105).abs() < 1e-9 && (bias.low_alarm - 0.0025).abs() < 1e-9);
        assert!((t(Sensor::RxPower).low_alarm - 0.0315).abs() < 1e-9);

        let mut no_flags = dump[..128].to_vec();
        no_flags[ENHANCED_OPTIONS] = 0x00;
        let m = decode(&no_flags, Ok(a2));
        assert_eq!((dom(&m).alarms.len(), dom(&m).warnings.len()), (0, 0));
    }

    #[test]
    fn compares_thresholds_without_flags() {
        let m = decode(&a0(0x68, 0x00), Ok(&a2()));
        assert_eq!(m.signals[0].rx_los, None);
        let dom = dom(&m);
        assert_eq!(
            dom.alarms,
            [Flag {
                sensor: Sensor::RxPower,
                lane: Some(1),
                high: false
            }]
        );
        assert_eq!(dom.warnings, []);
    }

    #[test]
    fn applies_external_calibration() {
        let mut a2 = a2();
        // Temperature slope 2.0, offset +256 (1 °C); voltage, bias and Tx power as is.
        put(&mut a2, 84, &[0x02, 0x00, 0x01, 0x00]);
        put(&mut a2, 76, &[0x01, 0x00, 0x00, 0x00]);
        put(&mut a2, 80, &[0x01, 0x00, 0x00, 0x00]);
        put(&mut a2, 88, &[0x01, 0x00, 0x00, 0x00]);
        // Rx power: 0.5 * raw + 10 (in 0.1 µW).
        put(&mut a2, 68, &0.5f32.to_be_bytes());
        put(&mut a2, 72, &10.0f32.to_be_bytes());
        let m = decode(&a0(0x58, 0x00), Ok(&a2));
        let dom = dom(&m);
        assert!(dom.externally_calibrated);
        // Raw 31.25 °C (8000): 2 * 8000 + 256 = 16256, 63.5 °C.
        assert_eq!(dom.temperature_celsius, Some(63.5));
        assert!((dom.voltage_volts.unwrap() - 3.3).abs() < 1e-9);
        // Raw 300: 0.5 * 300 + 10 = 160, 0.016 mW.
        assert!((dom.lanes[0].rx_power_mw.unwrap() - 0.016).abs() < 1e-9);
        // Thresholds convert too: temperature high alarm raw 75 °C becomes 151 °C.
        let temp = dom
            .thresholds
            .iter()
            .find(|t| t.sensor == Sensor::Temperature)
            .unwrap();
        assert_eq!(temp.high_alarm, 151.0);
    }

    #[test]
    fn explains_missing_dom() {
        let mut dac = a0(0x00, 0x00);
        dac[CABLE_TECHNOLOGY] = PASSIVE_CABLE;
        let m = decode(&dac, Err("unused"));
        let id = m.identity.as_ref().unwrap();
        assert!(id.copper);
        assert_eq!(id.compliance, [Compliance::PassiveCable]);
        assert_eq!(m.dom_missing, Some(DomMissing::CopperCable));
        assert_eq!(pages(&dac), []);

        let m = decode(&a0(0x00, 0x00), Err("unused"));
        assert_eq!(m.dom_missing, Some(DomMissing::NotImplemented));

        let m = decode(&a0(0x68, 0x00), Err("Input/output error"));
        assert_eq!(
            m.dom_missing.unwrap().to_string(),
            "read A2h: Input/output error"
        );
    }

    #[test]
    fn short_reads_do_not_panic() {
        let m = decode(&[0x03], Ok(&[]));
        assert_eq!(m.module_type, ModuleType::Sfp);
        assert!(m.dom.is_none());
        let m = decode(&a0(0x68, 0x90), Ok(&[0; 10]));
        assert_eq!(dom(&m).temperature_celsius, None);
        let m = decode(&a0(0x58, 0x90), Ok(&[0; 60]));
        assert_eq!(dom(&m).temperature_celsius, None);
    }
}
