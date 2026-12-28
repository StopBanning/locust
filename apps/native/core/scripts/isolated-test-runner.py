#!/usr/bin/env python3
"""Core's Cargo runner delegates to the single shared workspace script."""
from pathlib import Path
from runpy import run_path

run_path(str(Path(__file__).resolve().parents[2] / 'scripts' / 'isolated-test-runner.py'), run_name='__main__')
