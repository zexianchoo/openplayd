//! Bounds a binary property list before the general parser expands it.
use plist::{Dictionary, Value};
use std::io::Cursor;

/// Parses a dictionary whose containers form a tree. The general parser expands
/// every reference, so a small body that reuses arrays could fill memory.
pub fn dictionary(body: &[u8]) -> Option<Dictionary> {
    if !body.starts_with(b"bplist00") || !is_tree(body)? {
        return None;
    }
    // Not `from_bytes`, which turns dates into text and panics on some of them.
    Value::from_reader(Cursor::new(body))
        .ok()?
        .into_dictionary()
}

fn number(body: &[u8], at: usize, size: usize) -> Option<usize> {
    let bytes = body.get(at..at.checked_add(size)?)?;
    if size > 8 {
        return None;
    }
    let value = bytes.iter().fold(0, |n: u64, b| n << 8 | u64::from(*b));
    usize::try_from(value).ok()
}

fn is_tree(body: &[u8]) -> Option<bool> {
    let trailer = body.len().checked_sub(32)?;
    let offset_size = usize::from(body[trailer + 6]);
    let ref_size = usize::from(body[trailer + 7]);
    let objects = number(body, trailer + 8, 8)?;
    let table = number(body, trailer + 24, 8)?;
    if offset_size == 0 || ref_size == 0 || objects > body.len() {
        return None;
    }
    let object = |index: usize| {
        let at = number(body, table.checked_add(index * offset_size)?, offset_size)?;
        Some((at, *body.get(at)?))
    };
    let is_container = |marker: u8| matches!(marker >> 4, 0xa | 0xc | 0xd);
    let mut used = vec![false; objects];
    let mut total = 0_usize;
    for index in 0..objects {
        let (at, marker) = object(index)?;
        if !is_container(marker) {
            continue;
        }
        let (mut count, mut first) = (usize::from(marker & 0xf), at + 1);
        if count == 0xf {
            let size = *body.get(first)?;
            if size >> 4 != 1 || size & 0xf > 3 {
                return None;
            }
            let size = 1 << (size & 0xf);
            count = number(body, first + 1, size)?;
            first += 1 + size;
        }
        if marker >> 4 == 0xd {
            count = count.checked_mul(2)?;
        }
        total = total.checked_add(count)?;
        if total > body.len() {
            return Some(false);
        }
        for n in 0..count {
            let child = number(body, first.checked_add(n * ref_size)?, ref_size)?;
            let seen = used.get_mut(child)?;
            if is_container(object(child)?.1) && std::mem::replace(seen, true) {
                return Some(false);
            }
        }
    }
    Some(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Objects are `[dict {"a": first array}, "a", arrays...]`, one-byte references.
    fn body(arrays: &[&[u8]]) -> Vec<u8> {
        let mut out = b"bplist00".to_vec();
        let mut objects = vec![vec![0xd1, 1, 2], vec![0x51, b'a']];
        for refs in arrays {
            objects.push([&[0xa0 | refs.len() as u8][..], refs].concat());
        }
        let mut offsets = Vec::new();
        for object in &objects {
            offsets.extend((out.len() as u16).to_be_bytes());
            out.extend(object);
        }
        let table = out.len() as u64;
        out.extend(&offsets);
        out.extend([0, 0, 0, 0, 0, 0, 2, 1]);
        for value in [objects.len() as u64, 0, table] {
            out.extend(value.to_be_bytes());
        }
        out
    }

    #[test]
    fn accepts_a_tree_and_repeated_scalars() {
        let parsed = dictionary(&body(&[&[3, 4], &[1, 1], &[]])).unwrap();
        assert_eq!(parsed["a"].as_array().unwrap().len(), 2);
    }

    /// Found by QA: `{"a": date}` one hundred billion seconds before 2001.
    #[test]
    fn a_date_before_year_zero_does_not_panic() {
        let mut body = b"bplist00\xd1\x01\x02\x51a\x33\xc2\x37\x48\x76\xe8\0\0\0".to_vec();
        body.extend(b"\x08\x0b\x0d\0\0\0\0\0\0\x01\x01");
        for value in [3_u64, 0, 0x16] {
            body.extend(value.to_be_bytes());
        }
        assert_eq!(body.len(), 57);
        // Windows cannot hold this date, so the parser refuses it there.
        assert!(dictionary(&body).is_none_or(|d| d["a"].as_date().is_some()));
    }

    #[test]
    fn refuses_arrays_nested_too_deeply() {
        let refs: Vec<[u8; 1]> = (3..203).map(|n| [n]).collect();
        let mut arrays: Vec<&[u8]> = refs.iter().map(|r| &r[..]).collect();
        arrays.push(&[]);
        assert!(dictionary(&body(&arrays)).is_none());
        assert!(dictionary(&body(&[&[3], &[]])).is_some());
    }

    #[test]
    fn refuses_reused_arrays_cycles_and_every_truncation() {
        // Each level doubles the one below, so this would expand to 2^12 leaves.
        let refs: Vec<[u8; 2]> = (3..15).map(|n| [n, n]).collect();
        let mut arrays: Vec<&[u8]> = refs.iter().map(|r| &r[..]).collect();
        arrays.push(&[]);
        assert!(dictionary(&body(&arrays)).is_none());
        assert!(dictionary(&body(&[&[2]])).is_none());
        let good = body(&[&[1]]);
        for end in 0..good.len() {
            assert!(dictionary(&good[..end]).is_none(), "{end}");
        }
        for at in 0..good.len() {
            for value in [0, 0xdf, 0xff] {
                let mut bad = good.clone();
                bad[at] = value;
                let _ = dictionary(&bad);
            }
        }
        assert!(dictionary(b"<plist><dict/></plist>").is_none());
    }
}
