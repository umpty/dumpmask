//! Keyed randomness and keyed permutations. Nobody can compute or undo them
//! without the key, which a run draws and forgets.

use blake3::{Hasher, OutputReader};

const KEY_BYTES: usize = 32;
/// The number of rounds of NIST FF1.
const ROUNDS: u8 = 10;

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
        Dice(hasher.finalize_xof())
    }

    /// Replaces digits, each below its own radix, by others. For one context
    /// no two inputs have the same output. This is a Feistel network as in
    /// FF1, with a keyed hash as its round function.
    pub(crate) fn permute(&self, digits: &mut [u32], radix: &[u32], context: &[u8]) {
        assert_eq!(digits.len(), radix.len());
        if let ([digit], [radix]) = (&mut *digits, radix) {
            *digit = self.shuffled(*digit, *radix, context);
            return;
        }
        let half = digits.len() / 2;
        let (left_radix, right_radix) = radix.split_at(half);
        for round in 0..ROUNDS {
            let (left, right) = digits.split_at_mut(half);
            let (target, target_radix, other) = if round % 2 == 0 {
                (left, left_radix, right)
            } else {
                (right, right_radix, left)
            };
            let mut hasher = self.round(round, context);
            for digit in other.iter() {
                hasher.update(&digit.to_le_bytes());
            }
            let mut dice = Dice(hasher.finalize_xof());
            for (digit, radix) in target.iter_mut().zip(target_radix) {
                *digit = (*digit + dice.below(*radix)) % radix;
            }
        }
    }

    /// The same for whole bytes.
    pub(crate) fn permute_bytes(&self, bytes: &mut [u8]) {
        if let [byte] = bytes {
            *byte = self.shuffled(u32::from(*byte), 256, b"byte").to_le_bytes()[0];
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

    fn round(&self, round: u8, context: &[u8]) -> Hasher {
        let mut hasher = Hasher::new_keyed(&self.0);
        hasher
            .update(&[b'r', round])
            .update(&(context.len() as u64).to_le_bytes())
            .update(context);
        hasher
    }

    /// The place of a digit after a shuffle of all digits below the radix.
    fn shuffled(&self, digit: u32, radix: u32, context: &[u8]) -> u32 {
        let mut dice = Dice(self.round(ROUNDS, context).finalize_xof());
        let mut place = digit;
        for last in (1..radix).rev() {
            let other = dice.below(last + 1);
            if place == last {
                place = other;
            } else if place == other {
                place = last;
            }
        }
        place
    }
}

pub(crate) struct Dice(OutputReader);

impl Dice {
    pub(crate) fn below(&mut self, limit: u32) -> u32 {
        let mut bytes = [0; 8];
        self.0.fill(&mut bytes);
        u32::try_from(u64::from_le_bytes(bytes) % u64::from(limit)).unwrap_or(0)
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
            let mut moved = 0;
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
                moved += u32::from(digits != before);
                seen.insert(digits);
            }
            assert_eq!(seen.len(), count as usize);
            assert!(moved * 2 > count, "{moved} of {count}");
        }
    }

    #[test]
    fn permutes_bytes_without_clashes() {
        let one: HashSet<Vec<u8>> = (0..=255)
            .map(|byte| {
                let mut bytes = vec![byte];
                scope().permute_bytes(&mut bytes);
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
