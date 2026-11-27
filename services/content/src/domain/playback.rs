//! How a part is played (F01-R06): the files of the part laid end to end, the newest cut that
//! is not undone, and the silences that are not undone. Marks never move: they stay on the
//! source timeline and the segments convert them to the time the learner hears.

use serde::Serialize;

use super::tree::{AudioEdit, AudioFile, EditKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SegmentKind {
    Audio,
    Silence,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Segment {
    pub kind: SegmentKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_start_ms: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_end_ms: Option<i64>,
    pub play_start_ms: i64,
    pub duration_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PlaybackPlan {
    pub source_duration_ms: i64,
    pub play_duration_ms: i64,
    pub segments: Vec<Segment>,
}

impl PlaybackPlan {
    fn empty() -> Self {
        Self {
            source_duration_ms: 0,
            play_duration_ms: 0,
            segments: Vec::new(),
        }
    }
}

/// The plan of `part`. A part without audio has the empty plan; a file of unknown length counts
/// as 0 ms.
pub fn plan(audio: &[AudioFile], edits: &[AudioEdit], part: i32) -> PlaybackPlan {
    let source: i64 = audio
        .iter()
        .filter(|file| file.part == part)
        .map(|file| i64::from(file.duration_ms.unwrap_or(0)))
        .sum();
    if !audio.iter().any(|file| file.part == part) {
        return PlaybackPlan::empty();
    }
    let live = |kind: EditKind| {
        edits
            .iter()
            .filter(move |edit| edit.part == part && edit.kind == kind && !edit.undone)
    };
    let (kept_start, kept_end) = live(EditKind::Cut)
        .max_by_key(|edit| edit.seq)
        .and_then(|edit| Some((i64::from(edit.start_ms?), i64::from(edit.end_ms?))))
        .map_or((0, source), |(start, end)| {
            (start, if source > 0 { end.min(source) } else { end })
        });

    let mut silences: Vec<(i64, i32, i64)> = live(EditKind::Silence)
        .filter_map(|edit| {
            Some((
                i64::from(edit.at_ms?),
                edit.seq,
                i64::from(edit.duration_ms?),
            ))
        })
        .filter(|(at, _, duration)| *duration > 0 && (kept_start..=kept_end).contains(at))
        .collect();
    silences.sort_unstable();

    let mut segments = Vec::new();
    let mut cursor = kept_start;
    let mut play = 0;
    let audio_segment = |from: i64, to: i64, play: i64| Segment {
        kind: SegmentKind::Audio,
        source_start_ms: Some(from),
        source_end_ms: Some(to),
        play_start_ms: play,
        duration_ms: to - from,
    };
    for (at, _, duration) in silences {
        if at > cursor {
            segments.push(audio_segment(cursor, at, play));
            play += at - cursor;
            cursor = at;
        }
        segments.push(Segment {
            kind: SegmentKind::Silence,
            source_start_ms: None,
            source_end_ms: None,
            play_start_ms: play,
            duration_ms: duration,
        });
        play += duration;
    }
    if kept_end > cursor {
        segments.push(audio_segment(cursor, kept_end, play));
        play += kept_end - cursor;
    }
    PlaybackPlan {
        source_duration_ms: source,
        play_duration_ms: play,
        segments,
    }
}

/// Which end of a mark is converted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    Start,
    End,
}

/// A time of the source timeline on the play timeline. A start that is cut away or in a gap moves
/// to the start of the next audio segment, an end to the end of the previous one; on the border
/// of a silence the start goes after it and the end before it. `None` when nothing is left to
/// move to.
pub fn to_play_ms(segments: &[Segment], source_ms: i64, edge: Edge) -> Option<i64> {
    let audio = || {
        segments.iter().filter_map(|segment| {
            Some((
                segment.source_start_ms?,
                segment.source_end_ms?,
                segment.play_start_ms,
            ))
        })
    };
    match edge {
        Edge::Start => audio()
            .find(|(_, end, _)| source_ms < *end)
            .map(|(start, _, play)| play + (source_ms - start).max(0)),
        Edge::End => audio()
            .rfind(|(start, _, _)| *start < source_ms)
            .map(|(start, end, play)| play + (source_ms.min(end) - start)),
    }
}

/// Both ends of a mark on the play timeline, or `None` when the whole mark was cut away.
pub fn mark_to_play(segments: &[Segment], start_ms: i64, end_ms: i64) -> Option<(i64, i64)> {
    let start = to_play_ms(segments, start_ms, Edge::Start)?;
    let end = to_play_ms(segments, end_ms, Edge::End)?;
    (end > start).then_some((start, end))
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;

    fn file(part: i32, position: i32, duration_ms: Option<i32>) -> AudioFile {
        AudioFile {
            part,
            position,
            file_id: Uuid::nil(),
            duration_ms,
        }
    }

    fn cut(part: i32, seq: i32, start: i32, end: i32) -> AudioEdit {
        AudioEdit {
            part,
            seq,
            kind: EditKind::Cut,
            start_ms: Some(start),
            end_ms: Some(end),
            at_ms: None,
            duration_ms: None,
            undone: false,
        }
    }

    fn silence(part: i32, seq: i32, at: i32, duration: i32) -> AudioEdit {
        AudioEdit {
            part,
            seq,
            kind: EditKind::Silence,
            start_ms: None,
            end_ms: None,
            at_ms: Some(at),
            duration_ms: Some(duration),
            undone: false,
        }
    }

    fn audio(from: i64, to: i64, play: i64) -> Segment {
        Segment {
            kind: SegmentKind::Audio,
            source_start_ms: Some(from),
            source_end_ms: Some(to),
            play_start_ms: play,
            duration_ms: to - from,
        }
    }

    fn quiet(play: i64, duration: i64) -> Segment {
        Segment {
            kind: SegmentKind::Silence,
            source_start_ms: None,
            source_end_ms: None,
            play_start_ms: play,
            duration_ms: duration,
        }
    }

    #[test]
    fn f01_r06_playback_plan_matches_the_contract_example() {
        let files = [file(1, 1, Some(612_000))];
        let edits = [cut(1, 1, 5_000, 600_000), silence(1, 2, 300_000, 3_000)];
        let plan = plan(&files, &edits, 1);
        assert_eq!(
            plan,
            PlaybackPlan {
                source_duration_ms: 612_000,
                play_duration_ms: 598_000,
                segments: vec![
                    audio(5_000, 300_000, 0),
                    quiet(295_000, 3_000),
                    audio(300_000, 600_000, 298_000),
                ],
            }
        );
    }

    #[test]
    fn f01_r06_a_part_without_edits_is_one_audio_segment_and_files_are_laid_end_to_end() {
        let files = [
            file(1, 2, Some(1_000)),
            file(1, 1, Some(2_000)),
            file(2, 1, Some(9_000)),
        ];
        let plan = plan(&files, &[], 1);
        assert_eq!(plan.source_duration_ms, 3_000);
        assert_eq!(plan.play_duration_ms, 3_000);
        assert_eq!(plan.segments, vec![audio(0, 3_000, 0)]);
    }

    #[test]
    fn f01_r06_a_part_without_audio_has_the_empty_plan() {
        let files = [file(2, 1, Some(9_000))];
        let edits = [silence(1, 1, 0, 500)];
        assert_eq!(plan(&files, &edits, 1), PlaybackPlan::empty());
        assert_eq!(plan(&[], &[], 3), PlaybackPlan::empty());
    }

    #[test]
    fn f01_r06_a_file_of_unknown_length_counts_zero() {
        let files = [file(1, 1, Some(4_000)), file(1, 2, None)];
        assert_eq!(plan(&files, &[], 1).source_duration_ms, 4_000);
        let only_unknown = [file(1, 1, None)];
        let plan = plan(&only_unknown, &[], 1);
        assert_eq!(plan.source_duration_ms, 0);
        assert!(plan.segments.is_empty());
    }

    #[test]
    fn f01_r06_silence_outside_the_kept_range_is_not_played_and_borders_count() {
        let files = [file(1, 1, Some(10_000))];
        let edits = [
            cut(1, 1, 2_000, 8_000),
            silence(1, 2, 1_999, 500),
            silence(1, 3, 8_001, 500),
            silence(1, 4, 2_000, 100),
            silence(1, 5, 8_000, 200),
        ];
        let plan = plan(&files, &edits, 1);
        assert_eq!(
            plan.segments,
            vec![quiet(0, 100), audio(2_000, 8_000, 100), quiet(6_100, 200),]
        );
        assert_eq!(plan.play_duration_ms, 6_300);
    }

    #[test]
    fn f01_r06_the_newest_cut_wins_and_undone_edits_are_ignored() {
        let files = [file(1, 1, Some(10_000))];
        let mut older = cut(1, 1, 1_000, 9_000);
        let newer = cut(1, 2, 3_000, 4_000);
        let mut undone_cut = cut(1, 3, 5_000, 6_000);
        undone_cut.undone = true;
        let mut undone_silence = silence(1, 4, 3_500, 700);
        undone_silence.undone = true;
        let plan_of = |edits: &[AudioEdit]| plan(&files, edits, 1);
        assert_eq!(
            plan_of(&[
                older.clone(),
                newer.clone(),
                undone_cut.clone(),
                undone_silence.clone()
            ])
            .segments,
            vec![audio(3_000, 4_000, 0)]
        );
        older.undone = true;
        let mut newer_undone = newer;
        newer_undone.undone = true;
        assert_eq!(
            plan_of(&[older, newer_undone, undone_cut]).segments,
            vec![audio(0, 10_000, 0)]
        );
    }

    #[test]
    fn f01_r06_silence_at_the_same_position_is_played_in_edit_order_and_empty_audio_is_dropped() {
        let files = [file(1, 1, Some(1_000))];
        let edits = [
            silence(1, 2, 0, 300),
            silence(1, 1, 0, 100),
            silence(1, 3, 1_000, 50),
            silence(1, 4, 400, 0),
        ];
        let plan = plan(&files, &edits, 1);
        assert_eq!(
            plan.segments,
            vec![
                quiet(0, 100),
                quiet(100, 300),
                audio(0, 1_000, 400),
                quiet(1_400, 50)
            ]
        );
        assert_eq!(plan.play_duration_ms, 1_450);
    }

    #[test]
    fn f01_r06_a_cut_past_the_end_is_clamped_to_the_source() {
        let files = [file(1, 1, Some(5_000))];
        let plan = plan(&files, &[cut(1, 1, 1_000, 9_000)], 1);
        assert_eq!(plan.segments, vec![audio(1_000, 5_000, 0)]);
    }

    #[test]
    fn the_plan_serializes_the_way_the_contract_names_it() {
        let files = [file(1, 1, Some(2_000))];
        let value = serde_json::to_value(plan(&files, &[silence(1, 1, 1_000, 500)], 1)).unwrap();
        assert_eq!(
            value,
            serde_json::json!({
                "source_duration_ms": 2000,
                "play_duration_ms": 2500,
                "segments": [
                    {"kind": "audio", "source_start_ms": 0, "source_end_ms": 1000, "play_start_ms": 0, "duration_ms": 1000},
                    {"kind": "silence", "play_start_ms": 1000, "duration_ms": 500},
                    {"kind": "audio", "source_start_ms": 1000, "source_end_ms": 2000, "play_start_ms": 1500, "duration_ms": 1000},
                ]
            })
        );
    }

    fn marks(files: &[AudioFile], edits: &[AudioEdit], from: i64, to: i64) -> Option<(i64, i64)> {
        mark_to_play(&plan(files, edits, 1).segments, from, to)
    }

    #[test]
    fn f02_r10_evidence_to_play_timeline_identity_without_edits() {
        let files = [file(1, 1, Some(100_000))];
        assert_eq!(marks(&files, &[], 10_000, 14_000), Some((10_000, 14_000)));
    }

    #[test]
    fn f02_r10_evidence_to_play_timeline_cut_shifts_and_clamps() {
        let files = [file(1, 1, Some(100_000))];
        let edits = [cut(1, 1, 5_000, 100_000)];
        assert_eq!(marks(&files, &edits, 10_000, 14_000), Some((5_000, 9_000)));
        assert_eq!(marks(&files, &edits, 2_000, 8_000), Some((0, 3_000)));
        assert_eq!(marks(&files, &edits, 1_000, 4_000), None);
    }

    #[test]
    fn f02_r10_evidence_to_play_timeline_cut_tail_clamps_end() {
        let files = [file(1, 1, Some(100_000))];
        let edits = [cut(1, 1, 0, 50_000)];
        assert_eq!(
            marks(&files, &edits, 40_000, 70_000),
            Some((40_000, 50_000))
        );
        assert_eq!(marks(&files, &edits, 60_000, 70_000), None);
    }

    #[test]
    fn f02_r10_evidence_to_play_timeline_silence_shifts_and_grows() {
        let files = [file(1, 1, Some(100_000))];
        let edits = [silence(1, 1, 60_000, 10_000)];
        assert_eq!(
            marks(&files, &edits, 70_000, 72_000),
            Some((80_000, 82_000))
        );
        assert_eq!(
            marks(&files, &edits, 50_000, 52_000),
            Some((50_000, 52_000))
        );
        assert_eq!(
            marks(&files, &edits, 58_000, 62_000),
            Some((58_000, 72_000))
        );
    }

    #[test]
    fn f02_r10_evidence_to_play_timeline_border_of_a_silence() {
        let files = [file(1, 1, Some(100_000))];
        let edits = [silence(1, 1, 60_000, 10_000)];
        assert_eq!(
            marks(&files, &edits, 60_000, 65_000),
            Some((70_000, 75_000))
        );
        assert_eq!(
            marks(&files, &edits, 55_000, 60_000),
            Some((55_000, 60_000))
        );
    }

    #[test]
    fn f02_r10_evidence_to_play_timeline_files_end_to_end() {
        let files = [file(1, 1, Some(30_000)), file(1, 2, Some(30_000))];
        assert_eq!(marks(&files, &[], 31_000, 35_000), Some((31_000, 35_000)));
        let edits = [cut(1, 1, 10_000, 60_000)];
        assert_eq!(
            marks(&files, &edits, 31_000, 35_000),
            Some((21_000, 25_000))
        );
    }

    #[test]
    fn f02_r10_evidence_to_play_timeline_part_without_audio_has_no_times() {
        assert_eq!(mark_to_play(&[], 1_000, 2_000), None);
    }
}
