//! Whole-word spelling variants. The left word is rewritten to the right one before two answers
//! are compared, so `color` and `colour` are the same answer. A word that is not in the table is
//! left alone: there is no rule for suffixes, and `libary` can never match `library`.

/// `(variant, canonical)`. No canonical word is also a variant, so rewriting twice changes
/// nothing more than rewriting once.
pub const PAIRS: &[(&str, &str)] = &[
    // -or / -our
    ("color", "colour"),
    ("colors", "colours"),
    ("colored", "coloured"),
    ("flavor", "flavour"),
    ("honor", "honour"),
    ("humor", "humour"),
    ("labor", "labour"),
    ("neighbor", "neighbour"),
    ("neighbors", "neighbours"),
    ("neighborhood", "neighbourhood"),
    ("favor", "favour"),
    ("favorite", "favourite"),
    ("favorites", "favourites"),
    ("behavior", "behaviour"),
    ("behaviors", "behaviours"),
    ("harbor", "harbour"),
    ("rumor", "rumour"),
    ("vapor", "vapour"),
    ("savior", "saviour"),
    ("endeavor", "endeavour"),
    ("armor", "armour"),
    ("odor", "odour"),
    ("tumor", "tumour"),
    // -er / -re
    ("center", "centre"),
    ("centers", "centres"),
    ("theater", "theatre"),
    ("theaters", "theatres"),
    ("liter", "litre"),
    ("liters", "litres"),
    ("fiber", "fibre"),
    ("maneuver", "manoeuvre"),
    // -ize / -ise
    ("organize", "organise"),
    ("organized", "organised"),
    ("organizing", "organising"),
    ("organization", "organisation"),
    ("organizations", "organisations"),
    ("recognize", "recognise"),
    ("recognized", "recognised"),
    ("realize", "realise"),
    ("realized", "realised"),
    ("realization", "realisation"),
    ("apologize", "apologise"),
    ("analyze", "analyse"),
    ("analyzed", "analysed"),
    ("paralyze", "paralyse"),
    ("criticize", "criticise"),
    ("emphasize", "emphasise"),
    ("summarize", "summarise"),
    ("specialize", "specialise"),
    ("specialized", "specialised"),
    ("specialization", "specialisation"),
    ("memorize", "memorise"),
    ("minimize", "minimise"),
    ("maximize", "maximise"),
    ("capitalize", "capitalise"),
    ("civilize", "civilise"),
    ("civilization", "civilisation"),
    ("colonize", "colonise"),
    ("customize", "customise"),
    ("familiarize", "familiarise"),
    ("finalize", "finalise"),
    ("generalize", "generalise"),
    ("harmonize", "harmonise"),
    ("hypothesize", "hypothesise"),
    ("legalize", "legalise"),
    ("localize", "localise"),
    ("modernize", "modernise"),
    ("modernization", "modernisation"),
    ("normalize", "normalise"),
    ("optimize", "optimise"),
    ("personalize", "personalise"),
    ("privatize", "privatise"),
    ("publicize", "publicise"),
    ("standardize", "standardise"),
    ("stabilize", "stabilise"),
    ("sympathize", "sympathise"),
    ("utilize", "utilise"),
    ("visualize", "visualise"),
    ("authorize", "authorise"),
    ("authorization", "authorisation"),
    ("characterize", "characterise"),
    ("categorize", "categorise"),
    ("centralize", "centralise"),
    ("globalization", "globalisation"),
    ("urbanization", "urbanisation"),
    ("industrialization", "industrialisation"),
    // -ense / -ence, -og / -ogue
    ("defense", "defence"),
    ("offense", "offence"),
    ("pretense", "pretence"),
    ("catalog", "catalogue"),
    ("dialog", "dialogue"),
    ("analog", "analogue"),
    // doubled consonants
    ("traveling", "travelling"),
    ("traveled", "travelled"),
    ("traveler", "traveller"),
    ("travelers", "travellers"),
    ("canceled", "cancelled"),
    ("canceling", "cancelling"),
    ("labeled", "labelled"),
    ("modeling", "modelling"),
    ("counselor", "counsellor"),
    ("marvelous", "marvellous"),
    ("fueled", "fuelled"),
    ("leveled", "levelled"),
    ("signaling", "signalling"),
    ("enroll", "enrol"),
    ("fulfill", "fulfil"),
    ("skillful", "skilful"),
    ("installment", "instalment"),
    // other words
    ("gray", "grey"),
    ("curb", "kerb"),
    ("plow", "plough"),
    ("pajamas", "pyjamas"),
    ("aluminum", "aluminium"),
    ("program", "programme"),
    ("programs", "programmes"),
    ("mold", "mould"),
    ("mustache", "moustache"),
    ("skeptical", "sceptical"),
    ("skeptic", "sceptic"),
    ("jewelry", "jewellery"),
    ("aging", "ageing"),
    ("judgment", "judgement"),
    ("acknowledgment", "acknowledgement"),
    ("sulfur", "sulphur"),
    ("jail", "gaol"),
    ("cozy", "cosy"),
    ("donut", "doughnut"),
    ("artifact", "artefact"),
    ("artifacts", "artefacts"),
    ("specialty", "speciality"),
    ("medieval", "mediaeval"),
    ("ax", "axe"),
    ("mom", "mum"),
    ("math", "maths"),
    ("anesthetic", "anaesthetic"),
    ("pediatric", "paediatric"),
    ("estrogen", "oestrogen"),
    ("diarrhea", "diarrhoea"),
    ("encyclopedia", "encyclopaedia"),
    // the common form is the canonical one
    ("whilst", "while"),
    ("amongst", "among"),
    ("towards", "toward"),
    ("afterwards", "afterward"),
    ("learnt", "learned"),
    ("spelt", "spelled"),
    ("burnt", "burned"),
    ("dreamt", "dreamed"),
];

/// The canonical form of a whole word, or `None` when the word has no variant.
pub fn canonical(word: &str) -> Option<&'static str> {
    PAIRS
        .iter()
        .find(|(variant, _)| *variant == word)
        .map(|(_, canonical)| *canonical)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn the_table_has_between_80_and_150_pairs() {
        assert!((80..=150).contains(&PAIRS.len()), "{}", PAIRS.len());
    }

    #[test]
    fn no_word_is_both_a_variant_and_a_canonical_form() {
        let variants: BTreeSet<&str> = PAIRS.iter().map(|(variant, _)| *variant).collect();
        assert_eq!(variants.len(), PAIRS.len(), "a variant is listed twice");
        for (variant, canonical) in PAIRS {
            assert!(!variants.contains(canonical), "{canonical}");
            assert_ne!(variant, canonical);
            assert_eq!(*variant, variant.to_lowercase());
            assert_eq!(*canonical, canonical.to_lowercase());
        }
    }

    #[test]
    fn a_word_without_a_variant_is_left_alone() {
        assert_eq!(canonical("color"), Some("colour"));
        assert_eq!(canonical("colour"), None);
        assert_eq!(canonical("libary"), None);
    }
}
