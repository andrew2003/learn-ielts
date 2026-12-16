//! What a learner sees of a section's transcript (F03-R02): sentences with marks on the play
//! timeline, the questions each sentence answers and the words the speech engine was unsure of.
//! Pure: no database, no clock.

use std::collections::{BTreeMap, BTreeSet};

use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::hints::SOURCE_ORDER;
use super::playback::{PlaybackPlan, mark_to_play, plan};
use super::tree::{SectionContent, Sentence, Transcript, TranscriptSource};

/// A word with a stored confidence below this is shown as uncertain. Provisional: tune it after
/// the first measurements of the speech engine.
pub const LOW_CONFIDENCE: f32 = 0.60;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WordOut {
    pub text: String,
    pub start_ms: i32,
    pub end_ms: i32,
    pub low_confidence: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SentenceOut {
    pub id: Uuid,
    pub part: i32,
    pub index: i32,
    pub text: String,
    pub speaker: Option<String>,
    pub start_ms: i32,
    pub end_ms: i32,
    /// The stored marks, on the source timeline: cuts and silences do not move them.
    pub source_start_ms: i32,
    pub source_end_ms: i32,
    pub question_numbers: Vec<i32>,
    pub words: Vec<WordOut>,
}

/// A stable id for one sentence of one transcript: the SHA-256 of `sentence:<transcript>:<seq>`,
/// first 16 bytes, written as a version 8 UUID.
pub fn sentence_id(transcript_id: Uuid, seq: i32) -> Uuid {
    let digest = Sha256::digest(format!("sentence:{transcript_id}:{seq}").as_bytes());
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    bytes[6] = (bytes[6] & 0x0f) | 0x80;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    Uuid::from_bytes(bytes)
}

fn to_i32(value: i64) -> Option<i32> {
    i32::try_from(value).ok()
}

/// How marks reach the play timeline of a part.
#[derive(Clone, Copy)]
enum Timeline<'a> {
    /// The audio plan of the part: cuts and silences move or drop marks.
    Plan(&'a PlaybackPlan),
    /// A part that only has an embedded video: the video time is the play time.
    Video,
}

impl Timeline<'_> {
    fn map(self, start: i64, end: i64) -> Option<(i64, i64)> {
        match self {
            Self::Plan(plan) => mark_to_play(&plan.segments, start, end),
            Self::Video => Some((start, end)),
        }
    }
}

/// The words of a sentence that still have a place on the play timeline.
fn words_of(sentence: &Sentence, timeline: Timeline<'_>) -> Vec<WordOut> {
    sentence
        .words
        .iter()
        .filter_map(|word| {
            let (start, end) = timeline.map(i64::from(word.start_ms), i64::from(word.end_ms))?;
            Some(WordOut {
                text: word.text.clone(),
                start_ms: to_i32(start)?,
                end_ms: to_i32(end)?,
                low_confidence: word
                    .confidence
                    .is_some_and(|confidence| confidence < LOW_CONFIDENCE),
            })
        })
        .collect()
}

/// The numbers of the questions whose evidence names the sentence `seq` of `part`.
fn numbers_by_seq(content: &SectionContent) -> BTreeMap<(i32, i32), BTreeSet<i32>> {
    let mut found: BTreeMap<(i32, i32), BTreeSet<i32>> = BTreeMap::new();
    for group in &content.groups {
        for question in &group.questions {
            let Some(evidence) = &question.evidence else {
                continue;
            };
            for seq in &evidence.sentence_seqs {
                found
                    .entry((group.part, *seq))
                    .or_default()
                    .insert(question.number);
            }
        }
    }
    found
}

fn sentences_of(
    transcript: &Transcript,
    transcript_id: Uuid,
    timeline: Timeline<'_>,
    numbers: &BTreeMap<(i32, i32), BTreeSet<i32>>,
) -> Vec<SentenceOut> {
    let mut out = Vec::new();
    for (position, sentence) in transcript.sentences.iter().enumerate() {
        let Ok(seq) = i32::try_from(position + 1) else {
            break;
        };
        let (Some(start), Some(end)) = (sentence.start_ms, sentence.end_ms) else {
            continue;
        };
        let (source_start_ms, source_end_ms) = (start, end);
        let Some((start, end)) = timeline.map(i64::from(start), i64::from(end)) else {
            continue;
        };
        let (Some(start_ms), Some(end_ms)) = (to_i32(start), to_i32(end)) else {
            continue;
        };
        out.push(SentenceOut {
            id: sentence_id(transcript_id, seq),
            part: transcript.part,
            index: i32::try_from(out.len()).unwrap_or(i32::MAX),
            text: sentence.text.clone(),
            speaker: sentence.speaker.clone(),
            start_ms,
            end_ms,
            source_start_ms,
            source_end_ms,
            question_numbers: numbers
                .get(&(transcript.part, seq))
                .map(|set| set.iter().copied().collect())
                .unwrap_or_default(),
            words: words_of(sentence, timeline),
        });
    }
    out
}

/// Whether `part` has an embedded video and no audio file.
pub fn is_embedded(content: &SectionContent, part: i32) -> bool {
    content.embeds.iter().any(|embed| embed.part == part)
        && !content.audio.iter().any(|file| file.part == part)
}

/// The sentences of every part, in part and sentence order. Per part the first source of
/// `SOURCE_ORDER` that has a sentence left after the marks are moved to the play timeline.
/// `transcript_ids` holds the stored id of each transcript.
pub fn build(
    content: &SectionContent,
    transcript_ids: &BTreeMap<(i32, TranscriptSource), Uuid>,
) -> Vec<SentenceOut> {
    let numbers = numbers_by_seq(content);
    let parts: BTreeSet<i32> = content
        .transcripts
        .iter()
        .map(|transcript| transcript.part)
        .collect();
    let mut all = Vec::new();
    for part in parts {
        let playing = plan(&content.audio, &content.audio_edits, part);
        let timeline = if is_embedded(content, part) {
            Timeline::Video
        } else {
            Timeline::Plan(&playing)
        };
        let chosen = SOURCE_ORDER.iter().find_map(|source| {
            let transcript = content
                .transcripts
                .iter()
                .find(|found| found.part == part && found.source == *source)?;
            let id = *transcript_ids.get(&(part, *source))?;
            let sentences = sentences_of(transcript, id, timeline, &numbers);
            (!sentences.is_empty()).then_some(sentences)
        });
        all.extend(chosen.into_iter().flatten());
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::tree::{AudioEdit, AudioFile, EditKind, Evidence, Group, Question, Word};

    fn sentence(text: &str, marks: Option<(i32, i32)>) -> Sentence {
        Sentence {
            text: text.to_owned(),
            speaker: None,
            start_ms: marks.map(|(start, _)| start),
            end_ms: marks.map(|(_, end)| end),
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

    fn content(transcripts: Vec<Transcript>) -> SectionContent {
        SectionContent {
            audio: vec![AudioFile {
                part: 1,
                position: 1,
                file_id: Uuid::nil(),
                duration_ms: Some(100_000),
            }],
            transcripts,
            ..SectionContent::default()
        }
    }

    fn ids(content: &SectionContent) -> BTreeMap<(i32, TranscriptSource), Uuid> {
        content
            .transcripts
            .iter()
            .map(|t| ((t.part, t.source), Uuid::now_v7()))
            .collect()
    }

    #[test]
    fn f03_r02_sentence_ids_are_stable_and_distinct() {
        let transcript_id = Uuid::now_v7();
        assert_eq!(sentence_id(transcript_id, 1), sentence_id(transcript_id, 1));
        assert_ne!(sentence_id(transcript_id, 1), sentence_id(transcript_id, 2));
        assert_ne!(
            sentence_id(transcript_id, 1),
            sentence_id(Uuid::now_v7(), 1)
        );
        let id = sentence_id(transcript_id, 7);
        assert_eq!(id.get_version_num(), 8);
        assert_eq!(id.get_variant(), uuid::Variant::RFC4122);
    }

    #[test]
    fn f03_r05_the_first_source_with_a_sentence_wins() {
        let content = content(vec![
            transcript(
                1,
                TranscriptSource::Stt,
                vec![sentence("stt", Some((0, 1000)))],
            ),
            transcript(
                1,
                TranscriptSource::Book,
                vec![sentence("book", Some((0, 1000)))],
            ),
            transcript(
                1,
                TranscriptSource::User,
                vec![sentence("user", Some((0, 1000)))],
            ),
        ]);
        let ids = ids(&content);
        let out = build(&content, &ids);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].text, "user");

        let mut no_marks_user = content.clone();
        for t in &mut no_marks_user.transcripts {
            if t.source == TranscriptSource::User {
                t.sentences = vec![sentence("user", None)];
            }
        }
        let out = build(&no_marks_user, &ids);
        assert_eq!(out[0].text, "book");
    }

    #[test]
    fn f03_r02_marks_move_to_the_play_timeline_and_cut_sentences_go() {
        let mut content = content(vec![transcript(
            1,
            TranscriptSource::Book,
            vec![
                sentence("gone", Some((1_000, 3_000))),
                sentence("none", None),
                sentence("kept", Some((10_000, 14_000))),
            ],
        )]);
        content.audio_edits = vec![AudioEdit {
            part: 1,
            seq: 1,
            kind: EditKind::Cut,
            start_ms: Some(5_000),
            end_ms: Some(100_000),
            at_ms: None,
            duration_ms: None,
            undone: false,
        }];
        let ids = ids(&content);
        let out = build(&content, &ids);
        // The cut keeps [5 s, 100 s): the first sentence is cut away entirely.
        assert_eq!(out.len(), 1);
        assert_eq!(
            (out[0].text.as_str(), out[0].start_ms, out[0].end_ms),
            ("kept", 5_000, 9_000)
        );
        assert_eq!(
            (out[0].source_start_ms, out[0].source_end_ms),
            (10_000, 14_000)
        );
        assert_eq!(out[0].index, 0);
    }

    #[test]
    fn f03_r05_question_numbers_and_low_confidence() {
        let mut content = content(vec![transcript(
            1,
            TranscriptSource::Book,
            vec![
                sentence("one", Some((0, 1_000))),
                Sentence {
                    words: vec![
                        Word {
                            text: "a".to_owned(),
                            start_ms: 1_000,
                            end_ms: 1_500,
                            confidence: Some(0.59),
                        },
                        Word {
                            text: "b".to_owned(),
                            start_ms: 1_500,
                            end_ms: 2_000,
                            confidence: Some(0.60),
                        },
                        Word {
                            text: "c".to_owned(),
                            start_ms: 2_000,
                            end_ms: 2_500,
                            confidence: None,
                        },
                    ],
                    ..sentence("two", Some((1_000, 3_000)))
                },
            ],
        )]);
        let question = |number: i32, seqs: Vec<i32>| Question {
            lineage_id: Uuid::nil(),
            number,
            part: 1,
            question_type: "form_completion".to_owned(),
            prompt: String::new(),
            body: serde_json::json!({}),
            word_limit: None,
            flags: Vec::new(),
            answers: Vec::new(),
            evidence: Some(Evidence {
                text: "x".to_owned(),
                start_ms: None,
                end_ms: None,
                align_score: None,
                page_number: None,
                bbox: None,
                sentence_seqs: seqs,
            }),
        };
        content.groups = vec![Group {
            part: 1,
            position: 1,
            kind: "form_completion".to_owned(),
            instruction: String::new(),
            shared_text: None,
            options: None,
            first_question: 1,
            last_question: 3,
            questions: vec![
                question(3, vec![2]),
                question(1, vec![2]),
                question(2, vec![1]),
            ],
        }];
        let ids = ids(&content);
        let out = build(&content, &ids);
        assert_eq!(out[0].question_numbers, [2]);
        assert_eq!(out[1].question_numbers, [1, 3]);
        let flags: Vec<bool> = out[1].words.iter().map(|w| w.low_confidence).collect();
        assert_eq!(flags, [true, false, false]);
    }
}
