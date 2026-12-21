use std::io::{self, ErrorKind::InvalidData, Write};

const MAX_NAL: usize = 4 * 1024 * 1024;

/// Clear H.264 RTP payloads for one stream, in transmission order.
#[derive(Default)]
pub(super) struct Depacketizer {
    pending: Option<Fragment>,
}

struct Fragment {
    next_sequence: u16,
    timestamp: u32,
    nal: Vec<u8>,
}

impl Depacketizer {
    pub(super) fn finish(&self) -> io::Result<()> {
        if self.pending.is_some() {
            return Err(InvalidData.into());
        }
        Ok(())
    }

    pub(super) fn push(
        &mut self,
        sequence: u16,
        timestamp: u32,
        payload: &[u8],
        output: &mut impl Write,
    ) -> io::Result<()> {
        // Only a valid, unfinished FU-A restores state. Any error drops it.
        let pending = self.pending.take();
        let (&indicator, rest) = payload.split_first().ok_or(InvalidData)?;
        if indicator & 0x80 != 0 {
            return Err(InvalidData.into());
        }
        match indicator & 0x1f {
            1..=23 if pending.is_none() => return write_nal(output, payload),
            24 if pending.is_none() => return stap_a(rest, output),
            28 => {}
            _ => return Err(InvalidData.into()),
        }

        let (&fu, data) = rest.split_first().ok_or(InvalidData)?;
        let start = fu & 0x80 != 0;
        let end = fu & 0x40 != 0;
        let kind = fu & 0x1f;
        if data.is_empty() || fu & 0x20 != 0 || (start && end) || !(1..=23).contains(&kind) {
            return Err(InvalidData.into());
        }
        let header = (indicator & 0x60) | kind;
        let mut nal = match (start, pending) {
            (true, None) => vec![header],
            (false, Some(fragment))
                if fragment.next_sequence == sequence
                    && fragment.timestamp == timestamp
                    && fragment.nal.first() == Some(&header) =>
            {
                fragment.nal
            }
            _ => return Err(InvalidData.into()),
        };
        if data.len() > MAX_NAL - nal.len() {
            return Err(InvalidData.into());
        }
        // Grow geometrically without letting spare capacity exceed the cap.
        let needed = nal.len() + data.len();
        if needed > nal.capacity() {
            nal.reserve_exact(needed.next_power_of_two() - nal.len());
        }
        nal.extend_from_slice(data);
        if end {
            return write_nal(output, &nal);
        }
        self.pending = Some(Fragment {
            next_sequence: sequence.wrapping_add(1),
            timestamp,
            nal,
        });
        Ok(())
    }
}

fn stap_a(data: &[u8], output: &mut impl Write) -> io::Result<()> {
    if data.is_empty() {
        return Err(InvalidData.into());
    }
    // Validate the entire aggregate before emitting its first NAL. Both passes
    // borrow the packet, so no unbounded list of offsets or copies is needed.
    let mut rest = data;
    while !rest.is_empty() {
        (_, rest) = stap_unit(rest)?;
    }
    rest = data;
    while !rest.is_empty() {
        let (nal, tail) = stap_unit(rest)?;
        write_nal(output, nal)?;
        rest = tail;
    }
    Ok(())
}

fn stap_unit(data: &[u8]) -> io::Result<(&[u8], &[u8])> {
    let (length, rest) = data.split_first_chunk::<2>().ok_or(InvalidData)?;
    let size = usize::from(u16::from_be_bytes(*length));
    let (nal, tail) = rest.split_at_checked(size).ok_or(InvalidData)?;
    let &header = nal.first().ok_or(InvalidData)?;
    if header & 0x80 != 0 || !(1..=23).contains(&(header & 0x1f)) {
        return Err(InvalidData.into());
    }
    Ok((nal, tail))
}

fn write_nal(output: &mut impl Write, nal: &[u8]) -> io::Result<()> {
    output.write_all(&[0, 0, 0, 1])?;
    output.write_all(nal)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_and_stap_a_preserve_nal_order() {
        let mut dep = Depacketizer::default();
        let mut out = Vec::new();
        dep.push(1, 90, &[0x61, 1], &mut out).unwrap();
        dep.push(2, 180, &[0x78, 0, 2, 0x67, 2, 0, 3, 0x68, 3, 4], &mut out)
            .unwrap();
        assert_eq!(
            out,
            [
                0, 0, 0, 1, 0x61, 1, 0, 0, 0, 1, 0x67, 2, 0, 0, 0, 1, 0x68, 3, 4
            ]
        );
    }

    #[test]
    fn invalid_packets_never_emit_even_a_valid_stap_prefix() {
        let mut dep = Depacketizer::default();
        let mut out = Vec::new();
        for packet in [
            &[][..],
            &[0],
            &[0xe5, 1],
            &[25, 1],
            &[0x78],
            &[0x78, 0],
            &[0x78, 0, 0],
            &[0x78, 0, 2, 0x67, 1, 0, 3, 0x68, 2],
            &[0x78, 0, 2, 0x7c, 1],
            &[0x78, 0, 2, 0x78, 1],
            &[0x78, 0, 2, 0xe7, 1],
            &[0x7c],
            &[0x7c, 0x85],
            &[0x7c, 0xc5, 1],
            &[0x7c, 0xa5, 1],
            &[0x7c, 0x98, 1],
            &[0x7c, 5, 1],
            &[0x7c, 0x45, 1],
        ] {
            let err = dep.push(1, 42, packet, &mut out).unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::InvalidData, "{packet:?}");
            assert!(out.is_empty());
        }
    }

    #[test]
    fn fu_a_wraps_sequence_and_waits_for_the_end() {
        let mut dep = Depacketizer::default();
        let mut out = Vec::new();
        dep.push(u16::MAX, 42, &[0x7c, 0x85, 1], &mut out).unwrap();
        dep.push(0, 42, &[0x7c, 5, 2, 3], &mut out).unwrap();
        assert!(out.is_empty());
        dep.push(1, 42, &[0x7c, 0x45, 4], &mut out).unwrap();
        assert_eq!(out, [0, 0, 0, 1, 0x65, 1, 2, 3, 4]);
    }

    #[test]
    fn discontinuity_discards_partial_data_and_allows_recovery() {
        for (seq, time, packet) in [
            (10, 42, &[0x7c, 0x45, 2][..]),
            (12, 42, &[0x7c, 0x45, 2]),
            (11, 43, &[0x7c, 0x45, 2]),
            (11, 42, &[0x7c, 0x41, 2]),
            (11, 42, &[0x5c, 0x45, 2]),
            (11, 42, &[0x7c, 0x85, 2]),
            (11, 42, &[0x61, 2]),
            (11, 42, &[]),
        ] {
            let mut dep = Depacketizer::default();
            let mut out = Vec::new();
            dep.push(10, 42, &[0x7c, 0x85, 1], &mut out).unwrap();
            let err = dep.push(seq, time, packet, &mut out).unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::InvalidData);
            assert!(dep.push(11, 42, &[0x7c, 0x45, 3], &mut out).is_err());
            dep.push(12, 43, &[0x61, 4], &mut out).unwrap();
            assert_eq!(out, [0, 0, 0, 1, 0x61, 4]);
        }
    }

    #[test]
    fn fragment_limit_includes_the_reconstructed_header() {
        let mut start = vec![1; 4 * 1024 * 1024];
        start[..2].copy_from_slice(&[0x7c, 0x85]);
        let mut dep = Depacketizer::default();
        let mut out = Vec::new();
        dep.push(1, 42, &start, &mut out).unwrap();
        let err = dep.push(2, 42, &[0x7c, 0x45, 2, 3], &mut out).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        assert!(out.is_empty());
        dep.push(3, 43, &start, &mut out).unwrap();
        dep.push(4, 43, &[0x7c, 0x45, 2], &mut out).unwrap();
        assert_eq!(out.len(), 4 + 4 * 1024 * 1024);
    }
}
