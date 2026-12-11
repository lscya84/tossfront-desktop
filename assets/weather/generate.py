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
    <g fill="#46557e"><circle cx="-12" cy="0" r="2.4"/><circle cx="18" cy="0" r="2.4"/></g>
    <path d="M0 4q4 6 8 0" fill="none" stroke="#46557e" stroke-width="2" stroke-linecap="round"/>
    <g fill="#ffd7df"><ellipse cx="-20" cy="6" rx="5" ry="3"/><ellipse cx="26" cy="6" rx="5" ry="3"/></g></g>'''


def frame(kind, n):
    t = n / 24
    dy = 4 * math.sin(math.tau * t)
    top, bottom = PALETTES[kind]
    parts = [f'<svg xmlns="http://www.w3.org/2000/svg" width="320" height="160"><defs><linearGradient id="sky" x2="0" y2="1"><stop stop-color="{top}"/><stop offset="1" stop-color="{bottom}"/></linearGradient></defs><rect width="320" height="160" fill="url(#sky)"/>']
    if kind == "sunny":
        parts.append(f'<g transform="translate(236 {64+dy})">')
        for i in range(8):
            angle = i * 45 + 7 * math.sin(math.tau*t)
            parts.append(f'<path d="M0 -44v-9" stroke="#fff4b2" stroke-width="6" stroke-linecap="round" transform="rotate({angle})"/>')
        parts.append('<circle r="34" fill="#ffe58a"/><g fill="#72572c"><circle cx="-10" cy="-2" r="2.8"/><circle cx="10" cy="-2" r="2.8"/></g><path d="M-4 7q4 6 8 0" fill="none" stroke="#72572c" stroke-width="2"/><g fill="#ffb994"><circle cx="-17" cy="6" r="4"/><circle cx="17" cy="6" r="4"/></g></g>')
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
