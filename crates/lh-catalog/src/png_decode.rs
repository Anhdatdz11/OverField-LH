//! Minimal, pure-Rust 8-bit RGB/RGBA PNG decoder (`#![forbid(unsafe_code)]`, zero extra crates).
//! Used to load the 4 pinned `swirlnoisetexture/{1..4}.png` files verified in `Catalog::from_reader`.

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DecodedPng {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[derive(Debug)]
pub enum PngError {
    InvalidHeader,
    UnsupportedFormat,
    CorruptStream,
}

/// Decodes a non-interlaced 8-bit RGB (`color_type = 2`) or RGBA (`color_type = 6`) PNG into
/// top-down RGBA bytes.
pub fn decode_rgba(data: &[u8]) -> Result<DecodedPng, PngError> {
    const SIG: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
    if data.len() < 8 || &data[..8] != SIG {
        return Err(PngError::InvalidHeader);
    }
    let mut pos = 8;
    let mut width = 0_u32;
    let mut height = 0_u32;
    let mut color_type = 0_u8;
    let mut seen_ihdr = false;
    let mut idat = Vec::new();

    while pos + 8 <= data.len() {
        let len =
            u32::from_be_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]) as usize;
        let ctype = &data[pos + 4..pos + 8];
        pos += 8;
        if pos + len + 4 > data.len() {
            return Err(PngError::CorruptStream);
        }
        let chunk = &data[pos..pos + len];
        pos += len + 4; // skip payload + CRC32 (already pinned by manifest SHA-256)

        match ctype {
            b"IHDR" => {
                if len < 13 {
                    return Err(PngError::InvalidHeader);
                }
                width = u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
                height = u32::from_be_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
                let bit_depth = chunk[8];
                color_type = chunk[9];
                let compression = chunk[10];
                let filter = chunk[11];
                let interlace = chunk[12];
                if width == 0
                    || height == 0
                    || bit_depth != 8
                    || !matches!(color_type, 2 | 6)
                    || compression != 0
                    || filter != 0
                    || interlace != 0
                {
                    return Err(PngError::UnsupportedFormat);
                }
                seen_ihdr = true;
            }
            b"IDAT" => idat.extend_from_slice(chunk),
            b"IEND" => break,
            _ => {}
        }
    }
    if !seen_ihdr || idat.is_empty() {
        return Err(PngError::InvalidHeader);
    }

    let bpp = if color_type == 6 { 4_usize } else { 3_usize };
    let stride = (width as usize) * bpp;
    let raw = inflate_zlib(&idat)?;
    let expected = (height as usize) * (1 + stride);
    if raw.len() != expected {
        return Err(PngError::CorruptStream);
    }

    let mut prev = vec![0_u8; stride];
    let mut curr = vec![0_u8; stride];
    let mut rgba = Vec::with_capacity((width as usize) * (height as usize) * 4);

    for row in 0..(height as usize) {
        let base = row * (1 + stride);
        let filter = raw[base];
        let src = &raw[base + 1..base + 1 + stride];
        match filter {
            0 => curr.copy_from_slice(src),
            1 => {
                for i in 0..stride {
                    let left = if i >= bpp { curr[i - bpp] } else { 0 };
                    curr[i] = src[i].wrapping_add(left);
                }
            }
            2 => {
                for i in 0..stride {
                    curr[i] = src[i].wrapping_add(prev[i]);
                }
            }
            3 => {
                for i in 0..stride {
                    let left = if i >= bpp {
                        u16::from(curr[i - bpp])
                    } else {
                        0
                    };
                    let up = u16::from(prev[i]);
                    curr[i] = src[i].wrapping_add(((left + up) >> 1) as u8);
                }
            }
            4 => {
                for i in 0..stride {
                    let a = if i >= bpp { curr[i - bpp] } else { 0 };
                    let b = prev[i];
                    let c = if i >= bpp { prev[i - bpp] } else { 0 };
                    curr[i] = src[i].wrapping_add(paeth(a, b, c));
                }
            }
            _ => return Err(PngError::UnsupportedFormat),
        }
        if bpp == 4 {
            rgba.extend_from_slice(&curr);
        } else {
            for px in curr.as_chunks::<3>().0 {
                rgba.extend_from_slice(&[px[0], px[1], px[2], 255]);
            }
        }
        prev.copy_from_slice(&curr);
    }

    Ok(DecodedPng {
        width,
        height,
        rgba,
    })
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let a = i32::from(a);
    let b = i32::from(b);
    let c = i32::from(c);
    let p = a + b - c;
    let pa = (p - a).abs();
    let pb = (p - b).abs();
    let pc = (p - c).abs();
    if pa <= pb && pa <= pc {
        a as u8
    } else if pb <= pc {
        b as u8
    } else {
        c as u8
    }
}

struct BitReader<'a> {
    data: &'a [u8],
    byte_pos: usize,
    bit_buf: u64,
    bit_cnt: u8,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            byte_pos: 0,
            bit_buf: 0,
            bit_cnt: 0,
        }
    }

    fn ensure(&mut self, need: u8) -> Result<(), PngError> {
        while self.bit_cnt < need {
            if self.byte_pos >= self.data.len() {
                return Err(PngError::CorruptStream);
            }
            self.bit_buf |= u64::from(self.data[self.byte_pos]) << self.bit_cnt;
            self.byte_pos += 1;
            self.bit_cnt += 8;
        }
        Ok(())
    }

    fn read_bits(&mut self, n: u8) -> Result<u32, PngError> {
        if n == 0 {
            return Ok(0);
        }
        self.ensure(n)?;
        let val = (self.bit_buf & ((1_u64 << n) - 1)) as u32;
        self.bit_buf >>= n;
        self.bit_cnt -= n;
        Ok(val)
    }

    fn align_byte(&mut self) {
        let drop = self.bit_cnt & 7;
        self.bit_buf >>= drop;
        self.bit_cnt -= drop;
    }

    fn read_u16_le_aligned(&mut self) -> Result<u16, PngError> {
        let lo = self.read_bits(8)? as u16;
        let hi = self.read_bits(8)? as u16;
        Ok(lo | (hi << 8))
    }
}

struct Huffman {
    counts: [u16; 16],
    symbols: Vec<u16>,
}

impl Huffman {
    fn from_lengths(lengths: &[u8]) -> Result<Self, PngError> {
        let mut counts = [0_u16; 16];
        for &len in lengths {
            if usize::from(len) >= counts.len() {
                return Err(PngError::CorruptStream);
            }
            if len > 0 {
                counts[usize::from(len)] += 1;
            }
        }
        let mut offsets = [0_u16; 16];
        for bits in 1..15 {
            offsets[bits + 1] = offsets[bits] + counts[bits];
        }
        let total: usize = counts.iter().skip(1).map(|&c| usize::from(c)).sum();
        let mut symbols = vec![0_u16; total];
        for (sym, &len) in lengths.iter().enumerate() {
            if len > 0 {
                let idx = usize::from(offsets[usize::from(len)]);
                if idx >= symbols.len() {
                    return Err(PngError::CorruptStream);
                }
                symbols[idx] = sym as u16;
                offsets[usize::from(len)] += 1;
            }
        }
        Ok(Self { counts, symbols })
    }

    fn decode(&self, r: &mut BitReader<'_>) -> Result<u16, PngError> {
        let mut code = 0_i32;
        let mut first = 0_i32;
        let mut index = 0_i32;
        for len in 1..=15_usize {
            code |= r.read_bits(1)? as i32;
            let count = i32::from(self.counts[len]);
            if code - count < first {
                let sym_idx =
                    usize::try_from(index + (code - first)).map_err(|_| PngError::CorruptStream)?;
                return self
                    .symbols
                    .get(sym_idx)
                    .copied()
                    .ok_or(PngError::CorruptStream);
            }
            index += count;
            first += count;
            first <<= 1;
            code <<= 1;
        }
        Err(PngError::CorruptStream)
    }
}

fn fixed_tables() -> Result<(Huffman, Huffman), PngError> {
    let mut lit = [0_u8; 288];
    lit[..144].fill(8);
    lit[144..256].fill(9);
    lit[256..280].fill(7);
    lit[280..288].fill(8);
    let dist = [5_u8; 32];
    Ok((Huffman::from_lengths(&lit)?, Huffman::from_lengths(&dist)?))
}

fn dynamic_tables(r: &mut BitReader<'_>) -> Result<(Huffman, Huffman), PngError> {
    const ORDER: [usize; 19] = [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ];
    let hlit = r.read_bits(5)? as usize + 257;
    let hdist = r.read_bits(5)? as usize + 1;
    let hclen = r.read_bits(4)? as usize + 4;
    if hlit > 286 || hdist > 30 {
        return Err(PngError::CorruptStream);
    }
    let mut cl_lens = [0_u8; 19];
    for &idx in ORDER.iter().take(hclen) {
        cl_lens[idx] = r.read_bits(3)? as u8;
    }
    let cl = Huffman::from_lengths(&cl_lens)?;
    let mut lens = Vec::with_capacity(hlit + hdist);
    while lens.len() < hlit + hdist {
        let sym = cl.decode(r)?;
        match sym {
            0..=15 => lens.push(sym as u8),
            16 => {
                let prev = *lens.last().ok_or(PngError::CorruptStream)?;
                let rep = 3 + r.read_bits(2)? as usize;
                lens.resize((lens.len() + rep).min(hlit + hdist), prev);
            }
            17 => {
                let rep = 3 + r.read_bits(3)? as usize;
                lens.resize((lens.len() + rep).min(hlit + hdist), 0);
            }
            18 => {
                let rep = 11 + r.read_bits(7)? as usize;
                lens.resize((lens.len() + rep).min(hlit + hdist), 0);
            }
            _ => return Err(PngError::CorruptStream),
        }
    }
    Ok((
        Huffman::from_lengths(&lens[..hlit])?,
        Huffman::from_lengths(&lens[hlit..])?,
    ))
}

fn inflate_zlib(data: &[u8]) -> Result<Vec<u8>, PngError> {
    if data.len() < 6 {
        return Err(PngError::CorruptStream);
    }
    let cmf = data[0];
    let flg = data[1];
    if (cmf & 0x0F) != 8 || ((u16::from(cmf) * 256 + u16::from(flg)) % 31) != 0 {
        return Err(PngError::CorruptStream);
    }
    let start = if flg & 0x20 != 0 { 6 } else { 2 };
    let mut r = BitReader::new(&data[start..]);
    let mut out = Vec::new();

    const LEN_BASE: [usize; 29] = [
        3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115,
        131, 163, 195, 227, 258,
    ];
    const LEN_EXTRA: [u8; 29] = [
        0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
    ];
    const DIST_BASE: [usize; 30] = [
        1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
        2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
    ];
    const DIST_EXTRA: [u8; 30] = [
        0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12,
        13, 13,
    ];

    loop {
        let bfinal = r.read_bits(1)?;
        let btype = r.read_bits(2)?;
        match btype {
            0 => {
                r.align_byte();
                let len = r.read_u16_le_aligned()?;
                let nlen = r.read_u16_le_aligned()?;
                if len ^ nlen != 0xFFFF {
                    return Err(PngError::CorruptStream);
                }
                for _ in 0..len {
                    out.push(r.read_bits(8)? as u8);
                }
            }
            1 | 2 => {
                let (lit, dist) = if btype == 1 {
                    fixed_tables()?
                } else {
                    dynamic_tables(&mut r)?
                };
                loop {
                    let sym = usize::from(lit.decode(&mut r)?);
                    if sym < 256 {
                        out.push(sym as u8);
                    } else if sym == 256 {
                        break;
                    } else {
                        let lidx = sym - 257;
                        if lidx >= LEN_BASE.len() {
                            return Err(PngError::CorruptStream);
                        }
                        let length = LEN_BASE[lidx] + r.read_bits(LEN_EXTRA[lidx])? as usize;
                        let didx = usize::from(dist.decode(&mut r)?);
                        if didx >= DIST_BASE.len() {
                            return Err(PngError::CorruptStream);
                        }
                        let distance = DIST_BASE[didx] + r.read_bits(DIST_EXTRA[didx])? as usize;
                        if distance == 0 || distance > out.len() {
                            return Err(PngError::CorruptStream);
                        }
                        for _ in 0..length {
                            let b = out[out.len() - distance];
                            out.push(b);
                        }
                    }
                }
            }
            _ => return Err(PngError::CorruptStream),
        }
        if bfinal != 0 {
            break;
        }
    }
    Ok(out)
}
