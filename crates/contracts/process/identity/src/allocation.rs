//! Process identity range allocation supplied by the owning persistence backend.

/// Reserves process IDs from the application's authoritative allocator.
///
/// The returned half-open range must start at the end of the preceding range.
/// A successful reservation remains consumed even if later registration fails.
pub trait ProcessIdAllocator {
    type Error;

    fn reserve_block(&mut self) -> Result<std::ops::Range<u64>, Self::Error>;
}
