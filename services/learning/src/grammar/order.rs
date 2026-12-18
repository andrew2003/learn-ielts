//! The order in which a learner sees the topics (F08-R02). Pure.

/// `map` follows the map, `errors_first` puts the topics of today's repeated errors in front,
/// `custom` follows the learner's list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Map,
    ErrorsFirst,
    Custom,
}

impl Mode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Map => "map",
            Self::ErrorsFirst => "errors_first",
            Self::Custom => "custom",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "map" => Some(Self::Map),
            "errors_first" => Some(Self::ErrorsFirst),
            "custom" => Some(Self::Custom),
            _ => None,
        }
    }
}

/// A topic of the map as the order needs it.
pub struct Slot<'a> {
    pub code: &'a str,
    pub error_codes: &'a [String],
}

/// Most topics a custom list holds.
pub const MAX_CUSTOM: usize = 200;

/// All the topic codes in the order of the learner. `map` is the topics in map order;
/// `repeated` are the error codes made often enough, most errors first; `custom` is the list
/// the learner chose. Topics a custom list leaves out, or does not know any more, follow in map
/// order.
pub fn ordered(
    mode: Mode,
    map: &[Slot<'_>],
    repeated: &[String],
    custom: &[String],
) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(map.len());
    let place = |code: &str, out: &mut Vec<String>| {
        if !out.iter().any(|placed| placed == code) {
            out.push(code.to_owned());
        }
    };
    match mode {
        Mode::Map => {}
        Mode::ErrorsFirst => {
            for code in repeated {
                for slot in map {
                    if slot.error_codes.iter().any(|own| own == code) {
                        place(slot.code, &mut out);
                    }
                }
            }
        }
        Mode::Custom => {
            for code in custom {
                if map.iter().any(|slot| slot.code == code) {
                    place(code, &mut out);
                }
            }
        }
    }
    for slot in map {
        place(slot.code, &mut out);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slots(items: &[(&'static str, &'static [&'static str])]) -> Vec<(String, Vec<String>)> {
        items
            .iter()
            .map(|(code, codes)| {
                (
                    (*code).to_owned(),
                    codes.iter().map(|c| (*c).to_owned()).collect(),
                )
            })
            .collect()
    }

    fn run(mode: Mode, repeated: &[&str], custom: &[&str]) -> Vec<String> {
        let owned = slots(&[
            ("GR-1-01", &["SVA-01"]),
            ("GR-2-04", &["ART-01"]),
            ("GR-2-05", &["ART-01", "WOR-01"]),
            ("GR-4-01", &["CLA-01"]),
        ]);
        let map: Vec<Slot<'_>> = owned
            .iter()
            .map(|(code, codes)| Slot {
                code,
                error_codes: codes,
            })
            .collect();
        let repeated: Vec<String> = repeated.iter().map(|c| (*c).to_owned()).collect();
        let custom: Vec<String> = custom.iter().map(|c| (*c).to_owned()).collect();
        ordered(mode, &map, &repeated, &custom)
    }

    #[test]
    fn f08_r02_map_order_is_the_map() {
        assert_eq!(
            run(Mode::Map, &["ART-01"], &["GR-4-01"]),
            ["GR-1-01", "GR-2-04", "GR-2-05", "GR-4-01"]
        );
    }

    #[test]
    fn f08_r02_errors_first_puts_the_topics_of_repeated_codes_in_front() {
        assert_eq!(
            run(Mode::ErrorsFirst, &["CLA-01", "ART-01"], &[]),
            ["GR-4-01", "GR-2-04", "GR-2-05", "GR-1-01"]
        );
        assert_eq!(
            run(Mode::ErrorsFirst, &[], &[]),
            ["GR-1-01", "GR-2-04", "GR-2-05", "GR-4-01"]
        );
    }

    #[test]
    fn f08_r02_custom_follows_the_list_then_the_map_and_skips_unknown_and_repeated_codes() {
        assert_eq!(
            run(
                Mode::Custom,
                &[],
                &["GR-4-01", "GR-9-99", "GR-2-05", "GR-4-01"]
            ),
            ["GR-4-01", "GR-2-05", "GR-1-01", "GR-2-04"]
        );
    }
}
