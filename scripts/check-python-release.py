#!/usr/bin/env python3
"""Verify an installed distribution and execute the documented quick start."""
import os
from pathlib import Path
import re
import sys
import tempfile
from importlib.metadata import version

import pixelsrc

expected = sys.argv[1]
assert version("pixelsrc") == expected, (version("pixelsrc"), expected)
assert pixelsrc.__version__ == expected, (pixelsrc.__version__, expected)
readme = Path(__file__).resolve().parents[1] / "python" / "README.md"
example = re.search(r"```python\n(.*?)```", readme.read_text(), re.DOTALL)
assert example, "README quick start missing"
with tempfile.TemporaryDirectory() as directory:
    os.chdir(directory)
    namespace = {}
    exec(compile(example.group(1), "README quick start", "exec"), namespace)
    assert Path("dot.png").read_bytes().startswith(b"\x89PNG\r\n\x1a\n")
    result = namespace["result"]
    assert (result.width, result.height, len(result.pixels)) == (3, 3, 36)
print(f"Installed pixelsrc {expected}: README render passed")
