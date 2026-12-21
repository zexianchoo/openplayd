use std::io::{self, BufRead, Read};

const HEADER_LIMIT: u64 = 16 * 1024;

#[derive(Default)]
pub(crate) struct Frame {
    bytes: Vec<u8>,
}

impl Frame {
    /// Return only complete headers. EOF and budget exhaustion both end the
    /// connection, never resynchronize on bytes from an unfinished request.
    pub(crate) fn read(&mut self, input: &mut impl BufRead) -> io::Result<Option<&[u8]>> {
        self.bytes.clear();
        // Limit the buffered reader, not the socket: any read-ahead belongs to
        // the next frame. A terminator ending at byte 16,384 still fits.
        let mut bounded = input.take(HEADER_LIMIT);
        while bounded.read_until(b'\n', &mut self.bytes)? != 0 {
            if self.bytes.ends_with(b"\r\n\r\n") {
                return Ok(Some(&self.bytes));
            }
        }
        Ok(None)
    }
}
