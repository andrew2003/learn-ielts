//! Which audio file is which part, guessed from its name (F01-R15). The guess is a suggestion:
//! nothing follows it until the owner confirms the map. Names are data, read and never kept.

use std::collections::BTreeMap;

const MAX_NAME_CHARS: usize = 255;

fn separator(c: char) -> bool {
    matches!(c, '_' | '-' | ' ')
}

fn skip_separator(text: &str) -> &str {
    text.strip_prefix(separator).unwrap_or(text)
}

/// `t1_audio3.mp3` is test 1, part 3. The whole name must have the shape `t<N>`, optional
/// separator, `audio`, optional separator, `<M>`, with N from 1 to 99 and M from 1 to 4.
pub fn parse(name: &str) -> Option<(i32, i32)> {
    if name.chars().count() > MAX_NAME_CHARS {
        return None;
    }
    let lower = name.to_lowercase();
    let stem = lower
        .rsplit_once('.')
        .map_or(lower.as_str(), |(stem, _)| stem);
    let rest = stem.strip_prefix('t')?;
    let digits = rest.chars().take_while(char::is_ascii_digit).count();
    if !(1..=2).contains(&digits) {
        return None;
    }
    let (number, rest) = rest.split_at(digits);
    let test: i32 = number.parse().ok().filter(|n| *n >= 1)?;
    let rest = skip_separator(rest).strip_prefix("audio")?;
    let rest = skip_separator(rest);
    let mut chars = rest.chars();
    let part = chars.next()?.to_digit(10).filter(|n| (1..=4).contains(n))?;
    if chars.next().is_some() {
        return None;
    }
    Some((test, i32::try_from(part).ok()?))
}

/// One suggestion per name, in the same order. Two names that take the same test and part get
/// none, and with `chosen` (the tests the owner picked) a name of another test gets none.
pub fn suggest(names: &[&str], chosen: &[i32]) -> Vec<Option<(i32, i32)>> {
    let guesses: Vec<Option<(i32, i32)>> = names
        .iter()
        .map(|name| parse(name).filter(|(test, _)| chosen.is_empty() || chosen.contains(test)))
        .collect();
    let mut seen: BTreeMap<(i32, i32), usize> = BTreeMap::new();
    for guess in guesses.iter().flatten() {
        *seen.entry(*guess).or_default() += 1;
    }
    guesses
        .into_iter()
        .map(|guess| guess.filter(|key| seen.get(key) == Some(&1)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f01_r15_names_t1_audio1_to_4_are_suggested_as_parts_1_to_4() {
        assert_eq!(parse("t1_audio1.mp3"), Some((1, 1)));
        assert_eq!(parse("t1_audio4.mp3"), Some((1, 4)));
        assert_eq!(parse("T1_Audio2.MP3"), Some((1, 2)));
        assert_eq!(parse("t1-audio3.wav"), Some((1, 3)));
        assert_eq!(parse("t12 audio 2.m4a"), Some((12, 2)));
        assert_eq!(parse("t2audio1"), Some((2, 1)));
        let got = suggest(
            &[
                "t1_audio1.mp3",
                "t1_audio2.mp3",
                "t1_audio3.mp3",
                "t1_audio4.mp3",
            ],
            &[],
        );
        assert_eq!(
            got,
            vec![Some((1, 1)), Some((1, 2)), Some((1, 3)), Some((1, 4))]
        );
    }

    #[test]
    fn f01_r15_bad_or_clashing_names_get_no_suggestion() {
        let long = format!("t1_audio1{}.mp3", "x".repeat(300));
        for name in [
            "t1_audio5",
            "t1_audio0.mp3",
            "t0_audio1",
            "t100_audio1",
            "xt1_audio1",
            "t1_audio1_final",
            "t1_audio12",
            "audio1",
            "t_audio1",
            ".mp3",
            "",
            "t1__audio1",
            long.as_str(),
        ] {
            assert_eq!(parse(name), None, "{name}");
        }
        assert_eq!(
            suggest(&["t1_audio1.mp3", "t1_audio1.wav", "t1_audio2.mp3"], &[]),
            vec![None, None, Some((1, 2))]
        );
        assert_eq!(suggest(&["t1_audio1.mp3"], &[2]), vec![None]);
        assert_eq!(suggest(&["t2_audio1.mp3"], &[2]), vec![Some((2, 1))]);
    }
}
