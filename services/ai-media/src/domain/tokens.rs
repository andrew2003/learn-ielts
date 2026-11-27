//! Words as the alignment compares them: lower case, no punctuation, numbers spelled out, no
//! fillers. The book text and the speech words go through the same function.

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
const TENS: [&str; 10] = [
    "", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety",
];
pub const FILLERS: [&str; 8] = ["uh", "um", "er", "erm", "hmm", "mm", "ah", "uhm"];

fn units(n: u32) -> &'static str {
    UNITS.get(n as usize).copied().unwrap_or("zero")
}

fn number_words(n: u32, out: &mut Vec<String>) {
    let mut push = |word: &str| out.push(word.to_owned());
    match n {
        0..=19 => push(units(n)),
        20..=99 => {
            push(TENS.get((n / 10) as usize).copied().unwrap_or(""));
            if !n.is_multiple_of(10) {
                push(units(n % 10));
            }
        }
        _ => {}
    }
    if n >= 100 {
        let (big, word) = if n < 1000 {
            (100, "hundred")
        } else {
            (1000, "thousand")
        };
        out.push(units(n / big).to_owned());
        out.push(word.to_owned());
        if !n.is_multiple_of(big) {
            number_words(n % big, out);
        }
    }
}

/// The words of a run of digits: under 10 000 as a number, longer digit by digit.
fn digits_to_words(digits: &str, out: &mut Vec<String>) {
    let trimmed = digits.trim_start_matches('0');
    if trimmed.len() > 4 {
        for c in trimmed.chars() {
            out.push(units(c.to_digit(10).unwrap_or(0)).to_owned());
        }
        return;
    }
    let n: u32 = trimmed.parse().unwrap_or(0);
    number_words(n, out);
}

fn clock_words(hours: &str, minutes: &str, out: &mut Vec<String>) {
    digits_to_words(hours, out);
    let value: u32 = minutes.parse().unwrap_or(0);
    if value == 0 {
        return;
    }
    if minutes.starts_with('0') {
        out.push("oh".to_owned());
    }
    number_words(value, out);
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The tokens of a text, in order.
pub fn tokenize(text: &str) -> Vec<String> {
    let chars: Vec<char> = text
        .to_lowercase()
        .chars()
        .filter(|c| !matches!(c, '\'' | '’'))
        .map(|c| if c == '-' { ' ' } else { c })
        .collect();
    let mut spelled: Vec<String> = Vec::new();
    let mut letters = String::new();
    let flush = |letters: &mut String, spelled: &mut Vec<String>| {
        if !letters.is_empty() {
            spelled.push(std::mem::take(letters));
        }
    };
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_ascii_digit() {
            flush(&mut letters, &mut spelled);
            let start = i;
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
            let run: String = chars[start..i].iter().collect();
            let clock = chars.get(i).is_some_and(|c| matches!(c, '.' | ':'))
                && chars.get(i + 1).is_some_and(char::is_ascii_digit)
                && chars.get(i + 2).is_some_and(char::is_ascii_digit)
                && !chars.get(i + 3).is_some_and(|c| is_word_char(*c));
            if clock {
                let minutes: String = chars[i + 1..i + 3].iter().collect();
                clock_words(&run, &minutes, &mut spelled);
                i += 3;
            } else {
                digits_to_words(&run, &mut spelled);
            }
        } else if c.is_ascii_lowercase() {
            letters.push(c);
            i += 1;
        } else {
            flush(&mut letters, &mut spelled);
            i += 1;
        }
    }
    flush(&mut letters, &mut spelled);
    spelled.retain(|t| !FILLERS.contains(&t.as_str()));
    spelled
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str) -> Vec<String> {
        tokenize(text)
    }

    #[test]
    fn f01_r27_tokens() {
        let table: [(&str, &[&str]); 11] = [
            ("don't", &["dont"]),
            ("Don’t Stop", &["dont", "stop"]),
            ("7.30", &["seven", "thirty"]),
            ("7:05", &["seven", "oh", "five"]),
            ("7:00", &["seven"]),
            ("12", &["twelve"]),
            ("1,500", &["one", "five", "hundred"]),
            ("um well-known", &["well", "known"]),
            ("...", &[]),
            (
                "345 and 2024",
                &[
                    "three", "hundred", "forty", "five", "and", "two", "thousand", "twenty", "four",
                ],
            ),
            ("123456", &["one", "two", "three", "four", "five", "six"]),
        ];
        for (text, expected) in table {
            assert_eq!(words(text), expected, "{text}");
        }
    }
}
