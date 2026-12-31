//! Sound made smaller in memory, and back the same to the last bit: a guess
//! from the samples before (as FLAC and Shorten make it), and only how far
//! off it was, in as few bits as fit (Rice's code). Fast rather than small.
//! Never written to a disk, so it can change whenever something better comes.

/// Samples that share a width.
const BLOCK: usize = 256;
/// So many ones: the number follows as it is.
const PLAIN: u32 = 20;
/// Instead of the guess's order: three bytes to a sample.
const RAW: u8 = 4;

#[derive(Default)]
struct Bits {
    out: Vec<u8>,
    held: u64,
    count: u32,
}

impl Bits {
    /// The lowest `n` bits of `v`, 32 at most.
    fn put(&mut self, v: u32, n: u32) {
        self.held = (self.held << n) | (u64::from(v) & ((1u64 << n) - 1));
        self.count += n;
        while self.count >= 8 {
            self.count -= 8;
            self.out.push((self.held >> self.count) as u8);
        }
    }

    fn rice(&mut self, v: u32, k: u32) {
        let q = v >> k;
        if q >= PLAIN {
            self.put((1 << PLAIN) - 1, PLAIN);
            self.put(v, 32);
        } else {
            self.put(((1 << q) - 1) << 1, q + 1);
            self.put(v, k);
        }
    }
}

struct Unbits<'a> {
    from: std::slice::Iter<'a, u8>,
    held: u64,
    count: u32,
}

impl Unbits<'_> {
    fn fill(&mut self) {
        while self.count <= 56 {
            // Past the end is noughts.
            let b = self.from.next().copied().unwrap_or(0);
            self.held |= u64::from(b) << (56 - self.count);
            self.count += 8;
        }
    }

    fn take(&mut self, n: u32) -> u32 {
        if n == 0 {
            return 0;
        }
        self.fill();
        let v = self.held >> (64 - n);
        self.held <<= n;
        self.count -= n;
        v as u32
    }

    fn rice(&mut self, k: u32) -> u32 {
        self.fill();
        let q = self.held.leading_ones().min(PLAIN);
        if q == PLAIN {
            self.take(PLAIN);
            return self.take(32);
        }
        self.take(q + 1);
        (q << k) | self.take(k)
    }
}

/// How far off each guess is. `order` samples are looked back on.
fn off(order: u8, v: i32, back: [i32; 3]) -> i32 {
    let [a, b, c] = back;
    v - guess(order, a, b, c)
}

fn guess(order: u8, a: i32, b: i32, c: i32) -> i32 {
    match order {
        0 => 0,
        1 => a,
        2 => 2 * a - b,
        _ => 3 * (a - b) + c,
    }
}

/// 24-bit samples (anything wider isn't kept).
pub fn pack(sound: &[i32]) -> Box<[u8]> {
    let mut sums = [0u64; 4];
    let mut back = [0i32; 3];
    for &v in sound {
        for (order, sum) in (0u8..).zip(&mut sums) {
            *sum += u64::from(off(order, v, back).unsigned_abs());
        }
        back = [v, back[0], back[1]];
    }
    let best = (0u8..).zip(sums).min_by_key(|s| s.1).map_or(0, |s| s.0);
    let mut bits = Bits::default();
    bits.out.push(best);
    if sums[0] == 0 {
        return bits.out.into(); // silence
    }
    let mut back = [0i32; 3];
    let mut offs = [0u32; BLOCK];
    for block in sound.chunks(BLOCK) {
        let mut sum = 0u64;
        for (o, &v) in offs.iter_mut().zip(block) {
            let d = off(best, v, back);
            back = [v, back[0], back[1]];
            *o = ((d << 1) ^ (d >> 31)) as u32;
            sum += u64::from(*o);
        }
        let k = (sum / block.len() as u64).checked_ilog2().unwrap_or(0);
        bits.put(k, 5);
        offs.iter().take(block.len()).for_each(|&o| bits.rice(o, k));
    }
    bits.put(0, 7); // the last byte, whole
    if bits.out.len() <= sound.len() * 3 {
        return bits.out.into();
    }
    let raw = sound.iter().flat_map(|v| {
        let [a, b, c, _] = v.to_le_bytes();
        [a, b, c]
    });
    std::iter::once(RAW).chain(raw).collect()
}

/// `count` samples of it, added to `out`.
pub fn unpack(packed: &[u8], count: usize, out: &mut Vec<i32>) {
    let whole = out.len() + count;
    match packed.split_first() {
        None | Some((_, [])) => {}
        Some((&RAW, raw)) => {
            let (each, _) = raw.as_chunks::<3>();
            let each = each.iter().take(count);
            out.extend(each.map(|[a, b, c]| i32::from_le_bytes([0, *a, *b, *c]) >> 8));
        }
        Some((&order, from)) => {
            let mut bits = Unbits {
                from: from.iter(),
                held: 0,
                count: 0,
            };
            let mut back = [0i32; 3];
            let mut left = count;
            while left > 0 {
                let k = bits.take(5);
                for _ in 0..left.min(BLOCK) {
                    let o = bits.rice(k);
                    let d = (o >> 1) as i32 ^ -((o & 1) as i32);
                    let v = d.wrapping_add(guess(order, back[0], back[1], back[2]));
                    back = [v, back[0], back[1]];
                    out.push(v);
                }
                left -= left.min(BLOCK);
            }
        }
    }
    out.resize(whole, 0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const MOST: i32 = (1 << 23) - 1;

    fn there_and_back(sound: &[i32]) -> usize {
        let small = pack(sound);
        let mut back = vec![7];
        unpack(&small, sound.len(), &mut back);
        assert_eq!(&back[1..], sound);
        assert!(small.len() <= sound.len() * 3 + 1);
        small.len()
    }

    proptest! {
        #[test]
        fn whatever_it_is_comes_back_the_same(
            sound in prop::collection::vec(-MOST - 1..=MOST, 0..1_500),
            quieter in 0u32..24,
        ) {
            let sound: Vec<_> = sound.iter().map(|v| v >> quieter).collect();
            there_and_back(&sound);
        }
    }

    #[test]
    fn silence_is_a_byte_and_the_loudest_edges_come_back() {
        assert_eq!(there_and_back(&[0; 4_096]), 1);
        let edges: Vec<_> = (0..4_096)
            .map(|i| if i % 2 == 0 { MOST } else { -MOST - 1 })
            .collect();
        there_and_back(&edges);
        let mut lone = vec![0; 4_096];
        lone[4_095] = -MOST - 1;
        assert!(there_and_back(&lone) < 1_200);
    }

    #[test]
    fn a_played_note_takes_well_under_two_thirds() {
        // A string, with the hiss of a good input under it.
        let mut hiss = 1u32;
        let sound: Vec<_> = (0..48_000)
            .map(|i| {
                hiss = hiss.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let t = f64::from(i) / 48_000.0;
                let tone: f64 = (1..9)
                    .map(|h| {
                        (t * 196.0 * f64::from(h) * std::f64::consts::TAU).sin() / f64::from(h)
                    })
                    .sum();
                (tone * 2e6 * (-t).exp()) as i32 + (hiss >> 24) as i32 - 128
            })
            .collect();
        let bytes: usize = sound.chunks(4_096).map(there_and_back).sum();
        assert!(bytes * 100 < 48_000 * 3 * 60, "{bytes} of {}", 48_000 * 3);
    }
}
