//! Invented words and names.

use crate::secret::Dice;

const STARTS: &[&str] = &[
    "b", "br", "d", "dr", "f", "fl", "g", "gr", "h", "j", "k", "kl", "l", "m", "n", "p", "pl", "r",
    "s", "sl", "st", "t", "tr", "v", "w", "z",
];
const VOWELS: &[&str] = &["a", "e", "i", "o", "u", "ee", "oo", "ai"];
const ENDS: &[&str] = &["", "", "", "n", "r", "l", "s", "m", "t"];

const FIRST_NAMES: &[&str] = &[
    "Abel", "Ada", "Alma", "Amir", "Anouk", "Arno", "Astrid", "Basil", "Bea", "Boris", "Carla",
    "Cato", "Clara", "Dario", "Dina", "Edda", "Elias", "Emma", "Enzo", "Fatima", "Felix", "Femke",
    "Flora", "Gina", "Gustav", "Hanna", "Hugo", "Ida", "Imran", "Ines", "Ivo", "Jada", "Jonas",
    "Joris", "Kaya", "Kim", "Lars", "Leila", "Leo", "Lina", "Lotte", "Luca", "Magda", "Malik",
    "Mara", "Mila", "Nadia", "Nico", "Nora", "Olga", "Omar", "Oscar", "Petra", "Quinn", "Rosa",
    "Ruben", "Samira", "Sem", "Tara", "Timo", "Uma", "Vera", "Wout", "Yara",
];
const LAST_NAME_STARTS: &[&str] = &[
    "Alder", "Birch", "Brand", "Cold", "Dorn", "Elm", "Fern", "Glen", "Green", "Hale", "Hazel",
    "Heron", "Iron", "Kestrel", "Lind", "Marsh", "Moor", "North", "Oak", "Pine", "Quill", "Raven",
    "Reed", "Rook", "Sand", "Stern", "Stone", "Thorn", "Vale", "West", "Willow", "Winter",
];
const LAST_NAME_ENDS: &[&str] = &[
    "beck", "berg", "bourne", "bridge", "by", "dale", "feld", "ford", "gate", "ham", "hurst",
    "ley", "man", "mere", "stad", "ton",
];

/// Letters that differ in every collation, 18 of them, and so do their
/// capitals from all others.
const TAG_LETTERS: &[u8; 18] = b"abcdefghklmopqrsxz";
/// 62 bits: among ten million values two are the same once in 130,000 runs.
pub(crate) const TAG_LENGTH: usize = 15;

pub(crate) fn first_name(dice: &mut Dice) -> String {
    dice.pick(FIRST_NAMES).to_owned()
}

pub(crate) fn last_name(dice: &mut Dice) -> String {
    dice.pick(LAST_NAME_STARTS).to_owned() + dice.pick(LAST_NAME_ENDS)
}

/// Two of these letters that some language counts as one.
const PAIRS: &[&str] = &["aa", "ch", "cs", "dz", "ll", "sz", "zs"];

pub(crate) fn tag(dice: &mut Dice, length: usize) -> String {
    let mut tag = String::with_capacity(length);
    while tag.len() < length {
        tag.push(char::from(TAG_LETTERS[dice.below(18) as usize]));
        if PAIRS.iter().any(|pair| tag.ends_with(pair)) {
            tag.pop();
        }
    }
    tag
}

/// Appends invented words until the text has exactly this many characters, with
/// at most this many spaces between them.
pub(crate) fn fill(text: &mut String, length: usize, spaces: usize, dice: &mut Dice) {
    let mut spaces = spaces;
    while text.len() < length {
        if !text.is_empty() && spaces > 0 {
            text.push(' ');
            spaces -= 1;
        }
        for _ in 0..=dice.below(3) {
            text.push_str(dice.pick(STARTS));
            text.push_str(dice.pick(VOWELS));
        }
        text.push_str(dice.pick(ENDS));
    }
    text.truncate(length);
    if text.ends_with(' ') {
        text.pop();
        text.push('a');
    }
}
