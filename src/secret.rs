//! Keyed randomness and keyed permutations. Nobody can compute or undo them
//! without the key, which a run draws and forgets.

use std::hash::Hasher as _;

use blake3::{Hasher, OutputReader};
use siphasher::sip128::{Hasher128, SipHasher24};

const KEY_BYTES: usize = 32;
/// The number of rounds of NIST FF1.
const ROUNDS: u8 = 10;
/// The digits that one half of a round hash decides. With radices up to a
/// thousand they are as good as evenly spread.
const DIGITS_PER_HALF: usize = 3;
const SMALL_RADIX: u32 = 36;
const SMALL_DIGITS_PER_HALF: usize = 6;
const BLOCK: usize = 64;
/// Fewer bytes than this are few enough to try them all.
const SHORTEST_BLOCK: usize = 4;
/// Four bytes are evenly spread over the few choices that there are here.
const DRAW: usize = 4;

/// Whether something can become what it was. Never tells a little: who knows
/// both values of a column knows one from the other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Same {
    Never,
    ByChance,
}

pub(crate) struct Key([u8; KEY_BYTES]);

impl Key {
    /// Draws a key from the operating system.
    pub(crate) fn random() -> Result<Self, getrandom::Error> {
        let mut key = [0; KEY_BYTES];
        getrandom::fill(&mut key)?;
        Ok(Self(key))
    }

    pub(crate) fn derived_from(secret: &[u8]) -> Self {
        Self(blake3::derive_key("umpty dumpmask 2026 key file", secret))
    }

    /// Randomness for one purpose. Values in different scopes have nothing to
    /// do with each other.
    pub(crate) fn scope(&self, name: &str) -> Scope {
        Scope(*blake3::keyed_hash(&self.0, name.as_bytes()).as_bytes())
    }
}

#[derive(Clone)]
pub(crate) struct Scope([u8; KEY_BYTES]);

impl Scope {
    /// Always the same randomness for the same value.
    pub(crate) fn dice(&self, value: &[u8]) -> Dice {
        let mut hasher = Hasher::new_keyed(&self.0);
        hasher.update(b"dice").update(value);
        Dice::new(hasher.finalize_xof())
    }

    /// Replaces digits, each below its own radix of at most 65,536, by others.
    /// For one context no two inputs have the same output. Where there are so
    /// few inputs that one could stay the same by chance, none does.
    pub(crate) fn permute(&self, digits: &mut [u32], radix: &[u32], context: &[u8]) {
        self.permute_with(digits, radix, context, Same::Never);
    }

    /// The same with a say in whether an input can stay what it is.
    pub(crate) fn permute_with(
        &self,
        digits: &mut [u32],
        radix: &[u32],
        context: &[u8],
        same: Same,
    ) {
        assert_eq!(digits.len(), radix.len());
        if let ([digit], [radix]) = (&mut *digits, radix) {
            *digit = self.shuffled(*digit, *radix, context, same);
            return;
        }
        let start = self.short_round(context);
        let inputs = radix
            .iter()
            .try_fold(1_u32, |inputs, radix| inputs.checked_mul(*radix));
        if inputs.is_some() && same == Same::Never {
            // The network puts all inputs in some order. Going back to the
            // place in it, one step on, and forth again makes one large circle.
            for round in (0..ROUNDS).rev() {
                turn(digits, radix, start, round, Direction::Back);
            }
            for (digit, radix) in digits.iter_mut().zip(radix) {
                *digit = (*digit + 1) % radix;
                if *digit != 0 {
                    break;
                }
            }
        }
        for round in 0..ROUNDS {
            turn(digits, radix, start, round, Direction::Forth);
        }
    }

    /// The same for whole bytes.
    pub(crate) fn permute_bytes(&self, bytes: &mut [u8]) {
        if bytes.len() < SHORTEST_BLOCK {
            let mut digits: Vec<u32> = bytes.iter().copied().map(u32::from).collect();
            if !digits.is_empty() {
                self.permute(&mut digits, &vec![256; bytes.len()], b"bytes");
            }
            for (byte, digit) in bytes.iter_mut().zip(digits) {
                *byte = digit.to_le_bytes()[0];
            }
            return;
        }
        let half = bytes.len() / 2;
        let mut mask = vec![0; bytes.len() - half];
        for round in 0..ROUNDS {
            let (left, right) = bytes.split_at_mut(half);
            let (target, other) = if round % 2 == 0 {
                (left, right)
            } else {
                (right, left)
            };
            let mut hasher = self.round(round, b"bytes");
            hasher.update(other);
            let mask = &mut mask[..target.len()];
            hasher.finalize_xof().fill(mask);
            for (byte, mask) in target.iter_mut().zip(mask) {
                *byte ^= *mask;
            }
        }
    }

    fn short_round(&self, context: &[u8]) -> SipHasher24 {
        let mut key = [0; 16];
        key.copy_from_slice(&self.0[..16]);
        let mut hasher = SipHasher24::new_with_key(&key);
        hasher.write_u64(context.len() as u64);
        hasher.write(context);
        hasher
    }

    fn round(&self, round: u8, context: &[u8]) -> Hasher {
        let mut hasher = Hasher::new_keyed(&self.0);
        hasher
            .update(&[b'r', round])
            .update(&(context.len() as u64).to_le_bytes())
            .update(context);
        hasher
    }

    /// The place of one thing in an order of all of them that only the key
    /// tells. Here one can stay in its place, or two would always change.
    pub(crate) fn place_in_order(&self, place: u32, count: u32) -> u32 {
        let mut dice = Dice::new(self.round(ROUNDS, b"order").finalize_xof());
        swapped(place, count, |last| dice.below(last + 1))
    }

    /// The place of a digit after a shuffle of all digits below the radix. The
    /// algorithm of Sattolo leaves none in its place.
    fn shuffled(&self, digit: u32, radix: u32, context: &[u8], same: Same) -> u32 {
        let mut dice = Dice::new(self.round(ROUNDS, context).finalize_xof());
        let more = u32::from(same == Same::ByChance);
        swapped(digit, radix, |last| dice.below(last + more))
    }
}

/// Follows one place through the swaps of a shuffle.
fn swapped(place: u32, count: u32, mut other: impl FnMut(u32) -> u32) -> u32 {
    let mut place = place;
    for last in (1..count).rev() {
        let other = other(last);
        if place == last {
            place = other;
        } else if place == other {
            place = last;
        }
    }
    place
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Direction {
    Forth,
    Back,
}

/// One round of a Feistel network as in FF1, with `SipHash` as its round
/// function: a keyed hash made for short inputs.
fn turn(digits: &mut [u32], radix: &[u32], start: SipHasher24, round: u8, direction: Direction) {
    let half = digits.len() / 2;
    let (left, right) = digits.split_at_mut(half);
    let (left_radix, right_radix) = radix.split_at(half);
    let (target, target_radix, other) = if round.is_multiple_of(2) {
        (left, left_radix, right)
    } else {
        (right, right_radix, left)
    };
    let mut hasher = start;
    hasher.write_u64(u64::from(round));
    for digits in other.chunks(3) {
        let packed = digits
            .iter()
            .fold(1, |packed, digit| packed << 16 | u64::from(*digit));
        hasher.write_u64(packed);
    }
    let is_small = target_radix.iter().all(|radix| *radix <= SMALL_RADIX);
    let per_half = if is_small {
        SMALL_DIGITS_PER_HALF
    } else {
        DIGITS_PER_HALF
    };
    let parts = target
        .chunks_mut(per_half * 2)
        .zip(target_radix.chunks(per_half * 2));
    for (part, (target, radix)) in parts.enumerate() {
        let mut hasher = hasher;
        hasher.write_u64(part as u64);
        let hash = hasher.finish128();
        let halves = target.chunks_mut(per_half).zip(radix.chunks(per_half));
        for ((target, radix), mut rest) in halves.zip([hash.h1, hash.h2]) {
            for (digit, radix) in target.iter_mut().zip(radix) {
                let radix = u64::from(*radix);
                let step = match direction {
                    Direction::Forth => rest % radix,
                    Direction::Back => radix - rest % radix,
                };
                *digit = u32::try_from((u64::from(*digit) + step) % radix).unwrap_or(0);
                rest /= radix;
            }
        }
    }
}

pub(crate) struct Dice {
    source: OutputReader,
    block: [u8; BLOCK],
    used: usize,
}

impl Dice {
    fn new(source: OutputReader) -> Self {
        Self {
            source,
            block: [0; BLOCK],
            used: BLOCK,
        }
    }

    pub(crate) fn below(&mut self, limit: u32) -> u32 {
        if self.used == BLOCK {
            self.source.fill(&mut self.block);
            self.used = 0;
        }
        let mut bytes = [0; DRAW];
        bytes.copy_from_slice(&self.block[self.used..self.used + DRAW]);
        self.used += DRAW;
        u32::from_le_bytes(bytes) % limit
    }

    pub(crate) fn bit(&mut self) -> u8 {
        u8::from(self.below(2) == 1)
    }

    pub(crate) fn pick<'a, T: ?Sized>(&mut self, choices: &[&'a T]) -> &'a T {
        choices[self.below(u32::try_from(choices.len()).unwrap_or(u32::MAX)) as usize]
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    fn scope() -> Scope {
        Key::derived_from(b"a secret of a test").scope("test")
    }

    #[test]
    fn permutes_without_clashes() {
        for radix in [&[7][..], &[10, 10], &[9, 10, 26], &[3, 4, 5, 6]] {
            let count: u32 = radix.iter().product();
            let mut seen = HashSet::new();
            for number in 0..count {
                let mut rest = number;
                let mut digits: Vec<u32> = radix
                    .iter()
                    .map(|radix| {
                        let digit = rest % radix;
                        rest /= radix;
                        digit
                    })
                    .collect();
                let before = digits.clone();
                scope().permute(&mut digits, radix, b"");
                assert!(digits.iter().zip(radix).all(|(digit, radix)| digit < radix));
                assert_ne!(digits, before);
                seen.insert(digits);
            }
            assert_eq!(seen.len(), count as usize);
        }
    }

    #[test]
    fn permutes_bytes_without_clashes() {
        let one: HashSet<Vec<u8>> = (0..=255)
            .map(|byte| {
                let mut bytes = vec![byte];
                scope().permute_bytes(&mut bytes);
                assert_ne!(bytes, [byte]);
                bytes
            })
            .collect();
        assert_eq!(one.len(), 256);
        let two: HashSet<[u8; 2]> = (0..=u16::MAX)
            .map(|number| {
                let mut bytes = number.to_le_bytes();
                scope().permute_bytes(&mut bytes);
                bytes
            })
            .collect();
        assert_eq!(two.len(), 65_536);
        scope().permute_bytes(&mut []);
    }

    #[test]
    fn depends_on_key_scope_and_value() {
        let roll = |key: &[u8], name, value| {
            let mut dice = Key::derived_from(key).scope(name).dice(value);
            (dice.below(u32::MAX), dice.below(u32::MAX))
        };
        let first = roll(b"key", "a", b"x");
        assert_eq!(first, roll(b"key", "a", b"x"));
        assert_ne!(first, roll(b"kez", "a", b"x"));
        assert_ne!(first, roll(b"key", "b", b"x"));
        assert_ne!(first, roll(b"key", "a", b"y"));
        assert_ne!(Key::random().unwrap().0, Key::random().unwrap().0);
    }
}
