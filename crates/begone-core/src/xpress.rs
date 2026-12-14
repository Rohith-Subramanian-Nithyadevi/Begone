//! LZ77+Huffman ("Xpress Huffman") decompression, as specified in
//! [MS-XCA] section 2.2.4. Windows 10 and 11 store Prefetch files in this format
//! behind a small `MAM` header.
//!
//! The stream is a series of blocks. Each block starts with a 256-byte table of
//! 4-bit code lengths for 512 symbols (0-255 literals, 256-511 matches), then a
//! bit stream read as little-endian 16-bit words, most significant bit first.
//! A block produces 65,536 output bytes (the last one fewer).

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    Truncated,
    BadTable,
    BadMatch,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Error::Truncated => "compressed data ends early",
            Error::BadTable => "invalid Huffman table",
            Error::BadMatch => "match points before the start of the output",
        })
    }
}

impl std::error::Error for Error {}

const TABLE_BITS: u32 = 15;
const BLOCK: usize = 65_536;

fn build_table(lengths: &[u8; 512]) -> Result<Vec<u16>, Error> {
    let mut table = vec![0u16; 1 << TABLE_BITS];
    let mut pos = 0usize;
    for bits in 1..=15u32 {
        for (sym, &len) in lengths.iter().enumerate() {
            if u32::from(len) == bits {
                let n = 1usize << (TABLE_BITS - bits);
                if pos + n > table.len() {
                    return Err(Error::BadTable);
                }
                table[pos..pos + n].fill(sym as u16);
                pos += n;
            }
        }
    }
    if pos != table.len() {
        return Err(Error::BadTable);
    }
    Ok(table)
}

struct Input<'a> {
    data: &'a [u8],
    pos: usize,
}

impl Input<'_> {
    /// Past the end reads as zero: encoders pad the final words.
    fn u16(&mut self) -> u32 {
        let v = match self.data.get(self.pos..self.pos + 2) {
            Some(b) => u32::from(u16::from_le_bytes([b[0], b[1]])),
            None => 0,
        };
        self.pos += 2;
        v
    }
    fn u8(&mut self) -> Result<u32, Error> {
        let v = *self.data.get(self.pos).ok_or(Error::Truncated)?;
        self.pos += 1;
        Ok(u32::from(v))
    }
    fn u32(&mut self) -> Result<u32, Error> {
        let b = self
            .data
            .get(self.pos..self.pos + 4)
            .ok_or(Error::Truncated)?;
        self.pos += 4;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
}

/// Decompress `input` into exactly `out_len` bytes.
pub fn decompress(input: &[u8], out_len: usize) -> Result<Vec<u8>, Error> {
    let mut out: Vec<u8> = Vec::with_capacity(out_len);
    let mut inp = Input {
        data: input,
        pos: 0,
    };
    while out.len() < out_len {
        let header = inp
            .data
            .get(inp.pos..inp.pos + 256)
            .ok_or(Error::Truncated)?;
        let mut lengths = [0u8; 512];
        for (i, b) in header.iter().enumerate() {
            lengths[2 * i] = b & 0x0f;
            lengths[2 * i + 1] = b >> 4;
        }
        let table = build_table(&lengths)?;
        inp.pos += 256;

        let mut next_bits: u32 = (inp.u16() << 16) | inp.u16();
        let mut extra: i32 = 16;
        let block_end = out.len() + BLOCK;

        // Consume `n` bits from the window and refill when needed.
        macro_rules! consume {
            ($n:expr) => {{
                let n: u32 = $n;
                if n > 0 {
                    next_bits = if n >= 32 { 0 } else { next_bits << n };
                    extra -= n as i32;
                    if extra < 0 {
                        next_bits = next_bits.wrapping_add(inp.u16() << ((-extra) as u32));
                        extra += 16;
                    }
                }
            }};
        }

        while out.len() < block_end && out.len() < out_len {
            if inp.pos > input.len() + 4 {
                return Err(Error::Truncated);
            }
            let sym = table[(next_bits >> (32 - TABLE_BITS)) as usize] as usize;
            consume!(u32::from(lengths[sym]));
            if sym < 256 {
                out.push(sym as u8);
                continue;
            }
            let sym = sym - 256;
            let mut len = (sym & 0x0f) as u32;
            let off_bits = (sym >> 4) as u32;
            if len == 15 {
                len = inp.u8()?;
                if len == 255 {
                    len = inp.u16();
                    if len == 0 {
                        len = inp.u32()?;
                    }
                    if len < 15 {
                        return Err(Error::BadMatch);
                    }
                    len -= 15;
                }
                len += 15;
            }
            len += 3;
            let offset = if off_bits == 0 {
                0
            } else {
                next_bits >> (32 - off_bits)
            } as usize
                + (1usize << off_bits);
            consume!(off_bits);
            if offset > out.len() {
                return Err(Error::BadMatch);
            }
            let start = out.len() - offset;
            for i in 0..len as usize {
                let b = out[start + i];
                out.push(b);
            }
        }
    }
    out.truncate(out_len);
    Ok(out)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Minimal encoder for tests: every symbol has a 9-bit code (code = symbol),
    /// literals plus matches of length 3..=17. It writes the format the decoder
    /// reads, independently of the decoder's code.
    pub fn encode(ops: &[Op]) -> Vec<u8> {
        let mut out = vec![0x99u8; 256];
        let mut bits: Vec<bool> = Vec::new();
        let put = |v: u32, n: u32, bits: &mut Vec<bool>| {
            for i in (0..n).rev() {
                bits.push((v >> i) & 1 == 1);
            }
        };
        for op in ops {
            match *op {
                Op::Lit(b) => put(u32::from(b), 9, &mut bits),
                Op::Match { len, offset } => {
                    assert!((3..=17).contains(&len) && offset >= 1);
                    let off_bits = 31 - (offset as u32).leading_zeros();
                    let sym = 256 + (off_bits << 4) + (len as u32 - 3);
                    put(sym, 9, &mut bits);
                    put(offset as u32 - (1 << off_bits), off_bits, &mut bits);
                }
            }
        }
        while bits.len() % 16 != 0 {
            bits.push(false);
        }
        for w in bits.chunks(16) {
            let v = w.iter().fold(0u16, |acc, &b| (acc << 1) | u16::from(b));
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(&[0, 0, 0, 0]);
        out
    }

    #[derive(Clone, Copy)]
    pub enum Op {
        Lit(u8),
        Match { len: usize, offset: usize },
    }

    #[test]
    fn literals_and_matches() {
        let mut ops: Vec<Op> = b"abcabc".iter().map(|&b| Op::Lit(b)).collect();
        ops.push(Op::Match { len: 9, offset: 3 }); // overlapping copy
        ops.push(Op::Lit(b'!'));
        ops.push(Op::Match { len: 4, offset: 16 });
        let data = encode(&ops);
        let out = decompress(&data, 6 + 9 + 1 + 4).unwrap();
        let mut want = b"abcabcabcabcabc!".to_vec();
        let s = want.len() - 16;
        want.extend_from_slice(&want.clone()[s..s + 4]);
        assert_eq!(out, want);
    }

    #[test]
    fn rejects_bad_input() {
        assert_eq!(decompress(&[0u8; 10], 5), Err(Error::Truncated));
        assert_eq!(decompress(&[0u8; 260], 5), Err(Error::BadTable));
        let data = encode(&[Op::Match { len: 3, offset: 5 }]);
        assert_eq!(decompress(&data, 3), Err(Error::BadMatch));
    }
}
