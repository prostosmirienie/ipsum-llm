/// Longest run of letters or digits that forms one token.
const MAX_TOKEN_CHARS: usize = 6;

/// Splits text into approximate tokens. Joining them restores the input exactly.
///
/// A token is up to six letters or digits with an optional leading space, or
/// any other single character.
pub fn tokenize(text: &str) -> impl Iterator<Item = &str> {
    let mut rest = text;
    std::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let (token, tail) = rest.split_at(first_token_len(rest));
        rest = tail;
        Some(token)
    })
}

/// Counts tokens as defined by [`tokenize`].
#[must_use]
pub fn count_tokens(text: &str) -> usize {
    tokenize(text).count()
}

fn first_token_len(text: &str) -> usize {
    let space = usize::from(text.starts_with(' '));
    let word: usize = text[space..]
        .chars()
        .take(MAX_TOKEN_CHARS)
        .take_while(|c| c.is_alphanumeric())
        .map(char::len_utf8)
        .sum();
    if word > 0 {
        space + word
    } else {
        text.chars().next().map_or(0, char::len_utf8)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn splits_words_spaces_and_punctuation() {
        let tokens: Vec<_> = tokenize("Hi, consectetur  x").collect();
        assert_eq!(tokens, ["Hi", ",", " consec", "tetur", " ", " x"]);
    }

    #[test]
    fn empty_text_has_no_tokens() {
        assert_eq!(count_tokens(""), 0);
    }

    proptest! {
        #[test]
        fn joined_tokens_equal_the_input(text in any::<String>()) {
            prop_assert_eq!(tokenize(&text).collect::<String>(), text);
        }

        #[test]
        fn tokens_are_never_empty(text in any::<String>()) {
            prop_assert!(tokenize(&text).all(|t| !t.is_empty()));
        }
    }
}
