//! Shared bounds checks for layouts with PC-relative calls.
use super::handshake_locator::FunctionLookup;
use crate::elf::ElfImage;

pub(super) struct LayoutCode<'a> {
    image: &'a ElfImage,
    frames: FunctionLookup<'a>,
    ranges: Vec<(usize, &'a [u8])>,
}

impl<'a> LayoutCode<'a> {
    pub(super) fn new(image: &'a ElfImage) -> Option<Self> {
        Some(Self {
            image,
            frames: FunctionLookup::new(image).ok()?,
            ranges: image.executable_file_ranges().ok()?,
        })
    }

    // A branch to the middle of a function must not qualify as an entry.
    pub(super) fn function(&self, address: u64) -> Option<&'a [u8]> {
        let (start, end) = self.frames.range(address).ok()?;
        if start != address {
            return None;
        }
        self.executable(start, usize::try_from(end.checked_sub(start)?).ok()?)
    }

    // A caller or an assignment can start inside a function, but its
    // instructions must all belong to the same unwind range.
    pub(super) fn block(&self, address: u64, length: usize) -> Option<&'a [u8]> {
        let (start, end) = self.frames.range(address).ok()?;
        if address < start || address.checked_add(length as u64)? > end {
            return None;
        }
        self.executable(address, length)
    }

    fn executable(&self, address: u64, length: usize) -> Option<&'a [u8]> {
        let offset = self.image.file_offset_for_virtual_address(address).ok()?;
        let last = u64::try_from(length.checked_sub(1)?).ok()?;
        if self
            .image
            .file_offset_for_virtual_address(address.checked_add(last)?)
            .ok()?
            != offset.checked_add(last)?
        {
            return None;
        }
        let offset = usize::try_from(offset).ok()?;
        self.ranges.iter().find_map(|(base, bytes)| {
            let index = offset.checked_sub(*base)?;
            bytes.get(index..index.checked_add(length)?)
        })
    }
}
