//! Number words from zero to one hundred written as digits, so `two`, `2`, `twenty-one` and
//! `twenty one` are the same answer.

const UNITS: [&str; 20] = [
    "zero",
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
    "eleven",
    "twelve",
    "thirteen",
    "fourteen",
    "fifteen",
    "sixteen",
    "seventeen",
    "eighteen",
    "nineteen",
];

const TENS: [&str; 8] = [
    "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety",
];

fn units(word: &str) -> Option<u32> {
    UNITS
        .iter()
        .position(|candidate| *candidate == word)
        .and_then(|index| u32::try_from(index).ok())
}

fn tens(word: &str) -> Option<u32> {
    TENS.iter()
        .position(|candidate| *candidate == word)
        .and_then(|index| u32::try_from(index).ok())
        .map(|index| (index + 2) * 10)
}

/// A single word, `zero` to `ninety`.
fn word_value(word: &str) -> Option<u32> {
    units(word).or_else(|| tens(word))
}

/// `twenty-one` to `ninety-nine`.
fn hyphenated(token: &str) -> Option<u32> {
    let (left, right) = token.split_once('-')?;
    let ten = tens(left)?;
    let unit = units(right).filter(|value| (1..=9).contains(value))?;
    Some(ten + unit)
}

/// Rewrites number words of lower-case tokens into digits. A hyphenated token that is not a
/// number (`two-thirds`) and every other token stays as it is.
pub fn digits(tokens: &[&str]) -> Vec<String> {
    let mut out = Vec::with_capacity(tokens.len());
    let mut index = 0;
    while index < tokens.len() {
        let token = tokens[index];
        let next = tokens.get(index + 1).copied();
        if let Some(value) = hyphenated(token) {
            out.push(value.to_string());
        } else if let Some(value) = word_value(token) {
            let unit = next
                .and_then(units)
                .filter(|unit| (1..=9).contains(unit))
                .filter(|_| value >= 20);
            if let Some(unit) = unit {
                out.push((value + unit).to_string());
                index += 1;
            } else if token == "one" && next == Some("hundred") {
                out.push("100".to_owned());
                index += 1;
            } else {
                out.push(value.to_string());
            }
        } else {
            out.push(token.to_owned());
        }
        index += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str) -> String {
        let tokens: Vec<&str> = text.split(' ').collect();
        digits(&tokens).join(" ")
    }

    #[test]
    fn words_become_digits() {
        assert_eq!(run("two"), "2");
        assert_eq!(run("zero"), "0");
        assert_eq!(run("nineteen"), "19");
        assert_eq!(run("twenty"), "20");
        assert_eq!(run("ninety"), "90");
        assert_eq!(run("twenty-one"), "21");
        assert_eq!(run("twenty one"), "21");
        assert_eq!(run("ninety nine"), "99");
        assert_eq!(run("one hundred"), "100");
    }

    #[test]
    fn what_is_not_a_number_stays() {
        assert_eq!(run("two-thirds"), "two-thirds");
        assert_eq!(run("twenty-ten"), "twenty-ten");
        assert_eq!(run("ten one"), "10 1");
        assert_eq!(run("hundred"), "hundred");
        assert_eq!(run("library 21"), "library 21");
    }
}
