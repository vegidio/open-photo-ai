//! Emphasis inside a translated sentence: `<b>…</b>` and `<u>…</u>` in a catalogue string, drawn as GPUI
//! [`StyledText`] with bold or underlined runs.
//!
//! `gui_tauri` draws these with i18next's `<Trans>` and named tags, so a translator can move the emphasis to wherever
//! it belongs in their language. The catalogues keep that markup verbatim, and this reads it. Only the two tags are
//! known. A tag that is unknown, unbalanced or crosses another is drawn as the literal text it is, never dropped, so a
//! bad translation shows its angle brackets rather than losing words.

use std::ops::Range;

use gpui_kit::{FontWeight, HighlightStyle, Hsla, SharedString, StyledText, UnderlineStyle, px};

/// The two tags a catalogue string may hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tag {
    /// `<b>`: bold, and the caller's colour if it gives one.
    Bold,
    /// `<u>`: underlined.
    Underline,
}

/// One tag in the source: where it starts, how long it is, which it is and whether it closes.
#[derive(Debug, Clone, Copy)]
struct Token {
    at: usize,
    len: usize,
    tag: Tag,
    close: bool,
}

/// The tag spelled at the start of `text`, if any.
fn token_at(text: &str, at: usize) -> Option<Token> {
    const TAGS: [(&str, Tag, bool); 4] = [
        ("<b>", Tag::Bold, false),
        ("</b>", Tag::Bold, true),
        ("<u>", Tag::Underline, false),
        ("</u>", Tag::Underline, true),
    ];

    TAGS.iter()
        .find(|(spelling, _, _)| text[at..].starts_with(spelling))
        .map(|&(spelling, tag, close)| Token { at, len: spelling.len(), tag, close })
}

/// The tags of `text` that pair up: each opening tag with the closing tag of the same kind that ends it, properly
/// nested. A closing tag that does not close the innermost open one, and an opening tag never closed, are not paired.
fn paired(text: &str) -> Vec<Token> {
    let tokens: Vec<Token> = text.match_indices('<').filter_map(|(at, _)| token_at(text, at)).collect();
    let mut open: Vec<usize> = Vec::new();
    let mut keep = vec![false; tokens.len()];

    for (index, token) in tokens.iter().enumerate() {
        if !token.close {
            open.push(index);
        } else if let Some(&innermost) = open.last()
            && tokens[innermost].tag == token.tag
        {
            open.pop();
            keep[innermost] = true;
            keep[index] = true;
        }
    }

    tokens.into_iter().zip(keep).filter_map(|(token, keep)| keep.then_some(token)).collect()
}

/// The style of a run inside `bold` and `underline` levels of tags.
fn style(bold: bool, underline: bool, bold_color: Option<Hsla>) -> HighlightStyle {
    HighlightStyle {
        font_weight: bold.then_some(FontWeight::BOLD),
        color: if bold { bold_color } else { None },
        underline: underline.then_some(UnderlineStyle { thickness: px(1.0), color: None, wavy: false }),
        ..HighlightStyle::default()
    }
}

/// `text` with its paired tags removed, and the styled runs they mark, as byte ranges into the returned text.
///
/// The runs are in order and never overlap, as [`StyledText::with_highlights`] needs: where tags nest or touch, the text
/// is split into runs that each carry everything that applies to them. Bold takes `bold_color` when one is given.
pub fn parse(text: &str, bold_color: Option<Hsla>) -> (SharedString, Vec<(Range<usize>, HighlightStyle)>) {
    let mut out = String::with_capacity(text.len());
    let mut runs: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
    let (mut bold, mut underline) = (0usize, 0usize);
    let mut from = 0;
    // Where the current run began in `out`.
    let mut run_start = 0;

    let close_run = |out: &str, run_start: usize, bold: usize, underline: usize, runs: &mut Vec<_>| {
        if (bold > 0 || underline > 0) && out.len() > run_start {
            runs.push((run_start..out.len(), style(bold > 0, underline > 0, bold_color)));
        }
    };

    for token in paired(text) {
        out.push_str(&text[from..token.at]);
        close_run(&out, run_start, bold, underline, &mut runs);
        let level = match token.tag {
            Tag::Bold => &mut bold,
            Tag::Underline => &mut underline,
        };
        *level = if token.close { *level - 1 } else { *level + 1 };
        run_start = out.len();
        from = token.at + token.len;
    }
    out.push_str(&text[from..]);

    (out.into(), runs)
}

/// `text` drawn with its emphasis: [`parse`] fed to [`StyledText::with_highlights`].
pub fn styled(text: &str, bold_color: Option<Hsla>) -> StyledText {
    let (text, runs) = parse(text, bold_color);
    StyledText::new(text).with_highlights(runs)
}

#[cfg(test)]
mod tests {
    use gpui_kit::{FontWeight, HighlightStyle, black};

    use super::parse;

    fn bold(style: &HighlightStyle) -> bool {
        style.font_weight == Some(FontWeight::BOLD)
    }

    fn underlined(style: &HighlightStyle) -> bool {
        style.underline.is_some()
    }

    /// Each run's text and whether it is bold and underlined.
    fn runs(source: &str) -> (String, Vec<(String, bool, bool)>) {
        let (text, runs) = parse(source, None);
        let runs = runs
            .iter()
            .map(|(range, style)| (text[range.clone()].to_string(), bold(style), underlined(style)));
        (text.to_string(), runs.collect())
    }

    #[test]
    fn plain_text_is_unchanged() {
        assert_eq!(runs("no tags here"), ("no tags here".into(), vec![]));
    }

    #[test]
    fn bold_and_underline_land_on_byte_offsets_in_a_non_ascii_string() {
        let (text, ranges) = parse("Где <b>Настройки</b> и <u>процессор ИИ</u>.", None);

        assert_eq!(text, "Где Настройки и процессор ИИ.");
        assert_eq!(ranges.len(), 2);
        assert_eq!(&text[ranges[0].0.clone()], "Настройки");
        assert_eq!(ranges[0].0, "Где ".len().."Где Настройки".len());
        assert!(bold(&ranges[0].1) && !underlined(&ranges[0].1));
        assert_eq!(&text[ranges[1].0.clone()], "процессор ИИ");
        assert!(underlined(&ranges[1].1) && !bold(&ranges[1].1));
    }

    #[test]
    fn the_callers_colour_goes_on_bold_only() {
        let (_, ranges) = parse("<b>a</b><u>b</u>", Some(black()));
        assert_eq!(ranges[0].1.color, Some(black()));
        assert_eq!(ranges[1].1.color, None);
    }

    #[test]
    fn nested_tags_split_into_runs_that_carry_both() {
        assert_eq!(
            runs("x<b>bo<u>th</u>ld</b>y"),
            (
                "xbothldy".into(),
                vec![("bo".into(), true, false), ("th".into(), true, true), ("ld".into(), true, false)]
            )
        );
    }

    #[test]
    fn adjacent_tags_stay_separate_runs() {
        assert_eq!(
            runs("<b>one</b><u>two</u><b>three</b>"),
            (
                "onetwothree".into(),
                vec![("one".into(), true, false), ("two".into(), false, true), ("three".into(), true, false)]
            )
        );
    }

    #[test]
    fn an_empty_pair_is_removed_without_a_run() {
        assert_eq!(runs("a<b></b>b"), ("ab".into(), vec![]));
    }

    #[test]
    fn an_unbalanced_tag_is_drawn_literally() {
        assert_eq!(runs("an <b>open tag"), ("an <b>open tag".into(), vec![]));
        assert_eq!(runs("a stray </u> close"), ("a stray </u> close".into(), vec![]));
        // The pair that does balance is still read.
        assert_eq!(runs("<b>x</b> and <u>y"), ("x and <u>y".into(), vec![("x".into(), true, false)]));
    }

    #[test]
    fn an_unknown_tag_is_drawn_literally() {
        assert_eq!(runs("<i>italic</i> <B>loud</B> 1 < 2"), ("<i>italic</i> <B>loud</B> 1 < 2".into(), vec![]));
    }

    #[test]
    fn crossed_tags_keep_only_the_pair_that_nests() {
        // `</b>` does not close the innermost `<u>`, so it and its `<b>` are literal; `<u>…</u>` still pairs.
        assert_eq!(runs("<b>a<u>b</b>c</u>"), ("<b>ab</b>c".into(), vec![("b</b>c".into(), false, true)]));
    }
}
