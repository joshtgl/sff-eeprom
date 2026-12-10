//! Reading a module: which pages to read, and decoding them once read.

use std::fmt;
use std::future::Future;

use crate::{Layout, Module, ModuleType, sff8472, sff8636};

/// Bytes in each page read: the kernel will not cross a 128-byte half page.
pub const HALF_PAGE: u8 = 128;

/// One 128-byte half page of a module's memory, as ethtool's netlink `MODULE_EEPROM`
/// request addresses it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize),
    serde(rename_all = "camelCase")
)]
pub struct PageAddr {
    /// I²C address: `0x50` for identity and (on QSFP) everything else, `0x51` for an
    /// SFP's diagnostics.
    pub i2c_address: u8,
    /// Bank, for modules with more than one; always 0 for SFF-8472 and SFF-8636.
    pub bank: u8,
    /// Page; selects which upper half page is mapped at offset 128.
    pub page: u8,
    /// 0 for the lower half page, 128 for the upper. Each read is [`HALF_PAGE`] bytes.
    pub offset: u8,
}

impl PageAddr {
    /// Byte 0 onwards at `0x50`: every module's identifier, and the start of its memory.
    pub const FIRST: Self = Self::new(0x50, 0, 0, 0);

    /// A half page at an address.
    #[must_use]
    pub const fn new(i2c_address: u8, bank: u8, page: u8, offset: u8) -> Self {
        Self {
            i2c_address,
            bank,
            page,
            offset,
        }
    }
}

impl fmt::Display for PageAddr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // As the standards name them: A0h/A2h by address, then pages of the upper half.
        match (self.i2c_address, self.offset) {
            (0x50, 0) => f.write_str("A0h")?,
            (0x51, 0) => f.write_str("A2h")?,
            (0x50, _) => write!(f, "page {:02x}h", self.page)?,
            (addr, offset) => write!(
                f,
                "i2c 0x{addr:02x} page {:02x}h offset {offset}",
                self.page
            )?,
        }
        if self.bank != 0 {
            write!(f, " bank {}", self.bank)?;
        }
        Ok(())
    }
}

/// Decodes a module from its pages, and says which pages it needs.
///
/// No I/O: read [`PageAddr::FIRST`], pass it to [`Decoder::new`], then read each page
/// [`Decoder::next_page`] names and hand it to [`Decoder::add_page`] until it returns
/// `None`. [`read`] and [`read_async`] run that loop over a [`ReadPage`] or
/// [`AsyncReadPage`].
///
/// ```
/// use sff_eeprom::{Decoder, PageAddr};
///
/// // An SFP without diagnostics: the first half page is all it needs.
/// let mut a0 = vec![0u8; 128];
/// a0[0] = 0x03;
/// let decoder = Decoder::new(a0);
/// assert_eq!(decoder.next_page(), None);
/// assert_eq!(decoder.decode().module_type.to_string(), "SFP");
/// ```
#[derive(Debug, Clone)]
pub struct Decoder {
    first: Vec<u8>,
    pages: Vec<(PageAddr, Result<Vec<u8>, String>)>,
}

impl Decoder {
    /// Starts from the bytes read at [`PageAddr::FIRST`].
    #[must_use]
    pub fn new(first: Vec<u8>) -> Self {
        Self {
            first,
            pages: Vec::new(),
        }
    }

    /// The module's type, from its first byte.
    #[must_use]
    pub fn module_type(&self) -> ModuleType {
        ModuleType::from(self.first.first().copied().unwrap_or_default())
    }

    /// The next page to read, or `None` once [`Decoder::decode`] has all it needs.
    #[must_use]
    pub fn next_page(&self) -> Option<PageAddr> {
        self.wanted()
            .into_iter()
            .find(|want| !self.pages.iter().any(|(have, _)| have == want))
    }

    /// Adds a page that was read, or why it could not be. A page that could not be read
    /// is not asked for again; decoding says what is missing because of it.
    pub fn add_page<E: fmt::Display>(&mut self, page: PageAddr, data: Result<Vec<u8>, E>) {
        let data = data.map_err(|e| e.to_string());
        match self.pages.iter_mut().find(|(have, _)| *have == page) {
            Some(slot) => slot.1 = data,
            None => self.pages.push((page, data)),
        }
    }

    /// Decodes what has been read. Never fails: pages that are missing or short leave
    /// fields empty, and [`Module::dom_missing`] says why diagnostics are absent.
    #[must_use]
    pub fn decode(&self) -> Module {
        match self.module_type().layout() {
            Some(Layout::Sff8472) => sff8472::decode(&self.first, self.page(sff8472::A2)),
            Some(Layout::Sff8636) => sff8636::decode(
                &self.first,
                self.page(sff8636::UPPER_00),
                sff8636::paged(&self.first).then(|| self.page(sff8636::UPPER_03)),
            ),
            None => Module::unsupported(self.module_type()),
        }
    }

    /// Every page the module's layout needs, given what has been read so far.
    fn wanted(&self) -> Vec<PageAddr> {
        match self.module_type().layout() {
            Some(Layout::Sff8472) => sff8472::pages(&self.first),
            Some(Layout::Sff8636) => sff8636::pages(&self.first),
            None => Vec::new(),
        }
    }

    /// A page as read; a page never read counts as unreadable.
    fn page(&self, addr: PageAddr) -> Result<&[u8], &str> {
        match self.pages.iter().find(|(have, _)| *have == addr) {
            Some((_, Ok(bytes))) => Ok(bytes),
            Some((_, Err(err))) => Err(err),
            None => Err("not read"),
        }
    }
}

/// Reads half pages of a module's memory, e.g. over ethtool netlink or from a dump.
pub trait ReadPage {
    /// Why a page could not be read.
    type Error: fmt::Display;

    /// The [`HALF_PAGE`] bytes at `page`.
    ///
    /// # Errors
    ///
    /// When the page cannot be read; [`read`] returns the error for
    /// [`PageAddr::FIRST`], and records it for any other page.
    fn read_page(&mut self, page: PageAddr) -> Result<Vec<u8>, Self::Error>;
}

/// [`ReadPage`] for async readers.
pub trait AsyncReadPage {
    /// Why a page could not be read.
    type Error: fmt::Display;

    /// The [`HALF_PAGE`] bytes at `page`.
    fn read_page(&mut self, page: PageAddr) -> impl Future<Output = Result<Vec<u8>, Self::Error>>;
}

/// Reads and decodes the module `reader` reaches.
///
/// # Errors
///
/// When [`PageAddr::FIRST`] cannot be read (no module, or no access to it). Other pages
/// that cannot be read are reported in the [`Module`].
pub fn read<R: ReadPage>(reader: &mut R) -> Result<Module, R::Error> {
    let mut decoder = Decoder::new(reader.read_page(PageAddr::FIRST)?);
    while let Some(page) = decoder.next_page() {
        let data = reader.read_page(page);
        decoder.add_page(page, data);
    }
    Ok(decoder.decode())
}

/// [`read`] for async readers. Runtime-agnostic: it only awaits `reader`.
///
/// # Errors
///
/// When [`PageAddr::FIRST`] cannot be read.
pub async fn read_async<R: AsyncReadPage>(reader: &mut R) -> Result<Module, R::Error> {
    let mut decoder = Decoder::new(reader.read_page(PageAddr::FIRST).await?);
    while let Some(page) = decoder.next_page() {
        let data = reader.read_page(page).await;
        decoder.add_page(page, data);
    }
    Ok(decoder.decode())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DomMissing;
    use std::collections::HashMap;
    use std::pin::pin;
    use std::task::{Context, Poll, Waker};

    /// Pages from the real 10GBASE-SR dump; anything else fails.
    struct Dump(HashMap<PageAddr, Vec<u8>>, Vec<PageAddr>);

    impl Dump {
        fn sfp() -> Self {
            let dump = crate::hex_dump(include_str!("../testdata/sfp-10gbase-sr.hex"));
            Self(
                HashMap::from([
                    (PageAddr::FIRST, dump[..128].to_vec()),
                    (PageAddr::new(0x51, 0, 0, 0), dump[256..384].to_vec()),
                ]),
                Vec::new(),
            )
        }
    }

    impl ReadPage for Dump {
        type Error = &'static str;
        fn read_page(&mut self, page: PageAddr) -> Result<Vec<u8>, Self::Error> {
            self.1.push(page);
            self.0.get(&page).cloned().ok_or("Input/output error")
        }
    }

    impl AsyncReadPage for Dump {
        type Error = &'static str;
        fn read_page(
            &mut self,
            page: PageAddr,
        ) -> impl Future<Output = Result<Vec<u8>, Self::Error>> {
            std::future::ready(ReadPage::read_page(self, page))
        }
    }

    #[test]
    fn reads_the_pages_the_layout_needs() {
        let mut dump = Dump::sfp();
        let m = read(&mut dump).unwrap();
        assert_eq!(dump.1, [PageAddr::FIRST, PageAddr::new(0x51, 0, 0, 0)]);
        assert_eq!(m.identity.unwrap().vendor, "ACME");
        assert!(m.dom.is_some());
    }

    #[test]
    fn reads_async_without_a_runtime() {
        let mut dump = Dump::sfp();
        let mut future = pin!(read_async(&mut dump));
        let Poll::Ready(m) = future
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
        else {
            panic!("the dump's reads are ready at once");
        };
        assert!(m.unwrap().dom.is_some());
    }

    #[test]
    fn records_unreadable_pages() {
        let mut dump = Dump::sfp();
        let _ = dump.0.remove(&PageAddr::new(0x51, 0, 0, 0));
        let m = read(&mut dump).unwrap();
        assert_eq!(
            m.dom_missing,
            Some(DomMissing::Unreadable {
                page: PageAddr::new(0x51, 0, 0, 0),
                error: "Input/output error".into()
            })
        );
        // The first page's error is the caller's.
        assert_eq!(
            read(&mut Dump(HashMap::new(), Vec::new())).unwrap_err(),
            "Input/output error"
        );
    }

    #[test]
    fn qsfp_asks_for_page_03h_only_when_paged() {
        let mut lower = vec![0u8; 128];
        lower[0] = 0x11;
        let decoder = Decoder::new(lower.clone());
        assert_eq!(decoder.next_page(), Some(PageAddr::new(0x50, 0, 0, 128)));
        let mut decoder = decoder;
        decoder.add_page(PageAddr::new(0x50, 0, 0, 128), Ok::<_, &str>(vec![0; 128]));
        assert_eq!(decoder.next_page(), Some(PageAddr::new(0x50, 0, 3, 128)));
        decoder.add_page(PageAddr::new(0x50, 0, 3, 128), Err("Invalid argument"));
        assert_eq!(decoder.next_page(), None);

        lower[2] = 0x04;
        let mut flat = Decoder::new(lower);
        flat.add_page(PageAddr::new(0x50, 0, 0, 128), Ok::<_, &str>(vec![0; 128]));
        assert_eq!(flat.next_page(), None);
    }

    #[test]
    fn unsupported_types_need_nothing_more() {
        let decoder = Decoder::new(vec![0x18]);
        assert_eq!(decoder.next_page(), None);
        let m = decoder.decode();
        assert_eq!(m.module_type.to_string(), "QSFP-DD");
        assert_eq!(m.dom_missing, Some(DomMissing::Unsupported));
    }

    #[test]
    fn names_pages() {
        assert_eq!(PageAddr::FIRST.to_string(), "A0h");
        assert_eq!(PageAddr::new(0x50, 0, 3, 128).to_string(), "page 03h");
        assert_eq!(
            PageAddr::new(0x50, 1, 0x11, 128).to_string(),
            "page 11h bank 1"
        );
    }
}
