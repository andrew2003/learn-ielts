"""Speech to words for the ai-media service.

Usage: whisper_words.py --audio FILE --model NAME --models-dir DIR --language CODE
Prints one JSON object on stdout:
  {"language": "en", "duration_s": 421.3,
   "words": [{"text": "Hello", "start_s": 0.52, "end_s": 0.81, "probability": 0.93}]}
Nothing else is written to stdout. The model must already be in DIR (no download).
"""

import argparse
import json
import sys


def segments_to_words(segments):
    """faster-whisper segments (objects with .words of .word/.start/.end/.probability) to words."""
    words = []
    for segment in segments:
        for word in getattr(segment, "words", None) or []:
            text = word.word.strip()
            if not text:
                continue
            start = max(0.0, float(word.start))
            end = max(start, float(word.end))
            probability = min(1.0, max(0.0, float(getattr(word, "probability", 0.0))))
            words.append(
                {
                    "text": text,
                    "start_s": round(start, 3),
                    "end_s": round(end, 3),
                    "probability": round(probability, 4),
                }
            )
    words.sort(key=lambda item: (item["start_s"], item["end_s"]))
    return words


def transcribe(audio, model_name, models_dir, language):
    from faster_whisper import WhisperModel

    model = WhisperModel(model_name, device="cpu", compute_type="int8", download_root=models_dir)
    segments, info = model.transcribe(
        audio,
        language=language,
        beam_size=5,
        condition_on_previous_text=False,
        word_timestamps=True,
    )
    words = segments_to_words(list(segments))
    return {"language": language, "duration_s": round(float(info.duration), 3), "words": words}


def main(argv):
    parser = argparse.ArgumentParser()
    parser.add_argument("--audio", required=True)
    parser.add_argument("--model", required=True)
    parser.add_argument("--models-dir", required=True)
    parser.add_argument("--language", default="en")
    args = parser.parse_args(argv)
    result = transcribe(args.audio, args.model, args.models_dir, args.language)
    json.dump(result, sys.stdout)
    sys.stdout.write("\n")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
