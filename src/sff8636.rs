//! QSFP, QSFP+ and QSFP28 (SFF-8636), all at i2c 0x50: the lower page (bytes 0–127)
//! holds status, flags and live values; upper page 00h (128–255) the identity; upper
//! page 03h the thresholds, on modules with paged memory.
//!
//! The flags in the lower page latch and clear when read, so they cover the time since
//! the previous read (by any reader, `ethtool -m` included). With page 03h, alarms come from
//! comparing the live values with its thresholds instead, which says what is true now.

use crate::identity::{self, Compliance, Encoding, ExtendedCompliance, Lengths, PowerClass};
use crate::{
    Dom, DomMissing, Lane, Layout, Module, ModuleType, PageAddr, Sensor, Signals, Thresholds, bit,
    bit_field, flags, u16_at, value_at,
};

/// Upper page 00h: the identity.
pub(crate) const UPPER_00: PageAddr = PageAddr::new(0x50, 0, 0, 128);
/// Upper page 03h: the thresholds.
pub(crate) const UPPER_03: PageAddr = PageAddr::new(0x50, 0, 3, 128);

/// Lower page.
const REVISION_COMPLIANCE: usize = 1;
const STATUS: usize = 2;
const FLAT_MEM: u8 = 0x04;
const DATA_NOT_READY: u8 = 0x01;
/// Bits 0–3: Rx LOS, lanes 1–4; bits 4–7: Tx LOS.
const LOS: usize = 3;
/// Bits 0–3: Tx fault, lanes 1–4.
const FAULT: usize = 4;
/// Bits 0–3: Rx CDR loss of lock, lanes 1–4; bits 4–7: Tx.
const LOL: usize = 5;
const TEMPERATURE_FLAGS: usize = 6;
const VOLTAGE_FLAGS: usize = 7;
/// Two lanes per byte, the first in the high nibble.
const RX_POWER_FLAGS: usize = 9;
const BIAS_FLAGS: usize = 11;
const TX_POWER_FLAGS: usize = 13;
const TEMPERATURE: usize = 22;
const VOLTAGE: usize = 26;
const RX_POWER: usize = 34;
const BIAS: usize = 42;
const TX_POWER: usize = 50;
const LANES: u8 = 4;

/// Upper page 00h, offsets from byte 128.
const EXT_IDENTIFIER: usize = 1;
const ETHERNET_COMPLIANCE: usize = 3;
const EXTENDED_COMPLIANCE_PRESENT: u8 = 0x80;
const TRANSCEIVER_CODES: [usize; 9] = [3, 4, 5, 6, 7, 8, 9, 10, 64];
const ENCODING: usize = 11;
const NOMINAL_RATE: usize = 12;
/// When [`NOMINAL_RATE`] is `0xff`: the rate in units of 250 megabaud.
const NOMINAL_RATE_HIGH: usize = 94;
const DEVICE_TECHNOLOGY: usize = 19;
/// Transmitter technology (high nibble) 1010 and above: copper cables.
const COPPER_FROM: u8 = 0xa0;
/// In units of 0.05 nm; attenuation instead, for copper.
const WAVELENGTH: usize = 58;
const EXTENDED_COMPLIANCE: usize = 64;
const OPTIONS_3: usize = 66;
const TX_LOL_IMPLEMENTED: u8 = 0x20;
const RX_LOL_IMPLEMENTED: u8 = 0x10;
const OPTIONS_4: usize = 67;
const TX_FAULT_IMPLEMENTED: u8 = 0x08;
const TX_LOS_IMPLEMENTED: u8 = 0x02;
const MONITORING_TYPE: usize = 92;
const TX_POWER_SUPPORTED: u8 = 0x04;

/// Upper page 00h bit-flag compliance codes, in the order SFF-8636 lists them.
const COMPLIANCE: [(usize, u8, Compliance); 11] = [
    (ETHERNET_COMPLIANCE, 0x40, Compliance::TenGBaseLrm),
    (ETHERNET_COMPLIANCE, 0x20, Compliance::TenGBaseLr),
    (ETHERNET_COMPLIANCE, 0x10, Compliance::TenGBaseSr),
    (ETHERNET_COMPLIANCE, 0x08, Compliance::FortyGBaseCr4),
    (ETHERNET_COMPLIANCE, 0x04, Compliance::FortyGBaseSr4),
    (ETHERNET_COMPLIANCE, 0x02, Compliance::FortyGBaseLr4),
    (ETHERNET_COMPLIANCE, 0x01, Compliance::FortyGActiveCable),
    (6, 0x08, Compliance::GigBaseT),
    (6, 0x04, Compliance::GigBaseCx),
    (6, 0x02, Compliance::GigBaseLx),
    (6, 0x01, Compliance::GigBaseSx),
];

/// Upper page 03h thresholds, offsets from byte 128.
const THRESHOLDS: [(Sensor, usize); 5] = [
    (Sensor::Temperature, 0),
    (Sensor::Voltage, 16),
    (Sensor::RxPower, 48),
    (Sensor::Bias, 56),
    (Sensor::TxPower, 64),
];

/// Whether upper page 03h exists, from the lower page.
pub(crate) fn paged(lower: &[u8]) -> bool {
    !bit(lower, STATUS, FLAT_MEM)
}

/// The pages to read after the lower page.
pub(crate) fn pages(lower: &[u8]) -> Vec<PageAddr> {
    if paged(lower) {
        vec![UPPER_00, UPPER_03]
    } else {
        vec![UPPER_00]
    }
}

/// `upper00` and `page03` are bytes 128–255 of those pages, or why they could not be
/// read; `page03` is `None` for a module without paged memory.
pub(crate) fn decode(
    lower: &[u8],
    upper00: Result<&[u8], &str>,
    page03: Option<Result<&[u8], &str>>,
) -> Module {
    let module_type = ModuleType::from(lower.first().copied().unwrap_or_default());
    let upper = match upper00 {
        Ok(upper) => upper,
        Err(err) => {
            let mut module = Module::new(module_type, None);
            module.dom_missing = Some(DomMissing::Unreadable {
                page: UPPER_00,
                error: err.to_string(),
            });
            return module;
        }
    };
    let identity = identity(lower, upper);
    let copper = identity.copper;
    let mut module = Module::new(module_type, Some(identity));
    module.dom_missing = None;
    if copper {
        module.dom_missing = Some(DomMissing::CopperCable);
        return module;
    }
    if bit(lower, STATUS, DATA_NOT_READY) {
        module.dom_missing = Some(DomMissing::NotReady);
        return module;
    }
    module.signals = signals(lower, upper);

    let tx_power = bit(upper, MONITORING_TYPE, TX_POWER_SUPPORTED);
    let mut dom = Dom {
        temperature_celsius: value_at(Sensor::Temperature, lower, TEMPERATURE),
        voltage_volts: value_at(Sensor::Voltage, lower, VOLTAGE),
        lanes: (0..LANES)
            .map(|lane| {
                let at = |sensor, base: usize| {
                    usize::from(lane)
                        .checked_mul(2)
                        .and_then(|o| base.checked_add(o))
                        .and_then(|o| value_at(sensor, lower, o))
                };
                Lane::new(
                    at(Sensor::Bias, BIAS),
                    at(Sensor::TxPower, TX_POWER).filter(|_| tx_power),
                    at(Sensor::RxPower, RX_POWER),
                )
            })
            .collect(),
        ..Dom::default()
    };

    // mlx4's legacy EEPROM read may stop at byte 255; the latched flags still work.
    if let Some(Ok(page03)) = page03 {
        dom.thresholds = THRESHOLDS
            .iter()
            .filter(|(sensor, _)| tx_power || *sensor != Sensor::TxPower)
            .filter_map(|(sensor, offset)| {
                Thresholds::read(*sensor, page03, *offset, |b, o| value_at(*sensor, b, o))
            })
            .collect();
    }
    if dom.thresholds.is_empty() {
        latched_flags(&mut dom, lower);
    } else {
        dom.check_thresholds();
    }
    module.dom = Some(dom);
    module
}

fn identity(lower: &[u8], upper: &[u8]) -> identity::Identity {
    let mut id = identity::common(upper, 2);
    id.copper = bit_field(upper, DEVICE_TECHNOLOGY).is_some_and(|t| t & 0xf0 >= COPPER_FROM);
    id.compliance = identity::flags(upper, &COMPLIANCE);
    let extended = bit_field(upper, EXTENDED_COMPLIANCE)
        .filter(|c| *c != 0 && bit(upper, ETHERNET_COMPLIANCE, EXTENDED_COMPLIANCE_PRESENT));
    if let Some(code) = extended {
        id.compliance
            .insert(0, Compliance::Extended(ExtendedCompliance(code)));
    }
    id.transceiver_codes = TRANSCEIVER_CODES
        .iter()
        .map(|at| bit_field(upper, *at).unwrap_or_default())
        .collect();
    id.encoding = bit_field(upper, ENCODING).and_then(|c| Encoding::decode(c, Layout::Sff8636));
    id.nominal_rate_mbd = match bit_field(upper, NOMINAL_RATE) {
        None | Some(0) => None,
        Some(0xff) => {
            bit_field(upper, NOMINAL_RATE_HIGH).and_then(|r| u32::from(r).checked_mul(250))
        }
        Some(rate) => u32::from(rate).checked_mul(100),
    }
    .filter(|r| *r != 0);
    id.wavelength_nm = u16_at(upper, WAVELENGTH)
        .filter(|w| !id.copper && *w != 0)
        .map(|w| f64::from(w) * 0.05);
    let len = |at: usize, unit: u32| {
        bit_field(upper, at)
            .filter(|l| *l != 0)
            .and_then(|l| u32::from(l).checked_mul(unit))
    };
    id.lengths = Lengths {
        smf_m: len(14, 1000),
        om3_m: len(15, 2),
        om2_m: len(16, 1),
        om1_m: len(17, 1),
        // Byte 146: copper or active cable in metres, or OM4 in units of 2 m.
        copper_m: len(18, 1).filter(|_| id.copper),
        om4_m: len(18, 2).filter(|_| !id.copper),
    };
    id.power_class = bit_field(upper, EXT_IDENTIFIER).map(PowerClass::sff8636);
    id.spec_revision = bit_field(lower, REVISION_COMPLIANCE).unwrap_or_default();
    id
}

/// Per-lane LOS, fault and loss of lock from the lower page, where the options in
/// upper page 00h say the module reports them. Rx LOS is mandatory.
fn signals(lower: &[u8], upper: &[u8]) -> Vec<Signals> {
    let implemented = |at, mask| bit(upper, at, mask);
    let tx_los = implemented(OPTIONS_4, TX_LOS_IMPLEMENTED);
    let tx_fault = implemented(OPTIONS_4, TX_FAULT_IMPLEMENTED);
    let rx_lol = implemented(OPTIONS_3, RX_LOL_IMPLEMENTED);
    let tx_lol = implemented(OPTIONS_3, TX_LOL_IMPLEMENTED);
    (0..LANES)
        .map(|lane| {
            let rx_mask = 1u8 << lane;
            let tx_mask = 0x10u8 << lane;
            Signals {
                rx_los: Some(bit(lower, LOS, rx_mask)),
                tx_los: tx_los.then(|| bit(lower, LOS, tx_mask)),
                tx_fault: tx_fault.then(|| bit(lower, FAULT, rx_mask)),
                rx_cdr_lol: rx_lol.then(|| bit(lower, LOL, rx_mask)),
                tx_cdr_lol: tx_lol.then(|| bit(lower, LOL, tx_mask)),
            }
        })
        .collect()
}

/// Bits 7–4 of the module flags: high alarm, low alarm, high warning, low warning; the
/// lane flags use the same order in each nibble.
fn latched_flags(dom: &mut Dom, lower: &[u8]) {
    for (sensor, offset) in [
        (Sensor::Temperature, TEMPERATURE_FLAGS),
        (Sensor::Voltage, VOLTAGE_FLAGS),
    ] {
        flags(dom, sensor, None, nibble(lower, offset, true));
    }
    for (sensor, base) in [
        (Sensor::RxPower, RX_POWER_FLAGS),
        (Sensor::Bias, BIAS_FLAGS),
        (Sensor::TxPower, TX_POWER_FLAGS),
    ] {
        for (lane, offset, high) in [(1, 0, true), (2, 0, false), (3, 1, true), (4, 1, false)] {
            if let Some(o) = base.checked_add(offset) {
                flags(dom, sensor, Some(lane), nibble(lower, o, high));
            }
        }
    }
}

fn nibble(bytes: &[u8], offset: usize, high: bool) -> [bool; 4] {
    let masks = if high {
        [0x80, 0x40, 0x20, 0x10]
    } else {
        [0x08, 0x04, 0x02, 0x01]
    };
    masks.map(|m| bit(bytes, offset, m))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Connector, Flag, put};

    /// A paged 40G SR4 optic: 35 °C, 3.3 V, every lane at 0.6 mW Tx, 6 mA bias, and
    /// 0.6 mW Rx except lane 4 at 0.03 mW.
    fn lower() -> Vec<u8> {
        let mut lower = vec![0u8; 128];
        lower[0] = 0x0d;
        lower[REVISION_COMPLIANCE] = 0x07;
        put(&mut lower, TEMPERATURE, &[35, 0]);
        put(&mut lower, VOLTAGE, &[0x80, 0xe8]);
        put(&mut lower, RX_POWER, &[0x17, 0x70].repeat(4));
        put(&mut lower, BIAS, &[0x0b, 0xb8].repeat(4));
        put(&mut lower, TX_POWER, &[0x17, 0x70].repeat(4));
        put(&mut lower, RX_POWER + 6, &[0x01, 0x2c]);
        lower
    }

    fn upper(technology: u8) -> Vec<u8> {
        let mut upper = vec![0u8; 128];
        upper[EXT_IDENTIFIER] = 0x40;
        upper[2] = 0x0c;
        upper[ETHERNET_COMPLIANCE] = 0x04;
        upper[ENCODING] = 0x05;
        upper[NOMINAL_RATE] = 0x67;
        upper[15] = 50;
        upper[18] = 75;
        upper[DEVICE_TECHNOLOGY] = technology;
        put(&mut upper, 20, b"FS              ");
        put(&mut upper, 37, &[0x00, 0x90, 0x65]);
        put(&mut upper, 40, b"QSFP-SR4-40G    ");
        put(&mut upper, 56, b"1A");
        // 850 nm in 0.05 nm.
        put(&mut upper, WAVELENGTH, &[0x42, 0x68]);
        upper[OPTIONS_3] = RX_LOL_IMPLEMENTED;
        upper[OPTIONS_4] = TX_FAULT_IMPLEMENTED | TX_LOS_IMPLEMENTED;
        put(&mut upper, 68, b"G1234567890     ");
        put(&mut upper, 84, b"20010203");
        upper[MONITORING_TYPE] = 0x0c;
        upper
    }

    fn page03() -> Vec<u8> {
        let mut page = vec![0u8; 128];
        // Rx power 1.0/0.0316/0.7943/0.0398 mW, temperature 75/-5/70/0 °C.
        put(
            &mut page,
            48,
            &[0x27, 0x10, 0x01, 0x3c, 0x1f, 0x07, 0x01, 0x8e],
        );
        put(&mut page, 0, &[75, 0, 0xfb, 0, 70, 0, 0, 0]);
        page
    }

    #[test]
    fn decodes_identity() {
        let m = decode(&lower(), Ok(&upper(0x00)), None);
        assert_eq!(m.module_type, ModuleType::QsfpPlus);
        let id = m.identity.unwrap();
        assert_eq!(
            (id.vendor.as_str(), id.part.as_str(), id.revision.as_str()),
            ("FS", "QSFP-SR4-40G", "1A")
        );
        assert_eq!(id.vendor_oui, Some([0x00, 0x90, 0x65]));
        assert_eq!(id.connector, Some(Connector::Mpo1x12));
        assert_eq!(id.compliance, [Compliance::FortyGBaseSr4]);
        assert_eq!(id.encoding, Some(Encoding::B64B66));
        assert_eq!(id.nominal_rate_mbd, Some(10_300));
        assert_eq!(id.wavelength_nm, Some(850.0));
        assert_eq!((id.lengths.om3_m, id.lengths.om4_m), (Some(100), Some(150)));
        assert_eq!(id.power_class.map(|p| p.class), Some(2));
        let date = id.date_code.unwrap();
        assert_eq!(
            (date.year, date.month, date.day, date.lot.as_str()),
            (2020, 1, 2, "03")
        );
        assert_eq!(id.spec_revision, 0x07);
    }

    #[test]
    fn decodes_extended_compliance() {
        let mut upper = upper(0x00);
        upper[ETHERNET_COMPLIANCE] = EXTENDED_COMPLIANCE_PRESENT;
        upper[EXTENDED_COMPLIANCE] = 0x02;
        let id = decode(&lower(), Ok(&upper), None).identity.unwrap();
        assert_eq!(
            id.compliance,
            [Compliance::Extended(ExtendedCompliance(0x02))]
        );
        assert_eq!(id.transceiver_codes[0], 0x80);
        assert_eq!(id.transceiver_codes[8], 0x02);
    }

    #[test]
    fn decodes_signals() {
        let mut lower = lower();
        // Rx LOS lane 4, Tx LOS lane 1, Tx fault lane 2, Rx LOL lane 3.
        lower[LOS] = 0x18;
        lower[FAULT] = 0x02;
        lower[LOL] = 0x04;
        let m = decode(&lower, Ok(&upper(0x00)), None);
        let s = &m.signals;
        assert_eq!(
            s.iter().map(|l| l.rx_los).collect::<Vec<_>>(),
            [Some(false), Some(false), Some(false), Some(true)]
        );
        assert_eq!(s[0].tx_los, Some(true));
        assert_eq!(s[1].tx_fault, Some(true));
        assert_eq!(s[2].rx_cdr_lol, Some(true));
        assert_eq!(s[2].tx_cdr_lol, None);
    }

    #[test]
    fn decodes_paged_optic_against_thresholds() {
        let mut lower = lower();
        // A stale latched flag that page 03h's thresholds supersede.
        lower[TEMPERATURE_FLAGS] = 0x80;
        assert_eq!(pages(&lower), [UPPER_00, UPPER_03]);
        let page = page03();
        let m = decode(&lower, Ok(&upper(0x00)), Some(Ok(&page)));
        let dom = m.dom.unwrap();
        assert_eq!(dom.temperature_celsius, Some(35.0));
        assert_eq!(dom.lanes.len(), 4);
        assert!((dom.lanes[0].bias_amperes.unwrap() - 0.006).abs() < 1e-9);
        assert!(dom.lanes[3].rx_power_dbm.unwrap() < -15.0);
        assert_eq!(dom.thresholds.len(), 2);
        assert_eq!(
            dom.alarms,
            [Flag {
                sensor: Sensor::RxPower,
                lane: Some(4),
                high: false
            }]
        );
        assert_eq!(dom.warnings, []);
    }

    #[test]
    fn falls_back_to_latched_flags() {
        let mut lower = lower();
        lower[STATUS] = FLAT_MEM;
        assert!(!paged(&lower));
        assert_eq!(pages(&lower), [UPPER_00]);
        // Lane 4 Rx power low alarm and warning; temperature high warning.
        lower[RX_POWER_FLAGS + 1] = 0x05;
        lower[TEMPERATURE_FLAGS] = 0x20;
        let m = decode(&lower, Ok(&upper(0x00)), None);
        let dom = m.dom.unwrap();
        assert_eq!(
            dom.alarms,
            [Flag {
                sensor: Sensor::RxPower,
                lane: Some(4),
                high: false
            }]
        );
        assert_eq!(
            dom.warnings,
            [
                Flag {
                    sensor: Sensor::Temperature,
                    lane: None,
                    high: true
                },
                Flag {
                    sensor: Sensor::RxPower,
                    lane: Some(4),
                    high: false
                },
            ]
        );

        // An unreadable page 03h counts as none.
        let m = decode(&lower, Ok(&upper(0x00)), Some(Err("Invalid argument")));
        assert_eq!(m.dom.unwrap().alarms.len(), 1);
    }

    #[test]
    fn explains_missing_dom() {
        let m = decode(&lower(), Ok(&upper(0xa0)), None);
        let id = m.identity.as_ref().unwrap();
        assert!(id.copper);
        assert_eq!(id.wavelength_nm, None);
        assert_eq!((id.lengths.copper_m, id.lengths.om4_m), (Some(75), None));
        assert_eq!(m.dom_missing, Some(DomMissing::CopperCable));
        assert_eq!(m.signals, []);

        let mut lower = lower();
        lower[STATUS] = DATA_NOT_READY;
        let m = decode(&lower, Ok(&upper(0x00)), None);
        assert_eq!(m.dom_missing, Some(DomMissing::NotReady));

        let m = decode(&lower, Err("Input/output error"), None);
        assert_eq!(m.module_type.to_string(), "QSFP+");
        assert!(m.identity.is_none());
        assert_eq!(
            m.dom_missing.unwrap().to_string(),
            "read page 00h: Input/output error"
        );
    }

    #[test]
    fn omits_unsupported_tx_power() {
        let mut upper = upper(0x00);
        upper[MONITORING_TYPE] = 0x08;
        let m = decode(&lower(), Ok(&upper), None);
        assert!(m.dom.unwrap().lanes.iter().all(|l| l.tx_power_mw.is_none()));
    }

    #[test]
    fn short_reads_do_not_panic() {
        let m = decode(&[0x0d], Ok(&[]), Some(Ok(&[])));
        let dom = m.dom.unwrap();
        assert_eq!(dom.lanes.len(), 4);
        assert_eq!(dom.temperature_celsius, None);
    }
}
