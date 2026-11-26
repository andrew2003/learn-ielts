"""Loads infra/local/slot.py by path so the short commands reuse it instead of copying it."""

from __future__ import annotations

import importlib.util
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SLOT_FILE = ROOT / "infra" / "local" / "slot.py"
MODULE_NAME = "learn_ielts_slot"


def load_slot():
    existing = sys.modules.get(MODULE_NAME)
    if existing is not None:
        return existing
    spec = importlib.util.spec_from_file_location(MODULE_NAME, SLOT_FILE)
    if spec is None or spec.loader is None:
        raise ImportError(f"cannot load {SLOT_FILE}")
    module = importlib.util.module_from_spec(spec)
    sys.modules[MODULE_NAME] = module
    spec.loader.exec_module(module)
    return module


slot = load_slot()
