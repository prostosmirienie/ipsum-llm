use std::collections::VecDeque;

use crate::{rng::Rng, tokenizer::tokenize};

const OPENING: &str = "Lorem ipsum dolor sit amet, consectetur adipiscing elit.";

const WORDS: &[&str] = &[
    "ad",
    "aliqua",
    "aliquip",
    "anim",
    "aute",
    "cillum",
    "commodo",
    "consequat",
    "culpa",
    "cupidatat",
    "deserunt",
    "do",
    "dolor",
    "dolore",
    "duis",
    "ea",
    "eiusmod",
    "enim",
    "esse",
    "est",
    "et",
    "eu",
    "ex",
    "excepteur",
    "exercitation",
    "fugiat",
    "id",
    "in",
    "incididunt",
    "irure",
    "labore",
    "laboris",
    "laborum",
    "magna",
    "minim",
    "mollit",
    "nisi",
    "nostrud",
    "nulla",
    "occaecat",
    "officia",
    "pariatur",
    "proident",
    "qui",
    "quis",
    "reprehenderit",
    "sed",
    "sint",
    "sunt",
    "tempor",
    "ullamco",
    "ut",
    "velit",
    "veniam",
    "voluptate",
];

/// Why a generation ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FinishReason {
    /// The text reached its natural end.
    Stop,
    /// The token cap cut the text short.
    Length,
}

impl FinishReason {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Stop => "stop",
            Self::Length => "length",
        }
    }
}

/// Produces lorem ipsum one token at a time.
///
/// Only the current sentence is held in memory.
#[derive(Debug)]
pub struct LoremGenerator {
    rng: Rng,
    sentences_left: usize,
    opened: bool,
    pending: VecDeque<String>,
    emitted: usize,
    max_tokens: usize,
}

impl LoremGenerator {
    #[must_use]
    pub fn new(seed: u64, max_tokens: usize) -> Self {
        let mut rng = Rng::new(seed);
        let sentences_left = rng.between(3, 8);
        Self {
            rng,
            sentences_left,
            opened: false,
            pending: VecDeque::new(),
            emitted: 0,
            max_tokens,
        }
    }

    /// Number of tokens produced so far.
    #[must_use]
    pub fn emitted(&self) -> usize {
        self.emitted
    }

    /// The finish reason, meaningful once the iterator has returned `None`.
    #[must_use]
    pub fn finish_reason(&self) -> FinishReason {
        if self.pending.is_empty() && self.sentences_left == 0 {
            FinishReason::Stop
        } else {
            FinishReason::Length
        }
    }

    fn sentence(&mut self) -> String {
        if !self.opened {
            self.opened = true;
            return OPENING.to_owned();
        }
        let words = self.rng.between(5, 14);
        let comma_after = self.rng.between(2, words * 2);
        let mut text = String::new();
        for position in 1..=words {
            let word = WORDS[self.rng.between(0, WORDS.len() - 1)];
            text.push(' ');
            if position == 1 {
                text.push_str(&word[..1].to_uppercase());
                text.push_str(&word[1..]);
            } else {
                text.push_str(word);
            }
            if position == comma_after && position < words {
                text.push(',');
            }
        }
        text.push('.');
        text
    }
}

impl Iterator for LoremGenerator {
    type Item = String;

    fn next(&mut self) -> Option<String> {
        if self.emitted >= self.max_tokens {
            return None;
        }
        if self.pending.is_empty() {
            self.sentences_left = self.sentences_left.checked_sub(1)?;
            let sentence = self.sentence();
            self.pending.extend(tokenize(&sentence).map(str::to_owned));
        }
        let token = self.pending.pop_front()?;
        self.emitted += 1;
        Some(token)
    }
}

/// Mixes a user seed with the request text (FNV-1a), so that different prompts
/// sharing one seed still get different answers.
pub fn derive_seed<'a>(seed: u64, parts: impl IntoIterator<Item = &'a str>) -> u64 {
    const PRIME: u64 = 0x0000_0100_0000_01B3;
    let mut hash = 0xCBF2_9CE4_8422_2325_u64;
    let mut mix = |byte: u8| hash = (hash ^ u64::from(byte)).wrapping_mul(PRIME);
    seed.to_le_bytes().into_iter().for_each(&mut mix);
    for part in parts {
        part.bytes().for_each(&mut mix);
        mix(0xFF); // Not valid in UTF-8, so it separates parts unambiguously.
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::count_tokens;
    use proptest::prelude::*;

    fn run(seed: u64, cap: usize) -> (String, usize, FinishReason) {
        let mut generator = LoremGenerator::new(seed, cap);
        let text: String = generator.by_ref().collect();
        (text, generator.emitted(), generator.finish_reason())
    }

    #[test]
    fn starts_with_the_classic_opening_and_ends_naturally() {
        let (text, _, reason) = run(1, usize::MAX);
        assert!(text.starts_with(OPENING));
        assert!(text.ends_with('.'));
        assert_eq!(reason, FinishReason::Stop);
    }

    #[test]
    fn different_prompts_with_one_seed_differ() {
        assert_ne!(derive_seed(1, ["a"]), derive_seed(1, ["b"]));
        assert_ne!(derive_seed(1, ["ab", "c"]), derive_seed(1, ["a", "bc"]));
    }

    proptest! {
        #[test]
        fn same_seed_gives_same_text(seed: u64) {
            prop_assert_eq!(run(seed, 500), run(seed, 500));
        }

        #[test]
        fn cap_is_respected_and_reported(seed: u64, cap in 1_usize..400) {
            let full = run(seed, usize::MAX).1;
            let (_, emitted, reason) = run(seed, cap);
            prop_assert_eq!(emitted, full.min(cap));
            let expected = if cap < full { FinishReason::Length } else { FinishReason::Stop };
            prop_assert_eq!(reason, expected);
        }

        #[test]
        fn full_text_recounts_to_the_same_number(seed: u64) {
            let (text, emitted, _) = run(seed, usize::MAX);
            prop_assert_eq!(count_tokens(&text), emitted);
        }
    }
}
