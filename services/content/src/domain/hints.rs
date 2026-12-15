//! Suggestions that never stop the owner from finishing (F03-R08). A Listening part whose
//! questions start right after the speech gives the learner no time to read them: the owner is
//! offered 30 seconds of silence before the first speaker. Only marks of the transcript and of
//! the evidence are read; the audio itself is never opened.

use super::tree::{
    AudioEdit, EditKind, Question, SectionContent, Sentence, Skill, Transcript, TranscriptSource,
};

pub const MIN_READING_GAP_MS: i32 = 20_000;
pub const SUGGESTED_SILENCE_MS: i32 = 30_000;
pub const NO_READING_TIME: &str = "NO_READING_TIME";

pub const SOURCE_ORDER: [TranscriptSource; 3] = [
    TranscriptSource::User,
    TranscriptSource::Book,
    TranscriptSource::Stt,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReadingTimeHint {
    pub part: i32,
    pub at_ms: i32,
    pub duration_ms: i32,
}

/// A sentence with both marks, as `(start_ms, end_ms, has_speaker)`.
fn timed(transcript: &Transcript) -> Vec<(i32, i32, bool)> {
    transcript
        .sentences
        .iter()
        .filter_map(|sentence: &Sentence| {
            Some((
                sentence.start_ms?,
                sentence.end_ms?,
                sentence.speaker.is_some(),
            ))
        })
        .collect()
}

/// The first of the sources user, book, stt that has at least two timed sentences.
fn chosen_sentences(content: &SectionContent, part: i32) -> Option<Vec<(i32, i32, bool)>> {
    SOURCE_ORDER.iter().find_map(|source| {
        content
            .transcripts
            .iter()
            .find(|transcript| transcript.part == part && transcript.source == *source)
            .map(timed)
            .filter(|sentences| sentences.len() >= 2)
    })
}

fn first_evidence_start(content: &SectionContent, part: i32) -> Option<i32> {
    content
        .groups
        .iter()
        .flat_map(|group| group.questions.iter())
        .filter(|question: &&Question| question.part == part)
        .filter_map(|question| question.evidence.as_ref()?.start_ms)
        .min()
}

fn has_long_silence(edits: &[AudioEdit], part: i32, zone_end: i32) -> bool {
    edits.iter().any(|edit| {
        edit.part == part
            && edit.kind == EditKind::Silence
            && !edit.undone
            && edit.at_ms.is_some_and(|at| at <= zone_end)
            && edit
                .duration_ms
                .is_some_and(|duration| duration >= MIN_READING_GAP_MS)
    })
}

fn hint_for_part(content: &SectionContent, part: i32) -> Option<ReadingTimeHint> {
    let zone_end = first_evidence_start(content, part)?;
    let sentences = chosen_sentences(content, part)?;
    let before_zone: Vec<&(i32, i32, bool)> = sentences
        .iter()
        .filter(|(start, _, _)| *start <= zone_end)
        .collect();
    let has_gap = before_zone
        .windows(2)
        .any(|pair| pair[1].0 - pair[0].1 >= MIN_READING_GAP_MS);
    if has_gap || has_long_silence(&content.audio_edits, part, zone_end) {
        return None;
    }
    let at_ms = before_zone
        .iter()
        .find(|(_, _, speaker)| *speaker)
        .map(|(start, _, _)| *start)
        .or_else(|| {
            sentences
                .iter()
                .filter(|(_, end, _)| *end <= zone_end)
                .map(|(_, end, _)| *end)
                .next_back()
        })?;
    Some(ReadingTimeHint {
        part,
        at_ms,
        duration_ms: SUGGESTED_SILENCE_MS,
    })
}

/// The parts that have no time to read the questions, in part order, without those the owner
/// dismissed.
pub fn reading_time_hints(
    skill: Skill,
    content: &SectionContent,
    dismissed_parts: &[i32],
) -> Vec<ReadingTimeHint> {
    if skill != Skill::Listening {
        return Vec::new();
    }
    (1..=4)
        .filter(|part| !dismissed_parts.contains(part))
        .filter_map(|part| hint_for_part(content, part))
        .collect()
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;
    use crate::domain::tree::{Evidence, Group};

    fn sentence(start: i32, end: i32, speaker: Option<&str>) -> Sentence {
        Sentence {
            text: "x".to_owned(),
            speaker: speaker.map(str::to_owned),
            start_ms: Some(start),
            end_ms: Some(end),
            underlined: false,
            words: Vec::new(),
        }
    }

    fn transcript(part: i32, source: TranscriptSource, sentences: Vec<Sentence>) -> Transcript {
        Transcript {
            part,
            source,
            revision: 1,
            sentences,
        }
    }

    fn question(part: i32, number: i32, evidence_start: Option<i32>) -> Question {
        Question {
            lineage_id: Uuid::nil(),
            number,
            part,
            question_type: "form_completion".to_owned(),
            prompt: String::new(),
            body: serde_json::json!({}),
            word_limit: None,
            flags: Vec::new(),
            answers: Vec::new(),
            evidence: evidence_start.map(|start| Evidence {
                text: String::new(),
                start_ms: Some(start),
                end_ms: Some(start + 1_000),
                align_score: None,
                page_number: None,
                bbox: None,
                sentence_seqs: Vec::new(),
            }),
        }
    }

    fn content(
        part: i32,
        evidence_start: Option<i32>,
        transcripts: Vec<Transcript>,
    ) -> SectionContent {
        SectionContent {
            groups: vec![Group {
                part,
                position: 1,
                kind: "form_completion".to_owned(),
                instruction: String::new(),
                shared_text: None,
                options: None,
                first_question: 1,
                last_question: 1,
                questions: vec![question(part, 1, evidence_start)],
            }],
            transcripts,
            ..SectionContent::default()
        }
    }

    fn silence(part: i32, at: i32, duration: i32, undone: bool) -> AudioEdit {
        AudioEdit {
            part,
            seq: 1,
            kind: EditKind::Silence,
            start_ms: None,
            end_ms: None,
            at_ms: Some(at),
            duration_ms: Some(duration),
            undone,
        }
    }

    fn tight() -> Vec<Sentence> {
        vec![
            sentence(1_000, 3_000, Some("A")),
            sentence(5_000, 8_000, Some("B")),
            sentence(10_000, 12_000, Some("A")),
        ]
    }

    #[test]
    fn f03_r08_a_part_with_a_long_pause_gets_no_hint_and_a_part_without_gets_one() {
        let pause = vec![
            sentence(1_000, 3_000, Some("A")),
            sentence(28_000, 30_000, Some("A")),
        ];
        let with_pause = content(
            1,
            Some(40_000),
            vec![transcript(1, TranscriptSource::Stt, pause)],
        );
        assert!(reading_time_hints(Skill::Listening, &with_pause, &[]).is_empty());

        let tight_part = content(
            2,
            Some(11_000),
            vec![transcript(2, TranscriptSource::Stt, tight())],
        );
        assert_eq!(
            reading_time_hints(Skill::Listening, &tight_part, &[]),
            vec![ReadingTimeHint {
                part: 2,
                at_ms: 1_000,
                duration_ms: 30_000
            }]
        );
        let no_marks = content(3, None, vec![transcript(3, TranscriptSource::Stt, tight())]);
        assert!(reading_time_hints(Skill::Listening, &no_marks, &[]).is_empty());
        let no_transcript = content(4, Some(11_000), Vec::new());
        assert!(reading_time_hints(Skill::Listening, &no_transcript, &[]).is_empty());
        assert!(reading_time_hints(Skill::Reading, &tight_part, &[]).is_empty());
    }

    #[test]
    fn f03_r08_without_a_speaker_the_silence_goes_after_the_last_sentence_before_the_questions() {
        let sentences = vec![
            sentence(1_000, 3_000, None),
            sentence(5_000, 8_000, None),
            sentence(10_000, 14_000, None),
        ];
        let part = content(
            1,
            Some(11_000),
            vec![transcript(1, TranscriptSource::Stt, sentences)],
        );
        let hints = reading_time_hints(Skill::Listening, &part, &[]);
        assert_eq!(hints.len(), 1);
        assert_eq!(hints[0].at_ms, 8_000);
    }

    #[test]
    fn f03_r08_a_long_silence_removes_the_hint_unless_it_is_short_or_undone() {
        let mut part = content(
            2,
            Some(11_000),
            vec![transcript(2, TranscriptSource::Stt, tight())],
        );
        part.audio_edits = vec![silence(2, 1_000, 10_000, false)];
        assert_eq!(reading_time_hints(Skill::Listening, &part, &[]).len(), 1);
        part.audio_edits = vec![silence(2, 1_000, 30_000, true)];
        assert_eq!(reading_time_hints(Skill::Listening, &part, &[]).len(), 1);
        part.audio_edits = vec![silence(2, 1_000, 30_000, false)];
        assert!(reading_time_hints(Skill::Listening, &part, &[]).is_empty());
    }

    #[test]
    fn f03_r08_a_dismissed_part_has_no_hint() {
        let part = content(
            2,
            Some(11_000),
            vec![transcript(2, TranscriptSource::Stt, tight())],
        );
        assert!(reading_time_hints(Skill::Listening, &part, &[2]).is_empty());
        assert_eq!(reading_time_hints(Skill::Listening, &part, &[1]).len(), 1);
    }

    #[test]
    fn f03_r08_hint_rule_picks_the_transcript_by_source_order() {
        let pause = vec![
            sentence(1_000, 3_000, Some("A")),
            sentence(28_000, 30_000, Some("A")),
        ];
        let one_sentence = vec![sentence(1_000, 3_000, Some("A"))];
        let user_says_pause = content(
            1,
            Some(40_000),
            vec![
                transcript(1, TranscriptSource::Stt, tight()),
                transcript(1, TranscriptSource::User, pause),
            ],
        );
        assert!(reading_time_hints(Skill::Listening, &user_says_pause, &[]).is_empty());
        let user_too_short = content(
            1,
            Some(11_000),
            vec![
                transcript(1, TranscriptSource::User, one_sentence),
                transcript(1, TranscriptSource::Stt, tight()),
            ],
        );
        assert_eq!(
            reading_time_hints(Skill::Listening, &user_too_short, &[]).len(),
            1
        );
    }
}
