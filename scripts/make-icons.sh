#!/bin/sh
# Rebuild assets/icons from assets/logo/serenia-icon.svg. macOS only (uses qlmanage, sips, iconutil).
set -e
cd "$(dirname "$0")/.."
out=assets/icons
tmp=$(mktemp -d)
qlmanage -t -s 1024 -o "$tmp" assets/logo/serenia-icon.svg >/dev/null
cp "$tmp/serenia-icon.svg.png" "$out/icon.png"
for s in 16 32 48 64 128 256 512; do
  sips -z $s $s "$out/icon.png" --out "$out/$s.png" >/dev/null
done
set_dir="$tmp/icon.iconset"; mkdir "$set_dir"
for s in 16 32 128 256 512; do
  sips -z $s $s "$out/icon.png" --out "$set_dir/icon_${s}x${s}.png" >/dev/null
  sips -z $((s*2)) $((s*2)) "$out/icon.png" --out "$set_dir/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$set_dir" -o "$out/icon.icns"
# Windows .ico: a header plus PNG-compressed images.
python3 - "$out" <<'PY'
import struct, sys
d = sys.argv[1]; sizes = [16, 32, 48, 64, 128, 256]
imgs = [open(f"{d}/{s}.png", "rb").read() for s in sizes]
head = struct.pack("<HHH", 0, 1, len(sizes)); off = 6 + 16 * len(sizes); ents = b""
for s, b in zip(sizes, imgs):
    ents += struct.pack("<BBBBHHII", s % 256, s % 256, 0, 0, 1, 32, len(b), off); off += len(b)
open(f"{d}/icon.ico", "wb").write(head + ents + b"".join(imgs))
PY
rm -rf "$tmp"
