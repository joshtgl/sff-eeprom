# sff-eeprom

Decodes pluggable transceiver EEPROMs, as `ethtool -m` reads them: SFP and SFP+
(SFF-8472) and QSFP, QSFP+ and QSFP28 (SFF-8636).

- **Identity:** module type, vendor, OUI, part number, revision, serial number, date
  code, connector, Ethernet and cable compliance codes (with SFF-8024's extended codes
  for 25G and faster), encoding, nominal rate, wavelength, supported lengths per fibre
  type, power class, and the raw transceiver code bytes for everything else.
- **Signals per lane:** receiver and transmitter loss of signal, transmitter fault and
  CDR loss of lock, where the module reports them.
- **Digital diagnostics:** temperature, supply voltage, and per lane laser bias and
  transmit and receive power; the module's thresholds, and the alarms and warnings
  against them. Externally calibrated SFPs are converted with their calibration
  constants.

Pure decoding, no I/O and no dependencies. The crate says which 128-byte half pages to
read; the caller reads them (over ethtool netlink, `SIOCETHTOOL`, or from a dump):

- `read(&mut reader)` or `read_async(&mut reader)` with a `ReadPage` or `AsyncReadPage`
  implementation, which only knows how to read one half page at an address;
- or drive a `Decoder` yourself: `Decoder::new(first_page)`, then read each
  `next_page()` and hand it to `add_page` until there are none left, then `decode()`.

Decoding never fails: a page that could not be read, or short data, leaves fields
empty, and `Module::dom_missing` says why diagnostics are absent. Module types managed
with CMIS (QSFP-DD, OSFP) are recognised but not decoded yet.

## Installation

```sh
cargo add sff-eeprom
# or, with `serde::Serialize` on the decoded types:
cargo add sff-eeprom --features serde
```

Any platform; no dependencies by default. Minimum Rust version 1.85.

## Example

```rust
use std::collections::HashMap;
use sff_eeprom::{Compliance, PageAddr, ReadPage, read};

/// Pages from a saved dump; in a real program, an ethtool netlink request.
struct Dump(HashMap<PageAddr, Vec<u8>>);

impl ReadPage for Dump {
    type Error = &'static str;
    fn read_page(&mut self, page: PageAddr) -> Result<Vec<u8>, Self::Error> {
        self.0.get(&page).cloned().ok_or("not in the dump")
    }
}

// The first half page of A0h of a 10GBASE-SR SFP without diagnostics.
let mut a0 = vec![0u8; 128];
a0[0] = 0x03; // SFP
a0[3] = 0x10; // 10GBASE-SR
a0[20..36].copy_from_slice(b"ACME            ");
a0[40..56].copy_from_slice(b"SFP-10G-SR      ");

let module = read(&mut Dump(HashMap::from([(PageAddr::FIRST, a0)]))).unwrap();
assert_eq!(module.module_type.to_string(), "SFP");
let identity = module.identity.unwrap();
assert_eq!(identity.vendor, "ACME");
assert_eq!(identity.compliance, [Compliance::TenGBaseSr]);
assert_eq!(module.dom_missing.unwrap().to_string(), "no diagnostics");
```

## Features

- `serde`: derives `serde::Serialize` on the decoded types, with camel-case field
  names (`domMissing`, `txPowerDbm`, ...).

## Development

`nix develop` gives a shell with the Rust toolchain, rust-analyzer and cargo-deny;
`nix flake check` builds the crate and runs its tests. Without Nix:

```sh
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-features
cargo deny check
```

CI runs only the deterministic `cargo deny` checks (bans, licenses, sources); RustSec
advisories are checked by a separate workflow, `advisories.yml`, on dependency changes
and daily, and a failing daily run opens a "Security advisories" issue.

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or
  <https://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](LICENSE-MIT) or <https://opensource.org/licenses/MIT>)

at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for
inclusion in this project by you, as defined in the Apache-2.0 license, shall be dual
licensed as above, without any additional terms or conditions.
