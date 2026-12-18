#!/usr/bin/env python3
"""Builds text_killer.ico (Windows) and text_killer-256.png from text_killer.svg.

The SVG is the source (Entropy_OS style guide, OS10). It is rendered with
Playwright's Chromium, then the PNGs are packed into an .ico. Run it after
changing the SVG and commit the results:

    python3 packaging/icons/build_icons.py
"""

import struct
import subprocess
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
SIZES = [16, 24, 32, 48, 64, 128, 256]

RENDER_JS = r"""
const { chromium } = require('playwright');
const fs = require('fs');
const [svgPath, outDir, ...sizes] = process.argv.slice(2);
const svg = fs.readFileSync(svgPath, 'utf8');
(async () => {
  const b = await chromium.launch();
  for (const s of sizes.map(Number)) {
    const p = await b.newPage({ viewport: { width: s, height: s }, deviceScaleFactor: 1 });
    const sized = svg.replace(/width="256" height="256"/, `width="${s}" height="${s}"`);
    await p.setContent(`<style>html,body{margin:0;background:transparent}svg{display:block}</style>${sized}`);
    await p.screenshot({ path: `${outDir}/${s}.png`, omitBackground: true, clip: { x: 0, y: 0, width: s, height: s } });
    await p.close();
  }
  await b.close();
})();
"""


def ico(pngs: list[tuple[int, bytes]]) -> bytes:
    """An .ico holding PNG images (supported since Windows Vista)."""
    header = struct.pack("<HHH", 0, 1, len(pngs))
    entries, data = b"", b""
    offset = 6 + 16 * len(pngs)
    for size, png in pngs:
        dim = 0 if size >= 256 else size  # 0 means 256
        entries += struct.pack("<BBBBHHII", dim, dim, 0, 0, 1, 32, len(png), offset + len(data))
        data += png
    return header + entries + data


def main():
    with tempfile.TemporaryDirectory() as tmp:
        js = Path(tmp) / "render.js"
        js.write_text(RENDER_JS)
        subprocess.run(["node", js, HERE / "text_killer.svg", tmp, *map(str, SIZES)], check=True)
        pngs = [(s, (Path(tmp) / f"{s}.png").read_bytes()) for s in SIZES]
    (HERE / "text_killer.ico").write_bytes(ico(pngs))
    (HERE / "text_killer-256.png").write_bytes(pngs[-1][1])
    print("wrote text_killer.ico and text_killer-256.png")


if __name__ == "__main__":
    main()
