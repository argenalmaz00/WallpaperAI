#!/usr/bin/env python3
"""Convert giant tokenizer byte-array headers into binary asset files.

The upstream stable-diffusion.cpp repository embeds ~139 MB of tokenizer JSON
as C++ byte-array headers (`src/tokenizers/vocab/*.hpp`).  MSVC runs out of
compiler heap (fatal error C1060) compiling such translation units on machines
with a few GB of RAM.  This script extracts the arrays to raw `.bin` files that
the patched `vocab.cpp` loads at runtime from `<dir of stable-diffusion.dll>
/vocab_data/<array-name>.bin`.

Usage: gen_vocab_data.py <stable-diffusion.cpp dir> <output dir>
"""
import os
import re
import sys

ARRAYS = [
    ("clip_merges.hpp", "clip_merges_utf8_c_str"),
    ("gemma_merges.hpp", "gemma_merges_utf8_c_str"),
    ("gemma_vocab.hpp", "gemma_vocab_json_utf8_c_str"),
    ("mistral_merges.hpp", "mistral_merges_utf8_c_str"),
    ("mistral_vocab.hpp", "mistral_vocab_json_utf8_c_str"),
    ("qwen_merges.hpp", "qwen2_merges_utf8_c_str"),
    ("t5.hpp", "t5_tokenizer_json_str"),
    ("umt5.hpp", "umt5_tokenizer_json_str"),
]

HEX = re.compile(r"0x([0-9a-fA-F]{1,2})")


def extract(hpp_path: str, out_path: str) -> int:
    with open(hpp_path, "r", encoding="ascii", errors="ignore") as f:
        text = f.read()
    start = text.find("{")
    end = text.rfind("}")
    if start < 0 or end < 0 or end <= start:
        raise SystemExit(f"cannot find array body in {hpp_path}")
    body = text[start + 1:end]
    data = bytes(int(m, 16) for m in HEX.findall(body))
    os.makedirs(os.path.dirname(out_path), exist_ok=True)
    tmp = out_path + ".tmp"
    with open(tmp, "wb") as f:
        f.write(data)
    os.replace(tmp, out_path)
    return len(data)


def main() -> int:
    if len(sys.argv) != 3:
        print(__doc__)
        return 2
    root, out = sys.argv[1], sys.argv[2]
    vocab = os.path.join(root, "src", "tokenizers", "vocab")
    for hpp, name in ARRAYS:
        size = extract(os.path.join(vocab, hpp), os.path.join(out, name + ".bin"))
        print(f"{name}: {size} bytes")
    return 0


if __name__ == "__main__":
    sys.exit(main())
