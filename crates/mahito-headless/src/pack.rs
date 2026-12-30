//! Packing bytes: DEFLATE, for pictures and 3MF files, and the ZIP archive a 3MF file is.

/// Writes numbers of any length in bits, the lowest bit first.
#[derive(Default)]
struct Bits {
    out: Vec<u8>,
    held: u64,
    count: u32,
}

impl Bits {
    fn put(&mut self, value: u32, length: u32) {
        self.held |= u64::from(value) << self.count;
        self.count += length;
        while self.count >= 8 {
            self.out.push(self.held as u8);
            self.held >>= 8;
            self.count -= 8;
        }
    }

    /// Huffman codes go in from their highest bit.
    fn code(&mut self, value: u32, length: u32) {
        self.put(value.reverse_bits() >> (32 - length), length);
    }

    /// A literal or length symbol in the fixed code.
    fn symbol(&mut self, s: u32) {
        match s {
            0..=143 => self.code(0x30 + s, 8),
            144..=255 => self.code(0x190 + s - 144, 9),
            256..=279 => self.code(s - 256, 7),
            _ => self.code(0xC0 + s - 280, 8),
        }
    }

    fn finish(mut self) -> Vec<u8> {
        if self.count > 0 {
            self.out.push(self.held as u8);
        }
        self.out
    }
}

const LENGTHS: [u16; 29] =
    [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
const DISTANCES: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145,
    8193, 12289, 16385, 24577,
];

const WINDOW: usize = 32 * 1024;
/// How far past a place packing looks: the longest repeat, and the two bytes its last key takes.
const AHEAD: usize = 258 + 2;

/// Compresses with DEFLATE's fixed codes, looking back for repeats. The data can come in parts, of
/// which it keeps no more than it can look back to.
pub struct Deflate {
    bits: Bits,
    data: Vec<u8>,
    /// Where in all of the data the part that is kept begins.
    from: usize,
    /// How far it is packed.
    at: usize,
    /// The last place each run of three bytes was seen, and the one before it.
    last: Vec<usize>,
    before: Vec<usize>,
}

impl Deflate {
    pub fn new() -> Deflate {
        let mut bits = Bits::default();
        bits.put(1, 1); // the last block,
        bits.put(1, 2); // in fixed codes
        let (last, before) = (vec![usize::MAX; 1 << 15], vec![usize::MAX; WINDOW]);
        Deflate { bits, data: Vec::new(), from: 0, at: 0, last, before }
    }

    pub fn write(&mut self, data: &[u8]) {
        for part in data.chunks(WINDOW) {
            self.data.extend(part);
            self.pack(AHEAD);
            if self.at - self.from > 4 * WINDOW {
                self.data.drain(..self.at - self.from - WINDOW);
                self.from = self.at - WINDOW;
            }
        }
    }

    pub fn finish(mut self) -> Vec<u8> {
        self.pack(1);
        self.bits.symbol(256);
        self.bits.finish()
    }

    /// Packs up to where fewer bytes than this are left.
    fn pack(&mut self, least: usize) {
        let (data, from, bits) = (&self.data[..], self.from, &mut self.bits);
        let key = |i: usize| {
            let three = u32::from(data[i]) | u32::from(data[i + 1]) << 8 | u32::from(data[i + 2]) << 16;
            (three.wrapping_mul(0x9E37_79B1) >> 17) as usize
        };
        let mut i = self.at - from;
        while i + least <= data.len() {
            let (mut length, mut distance) = (0, 0);
            if i + 3 <= data.len() {
                let mut at = self.last[key(i)];
                for _ in 0..24 {
                    if at == usize::MAX || from + i - at > WINDOW - 1 {
                        break;
                    }
                    let most = (data.len() - i).min(258);
                    let n = (0..most).take_while(|&k| data[at - from + k] == data[i + k]).count();
                    if n > length {
                        (length, distance) = (n, from + i - at);
                        if n == most {
                            break;
                        }
                    }
                    at = self.before[at % WINDOW];
                }
            }
            let run = if length >= 3 {
                let l = LENGTHS.partition_point(|&base| usize::from(base) <= length) - 1;
                bits.symbol(257 + l as u32);
                let extra = if l < 8 || l == 28 { 0 } else { (l as u32 - 4) / 4 };
                bits.put((length - usize::from(LENGTHS[l])) as u32, extra);
                let d = DISTANCES.partition_point(|&base| usize::from(base) <= distance) - 1;
                bits.code(d as u32, 5);
                bits.put((distance - usize::from(DISTANCES[d])) as u32, if d < 4 { 0 } else { (d as u32 - 2) / 2 });
                length
            } else {
                bits.symbol(u32::from(data[i]));
                1
            };
            for j in i..(i + run).min(data.len().saturating_sub(2)) {
                let slot = &mut self.last[key(j)];
                self.before[(from + j) % WINDOW] = *slot;
                *slot = from + j;
            }
            i += run;
        }
        self.at = from + i;
    }
}

pub fn deflate(data: &[u8]) -> Vec<u8> {
    let mut packer = Deflate::new();
    packer.write(data);
    packer.finish()
}

pub fn crc32(data: &[u8]) -> u32 {
    let table: [u32; 256] =
        std::array::from_fn(|n| (0..8).fold(n as u32, |c, _| if c & 1 == 1 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 }));
    !data.iter().fold(!0, |c, b| table[((c ^ u32::from(*b)) & 0xFF) as usize] ^ (c >> 8))
}

/// The checksum of what came before, which starts at 1, carried on over more data.
pub fn adler32(so_far: u32, data: &[u8]) -> u32 {
    let (mut a, mut b) = (so_far & 0xFFFF, so_far >> 16);
    for part in data.chunks(5000) {
        for byte in part {
            a += u32::from(*byte);
            b += a;
        }
        a %= 65521;
        b %= 65521;
    }
    b << 16 | a
}

/// A ZIP archive of named files.
pub fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut index = Vec::new();
    for (name, data) in files {
        let packed = deflate(data);
        let start = out.len() as u32;
        let mut head = Vec::new();
        head.extend(20u16.to_le_bytes()); // the version it takes to unpack
        head.extend(0x800u16.to_le_bytes()); // names are UTF-8
        head.extend(8u16.to_le_bytes()); // deflated
        head.extend([0, 0, 0x21, 0]); // 1 January 1980, the first day there is
        head.extend(crc32(data).to_le_bytes());
        head.extend((packed.len() as u32).to_le_bytes());
        head.extend((data.len() as u32).to_le_bytes());
        head.extend((name.len() as u16).to_le_bytes());
        head.extend(0u16.to_le_bytes());
        out.extend(b"PK\x03\x04");
        out.extend(&head);
        out.extend(name.as_bytes());
        out.extend(&packed);
        index.extend(b"PK\x01\x02");
        index.extend(20u16.to_le_bytes());
        index.extend(&head);
        index.extend([0; 10]);
        index.extend(start.to_le_bytes());
        index.extend(name.as_bytes());
    }
    let start = out.len() as u32;
    out.extend(&index);
    out.extend(b"PK\x05\x06\0\0\0\0");
    out.extend((files.len() as u16).to_le_bytes());
    out.extend((files.len() as u16).to_le_bytes());
    out.extend((index.len() as u32).to_le_bytes());
    out.extend(start.to_le_bytes());
    out.extend([0, 0]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_in_parts_packs_the_same() {
        // Long enough to be let go of on the way, with repeats across every seam.
        let data: Vec<u8> = (0..700_000u32).map(|i| (i % 251 * (i / 977 % 7)) as u8).collect();
        let mut packer = Deflate::new();
        let mut sum = 1;
        for part in data.chunks(4099) {
            packer.write(part);
            sum = adler32(sum, part);
        }
        assert!(packer.data.len() < 6 * WINDOW);
        assert_eq!(packer.finish(), deflate(&data));
        assert_eq!(sum, adler32(1, &data));
    }
}
