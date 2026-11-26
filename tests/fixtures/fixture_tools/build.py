"""Build the audio files, the scan PDF and the two index files of the sample test."""

import json
import time
from pathlib import Path

from fixture_tools import audio, scan
from fixture_tools.model import load_sources, validate

PDF_NAME = "ai-test-1-scan.pdf"
PAGES_NAME = "scan_pages.json"


class BuildError(Exception):
    pass


class BuildResult:
    def __init__(self, out_dir, files, audio_seconds, pdf_seconds, pages):
        self.out_dir = out_dir
        self.files = files
        self.audio_seconds = audio_seconds
        self.pdf_seconds = pdf_seconds
        self.pages = pages


def resolve_out_dir(fixture_dir, out_dir=None):
    fixture_dir = Path(fixture_dir).resolve()
    generated = fixture_dir / "generated"
    target = generated if out_dir is None else Path(out_dir).resolve()
    inside_source = target == fixture_dir or fixture_dir in target.parents
    if inside_source and target != generated and generated not in target.parents:
        raise BuildError(f"refusing to write into the source folder {fixture_dir}")
    return target


def build_all(fixture_dir, out_dir=None):
    fixture_dir = Path(fixture_dir)
    errors = validate(fixture_dir)
    if errors:
        raise BuildError("fixture is not valid: " + "; ".join(errors))
    out = resolve_out_dir(fixture_dir, out_dir)
    out.mkdir(parents=True, exist_ok=True)
    sources, _ = load_sources(fixture_dir)
    test, answers, transcripts = sources["test"], sources["answers"], sources["transcripts"]

    started = time.perf_counter()
    audio.build_audio(test, answers, transcripts, out)
    audio_seconds = time.perf_counter() - started

    started = time.perf_counter()
    pages = scan.layout_pages(test, answers, transcripts)
    for page in pages:
        scan.render(page)
    scan.write_pdf(pages, out / PDF_NAME)
    (out / PAGES_NAME).write_text(json.dumps(scan.pages_json(pages), indent=2) + "\n", encoding="ascii")
    pdf_seconds = time.perf_counter() - started

    names = [p["audio_file"] for p in test["parts"]] + ["timing.json", PDF_NAME, PAGES_NAME]
    files = [(name, (out / name).stat().st_size) for name in names]
    return BuildResult(out, files, audio_seconds, pdf_seconds, pages)
