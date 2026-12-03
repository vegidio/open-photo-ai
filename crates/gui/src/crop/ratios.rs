//! The aspect-ratio grid's ten options: `gui_tauri`'s `features/crop/ratios.ts`, as data.
//!
//! The dialog marks an option by its key and the model holds the number; the two change together, only through the
//! dialog's three ratio-touching paths (choosing, swapping and reset).

use std::borrow::Cow;

use rust_i18n::t;

/// The key of the option with no constraint: what the grid opens on and what Reset returns to.
pub const FREE: &str = "free";

/// What one option is called.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Label {
    /// A catalogue key: Free and Square are words, said in the user's language.
    Key(&'static str),
    /// The text itself: a ratio reads the same in every language.
    Literal(&'static str),
}

/// One option in the aspect-ratio grid.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RatioOption {
    /// The option's own key, which the grid marks and [`RatioOption::inverse`] names.
    pub key: &'static str,
    pub label: Label,
    /// The constraint, width over height; `None` for Free.
    pub value: Option<f64>,
    // Declared rather than derived: `16 / 9` and `9 / 16` do not multiply back to exactly 1 in floating point, so a
    // lookup by inverting the number would miss for exactly the pairs it exists to serve.
    /// The key of this option's transpose, which is where the swap goes. Free and Square are their own.
    pub inverse: &'static str,
    /// The proportions of the shape the grid draws in the option's well, in pixels at a scale of 1: the reference's
    /// `box`, the design's own numbers sized by eye so ten shapes read as one row of controls.
    pub boxed: (f32, f32),
}

impl RatioOption {
    /// What the option is called, in the language being spoken.
    pub fn text(&self) -> Cow<'static, str> {
        match self.label {
            Label::Key(key) => t!(key),
            Label::Literal(text) => Cow::Borrowed(text),
        }
    }
}

/// The ten options in the order the design draws them: two columns, five rows, each beside its own transpose.
pub const RATIOS: [RatioOption; 10] = [
    option(FREE, Label::Key("crop.ratio.free"), None, FREE, (18.0, 18.0)),
    option("square", Label::Key("crop.ratio.square"), Some(1.0), "square", (16.0, 16.0)),
    option("5:4", Label::Literal("5:4"), Some(5.0 / 4.0), "4:5", (20.0, 16.0)),
    option("4:5", Label::Literal("4:5"), Some(4.0 / 5.0), "5:4", (16.0, 20.0)),
    option("4:3", Label::Literal("4:3"), Some(4.0 / 3.0), "3:4", (20.0, 15.0)),
    option("3:4", Label::Literal("3:4"), Some(3.0 / 4.0), "4:3", (15.0, 20.0)),
    option("3:2", Label::Literal("3:2"), Some(3.0 / 2.0), "2:3", (20.0, 13.0)),
    option("2:3", Label::Literal("2:3"), Some(2.0 / 3.0), "3:2", (13.0, 20.0)),
    option("16:9", Label::Literal("16:9"), Some(16.0 / 9.0), "9:16", (21.0, 12.0)),
    option("9:16", Label::Literal("9:16"), Some(9.0 / 16.0), "16:9", (12.0, 21.0)),
];

const fn option(
    key: &'static str,
    label: Label,
    value: Option<f64>,
    inverse: &'static str,
    boxed: (f32, f32),
) -> RatioOption {
    RatioOption { key, label, value, inverse, boxed }
}

/// The option keyed `key`, or `None` for a key the table does not carry.
pub fn by_key(key: &str) -> Option<&'static RatioOption> {
    RATIOS.iter().find(|option| option.key == key)
}

#[cfg(test)]
mod tests {
    use super::{FREE, Label, RATIOS, by_key};

    #[test]
    fn every_inverse_is_in_the_table_and_each_option_is_its_inverses_inverse() {
        for option in &RATIOS {
            let inverse = by_key(option.inverse).unwrap_or_else(|| panic!("{}'s inverse is missing", option.key));
            assert_eq!(inverse.inverse, option.key, "{} is not its inverse's inverse", option.key);
        }
    }

    #[test]
    fn free_and_square_are_their_own() {
        assert_eq!(by_key(FREE).unwrap().inverse, FREE);
        assert_eq!(by_key("square").unwrap().inverse, "square");
        assert_eq!(by_key(FREE).unwrap().value, None);
    }

    #[test]
    fn every_value_times_its_inverses_is_one() {
        for option in RATIOS.iter().filter(|option| option.value.is_some()) {
            let product = option.value.unwrap() * by_key(option.inverse).unwrap().value.unwrap();
            assert!((product - 1.0).abs() <= 1e-12, "{}: {product}", option.key);
        }
    }

    #[test]
    fn the_ten_are_in_the_designs_order_with_the_two_words_from_the_catalogue() {
        let keys: Vec<&str> = RATIOS.iter().map(|option| option.key).collect();
        assert_eq!(keys, [FREE, "square", "5:4", "4:5", "4:3", "3:4", "3:2", "2:3", "16:9", "9:16"]);
        let words: Vec<&str> = RATIOS
            .iter()
            .filter(|option| matches!(option.label, Label::Key(_)))
            .map(|option| option.key)
            .collect();
        assert_eq!(words, [FREE, "square"]);
        assert_eq!(RATIOS[8].text(), "16:9");
    }
}
