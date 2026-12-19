import io, sys

p = r"D:\opencode\WallpaperAI\crates\wallpaper-gui\ui\appwindow.slint"
with io.open(p, "r", encoding="utf-8") as f:
    t = f.read()
orig = t
pairs = {
    "\u0432\u0402\u00a6": "\u2026",   # mojibake ellipsis
    "\u0432\u0402\u201d": "\u2014",   # mojibake em dash
    "\u0413\u2014": "\u00d7",         # mojibake multiplication sign
    "\u0432\u0402\u201c": "\u2013",   # mojibake en dash
}
for k, v in pairs.items():
    t = t.replace(k, v)
with io.open(p, "w", encoding="utf-8", newline="\n") as f:
    f.write(t)
non_ascii = sorted(set(ch for ch in t if ord(ch) > 127))
print("changed", orig != t, "non-ascii:", [hex(ord(c)) for c in non_ascii])
