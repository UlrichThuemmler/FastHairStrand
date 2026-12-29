"""Builds the strand samples in samples/strands/ through the MCP server of the program.

Every project is made with the same tools an MCP client has (project_new, card_add, spline_add,
strand_add, modifier_add, material_set, command bake_set, mesh_import, mesh_shading_set, hair_set,
project_save, render_preview); nothing is written into the project files by hand.

    python tools/build_strand_samples.py [--exe target/release/fasthairstrand.exe]
                                         [--generator <make_strand_mesh.exe>] [name ...]

Projects, their meshes (`<name>.glb`: a head with hair cards whose UVs lie on the cards of the
project, written by `cargo run -p fhs-render --example make_strand_mesh`, which this script
builds and calls) and their thumbnails (`<name>.thumb.png`, needs Pillow) go to
samples/strands/, larger previews to target/strand_samples/. Without names it also writes the
thumbnails of the two samples in samples/ and samples/strands/overview.jpg, the thumbnails of
all samples on one sheet.
"""
import json
import os
import subprocess
import sys

REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__))).replace("\\", "/")


class Mcp:
    def __init__(self, exe, cwd):
        self.p = subprocess.Popen(
            [exe, "--mcp"], cwd=cwd, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL, text=True, encoding="utf-8", bufsize=1,
        )
        self.n = 0
        self.rpc("initialize", {"protocolVersion": "2024-11-05", "capabilities": {},
                                "clientInfo": {"name": "sample-builder", "version": "1"}})

    def rpc(self, method, params=None):
        self.n += 1
        msg = {"jsonrpc": "2.0", "id": self.n, "method": method}
        if params is not None:
            msg["params"] = params
        self.p.stdin.write(json.dumps(msg) + "\n")
        self.p.stdin.flush()
        line = self.p.stdout.readline()
        if not line:
            raise RuntimeError("server closed")
        return json.loads(line)

    def call(self, tool_, **args):
        r = self.rpc("tools/call", {"name": tool_, "arguments": args})
        if "error" in r:
            raise RuntimeError(f"{tool_}: {r['error']}")
        res = r["result"]
        text = "".join(c.get("text", "") for c in res.get("content", []))
        if res.get("isError"):
            raise RuntimeError(f"{tool_}({args}): {text}")
        try:
            return json.loads(text)
        except Exception:
            return text

    def close(self):
        try:
            self.p.stdin.close()
            self.p.wait(timeout=20)
        except Exception:
            self.p.kill()  # only the process this client started


def S(name, mods=(), **props):
    return {"name": name, "props": props, "mods": list(mods)}


def M(kind, **props):
    """A modifier. A clump has its centres evenly across the strand, as a new one in the
    program has; `centerRand=1` puts them at random places, where a hairstyle wants that."""
    return (kind, props)


def edges(mid=0.0):
    """Mask: the modifier acts on the hairs at both edges of the strand, less in the middle."""
    return dict(curveLeft=1, curveRight=1, curvePts=[{"t": 0.5, "v": mid}])


def keep_in(soft=0.5, margin=0.0, **more):
    """Contain, mode Bend, at the end of a stack: the hairs turn back before they leave the strand.
    With a margin they also keep away from its two edges by that share of half its width.
    `more`: `depth` (how far a hair stays off the border where it comes closest, 0 = it touches,
    default 0.15) and `rootMargin=0` (the roots stay where they are and the hairs run into the
    margin from there)."""
    return M("contain", mode=1, soft=soft, margin=margin, **more)


def gather(share):
    """A clump that draws every hair towards the middle by the same share from root to tip (its
    strength curve is flat: Curve root 1). For a strand that is as wide as its card only so
    that the card is the frame Contain keeps the hairs in, while the hairs themselves start in
    a narrower band (the strays around a single coil)."""
    return M("clump", count=1, strength=share, bias=1, rand=0, strengthRoot=1)


def trim(rand=0.3):
    """Contain, mode Cut, at the end of a stack: a hair ends where it leaves the strand."""
    return M("contain", mode=0, rand=rand)


def col4(prefix, strands_per_card, w=0.25, h=1.0, names=("Dense", "Medium", "Thin", "Wisps")):
    """Four vertical cards side by side in a square document."""
    cards = []
    for i, strands in enumerate(strands_per_card):
        cards.append({"name": f"Card_{prefix}_{names[i]}",
                      "frame": {"cx": w * (i + 0.5), "cy": h / 2, "w": w, "h": h, "rot": 0},
                      "strands": strands})
    return cards


def rows(prefix, strands_per_card, ratio=2, names=("Dense", "Medium", "Thin", "Wisps")):
    """Horizontal cards (root on the left) stacked in a wide document."""
    n = len(strands_per_card)
    cards = []
    for i, strands in enumerate(strands_per_card):
        cards.append({"name": f"Card_{prefix}_{names[i]}",
                      "frame": {"cx": ratio / 2, "cy": (i + 0.5) / n, "w": 1 / n, "h": ratio, "rot": -90},
                      "strands": strands})
    return cards


# ---------------------------------------------------------------- 1 straight, sleek, dark
BLK = dict(colRoot="#0c0908", colTip="#3b2a1f", gradPos=0.55, gradLen=1.0, valVar=0.22, hueVar=0.02, spec=0.85)
BLK_HI = dict(colRoot="#2a1c14", colTip="#8a6846", gradPos=0.5, gradLen=0.9, valVar=0.3, hueVar=0.03, spec=0.9)

def sleek_cards(prefix, base, shine, margin=0.0):
    """Four cards of smooth straight hair, from dense to single ends, in two colours. `margin`
    is the margin of the Contain that holds the flyaways of the last card."""
    return col4(prefix, [
    [S("Base", [M("clump", count=14, strength=0.3, bias=1.6, rand=0.4), M("frizz", amp=0.004, freq=6)],
       count=340, seed=3, spread=0.96, thickRoot=2.0, thickTip=0.5, tipStart=96, **base),
     S("Shine", [M("clump", count=8, strength=0.4, bias=1.4, rand=0.5)],
       count=46, seed=21, spread=0.9, thickRoot=1.4, thickTip=0.4, tipStart=94, **shine)],
    [S("Base", [M("clump", count=8, strength=0.5, bias=1.3, rand=0.4, centerRand=0.4), M("cut", amount=0.12, rand=0.9)],
       count=190, seed=5, spread=0.9, thickRoot=2.0, thickTip=0.5, tipStart=92, **base),
     S("Shine", [M("cut", amount=0.2, rand=0.9)],
       count=24, seed=17, spread=0.85, thickRoot=1.3, thickTip=0.4, tipStart=90, **shine)],
    [S("Base", [M("clump", count=5, strength=0.65, bias=1.2, rand=0.5), M("taper", start=0.65, power=1.4),
                M("cut", amount=0.3, rand=0.8)],
       count=95, seed=8, spread=0.72, thickRoot=1.9, thickTip=0.45, tipStart=88, **base)],
    # The flyaways used to run over the edge of the card and were cut off there.
    [S("Ends", [M("cut", amount=0.55, rand=0.9), M("flyaway", percent=0.35, amp=0.25),
                M("frizz", amp=0.012, freq=5, tipBias=3), keep_in(margin=margin)],
       count=38, seed=11, spread=0.7, thickRoot=1.4, thickTip=0.35, tipStart=75, **base)],
])


# Margin of Contain: the flyaways of the card "Wisps" turn back a fifth of half the strand
# width before its edge.
straight = dict(ratio=1, orient="h", cards=sleek_cards("Sleek", BLK, BLK_HI, margin=0.2))

# ---------------------------------------------------------------- 2 beach waves, blonde with dark roots
BLD = dict(colRoot="#4a3320", colTip="#f1dcab", gradPos=0.22, gradLen=0.45, valVar=0.28, hueVar=0.03, spec=0.6)
BLD_LO = dict(colRoot="#3a2718", colTip="#c9a66b", gradPos=0.3, gradLen=0.6, valVar=0.25, hueVar=0.03, spec=0.5)
# Freq random: every hair has a slightly different wave length, so the waves drift apart
# towards the tip as in real hair instead of running in step.
wave_a = dict(amp=0.07, freq=2.4, phase=0.0, phaseRand=0.18, ampRand=0.35, freqRand=0.06, pos=0.6, range=1.6)
wave_b = dict(amp=0.07, freq=2.4, phase=0.5, phaseRand=0.18, ampRand=0.35, freqRand=0.06, pos=0.6, range=1.6)
wavy = dict(ratio=2, orient="h", cards=rows("Wavy", [
    [S("Under", [M("wave", **wave_b), M("clump", count=5, strength=0.55, bias=1.2, rand=0.4, centerRand=1)],
       count=170, seed=4, spread=0.8, thickRoot=2.1, thickTip=0.6, tipStart=94, **BLD_LO),
     # Frizz with a mask: the hairs at the two edges of the strand fray, the body stays smooth.
     S("Top", [M("wave", **wave_a), M("clump", count=6, strength=0.7, bias=1.2, rand=0.4, centerRand=1),
               M("frizz", amp=0.03, freq=7, tipBias=2, **edges(0.15))],
       count=230, seed=9, spread=0.82, thickRoot=2.1, thickTip=0.6, tipStart=95, **BLD)],
    [S("Lock", [M("wave", **wave_a), M("clump", count=4, strength=0.8, bias=1.1, rand=0.4, centerRand=1),
                M("cut", amount=0.12, rand=0.8)],
       count=170, seed=6, spread=0.72, thickRoot=2.0, thickTip=0.55, tipStart=92, **BLD),
     S("Lowlights", [M("wave", **wave_b), M("clump", count=3, strength=0.7, bias=1.1, rand=0.4, centerRand=1)],
       count=40, seed=31, spread=0.65, thickRoot=1.8, thickTip=0.5, tipStart=90, **BLD_LO)],
    [S("Thin", [M("wave", amp=0.085, freq=2.0, phase=0.25, phaseRand=0.3, ampRand=0.4, freqRand=0.06, pos=0.6, range=1.6),
                M("clump", count=3, strength=0.75, bias=1.0, rand=0.5, centerRand=1), M("taper", start=0.6, power=1.3),
                M("cut", amount=0.3, rand=0.8)],
       count=85, seed=13, spread=0.6, thickRoot=1.9, thickTip=0.5, tipStart=86, **BLD)],
    [S("Wisps", [M("wave", amp=0.1, freq=1.8, phase=0.1, phaseRand=1.0, ampRand=0.6, freqRand=0.2),
                 M("frizz", amp=0.03, freq=6, tipBias=2), M("cut", amount=0.5, rand=0.9), keep_in()],
       count=26, seed=18, spread=0.8, thickRoot=1.3, thickTip=0.4, tipStart=75, **BLD)],
]))

# ---------------------------------------------------------------- 3 curls, copper red
# Strands with a wave are segmented finer by the program (12 segments per period), so tight curls stay round.
RED = dict(colRoot="#3b0f07", colTip="#c9562a", gradPos=0.45, gradLen=0.9, valVar=0.3, hueVar=0.05, spec=0.65)
RED_HI = dict(colRoot="#6b2410", colTip="#f0a060", gradPos=0.45, gradLen=0.9, valVar=0.3, hueVar=0.05, spec=0.7)


def curl(phase, amp=0.15, freq=4.0):
    return dict(amp=amp, freq=freq, phase=phase, phaseRand=0.06, ampRand=0.15, pos=0.6, range=1.7)


def ringlet(name, seed, phase, count, amp=0.15, freq=4.0, clumps=1, col=None, spread=0.34, **kw):
    """One half of a corkscrew curl; `spread` is its width at the root, in card widths.

    The strand itself is as wide as the card, because its box is the frame Contain keeps the
    hairs in: a wide coil then turns back before the edge of the card instead of being cut off
    there. The clump narrows the strand to `spread` at the root already (strength curve: it
    starts at `root`, not at 0) and gathers it fully within the first quarter of the length.
    """
    box = 0.96
    # At the tip a tenth of the width at the root is left, and up to a fifth more for some hairs.
    tip = 1 - 0.1 * spread / box
    root = (1 - spread / box) / tip
    props = dict(count=count, seed=seed, spread=box, thickRoot=2.0, thickTip=0.6, tipStart=93)
    props.update(col or RED)
    props.update(kw)
    return S(name, [M("clump", count=clumps, strength=round(tip, 3), bias=1, rand=round(0.18 * spread / box / tip, 3),
                      strengthRoot=round(root, 3),
                      strengthPts=[{"t": 0.2, "v": round(root + (1 - root) * 0.45, 3)},
                                   {"t": 0.6, "v": round(root + (1 - root) * 0.8, 3)}]),
                    M("wave", **curl(phase, amp, freq)), M("frizz", amp=0.004, freq=4), keep_in(0.3)], **props)


curly = dict(ratio=1, orient="h", cards=col4("Curl", [
    [ringlet("Ringlet A", 3, 0.0, 170), ringlet("Ringlet B", 14, 0.5, 170),
     ringlet("Glints", 27, 0.25, 30, col=RED_HI, thickRoot=1.5, thickTip=0.5)],
    [ringlet("Ringlet A", 5, 0.0, 120, 0.17, 3.3), ringlet("Ringlet B", 19, 0.5, 120, 0.17, 3.3)],
    [ringlet("Single coil", 8, 0.0, 100, 0.2, 2.8, spread=0.28),
     # Loose hairs around the coil: each with a wave length of its own (Freq random).
     S("Strays", [gather(0.58),
                  M("wave", **curl(0.3, 0.2, 2.8), freqRand=0.12), M("frizz", amp=0.02, freq=8, tipBias=2),
                  M("cut", amount=0.35, rand=0.9), keep_in(0.3)],
       count=16, seed=23, spread=0.96, thickRoot=1.2, thickTip=0.4, tipStart=80, **RED_HI)],
    # Margin at root off: the hairs start across the whole card and run into the margin of
    # Contain from there, so the card is full at its root and frays inside its edges below.
    [S("Frizz", [M("wave", amp=0.1, freq=3.6, phase=0.0, phaseRand=1.0, ampRand=0.7, freqRand=0.25),
                 M("frizz", amp=0.03, freq=9, tipBias=1.5), M("cut", amount=0.45, rand=0.9),
                 keep_in(margin=0.3, rootMargin=0)],
       count=40, seed=12, spread=0.96, thickRoot=1.2, thickTip=0.35, tipStart=75, **RED)],
]))

# ---------------------------------------------------------------- 4 wet look, hair gathers into points
WET = dict(colRoot="#070708", colTip="#2b2520", gradPos=0.6, gradLen=1.0, valVar=0.18, hueVar=0.02, spec=1.0)


def wet_strand(seed, count, clumps, spread, cut=0.0, bend=4, **clump):
    # Strength curve: the hair leaves the head loose, is drawn together between a third and
    # three quarters of its length and hangs from there to the tip as one string.
    clump.setdefault("centerRand", 0.5)
    mods = [M("bend", angle=bend, start=0.35, end=0.85, rand=0.25),
            M("clump", count=clumps, strength=1.0, bias=1, rand=0.45,
              strengthPts=[{"t": 0.3, "v": 0.04}, {"t": 0.8, "v": 0.9}], **clump),
            M("taper", start=0.55, power=2.0)]
    if cut:
        mods.append(M("cut", amount=cut, rand=0.7))
    mods.append(keep_in())
    return S("Wet", mods, count=count, seed=seed, spread=spread, thickRoot=2.3, thickTip=0.5, tipStart=90, **WET)


wet = dict(ratio=1, orient="h", cards=col4("Wet", [
    # Center random: half way between even and random places (0.5, the default of wet_strand);
    # below zero the random places are mirrored.
    [wet_strand(4, 320, 11, 0.94, centerRand=-0.5)],
    [wet_strand(7, 190, 6, 0.88, 0.15, 6)],
    [wet_strand(10, 110, 3, 0.75, 0.3, -7)],
    # One drip placed with Translate X: it hangs left of the middle, and the mask curve lets
    # the hairs on the right follow less and less, so the clump widens to the right.
    [wet_strand(15, 46, 1, 0.6, 0.45, 9, centerRand=0, translateX=-0.55, curveLeft=1, curveRight=0.2,
                curvePts=[{"t": 0.45, "v": 0.85}])],
], names=("Dense", "Medium", "Strings", "Drips")))

# ---------------------------------------------------------------- 5 fringe with custom splines, ash silver
ASH = dict(colRoot="#5d5853", colTip="#e8e3dc", gradPos=0.35, gradLen=0.8, valVar=0.25, hueVar=0.01, spec=0.75)
ASH_LO = dict(colRoot="#3d3a37", colTip="#a9a39b", gradPos=0.4, gradLen=0.9, valVar=0.22, hueVar=0.01, spec=0.6)


def swoosh(side):
    """S-shaped Bezier from the root to the tip, bulging to one side (side = +1 or -1)."""
    c = 0.5
    return [
        {"u": c - 0.16 * side, "v": 0.0, "ou": 0.0, "ov": 0.2},
        {"u": c + 0.18 * side, "v": 0.5, "iu": -0.05 * side, "iv": -0.18, "ou": 0.05 * side, "ov": 0.18},
        {"u": c - 0.1 * side, "v": 0.97, "iu": 0.12 * side, "iv": -0.2},
    ]


def sweep(side):
    """Side-swept fringe: starts at one side of the root and falls to the other."""
    c = 0.5
    return [
        {"u": c - 0.26 * side, "v": 0.0, "ou": 0.02 * side, "ov": 0.25},
        {"u": c + 0.26 * side, "v": 0.96, "iu": -0.2 * side, "iv": -0.35},
    ]


def lock(name, seed, count, spread, clumps, to=0.0):
    # Translate X: the lock runs together towards one side of its sweep (to = -1 … 1), as hair
    # does that is brushed across the forehead.
    return S(name, [M("clump", count=clumps, strength=0.85, bias=1.5, rand=0.35, centerRand=0.5, translateX=to),
                    M("frizz", amp=0.006, freq=5, tipBias=2), M("cut", amount=0.1, rand=0.8)],
             count=count, seed=seed, spread=spread, fan=0.45, thickRoot=1.9, thickTip=0.45, tipStart=84, **ASH)


def fringe_card(name, i, pts_a, pts_b, base_count, lean=0.0):
    w = 1 / 3
    # The hair behind the locks follows them: a bend that begins below the root and ends before
    # the tips (Bend with End), so the ends hang straight again. Contain keeps it in the card.
    back = [M("clump", count=6, strength=0.45, bias=1.3, rand=0.4, centerRand=1)]
    if lean:
        back.append(M("bend", angle=lean, start=0.15, end=0.6, rand=0.3))
    back += [M("cut", amount=0.25, rand=0.8), keep_in(0.6)]
    return {"name": name, "frame": {"cx": w * (i + 0.5), "cy": 0.5, "w": w, "h": 1.0, "rot": 0},
            "strands": [S("Back", back, count=base_count, seed=3 + i, spread=0.85 if not lean else 0.72, pos=0.5 - lean * 0.012,
                          thickRoot=1.8, thickTip=0.5, tipStart=88, **ASH_LO)],
            "splines": [{"name": "Sweep A", "pts": pts_a,
                         "strands": [lock("Lock A", 20 + i, 130, 0.34, 3, 0.35 if lean > 0 else -0.35 if lean < 0 else 0)]},
                        {"name": "Sweep B", "pts": pts_b, "strands": [lock("Lock B", 40 + i, 70, 0.22, 2)]}]}


fringe = dict(ratio=1, orient="h", cards=[
    fringe_card("Card_Fringe_Sweep_L", 0, sweep(1), swoosh(-1), 90, lean=-9),
    fringe_card("Card_Fringe_S_Curve", 1, swoosh(1), swoosh(-1), 70),
    fringe_card("Card_Fringe_Sweep_R", 2, sweep(-1), swoosh(1), 50, lean=9),
])

# ---------------------------------------------------------------- 6 short coils, dark brown: eight small cards
COIL = dict(colRoot="#120b07", colTip="#4a3020", gradPos=0.5, gradLen=1.0, valVar=0.3, hueVar=0.03, spec=0.45)


def coil_card(col, row, name, amp, freq, count, seed, halo=False):
    frame = {"cx": 0.25 * (col + 0.5), "cy": 0.5 * (row + 0.5), "w": 0.25, "h": 0.5, "rot": 0}
    if halo:
        # A halo of loose hairs: every hair its own wave length and its own amount of frizz.
        # The strand is as wide as the card and `gather` starts the hairs in a narrower band, so
        # the card is the frame of Contain and the halo has room to flare before it turns back.
        strands = [S("Halo", [gather(0.28), M("wave", amp=0.12, freq=5.5, phaseRand=1.0, ampRand=0.7, freqRand=0.3),
                              M("frizz", amp=0.04, freq=10, tipBias=1.5, ampRand=0.8), M("cut", amount=0.4, rand=0.9),
                              keep_in()],
                     count=count, seed=seed, spread=0.96, thickRoot=1.1, thickTip=0.4, tipStart=80, **COIL)]
    else:
        strands = [ringlet("Coil A", seed, 0.0, count, amp, freq, col=COIL, spread=0.3, thickRoot=1.7, tipStart=90),
                   ringlet("Coil B", seed + 30, 0.5, count, amp, freq, col=COIL, spread=0.3, thickRoot=1.7, tipStart=90)]
    return {"name": name, "frame": frame, "strands": strands}


coils = dict(ratio=1, orient="h", cards=[
    coil_card(0, 0, "Card_Coil_Tight_A", 0.15, 6.5, 110, 2),
    coil_card(1, 0, "Card_Coil_Tight_B", 0.16, 6.0, 90, 5),
    coil_card(2, 0, "Card_Coil_Tight_C", 0.17, 7.0, 70, 9),
    coil_card(3, 0, "Card_Coil_Thin", 0.19, 5.5, 36, 13),
    coil_card(0, 1, "Card_Coil_Loose_A", 0.2, 4.0, 100, 4),
    coil_card(1, 1, "Card_Coil_Loose_B", 0.22, 3.6, 70, 8),
    coil_card(2, 1, "Card_Coil_Loose_Thin", 0.24, 3.3, 34, 15),
    coil_card(3, 1, "Card_Coil_Halo", 0, 0, 46, 6, halo=True),
])

# ---------------------------------------------------------------- 7 straight, platinum blonde, wide texture
PLAT = dict(colRoot="#b9a27a", colTip="#f6ecd2", gradPos=0.2, gradLen=0.5, valVar=0.2, hueVar=0.02, spec=0.8)
PLAT_LO = dict(colRoot="#8d7650", colTip="#d9c69a", gradPos=0.3, gradLen=0.6, valVar=0.2, hueVar=0.02, spec=0.6)
platinum = dict(ratio=2, orient="h", cards=rows("Platinum", [
    [S("Under", [M("clump", count=10, strength=0.35, bias=1.5, rand=0.4)],
       count=160, seed=2, spread=0.92, thickRoot=1.9, thickTip=0.5, tipStart=96, **PLAT_LO),
     S("Top", [M("clump", count=14, strength=0.3, bias=1.6, rand=0.4), M("frizz", amp=0.004, freq=6)],
       count=300, seed=6, spread=0.95, thickRoot=1.9, thickTip=0.5, tipStart=97, **PLAT)],
    [S("Base", [M("clump", count=7, strength=0.5, bias=1.3, rand=0.4), M("cut", amount=0.12, rand=0.9)],
       count=200, seed=9, spread=0.88, thickRoot=1.9, thickTip=0.5, tipStart=93, **PLAT)],
    # Hairs at the two edges of the strand stray, the middle stays combed: a flyaway with a mask.
    [S("Thin", [M("clump", count=4, strength=0.65, bias=1.2, rand=0.5), M("taper", start=0.6, power=1.4),
                M("cut", amount=0.3, rand=0.8), M("flyaway", percent=0.5, amp=0.12, **edges())],
       count=95, seed=12, spread=0.7, thickRoot=1.8, thickTip=0.45, tipStart=88, **PLAT)],
    # Bend depth 0.6: a flyaway turns back well before the edge of the strand, by more than
    # half of how far it would have left.
    [S("Ends", [M("cut", amount=0.5, rand=0.9), M("flyaway", percent=0.3, amp=0.2), M("frizz", amp=0.01, freq=5, tipBias=3),
                keep_in(depth=0.6)],
       count=40, seed=16, spread=0.8, thickRoot=1.3, thickTip=0.35, tipStart=76, **PLAT)],
]))

# ---------------------------------------------------------------- 8 layered brown with balayage
BRN = dict(colRoot="#1d120b", colTip="#6e4a2c", gradPos=0.5, gradLen=0.9, valVar=0.25, hueVar=0.03, spec=0.65)
BAL = dict(colRoot="#3a2414", colTip="#e3bd84", gradPos=0.55, gradLen=0.5, valVar=0.25, hueVar=0.03, spec=0.7)
belly = [{"t": 0.3, "v": 2.6}, {"t": 0.75, "v": 1.6}]


def layer(seed, count, length, spread, col, clumps=6):
    # Strength curve: the hairs of a layer run loose and gather into points only near its end.
    return S(f"Layer {int(length * 100)}", [M("clump", count=clumps, strength=0.75, bias=1, rand=0.4, centerRand=1,
                                               strengthPts=[{"t": 0.55, "v": 0.12}]),
                                             M("bend", angle=6, start=0.6, rand=0.6), M("frizz", amp=0.006, freq=7, tipBias=2),
                                             keep_in()],
             count=count, seed=seed, spread=spread, length=length, thickRoot=2.1, thickTip=0.5, tipStart=92,
             thickPts=belly, **col)


layered = dict(ratio=1, orient="h", cards=col4("Layered", [
    [layer(3, 150, 1.0, 0.92, BRN, 8), layer(7, 110, 0.8, 0.88, BRN), layer(11, 70, 0.62, 0.8, BAL, 5)],
    [layer(5, 120, 1.0, 0.85, BRN), layer(9, 60, 0.72, 0.75, BAL, 4)],
    [layer(13, 70, 0.95, 0.7, BRN, 4), layer(17, 30, 0.6, 0.55, BAL, 3)],
    [layer(19, 28, 0.85, 0.55, BAL, 2)],
], names=("Full", "Medium", "Thin", "Accent")))

# ---------------------------------------------------------------- 9 big loose waves, black, wide texture
BIGW = dict(colRoot="#060505", colTip="#3a2d24", gradPos=0.6, gradLen=1.0, valVar=0.25, hueVar=0.02, spec=0.9)


def bigwave(phase, amp=0.11, freq=1.5):
    return dict(amp=amp, freq=freq, phase=phase, phaseRand=0.12, ampRand=0.3)


def wander(amp=0.035, freq=1.6):
    """Frizz with shared noise: all hairs follow the same slow noise, so the lock as a whole
    leaves the even sine wave and no two waves along it are alike."""
    return M("frizz", amp=amp, freq=freq, tipBias=1.2, shared=1)


loose = dict(ratio=2, orient="h", cards=rows("Loose", [
    [S("Body", [M("wave", **bigwave(0.0)), M("clump", count=5, strength=0.6, bias=1.2, rand=0.4, centerRand=1), wander()],
       count=260, seed=3, spread=0.64, thickRoot=2.1, thickTip=0.6, tipStart=95, **BIGW),
     S("Cross", [M("wave", **bigwave(0.35)), M("clump", count=3, strength=0.7, bias=1.2, rand=0.4, centerRand=1), wander()],
       count=80, seed=22, spread=0.6, thickRoot=1.9, thickTip=0.5, tipStart=92, **BIGW)],
    [S("Body", [M("wave", **bigwave(0.5, 0.12, 1.3)), M("clump", count=4, strength=0.75, bias=1.1, rand=0.4, centerRand=1),
                wander(), M("cut", amount=0.12, rand=0.8)],
       count=180, seed=6, spread=0.65, thickRoot=2.0, thickTip=0.55, tipStart=92, **BIGW)],
    [S("Thin", [M("wave", **bigwave(0.2, 0.13, 1.2)), M("clump", count=2, strength=0.8, bias=1.0, rand=0.5, centerRand=1),
                wander(0.04), M("taper", start=0.6, power=1.3), M("cut", amount=0.3, rand=0.8)],
       count=90, seed=10, spread=0.55, thickRoot=1.9, thickTip=0.5, tipStart=86, **BIGW)],
    [S("Wisps", [M("wave", amp=0.14, freq=1.4, phaseRand=1.0, ampRand=0.6, freqRand=0.2), M("frizz", amp=0.02, freq=6, tipBias=2),
                 M("cut", amount=0.5, rand=0.9), trim(0.5)],
       count=24, seed=14, spread=0.8, thickRoot=1.3, thickTip=0.4, tipStart=76, **BIGW)],
]))

# ---------------------------------------------------------------- 10 honey blonde ringlets
HONEY = dict(colRoot="#6a4a22", colTip="#f0cf8c", gradPos=0.3, gradLen=0.7, valVar=0.28, hueVar=0.03, spec=0.6)
HONEY_HI = dict(colRoot="#a47a3a", colTip="#fbe9bd", gradPos=0.3, gradLen=0.7, valVar=0.25, hueVar=0.03, spec=0.7)
honey = dict(ratio=1, orient="h", cards=col4("Honey", [
    [ringlet("Ringlet A", 4, 0.0, 160, 0.16, 5.0, col=HONEY), ringlet("Ringlet B", 16, 0.5, 160, 0.16, 5.0, col=HONEY),
     ringlet("Glints", 29, 0.25, 30, 0.16, 5.0, col=HONEY_HI, thickRoot=1.5, thickTip=0.5)],
    [ringlet("Ringlet A", 6, 0.0, 110, 0.18, 4.2, col=HONEY), ringlet("Ringlet B", 21, 0.5, 110, 0.18, 4.2, col=HONEY)],
    [ringlet("Spiral", 9, 0.0, 90, 0.2, 3.5, col=HONEY, spread=0.26),
     ringlet("Spiral glint", 33, 0.5, 20, 0.2, 3.5, col=HONEY_HI, spread=0.2, thickRoot=1.4)],
    [S("Loose ends", [M("wave", amp=0.12, freq=4.0, phaseRand=1.0, ampRand=0.7, freqRand=0.25),
                      M("frizz", amp=0.025, freq=9, tipBias=1.5), M("cut", amount=0.45, rand=0.9), keep_in(depth=0.8)],
       count=38, seed=13, spread=0.85, thickRoot=1.2, thickTip=0.35, tipStart=76, **HONEY)],
]))

# ---------------------------------------------------------------- 11 afro: very tight kinks, eight small cards
KINK = dict(colRoot="#0b0705", colTip="#2e1d12", gradPos=0.5, gradLen=1.0, valVar=0.35, hueVar=0.03, spec=0.35)


# Mask: in full between a fifth and four fifths of the width, a quarter at the two edges.
SOFT_EDGES = dict(curveLeft=0.25, curveRight=0.25, curvePts=[{"t": 0.2, "v": 1}, {"t": 0.8, "v": 1}])


def kink_card(col, row, name, count, freq, amp, seed, spread=0.8, cut=0.25):
    frame = {"cx": 0.25 * (col + 0.5), "cy": 0.5 * (row + 0.5), "w": 0.25, "h": 0.5, "rot": 0}
    return {"name": name, "frame": frame, "strands": [
        # Kinky hair is never regular: every hair has its own wave length (Freq random) and its
        # own amount of frizz (Amp random). The masks of wave and frizz let the kinks swing less
        # towards the two edges of the strand, so the texture ends softly inside its card;
        # Contain turns back the hairs that still reach the edge.
        S("Kinks", [M("clump", count=5, strength=0.5, bias=0.8, rand=0.5, centerRand=1),
                    M("wave", amp=amp, freq=freq, phaseRand=1.0, ampRand=0.6, freqRand=0.3, **SOFT_EDGES),
                    M("frizz", amp=0.03, freq=18, tipBias=0.6, ampRand=0.7, **SOFT_EDGES), M("cut", amount=cut, rand=0.8),
                    keep_in(0.6, depth=0.8)],
          count=count, seed=seed, spread=spread, thickRoot=1.5, thickTip=0.7, tipStart=90, **KINK)]}


afro = dict(ratio=1, orient="h", cards=[
    kink_card(0, 0, "Card_Afro_Dense_A", 260, 14, 0.045, 2, 0.92, 0.1),
    kink_card(1, 0, "Card_Afro_Dense_B", 200, 12, 0.05, 5, 0.9, 0.15),
    kink_card(2, 0, "Card_Afro_Medium", 140, 13, 0.05, 9),
    kink_card(3, 0, "Card_Afro_Thin", 80, 11, 0.06, 13, 0.75, 0.35),
    kink_card(0, 1, "Card_Afro_Soft_A", 180, 8, 0.07, 4, 0.9, 0.15),
    kink_card(1, 1, "Card_Afro_Soft_B", 120, 7, 0.08, 8),
    kink_card(2, 1, "Card_Afro_Sparse", 60, 9, 0.07, 15, 0.7, 0.4),
    kink_card(3, 1, "Card_Afro_Halo", 26, 10, 0.08, 6, 0.7, 0.55),
])

# ---------------------------------------------------------------- 12 baby hairs and flyaways for the hairline
WISP = dict(colRoot="#2b1a10", colTip="#a37a4c", gradPos=0.4, gradLen=0.9, valVar=0.3, hueVar=0.04, spec=0.5)


def wisp_card(col, row, name, count, seed, bend, wave_amp, length=1.0):
    frame = {"cx": 0.25 * (col + 0.5), "cy": 0.5 * (row + 0.5), "w": 0.25, "h": 0.5, "rot": 0}
    return {"name": name, "frame": frame, "strands": [
        # Bend with End: a baby hair curves near its root and runs out straight. Freq random
        # gives every hair its own wave. Contain, mode Cut: a hair that would leave the card
        # ends there (some earlier), instead of being cut off by the edge of the card.
        S("Wisps", [M("bend", angle=bend, start=0.05, end=0.55, rand=1.0),
                    M("wave", amp=wave_amp, freq=1.8, phaseRand=1.0, ampRand=0.8, freqRand=0.3),
                    M("frizz", amp=0.02, freq=7, tipBias=1.5), M("taper", start=0.3, power=1.6), M("cut", amount=0.5, rand=1.0),
                    trim(0.4)],
          count=count, seed=seed, spread=0.9, length=length, thickRoot=1.2, thickTip=0.3, tipStart=85, **WISP)]}


# A second material ID for the head of this sample: the hair the baby hairs belong to, combed
# back into a tail (form "slick"), so the hairline is in view.
WISP_BASE = dict(colRoot="#170e08", colTip="#5a3d24", gradPos=0.55, gradLen=1.0, valVar=0.22, hueVar=0.02, spec=0.8)
WISP_SHINE = dict(colRoot="#2e1d11", colTip="#9a7248", gradPos=0.5, gradLen=0.9, valVar=0.3, hueVar=0.03, spec=0.85)

wisps = dict(ratio=1, orient="h", more=[("Base", dict(ratio=1, orient="h", cards=sleek_cards("Base", WISP_BASE, WISP_SHINE)))], cards=[
    wisp_card(0, 0, "Card_Wisp_Hairline_A", 60, 2, 18, 0.03, 0.7),
    wisp_card(1, 0, "Card_Wisp_Hairline_B", 40, 5, -22, 0.04, 0.8),
    wisp_card(2, 0, "Card_Wisp_Curved_L", 26, 9, 45, 0.03),
    wisp_card(3, 0, "Card_Wisp_Curved_R", 26, 12, -45, 0.03),
    wisp_card(0, 1, "Card_Wisp_Long_A", 30, 4, 10, 0.08),
    wisp_card(1, 1, "Card_Wisp_Long_B", 18, 8, -14, 0.1),
    wisp_card(2, 1, "Card_Wisp_Few", 9, 15, 20, 0.07),
    wisp_card(3, 1, "Card_Wisp_Single", 4, 21, -16, 0.06),
])

# ---------------------------------------------------------------- 13 curtain bangs: two custom splines parting in the middle
CHEST = dict(colRoot="#2a170c", colTip="#9a6a3c", gradPos=0.45, gradLen=0.8, valVar=0.25, hueVar=0.03, spec=0.7)
CHEST_LO = dict(colRoot="#1a0e07", colTip="#5c3d22", gradPos=0.5, gradLen=0.9, valVar=0.22, hueVar=0.03, spec=0.55)


def curtain(side, reach):
    """From the parting at the top out to one side and back in a little at the tip."""
    c = 0.5
    return [
        {"u": c + 0.04 * side, "v": 0.0, "ou": 0.1 * side, "ov": 0.12},
        {"u": c + reach * side, "v": 0.55, "iu": -0.02 * side, "iv": -0.2, "ou": 0.02 * side, "ov": 0.18},
        {"u": c + (reach - 0.1) * side, "v": 0.97, "iu": 0.05 * side, "iv": -0.15},
    ]


def curtain_lock(name, seed, count, spread, col, side):
    # Translate X: each lock gathers towards its outer side, away from the parting.
    return S(name, [M("clump", count=3, strength=0.8, bias=1.4, rand=0.35, translateX=0.3 * side),
                    M("frizz", amp=0.006, freq=6, tipBias=2), M("cut", amount=0.12, rand=0.8)],
             count=count, seed=seed, spread=spread, fan=0.5, thickRoot=1.9, thickTip=0.45, tipStart=86, **col)


def curtain_card(name, i, reach, count):
    w = 1 / 3
    return {"name": name, "frame": {"cx": w * (i + 0.5), "cy": 0.5, "w": w, "h": 1.0, "rot": 0},
            # Length Cut with a mask: the hair behind the locks is shortest at the parting in
            # the middle and keeps its length towards the two sides, the outline of curtain bangs.
            "strands": [S("Back", [M("clump", count=5, strength=0.4, bias=1.3, rand=0.4, centerRand=1),
                                   M("cut", amount=0.75, rand=0.35, curveLeft=0.15, curveRight=0.15,
                                     curvePts=[{"t": 0.5, "v": 1}])],
                          count=70, seed=3 + i, spread=0.8, thickRoot=1.7, thickTip=0.5, tipStart=85, **CHEST_LO)],
            "splines": [{"name": "Left", "pts": curtain(-1, reach),
                         "strands": [curtain_lock("Left lock", 20 + i, count, 0.32, CHEST, -1)]},
                        {"name": "Right", "pts": curtain(1, reach),
                         "strands": [curtain_lock("Right lock", 40 + i, count, 0.32, CHEST, 1)]}]}


# A second material ID for the head of this sample: long hair behind the bangs.
LONG_BASE = dict(colRoot="#1f1109", colTip="#7a5230", gradPos=0.5, gradLen=0.9, valVar=0.24, hueVar=0.03, spec=0.7)
LONG_SHINE = dict(colRoot="#3a2212", colTip="#b07c48", gradPos=0.5, gradLen=0.85, valVar=0.28, hueVar=0.03, spec=0.8)

bangs = dict(ratio=1, orient="h", more=[("Long", dict(ratio=1, orient="h", cards=sleek_cards("Long", LONG_BASE, LONG_SHINE)))], cards=[
    curtain_card("Card_Curtain_Wide", 0, 0.36, 130),
    curtain_card("Card_Curtain_Medium", 1, 0.28, 100),
    curtain_card("Card_Curtain_Narrow", 2, 0.2, 70),
])

# ---------------------------------------------------------------- 14 coarse grey, salt and pepper
SALT = dict(colRoot="#c9c6c0", colTip="#f4f2ee", gradPos=0.5, gradLen=1.0, valVar=0.2, hueVar=0.01, spec=0.7)
PEPPER = dict(colRoot="#1c1a19", colTip="#4c4844", gradPos=0.5, gradLen=1.0, valVar=0.25, hueVar=0.01, spec=0.6)
STEEL = dict(colRoot="#6e6a66", colTip="#a9a5a0", gradPos=0.5, gradLen=1.0, valVar=0.3, hueVar=0.01, spec=0.65)


def coarse(name, seed, count, col, spread=0.9, cut=0.0, side=0):
    # Coarse hair: some hairs are wiry, others lie almost flat (Amp random of the frizz).
    # Clump with a mask: only one half of the strand is gathered into clumps, the other hangs
    # loose; the three colours take turns (side), so the card is not striped evenly.
    half = dict(maskLeft=0.0, maskRight=0.55) if side < 0 else dict(maskLeft=0.45, maskRight=1.0) if side > 0 else {}
    mods = [M("clump", count=9, strength=0.45 if side else 0.3, bias=1.2, rand=0.5, centerRand=1, **half),
            M("frizz", amp=0.022, freq=9, tipBias=0.8, ampRand=0.9),
            M("bend", angle=4, start=0.2, rand=1.0)]
    if cut:
        mods.append(M("cut", amount=cut, rand=0.9))
    mods.append(keep_in())
    return S(name, mods, count=count, seed=seed, spread=spread, thickRoot=2.8, thickTip=1.0, thickRand=0.5, tipStart=92, **col)


grey = dict(ratio=1, orient="h", cards=col4("Grey", [
    [coarse("Pepper", 3, 120, PEPPER, side=-1), coarse("Steel", 8, 90, STEEL), coarse("Salt", 14, 110, SALT, side=1)],
    [coarse("Pepper", 5, 70, PEPPER, 0.85, 0.15, side=1), coarse("Steel", 10, 50, STEEL, 0.85, 0.15),
     coarse("Salt", 16, 70, SALT, 0.85, 0.15, side=-1)],
    [coarse("Pepper", 7, 30, PEPPER, 0.7, 0.3), coarse("Salt", 18, 45, SALT, 0.7, 0.3)],
    [coarse("Salt", 20, 18, SALT, 0.6, 0.5)],
]))

# ---------------------------------------------------------------- 15 fantasy ombre: pink to cyan, soft waves
PINK = dict(colRoot="#d83a8c", colTip="#3fd0e6", gradPos=0.5, gradLen=0.6, valVar=0.2, hueVar=0.06, spec=0.8)
VIOLET = dict(colRoot="#7a2fb0", colTip="#8ef0d0", gradPos=0.55, gradLen=0.5, valVar=0.2, hueVar=0.06, spec=0.8)
soft = dict(amp=0.05, freq=1.8, phaseRand=0.2, ampRand=0.4)
soft_b = dict(amp=0.05, freq=1.8, phase=0.5, phaseRand=0.2, ampRand=0.4)
ombre = dict(ratio=1, orient="h", cards=col4("Ombre", [
    [S("Under", [M("wave", **soft_b), M("clump", count=6, strength=0.5, bias=1.2, rand=0.4, centerRand=1)],
       count=150, seed=3, spread=0.85, thickRoot=2.0, thickTip=0.6, tipStart=95, **VIOLET),
     S("Top", [M("wave", **soft), M("clump", count=8, strength=0.55, bias=1.2, rand=0.4, centerRand=1)],
       count=220, seed=7, spread=0.88, thickRoot=2.0, thickTip=0.6, tipStart=95, **PINK)],
    # Wave with a mask: the left of the lock hangs almost straight, the wave grows to the right.
    [S("Lock", [M("wave", amp=0.075, freq=1.8, phaseRand=0.2, ampRand=0.4, curveLeft=0.3, curveRight=1),
                M("clump", count=4, strength=0.75, bias=1.1, rand=0.4), M("cut", amount=0.12, rand=0.8)],
       count=150, seed=5, spread=0.75, thickRoot=2.0, thickTip=0.55, tipStart=92, **PINK),
     S("Streak", [M("wave", **soft_b), M("clump", count=2, strength=0.8, bias=1.1, rand=0.4, centerRand=1)],
       count=36, seed=25, spread=0.5, thickRoot=1.8, thickTip=0.5, tipStart=90, **VIOLET)],
    [S("Thin", [M("wave", amp=0.07, freq=1.6, phase=0.25, phaseRand=0.3, ampRand=0.4), M("clump", count=3, strength=0.75, bias=1.0, rand=0.5),
                M("taper", start=0.6, power=1.3), M("cut", amount=0.3, rand=0.8)],
       count=80, seed=11, spread=0.6, thickRoot=1.9, thickTip=0.5, tipStart=86, **PINK)],
    [S("Wisps", [M("wave", amp=0.09, freq=1.6, phaseRand=1.0, ampRand=0.6, freqRand=0.2), M("frizz", amp=0.025, freq=6, tipBias=2),
                 # Bend depth 0: a hair that would leave touches the edge of the strand.
                 M("cut", amount=0.5, rand=0.9), keep_in(depth=0)],
       count=24, seed=15, spread=0.8, thickRoot=1.3, thickTip=0.4, tipStart=76, **VIOLET)],
]))

# ---------------------------------------------------------------- 16 short bob: blunt ends, copper, two rows of short cards
BOB = dict(colRoot="#4a1608", colTip="#d0652e", gradPos=0.4, gradLen=0.9, valVar=0.25, hueVar=0.04, spec=0.8)


def bob_card(col, row, name, count, seed, spread, bend, blunt=True, cut=0.0):
    frame = {"cx": 0.25 * (col + 0.5), "cy": 0.5 * (row + 0.5), "w": 0.25, "h": 0.5, "rot": 0}
    # Bend with End: the hair turns in (or out) over the lower third and the very ends hang
    # straight again, as cut hair does.
    mods = [M("clump", count=7, strength=0.4, bias=1.3, rand=0.4), M("bend", angle=bend, start=0.45, end=0.8, rand=0.2)]
    if cut:
        mods.append(M("cut", amount=cut, rand=0.9))
    return {"name": name, "frame": frame, "strands": [
        # The strand starts a little to the side it bends away from, so its ends stay in the card.
        S("Bob", mods, count=count, seed=seed, spread=spread, pos=0.5 - bend * 0.006, thickRoot=2.1, thickTip=1.6 if blunt else 0.5,
          tipStart=99 if blunt else 88, **BOB)]}


bob = dict(ratio=1, orient="h", cards=[
    bob_card(0, 0, "Card_Bob_Blunt_Dense", 300, 2, 0.95, 0),
    bob_card(1, 0, "Card_Bob_Blunt_In", 240, 5, 0.8, 9),
    bob_card(2, 0, "Card_Bob_Blunt_Out", 240, 9, 0.8, -9),
    bob_card(3, 0, "Card_Bob_Blunt_Thin", 110, 13, 0.75, 5),
    bob_card(0, 1, "Card_Bob_Soft_Dense", 240, 4, 0.92, 0, False, 0.12),
    bob_card(1, 1, "Card_Bob_Soft_In", 170, 8, 0.78, 11, False, 0.2),
    bob_card(2, 1, "Card_Bob_Soft_Out", 170, 15, 0.78, -11, False, 0.2),
    bob_card(3, 1, "Card_Bob_Ends", 50, 21, 0.65, 7, False, 0.5),
])

# ---------------------------------------------------------------- 17 twists: rope-like locks, dark
TWIST = dict(colRoot="#0d0806", colTip="#3d281a", gradPos=0.5, gradLen=1.0, valVar=0.3, hueVar=0.03, spec=0.4)


def twist(seed, pos, phase, count=80, amp=0.035, freq=15):
    # Strength curve: the hairs are bound right below the root and stay bound down the rope;
    # at the very end the binding loosens and the twist opens into a small tuft.
    return [S(f"Twist {seed}{tag}", [M("clump", count=1, strength=0.97, bias=1, rand=0.1,
                                       strengthPts=[{"t": 0.04, "v": 0.5}, {"t": 0.25, "v": 0.72}, {"t": 0.9, "v": 0.93}],
                                       strengthTip=0.55),
                                     M("wave", amp=amp, freq=freq, phase=ph, phaseRand=0.05, ampRand=0.2),
                                     M("taper", start=0.85, power=1.2)],
              count=count, seed=seed + k * 50, pos=pos, spread=0.14, thickRoot=1.8, thickTip=1.0, tipStart=96, **TWIST)
            for k, (tag, ph) in enumerate((("a", phase), ("b", phase + 0.5)))]


def twist_card(i, name, positions, **kw):
    strands = []
    for k, pos in enumerate(positions):
        strands += twist(3 + i * 7 + k, pos, (k * 0.31) % 1, **kw)
    return {"name": name, "frame": {"cx": 0.25 * (i + 0.5), "cy": 0.5, "w": 0.25, "h": 1.0, "rot": 0}, "strands": strands}


twists = dict(ratio=1, orient="h", cards=[
    twist_card(0, "Card_Twist_Three", (0.2, 0.5, 0.8)),
    twist_card(1, "Card_Twist_Two", (0.3, 0.7), count=100, amp=0.045, freq=13),
    twist_card(2, "Card_Twist_Thick", (0.5,), count=150, amp=0.07, freq=10),
    twist_card(3, "Card_Twist_Thin", (0.35, 0.65), count=40, amp=0.03, freq=17),
])

# ---------------------------------------------------------------- 18 short hair for beard and brows
SHORT = dict(colRoot="#120c08", colTip="#5a4030", gradPos=0.5, gradLen=1.0, valVar=0.35, hueVar=0.03, spec=0.4)


def short_card(col, row, name, count, seed, bend, length, thick=2.4, wave=0.0):
    frame = {"cx": 0.25 * (col + 0.5), "cy": 0.25 * (row + 0.5), "w": 0.25, "h": 0.25, "rot": 0}
    # Brows (the last row): the hair turns right above the root and then lies straight (Bend
    # with End). Every stack ends with Contain, mode Cut: short hair that leans out of its card
    # ends at the edge of the strand with a tip of its own.
    end = 0.45 if row == 3 else 1.0
    mods = [M("bend", angle=bend, start=0.0, end=end, rand=0.8), M("taper", start=0.15, power=1.1),
            M("cut", amount=0.45, rand=1.0), trim(0.5)]
    if wave:
        mods.insert(1, M("wave", amp=wave, freq=2.2, phaseRand=1.0, ampRand=0.7, freqRand=0.35))
    return {"name": name, "frame": frame, "strands": [
        S("Short", mods, count=count, seed=seed, spread=0.94, length=length, thickRoot=thick, thickTip=0.4, thickRand=0.5,
          tipStart=80, **SHORT)]}


short = dict(ratio=1, orient="h", cards=[
    short_card(c, r, f"Card_Short_{'Stubble Beard Curly Brow'.split()[r]}_{'Dense Medium Thin Few'.split()[c]}",
               (150, 90, 45, 16)[c], 2 + 4 * r + c, (10, 25, 35, 55)[r] * (1 if c % 2 == 0 else -1),
               (0.45, 0.8, 0.9, 0.7)[r], (2.6, 2.4, 2.2, 1.8)[r], (0.0, 0.0, 0.12, 0.0)[r])
    for r in range(4) for c in range(4)
])

# file name -> (name of the material ID, which appears in the exported file names; layout and
# cards; form of the hair cards of its mesh, see `fhs_render::hair::forms`). A layout with
# "more" has further material IDs (name, layout); its mesh then names one form per ID. A layout
# with "hair" sets controls of the hair shader for the 3D viewport.
SAMPLES = {
    "Strands_Straight_Sleek": ("Sleek", straight, "long"),
    "Strands_Straight_Platinum": ("Platinum", platinum, "long"),
    "Strands_Layered_Balayage": ("Layered", layered, "long"),
    "Strands_Bob_Copper": ("Bob", bob, "bob"),
    "Strands_Wavy_Blonde": ("Wavy", wavy, "long"),
    "Strands_Waves_Loose_Black": ("Loose", loose, "long"),
    "Strands_Ombre_Fantasy": ("Ombre", ombre, "long"),
    "Strands_Curly_Copper": ("Curly", curly, "medium"),
    "Strands_Curly_Honey": ("Honey", honey, "long"),
    "Strands_Coils_Dark": ("Coils", coils, "coils"),
    "Strands_Afro_Kinks": ("Afro", afro, "afro"),
    "Strands_Twists_Dark": ("Twists", twists, "long"),
    "Strands_Wet_Clumps": ("Wet", wet, "medium"),
    "Strands_Grey_Coarse": ("Grey", grey, "medium"),
    "Strands_Fringe_Ash": ("Fringe", fringe, "fringe"),
    "Strands_Bangs_Curtain": ("Bangs", bangs, "curtain+long"),
    "Strands_Wisps_Hairline": ("Wisps", wisps, "hairline+slick"),
    "Strands_Short_Beard_Brow": ("Short", short, "beard_brow"),
}
# Twelve samples of one family, one per kind of hair (tools/strand_samples_natural.py).
from strand_samples_natural import samples as natural_samples  # noqa: E402

SAMPLES.update(natural_samples(S, M, keep_in))


def add_strand(m, parent, s):
    sid = m.call("strand_add", parent=parent, name=s["name"], props=s["props"])
    sid = sid["created"][0]["id"]
    for kind, props in s["mods"]:
        m.call("modifier_add", strands=[sid], kind=kind, props=props)
    return sid


def write_thumb(m, path, material=None):
    """256 x 256 preview next to the project: `<name>.thumb.png`, for the Select Sample dialog."""
    from PIL import Image
    tmp = f"{REPO}/target/strand_samples/thumb_tmp.png"
    args = dict(channel="shaded", quality="render", size=768, path=tmp)
    if material:
        args["material"] = material
    m.call("render_preview", **args)
    im = Image.open(tmp).convert("RGBA")
    bg = Image.new("RGBA", im.size, (84, 86, 90, 255))
    bg.alpha_composite(im)
    bg.thumbnail((256, 256), Image.LANCZOS)
    tile = Image.new("RGB", (256, 256), (46, 47, 50))
    tile.paste(bg.convert("RGB"), ((256 - bg.size[0]) // 2, (256 - bg.size[1]) // 2))
    tile.save(path, optimize=True)


def mesh_generator(repo):
    """Builds the program that writes the meshes (`make_strand_mesh`) and returns its path."""
    subprocess.run(["cargo", "build", "--quiet", "-p", "fhs-render", "--example", "make_strand_mesh"],
                   cwd=repo, check=True)
    # Cargo builds where CARGO_TARGET_DIR says, if it is set (a build folder of one's own).
    target = os.environ.get("CARGO_TARGET_DIR") or "target"
    target = target.replace("\\", "/") if os.path.isabs(target) else f"{repo}/{target}"
    exe = f"{target}/debug/examples/make_strand_mesh.exe"
    if not os.path.isfile(exe):
        raise RuntimeError(f"{exe} is missing after the build")
    return exe


def add_mesh(m, generator, name, form, out):
    """The head with hair cards for the saved project `out`: `<name>.glb` next to it, written
    by `make_strand_mesh` from the cards of the project, then named in the project with the
    tools an MCP client has. The server runs in samples/strands, so the project names its mesh
    by the file name alone and finds it wherever the two are moved together."""
    subprocess.run([generator, f"{out}={form}"], check=True, stdout=subprocess.DEVNULL)
    meshes = m.call("mesh_import", path=f"{name}.glb")["meshes"]
    hair = [mesh["name"] for mesh in meshes if mesh["name"].startswith("Hair_")]
    if not hair:
        raise RuntimeError(f"{name}.glb has no hair meshes")
    m.call("mesh_shading_set", meshes=hair, shading="pbr_hair")


def add_cards(m, cards, material):
    """The cards of one material ID, with their strands and splines."""
    for c in cards:
        r = m.call("card_add", name=c["name"], frame=c["frame"], with_strand=False, material=material)
        cid = r["created"][0]["id"]
        for s in c.get("strands", []):
            add_strand(m, {"kind": "card", "id": cid}, s)
        for sp in c.get("splines", []):
            r = m.call("spline_add", card=cid, name=sp["name"], pts=sp["pts"])
            spid = r["created"][0]["id"]
            for s in sp["strands"]:
                add_strand(m, {"kind": "spline", "id": spid}, s)


def build(m, generator, name, material, spec, form, repo):
    m.call("project_new", ratio=spec["ratio"], orient=spec["orient"], discard_changes=True)
    first = m.call("material_list")["materials"][0]["id"]
    m.call("material_set", ids=[first], props={"name": material})
    # Exports of a sample stay next to it (samples/strands/export/, not in the repository).
    m.call("command", command={"cmd": "bake_set", "props": {"out": "export/"}})
    add_cards(m, spec["cards"], material)
    for more_name, more in spec.get("more", []):
        m.call("material_add", name=more_name, ratio=more["ratio"], orient=more["orient"])
        add_cards(m, more["cards"], more_name)
    out = f"{repo}/samples/strands/{name}.fhs.json"
    m.call("project_save", path=out)
    add_mesh(m, generator, name, form, out)
    if spec.get("hair"):
        # The controls of the hair shader that suit this hair (the others keep their defaults).
        m.call("hair_set", props=spec["hair"])
    m.call("project_save", path=out)
    prev = f"{repo}/target/strand_samples"
    os.makedirs(prev, exist_ok=True)
    # The thumbnail and the first preview show the first material ID.
    m.call("render_preview", channel="shaded", quality="render", size=1024, material=material,
           path=f"{prev}/{name}_shaded.png")
    for more_name, _ in spec.get("more", []):
        m.call("render_preview", channel="shaded", quality="render", size=1024, material=more_name,
               path=f"{prev}/{name}_{more_name}_shaded.png")
    write_thumb(m, f"{repo}/samples/strands/{name}.thumb.png", material)
    return out


def thumbs_of_existing(m, repo):
    """Thumbnails for the projects that are not built here (the two samples with the head)."""
    for name in ("LongHair_A", "LongHair_TwoIDs"):
        m.call("project_open", path=f"{repo}/samples/{name}.fhs.json", discard_changes=True)
        write_thumb(m, f"{repo}/samples/{name}.thumb.png")
        print("thumb", name)


def write_overview(repo):
    """samples/strands/overview.jpg: the thumbnails of all samples with their names, in the
    order of File → Select Sample (the folder itself first, then its subfolders by name)."""
    from PIL import Image, ImageDraw, ImageFont
    root = f"{repo}/samples"
    thumbs = sorted(f for f in os.listdir(root) if f.endswith(".thumb.png"))
    thumbs = [f"{root}/{f}" for f in thumbs]
    for sub in sorted(d for d in os.listdir(root) if os.path.isdir(f"{root}/{d}")):
        thumbs += [f"{root}/{sub}/{f}" for f in sorted(os.listdir(f"{root}/{sub}"), key=str.lower)
                   if f.endswith(".thumb.png")]
    try:
        font = ImageFont.truetype("segoeui.ttf", 12)
    except OSError:
        font = ImageFont.load_default()
    columns, tile, gap, label = 4, 256, 8, 22
    rows_ = -(-len(thumbs) // columns)
    sheet = Image.new("RGB", (gap + columns * (tile + gap), gap + rows_ * (tile + label + gap)), (30, 31, 34))
    draw = ImageDraw.Draw(sheet)
    for i, path in enumerate(thumbs):
        x, y = gap + (i % columns) * (tile + gap), gap + (i // columns) * (tile + label + gap)
        sheet.paste(Image.open(path).convert("RGB"), (x, y))
        title = os.path.basename(path)[:-len(".thumb.png")].removeprefix("Strands_").replace("_", " ")
        draw.text((x + 2, y + tile + 3), title, fill=(214, 216, 220), font=font)
    sheet.save(f"{root}/strands/overview.jpg", quality=88)
    print("overview", len(thumbs))


if __name__ == "__main__":
    args = sys.argv[1:]
    exe = f"{REPO}/target/release/fasthairstrand.exe"
    if args[:1] == ["--exe"]:
        exe, args = os.path.abspath(args[1]).replace("\\", "/"), args[2:]
    generator = None
    if args[:1] == ["--generator"]:
        # An already built make_strand_mesh, when the source tree does not compile just now.
        generator, args = os.path.abspath(args[1]).replace("\\", "/"), args[2:]
    names = args or list(SAMPLES)
    os.makedirs(f"{REPO}/samples/strands", exist_ok=True)
    os.makedirs(f"{REPO}/target/strand_samples", exist_ok=True)
    generator = generator or mesh_generator(REPO)
    # The server runs in the folder of the samples: see add_mesh.
    m = Mcp(exe, f"{REPO}/samples/strands")
    try:
        for n in names:
            material, spec, form = SAMPLES[n]
            print("built", build(m, generator, n, material, spec, form, REPO))
        if not args:
            thumbs_of_existing(m, REPO)
    finally:
        m.close()
    if not args:
        write_overview(REPO)
