"""Generate original 2:1 animated weather backgrounds using ImageMagick."""
import math
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).parent
PALETTES = {"sunny": ("#ef9d42", "#ffe6a3"), "cloudy": ("#8793a1", "#e2e6e9"),
            "rain": ("#3667ab", "#b0d7fb"), "snow": ("#9273cb", "#f3ddff")}


def cloud(x, y, scale=1):
    return f'''<g transform="translate({x} {y}) scale({scale})">
    <path d="M-37 13 Q-54 -9 -31 -19 Q-24 -42 -3 -33 Q18 -48 32 -22 Q56 -19 54 4 Q53 19 33 20 H-22 Q-34 20 -37 13Z" fill="#fff"/>
    </g>'''


def frame(kind, n):
    t = n / 24
    dy = 4 * math.sin(math.tau * t)
    top, bottom = PALETTES[kind]
    parts = ['<svg xmlns="http://www.w3.org/2000/svg" width="320" height="160">']
    lo, hi = (bytes.fromhex(color[1:]) for color in (top, bottom))
    for y in range(0, 160, 4):
        color = bytes(round(a + (b - a) * y / 156) for a, b in zip(lo, hi)).hex()
        parts.append(f'<rect y="{y}" x="0" width="320" height="4" stroke="none" fill="#{color}"/>')
    if kind == "sunny":
        parts.append(f'<g transform="translate(236 {64+dy})">')
        for i in range(8):
            angle = i * 45 + 7 * math.sin(math.tau*t)
            parts.append(f'<path d="M0 -44v-9" stroke="#fff4b2" stroke-width="6" stroke-linecap="round" transform="rotate({angle})"/>')
        parts.append('<circle r="34" fill="#ffe58a"/></g>')
        parts.append(cloud(302,122,.65))
    else:
        parts.append(cloud(291,36,.65))
        parts.append(cloud(225,64+dy))
        for i in range(9):
            x = 178 + (i*29 % 125)
            y = 86 + ((i*17 + t*60) % 60)
            if kind == "rain":
                parts.append(f'<path d="M{x} {y}l-4 10" stroke="#e3f5ff" stroke-width="3" stroke-linecap="round"/>')
            if kind == "snow":
                parts.append(f'<circle cx="{x+4*math.sin(math.tau*t+i)}" cy="{y}" r="{2+i%3}" fill="white"/>')
    return "".join(parts)+"</svg>"


for kind in PALETTES:
    with tempfile.TemporaryDirectory() as temp:
        files = []
        for n in range(24):
            source = Path(temp) / f"{n:02}.svg"
            png = source.with_suffix(".png")
            source.write_text(frame(kind,n))
            subprocess.run(["convert",str(source),str(png)],check=True)
            files.append(str(png))
        subprocess.run(["convert","-delay","10","-loop","0",*files,"-layers","Optimize",str(ROOT/f"{kind}.gif")],check=True)
