use std::io::{self, Write};

use semantic_action::{LlmRequestContentPage, SemanticActionStoreError};

use super::{
    canonical::{CanonicalTraversal, ContentOutput},
    read::{BlockMeta, ContentReader},
};

impl ContentReader<'_> {
    pub(in crate::semantic_actions) fn page(
        &self,
        offset: usize,
        max_bytes: usize,
    ) -> Result<LlmRequestContentPage, SemanticActionStoreError> {
        let offset = offset as u64;
        let remaining = self
            .canonical_body_bytes
            .checked_sub(offset)
            .ok_or_else(|| Self::error("offset is past the end of the canonical body"))?;
        let limit = max_bytes.min(usize::try_from(remaining).unwrap_or(usize::MAX));
        let mut output = PageWriter {
            reader: self,
            skip: offset,
            bytes: Vec::new(),
            limit,
        };
        if limit > 0 {
            output.bytes.try_reserve_exact(limit).map_err(Self::error)?;
            if let Err(error) =
                CanonicalTraversal::new(&self.blocks).write(&self.skeleton, &mut output)
            {
                if error.kind() != io::ErrorKind::WriteZero {
                    return Err(Self::error(error));
                }
            }
        }
        let body_json = match String::from_utf8(output.bytes) {
            Ok(body) => body,
            Err(error) if error.utf8_error().error_len().is_none() => {
                let end = error.utf8_error().valid_up_to();
                let mut bytes = error.into_bytes();
                bytes.truncate(end);
                String::from_utf8(bytes).map_err(Self::error)?
            }
            Err(error) => return Err(Self::error(error)),
        };
        let returned_bytes = body_json.len() as u64;
        if returned_bytes == 0 && remaining > 0 {
            return Err(Self::error("max_bytes cannot fit the next UTF-8 character"));
        }
        Ok(LlmRequestContentPage {
            trace_id: self.trace_id,
            action_id: self.action_id.clone(),
            format_version: self.format_version,
            canonical_body_bytes: self.canonical_body_bytes,
            returned_bytes,
            truncated: returned_bytes < remaining,
            body_json,
        })
    }
}

struct PageWriter<'r, 'c> {
    reader: &'r ContentReader<'c>,
    skip: u64,
    bytes: Vec<u8>,
    limit: usize,
}

impl PageWriter<'_, '_> {
    fn skip_bytes(&mut self, bytes: u64) -> u64 {
        let skipped = self.skip.min(bytes);
        self.skip -= skipped;
        skipped
    }

    fn remaining(&self) -> usize {
        self.limit.saturating_sub(self.bytes.len())
    }
    fn complete() -> io::Error {
        io::Error::new(io::ErrorKind::WriteZero, "canonical page complete")
    }
}

impl Write for PageWriter<'_, '_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.is_empty() {
            return Ok(0);
        }
        let skipped = self.skip_bytes(bytes.len() as u64) as usize;
        let count = (bytes.len() - skipped).min(self.remaining());
        let consumed = skipped + count;
        if consumed == 0 {
            return Err(Self::complete());
        }
        self.bytes.extend_from_slice(&bytes[skipped..consumed]);
        Ok(consumed)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl ContentOutput for PageWriter<'_, '_> {
    fn block(&mut self, meta: &BlockMeta) -> io::Result<()> {
        if self.remaining() == 0 {
            return Err(Self::complete());
        }
        let skipped = self.skip_bytes(meta.bytes);
        let available = usize::try_from(meta.bytes - skipped).map_err(io::Error::other)?;
        if available == 0 {
            return Ok(());
        }
        let count = self.remaining().min(available);
        let blob = self
            .reader
            .blob(meta)
            .map_err(|error| io::Error::other(error.message))?;
        let start = self.bytes.len();
        self.bytes.resize(start + count, 0);
        let block_offset = usize::try_from(skipped).map_err(io::Error::other)?;
        blob.read_at_exact(&mut self.bytes[start..], block_offset)
            .map_err(io::Error::other)?;
        if count < available {
            return Err(Self::complete());
        }
        Ok(())
    }
}
