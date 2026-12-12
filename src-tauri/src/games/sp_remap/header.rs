//! UE 5.4 FUnversionedHeader. Only fragments with bit 7 set contribute
//! bits to the single, little-endian mask following the last fragment.
use super::{binary::Reader, Result};

const MASKED: u16 = 0x80;
const LAST: u16 = 0x100;
const MAX: usize = 127;

fn mask_size(bits: usize) -> usize {
    match bits {
        0 => 0,
        1..=8 => 1,
        9..=16 => 2,
        _ => bits.div_ceil(32) * 4,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Field {
    pub slot: usize,
    pub zero: bool,
}

pub(super) fn decode(r: &mut Reader) -> Result<Vec<Field>> {
    let start = r.pos;
    let mut bits = 0;
    let mut slots = 0;
    loop {
        let word = r.u16()?;
        let values = usize::from(word >> 9);
        slots += usize::from(word & 127) + values;
        if slots > 1_000_000 || word == 0 {
            return Err("无效的 UPS 片段".into());
        }
        if word & MASKED != 0 {
            bits += values;
        }
        if word & LAST != 0 {
            break;
        }
    }
    let fragments = &r.data[start..r.pos];
    let mask = r.take(mask_size(bits))?;
    let mut fields = Vec::new();
    let mut slot = 0;
    let mut bit = 0;
    for pair in fragments.chunks_exact(2) {
        let word = u16::from_le_bytes([pair[0], pair[1]]);
        slot += usize::from(word & 127);
        let masked = word & MASKED != 0;
        for _ in 0..word >> 9 {
            let zero = masked && mask[bit / 8] & (1 << (bit % 8)) != 0;
            fields.push(Field { slot, zero });
            slot += 1;
            bit += usize::from(masked);
        }
    }
    Ok(fields)
}

/// Fields must be in strictly increasing target slot order.
pub(super) fn encode(mut fields: &[Field], out: &mut Vec<u8>) {
    if fields.is_empty() {
        out.extend(LAST.to_le_bytes());
        return;
    }
    let mut mask = Vec::new();
    let mut bit = 0;
    let mut next = 0;
    while let Some(first) = fields.first() {
        let mut skip = first.slot - next;
        while skip > MAX {
            out.extend((MAX as u16).to_le_bytes());
            skip -= MAX;
        }
        let count = fields
            .iter()
            .take(MAX)
            .enumerate()
            .take_while(|(i, f)| f.slot == first.slot + i)
            .count();
        let (run, rest) = fields.split_at(count);
        let mut word = skip as u16 | (count as u16) << 9;
        if run.iter().any(|f| f.zero) {
            word |= MASKED;
            mask.resize(mask_size(bit + count), 0u8);
            for field in run {
                if field.zero {
                    mask[bit / 8] |= 1 << (bit % 8);
                }
                bit += 1;
            }
        }
        if rest.is_empty() {
            word |= LAST;
        }
        out.extend(word.to_le_bytes());
        next = first.slot + count;
        fields = rest;
    }
    out.extend(mask);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_skips_and_runs_and_packs_only_masked_fragments() {
        for (count, bytes) in [
            (1, 1),
            (8, 1),
            (9, 2),
            (16, 2),
            (17, 4),
            (32, 4),
            (33, 8),
            (127, 16),
            (128, 16),
            (270, 36),
        ] {
            let mut fields = vec![Field {
                slot: 0,
                zero: false,
            }];
            fields.extend((0..count).map(|i| Field {
                slot: i + 258,
                zero: i % 3 == 0 || i + 1 == count,
            }));
            let mut data = vec![];
            encode(&fields, &mut data);
            assert_eq!(data[..6], [0, 2, 127, 0, 127, 0]);
            assert_eq!(data.len(), 6 + count.div_ceil(127) * 2 + bytes);
            let mut r = Reader::new(&data);
            assert_eq!(decode(&mut r).unwrap(), fields);
            assert_eq!(r.remaining(), 0);
        }
        let mut encoded = vec![];
        encode(&[], &mut encoded);
        assert_eq!(encoded, [0, 1]);
        assert!(decode(&mut Reader::new(&[12, 1])).unwrap().is_empty());
        assert!(decode(&mut Reader::new(&[0x80, 3])).is_err());
    }

    #[test]
    fn multiple_runs_share_mask_bytes() {
        let fields = [
            Field {
                slot: 2,
                zero: true,
            },
            Field {
                slot: 3,
                zero: false,
            },
            Field {
                slot: 6,
                zero: false,
            },
            Field {
                slot: 9,
                zero: true,
            },
        ];
        let mut data = vec![];
        encode(&fields, &mut data);
        assert_eq!(data, [0x82, 4, 2, 2, 0x82, 3, 5]);
        assert_eq!(decode(&mut Reader::new(&data)).unwrap(), fields);
    }
}
