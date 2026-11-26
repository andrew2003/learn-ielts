"""Synthetic audio for the sample test: a hum per sentence, a beep on evidence sentences."""

import json
import math
import sys
import wave
from array import array
from pathlib import Path

SAMPLE_RATE = 16000
SAMPLES_PER_MS = SAMPLE_RATE // 1000
LEAD_MS = 1000
TAIL_MS = 1000
GAP_MS = 400
MIN_VOICED_MS = 1500
MS_PER_CHAR = 70
HUM_HZ = 180
HUM_HARMONIC = 0.15
HUM_PEAK = 0.25
MODULATION_HZ = 4
BEEP_HZ = 1000
BEEP_MS = 150
BEEP_OFFSET_MS = 100
BEEP_PEAK = 0.5
FULL_SCALE = 32767


def voiced_ms(text):
    return max(MIN_VOICED_MS, MS_PER_CHAR * len(text))


def timeline(sentences):
    """Return ([(start_ms, end_ms)], duration_ms) for a list of sentences with a `text` field."""
    spans = []
    cursor = LEAD_MS
    for sentence in sentences:
        end = cursor + voiced_ms(sentence["text"])
        spans.append((cursor, end))
        cursor = end + GAP_MS
    return spans, cursor + TAIL_MS


def _hum_table():
    # 180 Hz, 540 Hz and 4 Hz all complete whole cycles in one second, so one second repeats.
    raw = []
    for i in range(SAMPLE_RATE):
        t = i / SAMPLE_RATE
        carrier = math.sin(2 * math.pi * HUM_HZ * t)
        carrier += HUM_HARMONIC * math.sin(2 * math.pi * 3 * HUM_HZ * t)
        raw.append(carrier * 0.5 * (1 + math.sin(2 * math.pi * MODULATION_HZ * t)))
    peak = max(abs(v) for v in raw)
    return array("h", [round(v / peak * HUM_PEAK * FULL_SCALE) for v in raw])


def _beep_table():
    count = BEEP_MS * SAMPLES_PER_MS
    return [
        round(BEEP_PEAK * FULL_SCALE * math.sin(2 * math.pi * BEEP_HZ * i / SAMPLE_RATE))
        for i in range(count)
    ]


def _silence(ms):
    return array("h", bytes(2 * ms * SAMPLES_PER_MS))


def render_part(sentences):
    """Return an array('h') with the samples of one part; `underlined` sentences get a beep."""
    hum = _hum_table()
    beep = _beep_table()
    samples = _silence(LEAD_MS)
    for sentence in sentences:
        count = voiced_ms(sentence["text"]) * SAMPLES_PER_MS
        voice = (hum * (count // len(hum) + 1))[:count]
        if sentence["underlined"]:
            offset = BEEP_OFFSET_MS * SAMPLES_PER_MS
            for i, value in enumerate(beep):
                voice[offset + i] += value
        samples.extend(voice)
        samples.extend(_silence(GAP_MS))
    samples.extend(_silence(TAIL_MS))
    return samples


def write_wav(path, samples):
    if sys.byteorder == "big":
        samples = array("h", samples)
        samples.byteswap()
    with wave.open(str(path), "wb") as handle:
        handle.setnchannels(1)
        handle.setsampwidth(2)
        handle.setframerate(SAMPLE_RATE)
        handle.writeframes(samples.tobytes())


def build_audio(test, answers, transcripts, out_dir):
    """Write the WAV files and timing.json; return the timing dictionary."""
    out_dir = Path(out_dir)
    first_evidence = {a["number"]: a["evidence_sentence_ids"][0] for a in answers["answers"]}
    spans_by_id = {}
    parts_timing = []
    audio_by_part = {p["number"]: p["audio_file"] for p in test["parts"]}
    for part in transcripts["parts"]:
        sentences = part["sentences"]
        spans, duration = timeline(sentences)
        for sentence, (start, end) in zip(sentences, spans):
            spans_by_id[sentence["id"]] = (start, end)
        name = audio_by_part[part["number"]]
        write_wav(out_dir / name, render_part(sentences))
        parts_timing.append(
            {
                "part": part["number"],
                "audio_file": name,
                "duration_ms": duration,
                "sentences": [
                    {"id": s["id"], "start_ms": a, "end_ms": b}
                    for s, (a, b) in zip(sentences, spans)
                ],
            }
        )
    questions = []
    for number in sorted(first_evidence):
        start, end = spans_by_id[first_evidence[number]]
        questions.append(
            {
                "number": number,
                "part": (number - 1) // 10 + 1,
                "evidence_start_ms": start,
                "evidence_end_ms": end,
            }
        )
    timing = {"parts": parts_timing, "questions": questions}
    (out_dir / "timing.json").write_text(json.dumps(timing, indent=2) + "\n", encoding="ascii")
    return timing
