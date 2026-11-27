//! Printed page numbers: which number a page carries, which are inferred between neighbours, and
//! which PDF page a printed number belongs to. Pure functions, no file and no model.

use serde::Serialize;

/// How a printed number was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NumberSource {
    Read,
    Inferred,
    None,
}

/// The number of one page after reading and inference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageNumber {
    /// 1-based page of the PDF.
    pub pdf_page: u32,
    pub printed: Option<u32>,
    pub source: NumberSource,
}

/// The number the tool read in a band of the page: a token of 1 to 4 digits. The bottom band
/// wins when it holds exactly one distinct token, else the top band, else none.
pub fn choose_printed(bottom: &[String], top: &[String]) -> Option<u32> {
    let single = |tokens: &[String]| -> Option<u32> {
        let mut distinct: Vec<&String> = Vec::new();
        for token in tokens {
            if !distinct.contains(&token) {
                distinct.push(token);
            }
        }
        match distinct.as_slice() {
            [one] => valid_token(one),
            _ => None,
        }
    };
    single(bottom).or_else(|| single(top))
}

fn valid_token(token: &str) -> Option<u32> {
    let bytes = token.as_bytes();
    if bytes.is_empty()
        || bytes.len() > 4
        || bytes[0] == b'0'
        || !bytes.iter().all(u8::is_ascii_digit)
    {
        return None;
    }
    token.parse().ok()
}

/// Gives a number to a page that has none when the nearest read pages on both sides agree on
/// `pdf_page - printed`. Pages before the first or after the last read number stay without.
pub fn infer_between_neighbours(pages: &mut [PageNumber]) {
    let read: Vec<(usize, i64)> = pages
        .iter()
        .enumerate()
        .filter(|(_, page)| page.source == NumberSource::Read)
        .filter_map(|(index, page)| {
            page.printed
                .map(|printed| (index, i64::from(page.pdf_page) - i64::from(printed)))
        })
        .collect();
    for pair in read.windows(2) {
        let ((left, left_offset), (right, right_offset)) = (pair[0], pair[1]);
        if left_offset != right_offset {
            continue;
        }
        for page in &mut pages[left + 1..right] {
            let printed = i64::from(page.pdf_page) - left_offset;
            if let Ok(printed) = u32::try_from(printed)
                && printed >= 1
                && page.printed.is_none()
            {
                page.printed = Some(printed);
                page.source = NumberSource::Inferred;
            }
        }
    }
}

/// Indexes of the pages without a number that sit between two pages that have one.
pub fn unreadable_between_numbers(pages: &[PageNumber]) -> Vec<usize> {
    let first = pages.iter().position(|page| page.printed.is_some());
    let last = pages.iter().rposition(|page| page.printed.is_some());
    match (first, last) {
        (Some(first), Some(last)) => (first + 1..last)
            .filter(|index| pages[*index].printed.is_none())
            .collect(),
        _ => Vec::new(),
    }
}

/// The PDF page that carries a printed number: the first one in the list.
pub fn pdf_page_for_printed(map: &[(u32, String)], printed: &str) -> Option<u32> {
    map.iter()
        .find(|(_, number)| number == printed)
        .map(|(page, _)| *page)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    fn page(pdf_page: u32, printed: Option<u32>) -> PageNumber {
        PageNumber {
            pdf_page,
            printed,
            source: if printed.is_some() {
                NumberSource::Read
            } else {
                NumberSource::None
            },
        }
    }

    #[test]
    fn f01_r16_the_bottom_band_wins_with_exactly_one_token() {
        assert_eq!(choose_printed(&tokens(&["10"]), &tokens(&["7"])), Some(10));
        assert_eq!(choose_printed(&tokens(&["10", "10"]), &[]), Some(10));
    }

    #[test]
    fn f01_r16_two_tokens_in_the_bottom_band_fall_back_to_the_top() {
        assert_eq!(
            choose_printed(&tokens(&["10", "3"]), &tokens(&["7"])),
            Some(7)
        );
        assert_eq!(
            choose_printed(&tokens(&["10", "3"]), &tokens(&["7", "8"])),
            None
        );
        assert_eq!(choose_printed(&[], &[]), None);
    }

    #[test]
    fn f01_r16_tokens_with_a_leading_zero_or_too_long_are_not_numbers() {
        assert_eq!(choose_printed(&tokens(&["07"]), &[]), None);
        assert_eq!(choose_printed(&tokens(&["12345"]), &[]), None);
        assert_eq!(choose_printed(&tokens(&["1a"]), &[]), None);
    }

    #[test]
    fn f01_r16_printed_ten_on_pdf_page_three() {
        let map = vec![
            (1, "8".to_owned()),
            (2, "9".to_owned()),
            (3, "10".to_owned()),
        ];
        assert_eq!(pdf_page_for_printed(&map, "10"), Some(3));
        assert_eq!(pdf_page_for_printed(&map, "11"), None);
    }

    #[test]
    fn f01_r16_a_blank_page_between_neighbours_gets_the_inferred_number() {
        let mut pages = vec![
            page(1, None),
            page(2, None),
            page(5, Some(5)),
            page(6, None),
            page(7, Some(7)),
        ];
        infer_between_neighbours(&mut pages);
        assert_eq!(pages[0].source, NumberSource::None);
        assert_eq!(pages[1].source, NumberSource::None);
        assert_eq!(pages[3].printed, Some(6));
        assert_eq!(pages[3].source, NumberSource::Inferred);
        assert!(unreadable_between_numbers(&pages).is_empty());
    }

    #[test]
    fn f01_r16_a_gap_with_different_offsets_stays_without_a_number() {
        let mut pages = vec![page(5, Some(5)), page(6, None), page(7, Some(9))];
        infer_between_neighbours(&mut pages);
        assert_eq!(pages[1].source, NumberSource::None);
        assert_eq!(unreadable_between_numbers(&pages), vec![1]);
    }

    #[test]
    fn f01_r16_a_longer_gap_is_filled_when_both_sides_agree() {
        let mut pages = vec![
            page(3, Some(1)),
            page(4, None),
            page(5, None),
            page(6, Some(4)),
        ];
        infer_between_neighbours(&mut pages);
        assert_eq!(pages[1].printed, Some(2));
        assert_eq!(pages[2].printed, Some(3));
    }

    #[test]
    fn f01_r16_front_matter_raises_no_warning() {
        let pages = vec![
            page(1, None),
            page(2, None),
            page(3, Some(1)),
            page(4, Some(2)),
        ];
        assert!(unreadable_between_numbers(&pages).is_empty());
    }
}
