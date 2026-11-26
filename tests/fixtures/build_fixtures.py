#!/usr/bin/env python3
"""Check and build the AI-written sample Listening test."""

import argparse
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

from fixture_tools import build, model  # noqa: E402

DEFAULT_FIXTURE = HERE / "ielts-ai-test-1"


def parse_args(argv):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="validate the sources only")
    parser.add_argument("--fixture", type=Path, default=DEFAULT_FIXTURE, help="source folder")
    parser.add_argument("--out", type=Path, default=None, help="output folder")
    return parser.parse_args(argv)


def main(argv=None):
    args = parse_args(sys.argv[1:] if argv is None else argv)
    errors = model.validate(args.fixture)
    if errors:
        for error in errors:
            print(f"ERROR: {error}", file=sys.stderr)
        return 1
    if args.check:
        print(model.OK_LINE)
        return 0
    try:
        result = build.build_all(args.fixture, args.out)
    except (build.BuildError, OSError) as problem:
        print(f"ERROR: {problem}", file=sys.stderr)
        return 1
    for name, size in result.files:
        print(f"{name:<24} {size:>10} bytes")
    print(f"audio: {result.audio_seconds:.1f} s, pdf: {result.pdf_seconds:.1f} s, folder: {result.out_dir}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
