"""Draws Lalia's app, tray and browser-extension icons from the logo (logo-lalia.svg).

Run from the repo root: python src-tauri/icons/src/make-icons.py

- logo-lalia-quadrado.svg / logo-lalia-1024.png: the logo centred, with margin, in a square.
- src-tauri/icons/*: every app icon, made by `bun run tauri icon` from the 1024 px PNG.
- src-tauri/resources/<tray>.png: the tray icons (same file names tray.rs maps). At tray size
  the faded bars and the thin strokes vanish, so the tray uses solid bars and a bolder λ
  (src/components/icons/TrayIcon.tsx draws the same thing for onboarding).
- extensao/icons/icon-{16,32,48,128}.png and icon.svg: the tray glyph in the brand colour.
"""

import os
import shutil
import subprocess
import tempfile

SRC = "src-tauri/icons/src"
# Logo geometry, in the 120 x 90 grid of logo-lalia.svg: the λ and four voice bars (x, y, h, opacity).
LAMBDA = "M18 72 L38 22 L60 72 M38 22 L28 22"
BARS = [(70, 40, 22, 1), (81, 30, 42, 0.75), (92, 38, 26, 0.55), (103, 44, 14, 0.35)]
BRAND = "#D85A30"
SQUARE = "2.75 -12 118 118"  # logo bbox (14.5..109 x 18.5..75.5) centred, 80% wide
TRAY = "13.75 -1 96 96"  # tighter square for the small icons


def svg(view, body, size=None):
    wh = f' width="{size}" height="{size}"' if size else ""
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="{view}"{wh}>{body}</svg>\n'


def lam(color, stroke):
    return (
        f'<path d="{LAMBDA}" fill="none" stroke="{color}" stroke-width="{stroke}" '
        'stroke-linecap="round" stroke-linejoin="round"/>'
    )


def bars(color, width=6, solid=False):
    out = ""
    for x, y, h, o in BARS:
        alpha = "" if solid or o == 1 else f' opacity="{o}"'
        out += (
            f'<rect x="{x + 3 - width / 2:g}" y="{y}" width="{width}" height="{h}" '
            f'rx="{width / 2:g}" fill="{color}"{alpha}/>'
        )
    return out


TAIL = {
    "idle": lambda c: bars(c, 8, solid=True),
    "recording": lambda c: f'<circle cx="89" cy="51" r="15" fill="{c}"/>',
    "transcribing": lambda c: (
        f'<path d="M76 62h.01M89 62h.01M102 62h.01" stroke="{c}" stroke-width="9" '
        'stroke-linecap="round"/>'
    ),
}
BADGE = '<circle cx="98" cy="12" r="10" fill="{c}"/>'

# Linux has one colored set; Windows and macOS follow the bar's theme.
SETS = [
    (BRAND, "#F2B84B", "{0}", {"idle": "lalia", "warning": "lalia_warning"}),
    ("#FBF7F0", "#F2B84B", "tray_{0}", {"warning": "tray_idle_warning"}),
    ("#2A211A", "#B8502F", "tray_{0}_dark", {"warning": "tray_idle_warning_dark"}),
]


def tauri(source, out, *args):
    command = ["bun", "run", "tauri", "icon", source, "-o", out, *args]
    subprocess.run(command, check=True, shell=os.name == "nt")


def write(path, text):
    with open(path, "w", encoding="utf-8", newline="\n") as f:
        f.write(text)


with tempfile.TemporaryDirectory() as tmp:
    # The square logo and its 1024 px PNG, then every app icon from that PNG.
    square = f"{SRC}/logo-lalia-quadrado.svg"
    write(square, svg(SQUARE, lam(BRAND, 7) + bars(BRAND), size=1024))
    tauri(square, os.path.join(tmp, "q"), "-p", "1024")
    png = f"{SRC}/logo-lalia-1024.png"
    shutil.copy(os.path.join(tmp, "q", "1024x1024.png"), png)
    tauri(png, os.path.join(tmp, "app"))
    for entry in os.scandir("src-tauri/icons"):
        if entry.is_file():
            shutil.copy(os.path.join(tmp, "app", entry.name), entry.path)

    # Tray icons: every state of every set.
    for color, badge, pattern, names in SETS:
        for state in [*TAIL, "warning"]:
            name = names.get(state, pattern.format(state))
            body = lam(color, 9) + TAIL.get(state, TAIL["idle"])(color)
            if state == "warning":
                body += BADGE.format(c=badge)
            source = os.path.join(tmp, f"{name}.svg")
            write(source, svg(TRAY, body))
            out = os.path.join(tmp, name)
            tauri(source, out, "-p", "64")
            shutil.copy(os.path.join(out, "64x64.png"), f"src-tauri/resources/{name}.png")

    # Browser extension: the tray glyph in the brand colour.
    ext = "extensao/icons/icon.svg"
    write(ext, svg(TRAY, lam(BRAND, 9) + TAIL["idle"](BRAND)))
    for size in (16, 32, 48, 128):
        out = os.path.join(tmp, f"ext{size}")
        tauri(ext, out, "-p", str(size))
        shutil.copy(os.path.join(out, f"{size}x{size}.png"), f"extensao/icons/icon-{size}.png")
