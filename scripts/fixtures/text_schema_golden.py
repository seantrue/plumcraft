"""Rewrite python/tests/golden/text_schema.json from the Python text engine, as
test_the_text_engine_catalogue_is_unchanged compares it (the salt cut to its fixed prefix).

    (cd python && uv run python ../scripts/fixtures/text_schema_golden.py)
"""

import json
import pathlib

from plumcraft_text import TextEngine

path = pathlib.Path(__file__).resolve().parents[2] / "python/tests/golden/text_schema.json"
golden = json.loads(path.read_text("utf-8"))
e = TextEngine()
got = {**e.schema(), "engine": {**e.info, "salt": golden["engine"]["salt"]}}
path.write_text(json.dumps(got, indent=1, ensure_ascii=False) + "\n", "utf-8")
print("wrote", path)
