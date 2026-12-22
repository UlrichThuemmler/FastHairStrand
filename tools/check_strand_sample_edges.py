"""Checks that no hair of a strand sample reaches the side edges of its card.

    python tools/check_strand_sample_edges.py [name ...]

Reads the previews `target/strand_samples/<name>_shaded.png` that
`tools/build_strand_samples.py` writes (1024 px, quality Render; one per material ID) and the
card frames of the projects in samples/strands. For every card it looks at 400 places, 2.5 pixels inside its two
long sides (the first 3 % at the root left out: a strand may be as wide as its card there), and
counts those the hair covers by more than 16 %. Hair that lies there would be cut off by the
edge of the card in the texture. The lower end of a card is not looked at: full-length hair
ends there by design. Exit code 1 if any place is covered. Needs Pillow.
"""
import json
import math
import os
import sys

from PIL import Image

REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__))).replace("\\", "/")
PLACES = 200
INSET_PX = 2.5
ALPHA = 40


def edge_hits(image_path, cards):
    """[(card name, covered places)] for the cards of one material ID."""
    image = Image.open(image_path).convert("RGBA")
    width, height = image.size
    alpha = image.getchannel("A").load()
    ratio = width / height
    doc = (ratio, 1.0) if ratio >= 1 else (1.0, 1 / ratio)
    result = []
    for card in cards:
        angle = math.radians(card.get("rot", 0))
        ca, sa = math.cos(angle), math.sin(angle)
        inset = INSET_PX / (width / doc[0])
        hits = 0
        for side in (-1, 1):
            for k in range(PLACES):
                t = (k + 0.5) / PLACES
                if t < 0.03:
                    continue
                x, y = side * (card["w"] / 2 - inset), (t - 0.5) * card["h"]
                px = int((card["cx"] + x * ca - y * sa) / doc[0] * width)
                py = int((card["cy"] + x * sa + y * ca) / doc[1] * height)
                if 0 <= px < width and 0 <= py < height and alpha[px, py] > ALPHA:
                    hits += 1
        result.append((card["name"], hits))
    return result


if __name__ == "__main__":
    folder = f"{REPO}/samples/strands"
    names = sys.argv[1:] or sorted(f[:-len(".fhs.json")] for f in os.listdir(folder) if f.endswith(".fhs.json"))
    total = 0
    for name in names:
        with open(f"{folder}/{name}.fhs.json", encoding="utf-8") as f:
            materials = json.load(f)["materials"]
        hits = []
        # The preview of the first material ID has no ID in its name, the others have.
        for index, material in enumerate(materials):
            tag = "" if index == 0 else f"_{material['name']}"
            preview = f"{REPO}/target/strand_samples/{name}{tag}_shaded.png"
            if not os.path.isfile(preview):
                sys.exit(f"{preview} is missing: run python tools/build_strand_samples.py first")
            hits += [(card, n) for card, n in edge_hits(preview, material["cards"]) if n]
        total += sum(n for _, n in hits)
        print(name, "ok" if not hits else hits)
    print("places covered:", total)
    sys.exit(1 if total else 0)
