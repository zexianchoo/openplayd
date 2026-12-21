/// The requested bytes are not available. The reader has not advanced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Truncated;

/// Reads network-order fields from a borrowed slice.
pub struct Reader<'a> {
    remaining: &'a [u8],
}

impl<'a> Reader<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Self { remaining: bytes }
    }

    pub fn take(&mut self, len: usize) -> Result<&'a [u8], Truncated> {
        let (bytes, rest) = self.remaining.split_at_checked(len).ok_or(Truncated)?;
        self.remaining = rest;
        Ok(bytes)
    }

    fn read_array<const N: usize>(&mut self) -> Result<[u8; N], Truncated> {
        let (bytes, rest) = self.remaining.split_first_chunk::<N>().ok_or(Truncated)?;
        self.remaining = rest;
        Ok(*bytes)
    }

    pub fn read_u16_be(&mut self) -> Result<u16, Truncated> {
        self.read_array().map(u16::from_be_bytes)
    }

    pub fn read_u32_be(&mut self) -> Result<u32, Truncated> {
        self.read_array().map(u32::from_be_bytes)
    }
}

#[test]
fn reads_network_order() {
    let mut reader = Reader::new(&[0x81, 2, 3, 4, 5, 6]);
    assert_eq!(reader.read_u16_be(), Ok(0x8102));
    assert_eq!(reader.read_u32_be(), Ok(0x03040506));
    assert_eq!(reader.take(1), Err(Truncated));
    assert_eq!(reader.take(0), Ok(&[][..]));
}

#[test]
fn failed_reads_preserve_the_remaining_bytes() {
    let mut reader = Reader::new(b"abcd");
    assert_eq!(reader.take(1), Ok(&b"a"[..]));
    assert_eq!(reader.take(usize::MAX), Err(Truncated));
    assert_eq!(reader.read_u32_be(), Err(Truncated));
    assert_eq!(reader.take(2), Ok(&b"bc"[..]));
    assert_eq!(reader.read_u16_be(), Err(Truncated));
    assert_eq!(reader.take(1), Ok(&b"d"[..]));
}
