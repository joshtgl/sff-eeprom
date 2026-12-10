//! What a module is: type, vendor, connector, compliance codes and reach. The code
//! tables are SFF-8024's.

use std::fmt;

use crate::Layout;

/// Writes `$t` as its [`fmt::Display`] text under the `serde` feature.
macro_rules! serialize_as_display {
    ($($t:ty),*) => {$(
        #[cfg(feature = "serde")]
        impl serde::Serialize for $t {
            fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.collect_str(self)
            }
        }
    )*};
}
serialize_as_display!(
    ModuleType,
    Connector,
    Encoding,
    Compliance,
    ExtendedCompliance
);

/// The module type: SFF-8024 identifier, byte 0 of every module.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ModuleType {
    /// GBIC (0x01).
    Gbic,
    /// Module or connector soldered to the board (0x02).
    Soldered,
    /// SFP and SFP+ (0x03).
    Sfp,
    /// XFP (0x06).
    Xfp,
    /// QSFP (0x0c).
    Qsfp,
    /// QSFP+ (0x0d).
    QsfpPlus,
    /// QSFP28 (0x11).
    Qsfp28,
    /// QSFP-DD (0x18), managed with CMIS.
    QsfpDd,
    /// OSFP (0x19), managed with CMIS.
    Osfp,
    /// QSFP+ or later managed with CMIS (0x1e).
    QsfpCmis,
    /// SFP-DD managed with CMIS (0x1f).
    SfpDdCmis,
    /// SFP+ managed with CMIS (0x20).
    SfpPlusCmis,
    /// Any other identifier.
    Other(u8),
}

impl ModuleType {
    /// The identifier byte.
    #[must_use]
    pub fn code(self) -> u8 {
        match self {
            Self::Gbic => 0x01,
            Self::Soldered => 0x02,
            Self::Sfp => 0x03,
            Self::Xfp => 0x06,
            Self::Qsfp => 0x0c,
            Self::QsfpPlus => 0x0d,
            Self::Qsfp28 => 0x11,
            Self::QsfpDd => 0x18,
            Self::Osfp => 0x19,
            Self::QsfpCmis => 0x1e,
            Self::SfpDdCmis => 0x1f,
            Self::SfpPlusCmis => 0x20,
            Self::Other(code) => code,
        }
    }

    /// The standard that lays out this type's memory, if this crate decodes it.
    #[must_use]
    pub fn layout(self) -> Option<Layout> {
        match self {
            Self::Sfp => Some(Layout::Sff8472),
            Self::Qsfp | Self::QsfpPlus | Self::Qsfp28 => Some(Layout::Sff8636),
            _ => None,
        }
    }
}

impl From<u8> for ModuleType {
    fn from(code: u8) -> Self {
        match code {
            0x01 => Self::Gbic,
            0x02 => Self::Soldered,
            0x03 => Self::Sfp,
            0x06 => Self::Xfp,
            0x0c => Self::Qsfp,
            0x0d => Self::QsfpPlus,
            0x11 => Self::Qsfp28,
            0x18 => Self::QsfpDd,
            0x19 => Self::Osfp,
            0x1e => Self::QsfpCmis,
            0x1f => Self::SfpDdCmis,
            0x20 => Self::SfpPlusCmis,
            other => Self::Other(other),
        }
    }
}

impl fmt::Display for ModuleType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Gbic => "GBIC",
            Self::Soldered => "soldered",
            Self::Sfp => "SFP",
            Self::Xfp => "XFP",
            Self::Qsfp => "QSFP",
            Self::QsfpPlus => "QSFP+",
            Self::Qsfp28 => "QSFP28",
            Self::QsfpDd => "QSFP-DD",
            Self::Osfp => "OSFP",
            Self::QsfpCmis => "QSFP+ (CMIS)",
            Self::SfpDdCmis => "SFP-DD (CMIS)",
            Self::SfpPlusCmis => "SFP+ (CMIS)",
            Self::Other(code) => return write!(f, "0x{code:02x}"),
        })
    }
}

/// The module's connector (SFF-8024 table 4-3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Connector {
    /// SC.
    Sc,
    /// LC.
    Lc,
    /// MT-RJ.
    MtRj,
    /// MU.
    Mu,
    /// Optical pigtail.
    OpticalPigtail,
    /// MPO 1x12.
    Mpo1x12,
    /// MPO 2x16.
    Mpo2x16,
    /// HSSDC II.
    HssdcII,
    /// Copper pigtail: a direct-attach cable.
    CopperPigtail,
    /// RJ45.
    Rj45,
    /// No separable connector: an active optical cable, or a cable assembly.
    NoSeparable,
    /// MXC 2x16.
    Mxc2x16,
    /// CS.
    Cs,
    /// SN.
    Sn,
    /// MPO 2x12.
    Mpo2x12,
    /// MPO 1x16.
    Mpo1x16,
    /// Any other code, including 0 (unknown).
    Other(u8),
}

impl From<u8> for Connector {
    fn from(code: u8) -> Self {
        match code {
            0x01 => Self::Sc,
            0x07 => Self::Lc,
            0x08 => Self::MtRj,
            0x09 => Self::Mu,
            0x0b => Self::OpticalPigtail,
            0x0c => Self::Mpo1x12,
            0x0d => Self::Mpo2x16,
            0x20 => Self::HssdcII,
            0x21 => Self::CopperPigtail,
            0x22 => Self::Rj45,
            0x23 => Self::NoSeparable,
            0x24 => Self::Mxc2x16,
            0x25 => Self::Cs,
            0x26 => Self::Sn,
            0x27 => Self::Mpo2x12,
            0x28 => Self::Mpo1x16,
            other => Self::Other(other),
        }
    }
}

impl fmt::Display for Connector {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Sc => "SC",
            Self::Lc => "LC",
            Self::MtRj => "MT-RJ",
            Self::Mu => "MU",
            Self::OpticalPigtail => "optical pigtail",
            Self::Mpo1x12 => "MPO 1x12",
            Self::Mpo2x16 => "MPO 2x16",
            Self::HssdcII => "HSSDC II",
            Self::CopperPigtail => "copper pigtail",
            Self::Rj45 => "RJ45",
            Self::NoSeparable => "no separable connector",
            Self::Mxc2x16 => "MXC 2x16",
            Self::Cs => "CS",
            Self::Sn => "SN",
            Self::Mpo2x12 => "MPO 2x12",
            Self::Mpo1x16 => "MPO 1x16",
            Self::Other(code) => return write!(f, "0x{code:02x}"),
        })
    }
}

/// Serial encoding (SFF-8024 table 4-2). Codes 4 to 6 differ between SFF-8472 and
/// SFF-8636; this is already resolved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Encoding {
    /// 8B/10B.
    B8B10,
    /// 4B/5B.
    B4B5,
    /// NRZ.
    Nrz,
    /// Manchester.
    Manchester,
    /// SONET scrambled.
    SonetScrambled,
    /// 64B/66B.
    B64B66,
    /// 256B/257B, transcoded FEC-enabled data.
    B256B257,
    /// PAM4.
    Pam4,
    /// Any other code.
    Other(u8),
}

impl Encoding {
    /// Decodes `code` as `layout` assigns it; `None` for 0 (unspecified).
    pub(crate) fn decode(code: u8, layout: Layout) -> Option<Self> {
        Some(match (code, layout) {
            (0x00, _) => return None,
            (0x01, _) => Self::B8B10,
            (0x02, _) => Self::B4B5,
            (0x03, _) => Self::Nrz,
            (0x04, Layout::Sff8472) | (0x06, Layout::Sff8636) => Self::Manchester,
            (0x05, Layout::Sff8472) | (0x04, Layout::Sff8636) => Self::SonetScrambled,
            (0x06, Layout::Sff8472) | (0x05, Layout::Sff8636) => Self::B64B66,
            (0x07, _) => Self::B256B257,
            (0x08, _) => Self::Pam4,
            (other, _) => Self::Other(other),
        })
    }
}

impl fmt::Display for Encoding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::B8B10 => "8B/10B",
            Self::B4B5 => "4B/5B",
            Self::Nrz => "NRZ",
            Self::Manchester => "Manchester",
            Self::SonetScrambled => "SONET scrambled",
            Self::B64B66 => "64B/66B",
            Self::B256B257 => "256B/257B",
            Self::Pam4 => "PAM4",
            Self::Other(code) => return write!(f, "0x{code:02x}"),
        })
    }
}

/// An Ethernet or cable compliance code. Fibre Channel, SONET and InfiniBand codes are
/// not named; [`Identity::transceiver_codes`] has them raw.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Compliance {
    /// 10GBASE-SR.
    TenGBaseSr,
    /// 10GBASE-LR.
    TenGBaseLr,
    /// 10GBASE-LRM.
    TenGBaseLrm,
    /// 10GBASE-ER.
    TenGBaseEr,
    /// 40GBASE-SR4.
    FortyGBaseSr4,
    /// 40GBASE-LR4.
    FortyGBaseLr4,
    /// 40GBASE-CR4.
    FortyGBaseCr4,
    /// 40G active cable (XLPPI).
    FortyGActiveCable,
    /// 1000BASE-SX.
    GigBaseSx,
    /// 1000BASE-LX.
    GigBaseLx,
    /// 1000BASE-CX.
    GigBaseCx,
    /// 1000BASE-T.
    GigBaseT,
    /// 100BASE-LX/LX10.
    FastBaseLx,
    /// 100BASE-FX.
    FastBaseFx,
    /// BASE-BX10.
    BaseBx10,
    /// BASE-PX.
    BasePx,
    /// SFP+ passive copper cable.
    PassiveCable,
    /// SFP+ active copper cable.
    ActiveCable,
    /// A code from SFF-8024's extended compliance table.
    Extended(ExtendedCompliance),
}

impl fmt::Display for Compliance {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::TenGBaseSr => "10GBASE-SR",
            Self::TenGBaseLr => "10GBASE-LR",
            Self::TenGBaseLrm => "10GBASE-LRM",
            Self::TenGBaseEr => "10GBASE-ER",
            Self::FortyGBaseSr4 => "40GBASE-SR4",
            Self::FortyGBaseLr4 => "40GBASE-LR4",
            Self::FortyGBaseCr4 => "40GBASE-CR4",
            Self::FortyGActiveCable => "40G active cable (XLPPI)",
            Self::GigBaseSx => "1000BASE-SX",
            Self::GigBaseLx => "1000BASE-LX",
            Self::GigBaseCx => "1000BASE-CX",
            Self::GigBaseT => "1000BASE-T",
            Self::FastBaseLx => "100BASE-LX/LX10",
            Self::FastBaseFx => "100BASE-FX",
            Self::BaseBx10 => "BASE-BX10",
            Self::BasePx => "BASE-PX",
            Self::PassiveCable => "passive copper cable",
            Self::ActiveCable => "active copper cable",
            Self::Extended(code) => return code.fmt(f),
        })
    }
}

/// A code from SFF-8024's extended specification compliance table (4-4): what 25G and
/// faster modules (and some 10GBASE-T ones) report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ExtendedCompliance(pub u8);

impl ExtendedCompliance {
    /// The standard or variant the code names, when the table assigns it.
    #[must_use]
    pub fn name(self) -> Option<&'static str> {
        Some(match self.0 {
            0x01 => "100G AOC or 25GAUI C2M AOC (BER 5e-5)",
            0x02 => "100GBASE-SR4 or 25GBASE-SR",
            0x03 => "100GBASE-LR4 or 25GBASE-LR",
            0x04 => "100GBASE-ER4 or 25GBASE-ER",
            0x05 => "100GBASE-SR10",
            0x06 => "100G CWDM4",
            0x07 => "100G PSM4",
            0x08 => "100G ACC or 25GAUI C2M ACC (BER 5e-5)",
            0x09 => "100G CWDM4 (no FEC)",
            0x0b => "100GBASE-CR4 or 25GBASE-CR CA-L",
            0x0c => "25GBASE-CR CA-S",
            0x0d => "25GBASE-CR CA-N",
            0x10 => "40GBASE-ER4",
            0x11 => "4 x 10GBASE-SR",
            0x12 => "40G PSM4",
            0x13 => "G.959.1 P1I1-2D1",
            0x14 => "G.959.1 P1S1-2D2",
            0x15 => "G.959.1 P1L1-2D2",
            0x16 => "10GBASE-T with SFI",
            0x17 => "100G CLR4",
            0x18 => "100G AOC or 25GAUI C2M AOC (BER 1e-12)",
            0x19 => "100G ACC or 25GAUI C2M ACC (BER 1e-12)",
            0x1a => "100GE-DWDM2",
            0x1b => "100G 1550 nm WDM",
            0x1c => "10GBASE-T short reach",
            0x1d => "5GBASE-T",
            0x1e => "2.5GBASE-T",
            0x1f => "40G SWDM4",
            0x20 => "100G SWDM4",
            0x21 => "100G PAM4 BiDi",
            0x22 => "4WDM-10",
            0x23 => "4WDM-20",
            0x24 => "4WDM-40",
            0x25 => "100GBASE-DR",
            0x26 => "100G-FR or 100GBASE-FR1",
            0x27 => "100G-LR or 100GBASE-LR1",
            0x30 => "ACC with 50GAUI, 100GAUI-2 or 200GAUI-4 C2M (BER 1e-6)",
            0x31 => "AOC with 50GAUI, 100GAUI-2 or 200GAUI-4 C2M (BER 1e-6)",
            0x32 => "ACC with 50GAUI, 100GAUI-2 or 200GAUI-4 C2M (BER 2.6e-4)",
            0x33 => "AOC with 50GAUI, 100GAUI-2 or 200GAUI-4 C2M (BER 2.6e-4)",
            0x40 => "50GBASE-CR, 100GBASE-CR2 or 200GBASE-CR4",
            0x41 => "50GBASE-SR, 100GBASE-SR2 or 200GBASE-SR4",
            0x42 => "50GBASE-FR or 200GBASE-DR4",
            0x43 => "200GBASE-FR4",
            0x44 => "200G 1550 nm PSM4",
            0x45 => "50GBASE-LR",
            0x46 => "200GBASE-LR4",
            0x50 => "64GFC EA",
            0x51 => "64GFC SW",
            0x52 => "64GFC LW",
            0x53 => "128GFC EA",
            0x54 => "128GFC SW",
            0x55 => "128GFC LW",
            _ => return None,
        })
    }
}

impl fmt::Display for ExtendedCompliance {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.name() {
            Some(name) => f.write_str(name),
            None => write!(f, "extended compliance 0x{:02x}", self.0),
        }
    }
}

/// The module's identity: who made it, what it is and what it is for.
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize),
    serde(rename_all = "camelCase")
)]
pub struct Identity {
    /// Vendor name, without padding.
    pub vendor: String,
    /// Vendor's IEEE company ID; `None` when all zero.
    pub vendor_oui: Option<[u8; 3]>,
    /// Vendor part number, without padding.
    pub part: String,
    /// Vendor revision, without padding.
    pub revision: String,
    /// Vendor serial number, without padding.
    pub serial: String,
    /// Manufacturing date and lot, when the code is well-formed.
    pub date_code: Option<DateCode>,
    /// The connector; `None` for code 0 (unknown).
    pub connector: Option<Connector>,
    /// A copper cable (direct attach, passive or active), which has no optics to
    /// monitor.
    pub copper: bool,
    /// Ethernet and cable compliance codes, in the order the standard lists them.
    pub compliance: Vec<Compliance>,
    /// The raw transceiver code bytes: SFF-8472 bytes 3–10 and 36, or SFF-8636 bytes
    /// 131–138 and 192. They hold the Fibre Channel, SONET and InfiniBand codes
    /// [`Identity::compliance`] does not name.
    pub transceiver_codes: Vec<u8>,
    /// Serial encoding.
    pub encoding: Option<Encoding>,
    /// Nominal signalling rate, in megabaud.
    pub nominal_rate_mbd: Option<u32>,
    /// Laser wavelength, for optics.
    pub wavelength_nm: Option<f64>,
    /// Supported link lengths per medium.
    pub lengths: Lengths,
    /// Maximum power consumption, for modules that declare a class (SFF-8636).
    pub power_class: Option<PowerClass>,
    /// The revision of the management standard the module complies with (SFF-8472 byte
    /// 94, SFF-8636 byte 1), as the standard encodes it.
    pub spec_revision: u8,
}

/// Manufacturing date code: `YYMMDD` and a vendor lot code.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize),
    serde(rename_all = "camelCase")
)]
pub struct DateCode {
    /// Four digits, 2000 onwards.
    pub year: u16,
    /// 1–12.
    pub month: u8,
    /// 1–31.
    pub day: u8,
    /// Vendor lot code, without padding; often empty.
    pub lot: String,
}

/// Supported link lengths, in metres; `None` when the module does not say. A value at
/// the field's maximum means "at least".
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize),
    serde(rename_all = "camelCase")
)]
pub struct Lengths {
    /// Single-mode fibre.
    pub smf_m: Option<u32>,
    /// OM1 (62.5 µm) multimode fibre.
    pub om1_m: Option<u32>,
    /// OM2 (50 µm) multimode fibre.
    pub om2_m: Option<u32>,
    /// OM3 multimode fibre.
    pub om3_m: Option<u32>,
    /// OM4 multimode fibre.
    pub om4_m: Option<u32>,
    /// Copper or active cable.
    pub copper_m: Option<u32>,
}

/// SFF-8636 power class: the most power the module may draw.
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize),
    serde(rename_all = "camelCase")
)]
pub struct PowerClass {
    /// 1–7.
    pub class: u8,
    /// The class's maximum, in watts.
    pub max_watts: f64,
}

impl PowerClass {
    /// SFF-8636 byte 129: classes 1–4 in bits 7–6; classes 5–7 in bits 1–0 replace them.
    pub(crate) fn sff8636(ext_identifier: u8) -> Self {
        let class = match ext_identifier & 0x03 {
            0 => ((ext_identifier >> 6) & 0x03).saturating_add(1),
            high => high.saturating_add(4),
        };
        let max_watts = match class {
            1 => 1.5,
            2 => 2.0,
            3 => 2.5,
            4 => 3.5,
            5 => 4.0,
            6 => 4.5,
            _ => 5.0,
        };
        Self { class, max_watts }
    }
}

/// Where SFF-8472 (A0h) and SFF-8636 (upper page 00h, offsets from byte 128) agree:
/// connector, vendor fields, date code.
pub(crate) fn common(bytes: &[u8], revision_len: usize) -> Identity {
    use crate::{bit_field, text};
    Identity {
        vendor: text(bytes, 20, 16),
        vendor_oui: bytes
            .get(37..40)
            .and_then(|b| <[u8; 3]>::try_from(b).ok())
            .filter(|oui| oui != &[0, 0, 0]),
        part: text(bytes, 40, 16),
        revision: text(bytes, 56, revision_len),
        serial: text(bytes, 68, 16),
        date_code: date_code(bytes),
        connector: bit_field(bytes, 2).filter(|c| *c != 0).map(Connector::from),
        ..Identity::default()
    }
}

/// Bytes 84–91: `YYMMDDLL`.
fn date_code(bytes: &[u8]) -> Option<DateCode> {
    let digits = |at: usize| -> Option<u8> {
        let pair = bytes.get(at..at.checked_add(2)?)?;
        let [hi, lo] = <[u8; 2]>::try_from(pair).ok()?;
        let digit = |c: u8| c.is_ascii_digit().then(|| c.checked_sub(b'0')).flatten();
        digit(hi)?.checked_mul(10)?.checked_add(digit(lo)?)
    };
    let (year, month, day) = (digits(84)?, digits(86)?, digits(88)?);
    let year = 2000u16.checked_add(u16::from(year))?;
    ((1..=12).contains(&month) && (1..=31).contains(&day)).then(|| DateCode {
        year,
        month,
        day,
        lot: crate::text(bytes, 90, 2),
    })
}

/// Bit-flag compliance codes: (byte, mask, code).
pub(crate) fn flags(bytes: &[u8], table: &[(usize, u8, Compliance)]) -> Vec<Compliance> {
    table
        .iter()
        .filter(|(at, mask, _)| crate::bit(bytes, *at, *mask))
        .map(|(_, _, code)| *code)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn module_types_round_trip() {
        for code in 0..=u8::MAX {
            assert_eq!(ModuleType::from(code).code(), code);
        }
        assert_eq!(ModuleType::from(0x11).to_string(), "QSFP28");
        assert_eq!(ModuleType::from(0x7f).to_string(), "0x7f");
        assert_eq!(ModuleType::QsfpDd.layout(), None);
    }

    #[test]
    fn encodings_follow_the_layout() {
        assert_eq!(
            Encoding::decode(0x06, Layout::Sff8472),
            Some(Encoding::B64B66)
        );
        assert_eq!(
            Encoding::decode(0x05, Layout::Sff8636),
            Some(Encoding::B64B66)
        );
        assert_eq!(Encoding::decode(0x00, Layout::Sff8636), None);
    }

    #[test]
    fn power_classes() {
        assert_eq!(PowerClass::sff8636(0x00).class, 1);
        assert_eq!(PowerClass::sff8636(0xc0).class, 4);
        let class7 = PowerClass::sff8636(0xc3);
        assert_eq!((class7.class, class7.max_watts), (7, 5.0));
    }

    #[test]
    fn date_codes() {
        let mut bytes = vec![b' '; 92];
        bytes[84..92].copy_from_slice(b"231205A ");
        let date = date_code(&bytes).unwrap();
        assert_eq!((date.year, date.month, date.day), (2023, 12, 5));
        assert_eq!(date.lot, "A");
        bytes[86..88].copy_from_slice(b"13");
        assert_eq!(date_code(&bytes), None);
        assert_eq!(date_code(&[]), None);
    }

    #[test]
    fn names_extended_compliance() {
        assert_eq!(
            Compliance::Extended(ExtendedCompliance(0x02)).to_string(),
            "100GBASE-SR4 or 25GBASE-SR"
        );
        assert_eq!(
            ExtendedCompliance(0x7e).to_string(),
            "extended compliance 0x7e"
        );
    }
}
