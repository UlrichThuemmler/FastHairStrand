"""Seventeen strand samples of one family: strips as they are drawn by hand for hair cards.

Every sample has the same kinds of strip (a full one, one that opens in the middle, an airy
one, a thin one, single hairs, baby hair) for another kind of hair: straight, wavy, curly,
coarse, fine, wet, short. What they share:

- a hair starts thin, is thickest in the middle of its length and thins out to the tip;
- three layers of one colour family per card (a dark back, the body, a few light hairs in
  front), which gives the depth;
- every strip gathers at its own heights and runs loose in between, so that it has thin and
  thick places along its length instead of one width from root to tip;
- thin part strands on custom splines change from one part strand of a strip to another; in
  the thin strip two of them swap sides and cross like an X (`crossing`, `crossers`);
- about a fifth of the hairs of a strip belong to no part strand: long, smooth, rather light
  hairs, each on a slant of its own, which cross the part strands (`loose`);
- a few light hairs leave each strip in long bows (`strays`), and the single hairs are one
  strand each, every one with a bow of its own (`singles`);
- a curl is built from a few part strands that swing together (`ringlet`, `curl`).

Five of them are atlases for one head of hair each, with a building block of their own: part
strands of another tone inside a strip (`streak`), short hairs that stand off wavy hair
(`fuzz`), a lock that rolls in at its end (`hook`, `rolled`), soft waves whose part strands
differ in tone (`soft_waves`) and a lock that fans out into pointed tails (`fan`).

`samples(S, M, keep_in)` returns the entries for the table of tools/build_strand_samples.py,
which builds them through the MCP server like all other samples.
"""
import random


def samples(S, M, keep_in):
    # How far the centres of the part strands leave their even places (Center random).
    RANDOM_CENTRES = 0.45

    def colours(back, body, glint, spec=0.8, var=0.3, pigment=None, grad=None):
        """The colours of the three layers. With `pigment` the colour comes from the pigment of
        the hair instead (colour mode Melanin): `melanin` for back, body and glints (more behind,
        less in front), one `redness` for all, and a grey root tint that darkens the roots;
        `dye` is a colour the pigment is multiplied with, `saturation` below 1 takes colour
        out of it (a brown without a red cast). The two colours stay in the file for
        a program that does not know the pigment yet. `grad` (position, length) places the
        blend from root to tip for all three layers, for an ombre."""
        def one(pair, k, pos, layer):
            pos, length = grad or (pos, 1.0)
            col = dict(colRoot=pair[0], colTip=pair[1], gradPos=pos, gradLen=length, valVar=var, hueVar=0.03,
                       spec=spec * k)
            if pigment:
                col.update(colorMode="melanin", melanin=pigment["melanin"][layer], redness=pigment["redness"],
                           melaninVar=pigment.get("variation", 0.2), tintRoot=pigment.get("root", "#ffffff"),
                           tintTip="#ffffff")
                for key in ("dye", "saturation"):
                    if key in pigment:
                        col[key] = pigment[key]
            return col
        return one(back, 0.6, 0.5, 0), one(body, 1.0, 0.45, 1), one(glint, 1.2, 0.4, 2)

    def thickness(mid, root=0.25, tip=0.1):
        """Thin at the root, thickest in the middle of the length, thin again at the tip."""
        return dict(thickRoot=root, thickTip=tip, thickRand=0.4,
                    thickPts=[{"t": 0.12, "v": mid * 0.7}, {"t": 0.5, "v": mid}, {"t": 0.8, "v": mid * 0.5}])

    def pinch(count, at, strength, reach=0.17):
        """A clump that acts only around one height: the hairs gather into `count` locks there."""
        pts = [{"t": max(at - reach, 0.02), "v": 0.04}, {"t": at, "v": 1.0}, {"t": min(at + reach, 0.98), "v": 0.04}]
        return M("clump", count=count, strength=strength, bias=1, rand=0.35, strengthRoot=0, strengthTip=0.04,
                 strengthPts=pts)

    def pins(rng, locks=(1, 2, 3), strength=(0.5, 0.75)):
        """Two or three heights for one strip, each with its own number of locks."""
        n = rng.choice((2, 3, 3))
        base = (0.3, 0.68) if n == 2 else (0.22, 0.52, 0.82)
        return tuple((rng.choice(locks), h + rng.uniform(-0.07, 0.07), rng.uniform(*strength)) for h in base)

    def join(count, stick):
        """Hairs find together to fine strands: many small clumps. Two modifiers, one that holds
        in the upper part of the length and one in the lower part with other centres, so that
        hairs which run together above part further down and join other hairs there."""
        if count < 1 or stick <= 0:
            return []
        upper = M("clump", count=count, strength=stick, bias=1, rand=0.3, centerRand=1, strengthRoot=0.2,
                  strengthTip=0.05, strengthPts=[{"t": 0.12, "v": 0.9}, {"t": 0.48, "v": 1.0}, {"t": 0.64, "v": 0.15}])
        lower = M("clump", count=max(int(count * 0.6 + 0.5), 1), strength=stick, bias=1, rand=0.3, centerRand=1,
                  strengthRoot=0, strengthTip=0.5, strengthPts=[{"t": 0.42, "v": 0.05}, {"t": 0.62, "v": 1.0},
                                                                {"t": 0.9, "v": 0.85}])
        return [upper, lower]

    def ribbons(count, strength, tone=0.0):
        """The part strands of a strip: a few clumps that hold over the whole length, loosely
        enough that each keeps a width, tighter towards the tip. The centres are even (Center
        random 0), so that the three layers of a card and the clump for the points (below) share
        them; the weak clumps at single heights and the shared noise then move the part strands
        against each other. With `tone` the hairs of a part strand share a part of their
        brightness and hue random (Clump color): the part strands differ in tone."""
        if strength <= 0:
            return []
        return [M("clump", count=max(count, 1), strength=strength, bias=1, rand=0.25, centerRand=RANDOM_CENTRES,
                  strengthRoot=0.5, strengthTip=0.6, colorVar=tone,
                  strengthPts=[{"t": 0.14, "v": 0.5}, {"t": 0.55, "v": 0.56}, {"t": 0.85, "v": 0.58}])]

    def points(count, strength):
        """The ends find together: a clump that acts only in the last third of the length and is
        strongest at the tip, so that a strip ends in a few soft points instead of single hairs.
        It comes after the modifiers that let the hairs wander, or they would open the points again."""
        if strength <= 0:
            return []
        return [M("clump", count=max(count, 1), strength=strength, bias=1, rand=0.2, centerRand=RANDOM_CENTRES,
                  strengthRoot=0, strengthTip=1.0, strengthPts=[{"t": 0.76, "v": 0.0}, {"t": 0.92, "v": 0.6}])]

    def sway(amp=0.035, freq=0.8):
        return M("frizz", amp=amp, freq=freq, tipBias=1.0, shared=1)

    def wander(amp, freq):
        return M("frizz", amp=amp, freq=freq, tipBias=1.2, ampRand=0.6)

    def in_step(look, tip, short=1.0):
        """Where the hairs of a strand start and end, and how long the strand is: (rootEnd,
        tipStart, length). In hair with a clear wave (`step` in its look) the strands of a card
        differ in length (`short`), so that the strip thins out towards its end."""
        if not look["step"]:
            return look["root"], tip - look["ragged"], 1.0
        return look["root"], tip - look["ragged"], round(short * (1 - (86 - tip) / 200), 3)

    def shared_wave(look, phase):
        """The wave all hairs of a strip share. Where it is clear (`step`), it counts its
        periods along the card (Periods per: Card): hairs that start and end at different
        heights and strands of different length then stay in step. Counted along each hair
        they would fall out of step, and the wave would turn into a mesh."""
        amp, freq = look["wave"]
        return M("wave", amp=amp, freq=freq, phase=phase, phaseRand=look["wave_rand"], ampRand=0.3, freqRand=0.02,
                 per=2 if look["step"] else 0)

    def layer(look, name, seed, count, col, mid, pin, spread=0.9, pos=0.5, clumps=7, strength=0.35, tip=86,
              phase=0.0, contain=True, fine=24, short=1.0):
        parts = max(int(clumps * 0.72 + 0.5), 1)
        root, tip_start, length = in_step(look, tip, short)
        mods = [*join(max(fine // 2, 1), look["stick"] * 0.7),
                *ribbons(parts, look["ribbon"], look["streaks"]),
                *[pinch(n, at, k * look["pinch"]) for n, at, k in pin],
                sway(), wander(look["wander"], 0.7), wander(look["frizz"], 3.2),
                M("wave", amp=look["stray"], freq=0.6, phaseRand=1.0, ampRand=0.9, freqRand=0.4)]
        if look["wave"]:
            mods.append(shared_wave(look, phase))
        mods += points(parts, look["tips"])
        if contain:  # without Contain (a part strand on a curve) nothing would hold the flyaways in the card
            mods += [M("flyaway", percent=look["fly"], amp=0.35), keep_in(0.4)]
        return S(name, mods, count=max(int(count * look["density"] + 0.5), 1), seed=seed, pos=pos,
                 spread=spread * look["spread"], rootEnd=root, tipStart=tip_start, length=length,
                 **thickness(mid * look["thick"]), **col)

    def three(look, seed, counts, cols, pin, **kw):
        """The three layers of a strip and its strays. Body and glints are a little shorter
        where the hairs of a strand end together (`in_step`), so that the strip still thins out."""
        (back, body, glint), free = held(look, counts)
        fine = kw.pop("fine", 24)
        return [layer(look, "Back", seed, back, cols[0], 1.5, pin, fine=fine, **kw),
                layer(look, "Body", seed + 4, body, cols[1], 1.5, pin, fine=fine, short=0.95, **kw),
                layer(look, "Glints", seed + 9, glint, cols[2], 1.15, pin, fine=max(fine // 2, 2), short=0.89, **kw),
                loose(look, seed + 17, free, cols, kw.get("spread", 0.9), kw.get("pos", 0.5), kw.get("tip", 86),
                      kw.get("phase", 0.0)),
                strays(look, seed + 14, max(int(counts[1] * 0.08 + 0.5), 3), cols, kw.get("spread", 0.9),
                       kw.get("pos", 0.5))]

    def mix(a, b, k):
        k = min(max(k, 0.0), 1.0)
        pa, pb = (int(a[i:i + 2], 16) for i in (1, 3, 5)), (int(b[i:i + 2], 16) for i in (1, 3, 5))
        return "#" + "".join(f"{int(x + (y - x) * k + 0.5):02x}" for x, y in zip(pa, pb))

    def light(col, k=0.5):
        """The colour of the hairs that lie on top and catch the light: between root and tip
        colour of the given layer at the root, towards white at the tip. Where the colour comes
        from the pigment, the hair has less melanin instead."""
        out = dict(col, colRoot=mix(col["colRoot"], col["colTip"], k), colTip=mix(col["colTip"], "#ffffff", k * 0.4),
                   valVar=0.12)
        if "melanin" in col:
            # A little less melanin (much less turns the hair khaki) and a lighter root tint.
            # A dark root tint is not shade at the roots but the dark part of an ombre: it stays.
            ombre = sum(int(col["tintRoot"][i:i + 2], 16) for i in (1, 3, 5)) < 3 * 128
            out.update(melanin=round(col["melanin"] * (1 - 0.2 * k), 3), melaninVar=0.1,
                       tintRoot=mix(col["tintRoot"], "#ffffff", 0.12 if ombre else 0.5 + k))
        return out

    def held(look, counts):
        """Splits the hairs of a strip: (the hairs of its layers that the part strands hold,
        the number of hairs that run loose). The share of loose hairs is `free` of the look."""
        share = look["free"]
        return tuple(max(int(n * (1 - share) + 0.5), 1) for n in counts), max(int(sum(counts) * share + 0.5), 1)

    def slant(amp, bow=0.0):
        """Every hair gets a slant of its own (modifier Slant): it runs straight to a place up
        to `amp` card widths beside the one it would have reached, and with `bow` in a long arc
        of its own on the way."""
        return M("slant", amount=round(amp, 3), bow=bow)

    def loose(look, seed, count, cols, spread, pos, tip=86, phase=0.0, lean=1.0, contain=True, wave=True):
        """The hairs of a strip that no part strand holds: long, smooth hairs, each on a slant
        and in a long bow of its own, so that they cross the part strands and each other at a
        small angle over a long way. No clump acts on them and they do not wander or fray; in
        wavy hair they swing with the strip. Their colour lies between the body and the light
        hairs, they are thin and lie on top. They start inside the strip and may leave it: the
        card is the frame that holds them (Contain, Frame: Card), with a margin at its edges."""
        root, tip_start, length = in_step(look, tip, 0.97)
        mods = [slant(look["slant"] * lean * 0.6, 0.45)]
        if look["wave"] and wave:
            mods.append(shared_wave(look, phase))
        if contain:
            mods.append(keep_in(0.5, margin=0.12, frame=1))
        return S("Loose", mods, count=max(int(count * look["density"] + 0.5), 1), seed=seed, pos=pos,
                 spread=round(spread * look["spread"] * 0.85, 4), rootEnd=root,
                 tipStart=tip_start if look["step"] else tip - 16, length=length,
                 **thickness(0.95 * look["thick"]), **dict(between(cols[1], cols[2], 0.65), valVar=0.3))

    def between(a, b, k):
        """A colour between those of two layers (0 = `a`, 1 = `b`), also in its pigment."""
        out = dict(b, colRoot=mix(a["colRoot"], b["colRoot"], k), colTip=mix(a["colTip"], b["colTip"], k))
        if "melanin" in b:
            out.update(melanin=round(a["melanin"] + (b["melanin"] - a["melanin"]) * k, 3),
                       tintRoot=mix(a["tintRoot"], b["tintRoot"], k))
        return out

    def strays(look, seed, count, cols, spread, pos):
        """A few hairs that leave the strip and cross it in long bows. Most hairs of a strip run
        calm and nearly parallel; these few carry the movement, as in hair that hangs. They are
        the lightest hairs of the card and lie on top."""
        k = look["loose"]
        # A long bow and a slow noise on it: the noise keeps the bow from being a plain sine.
        mods = [M("wave", amp=0.17 * k, freq=0.45, phaseRand=1.0, ampRand=0.6, freqRand=0.35),
                wander(0.14 * k, 0.9), keep_in(0.5)]
        return S("Strays", mods, count=count, seed=seed, pos=pos, spread=spread * look["spread"], rootEnd=look["root"],
                 tipStart=66, **thickness(1.3 * look["thick"]), **light(cols[2]))

    HALF = (45, 55, 16)  # the hairs of the three layers of one half of the open strip

    def half(look, seed, pos, phase, cols):
        """One half of the open strip: a narrow band that leaves to its side and comes back.
        No Contain here: it would press the bulge back into the band."""
        def one(name, sd, count, col, mid):
            mods = [*join(4, look["stick"] * 0.7), *ribbons(2, look["ribbon"]),
                    M("wave", amp=look["bulge"], freq=0.5, phase=phase, phaseRand=0.03, ampRand=0.35),
                    wander(look["wander"] * 0.4, 0.8), wander(look["frizz"], 3.2),
                    M("wave", amp=look["stray"] * 0.6, freq=0.7, phaseRand=1.0, ampRand=0.9),
                    *points(2, look["tips"]), M("flyaway", percent=look["fly"], amp=0.15)]
            return S(f"{name} {'left' if phase else 'right'}", mods,
                     count=max(int(count * look["density"] + 0.5), 1), seed=sd, pos=pos, spread=0.22,
                     rootEnd=look["root"], tipStart=86 - look["ragged"], **thickness(mid * look["thick"]), **col)
        (back, body, glint), _ = held(look, HALF)
        return [one("Back", seed, back, cols[0], 1.5), one("Body", seed + 4, body, cols[1], 1.5),
                one("Glints", seed + 9, glint, cols[2], 1.15)]

    def open_loose(look, seed, cols):
        """The loose hairs of the open strip, for both halves together: they run through the
        opening and cross it. Half as many as the halves gave up, or the opening would close."""
        return loose(look, seed, held(look, HALF)[1], cols, 0.68 / look["spread"], 0.5, wave=False)

    def baby(look, seed, count, col, length, wave=(0.05, 0.9)):
        return S("Baby", [M("wave", amp=wave[0], freq=wave[1], phaseRand=1.0, ampRand=0.7, freqRand=0.3),
                          M("bend", angle=14, start=0.2, rand=1.0), M("frizz", amp=0.02, freq=5, tipBias=1.5),
                          M("cut", amount=0.45, rand=0.9), keep_in(0.4)],
                 count=count, seed=seed, spread=0.8, length=length, rootEnd=12, tipStart=70,
                 **thickness(1.1 * look["thick"], 0.25, 0.1), **col)

    def singles(look, seed, cols, rng, count=5):
        """Single hairs, one strand each, evenly across the card: every hair swings in a long
        soft bow of its own (its own width, length and direction), and all are light. Each
        strand is as wide as the card, which makes the card the frame of Contain; a clump with a
        flat strength curve puts its one hair at its place (Translate X)."""
        box = 0.92
        wave = look["wave"] or (0.0, 1.0)
        inset = 0.14 + wave[0] * 0.9
        out = []
        for i in range(count):
            pos = inset + (1 - 2 * inset) * i / (count - 1) + rng.uniform(-0.03, 0.03)
            # The two bows and the wave of the hair together stay inside the card.
            amp = max(min(rng.uniform(0.05, 0.15), (min(pos, 1 - pos) - 0.07 - wave[0]) / 1.4), 0.015)
            mods = [M("clump", count=1, strength=1, bias=1, rand=0, strengthRoot=1,
                      translateX=round((pos - 0.5) / (box / 2), 3)),
                    M("wave", amp=round(amp, 3), freq=round(rng.uniform(0.4, 0.85), 2), phase=round(rng.random(), 2),
                      phaseRand=0, ampRand=0),
                    M("wave", amp=round(amp * rng.uniform(0.15, 0.4), 3), freq=round(rng.uniform(1.1, 1.7), 2),
                      phase=round(rng.random(), 2), phaseRand=0, ampRand=0),
                    wander(0.008, 3.0)]
            if look["wave"]:
                mods.append(M("wave", amp=wave[0], freq=wave[1], phase=round(rng.random(), 2), phaseRand=0, ampRand=0))
            mods.append(keep_in(0.4, depth=0.4))
            col = light(cols[2], rng.uniform(0.3, 0.6))
            out.append(S(f"Single {i + 1}", mods, count=1, seed=seed + 3 * i, spread=box, rootEnd=3,
                         tipStart=rng.choice((88, 90, 93)), length=round(rng.uniform(0.9, 1.0), 2),
                         **thickness(1.8 * look["thick"]), **col))
        return out

    def crossing(u0, u1, at, over, end=0.98):
        """A Bezier curve for a part strand that changes sides: it runs down at `u0` (across the
        card, 0-1), leaves around the height `at` and arrives at `u1` within the share `over` of
        the length, then runs on there. It leaves and arrives along the direction of the hair,
        as a few hairs do that slip from one part strand of a lock into its neighbour."""
        a, b = max(at - over / 2, 0.04), min(at + over / 2, end - 0.04)
        k = (b - a) * 0.5
        return [{"u": u0, "v": 0.0, "ou": 0.0, "ov": round(a / 3, 4)},
                {"u": u0, "v": round(a, 4), "iu": 0.0, "iv": round(-a / 3, 4), "ou": 0.0, "ov": round(k, 4)},
                {"u": u1, "v": round(b, 4), "iu": 0.0, "iv": round(-k, 4), "ou": 0.0, "ov": round((end - b) / 3, 4)},
                {"u": u1, "v": end, "iu": 0.0, "iv": round(-(end - b) / 3, 4)}]

    def swing(u, *bows, end=0.98):
        """A Bezier curve for a part strand that stays on its side and sways: `bows` are how far
        it leaves `u` at even heights between root and tip."""
        us = [u, *[u + b for b in bows]]
        n = len(us) - 1
        pts = [(x, end * i / n) for i, x in enumerate(us)]
        out = []
        for i, (x, v) in enumerate(pts):
            a, b = pts[max(i - 1, 0)], pts[min(i + 1, n)]
            k = 6 if 0 < i < n else 3
            du, dv = (b[0] - a[0]) / k, (b[1] - a[1]) / k
            pt = {"u": round(x, 4), "v": round(v, 4)}
            if i > 0:
                pt.update(iu=round(-du, 4), iv=round(-dv, 4))
            if i < n:
                pt.update(ou=round(du, 4), ov=round(dv, 4))
            out.append(pt)
        return out

    def bundle(look, name, seed, count, col, mid, spread, tip=84, phase=None):
        """A few hairs that run together, for a curve: they keep close, wander little and end
        in one point."""
        root, tip_start, length = in_step(look, tip)
        mods = [*ribbons(1, look["ribbon"] * 0.45), sway(0.02), wander(look["wander"] * 0.6, 0.8),
                wander(look["frizz"], 3.2)]
        if look["wave"]:
            mods.append(shared_wave(look, phase or 0.0))
        mods += points(1, look["tips"] * 0.8)
        return S(name, mods, count=max(int(count * look["density"] + 0.5), 2), seed=seed, spread=spread,
                 rootEnd=root, tipStart=tip_start, length=length, **thickness(mid * look["thick"]), **col)

    def crossers(look, seed, cols, rx, lanes, count, hairs=(4, 8), heights=(0.3, 0.7), width=0.12, phase=None,
                 over=(0.32, 0.5), far=True):
        """Thin part strands that change from one lane of a strip to another (`lanes`: places
        across the card where its part strands run). Each is a custom spline with a few light
        hairs on it; where two of them pass each other they cross like an X."""
        out = []
        for k in range(count):
            a, b = rx.sample(range(len(lanes)), 2)
            if not far:  # a short piece: only into the lane next to it
                b = a + 1 if a + 1 < len(lanes) else a - 1
            u0, u1 = lanes[a] + rx.uniform(-0.03, 0.03), lanes[b] + rx.uniform(-0.03, 0.03)
            at, length = rx.uniform(*heights), rx.uniform(*over)
            n, tip = rx.randint(*hairs), rx.choice((78, 84, 88))
            out.append({"name": f"Crossing {k + 1}", "pts": crossing(round(u0, 4), round(u1, 4), at, length),
                        "strands": [bundle(look, f"Cross {k + 1}", seed + 7 * k, n, cols[1], 1.4, width, tip, phase),
                                    bundle(look, f"Cross {k + 1} glints", seed + 7 * k + 3, max(n // 2, 2), cols[2],
                                           1.2, width, tip, phase)]})
        return out

    def streak(look, name, seed, count, tone, pos, width, pin, tip, phase):
        """A part strand of another tone inside a strip, as hair has that is lightened in
        strands or bleached by the sun: a narrow strand of two layers in the lane of one part
        strand, which gathers and swings with the strip. Without Contain: its box is only as
        wide as the part strand and would press the wave flat."""
        one = tuple((1, at, k) for _, at, k in pin)
        kw = dict(spread=width / look["spread"], pos=pos, clumps=1, tip=tip, phase=phase, contain=False)
        return [layer(look, name, seed, count, tone[1], 1.5, one, fine=max(count // 6, 2), short=0.95, **kw),
                layer(look, f"{name} glints", seed + 5, max(count // 3, 2), tone[2], 1.15, one, fine=2, short=0.89,
                      **kw)]

    def strip(look, seed, counts, cols, pin, rx, cross=0, short=False, streaks=(), **kw):
        """A strip: its three layers and its strays, and `cross` thin part strands on curves
        that change between its part strands. `streaks`: (lane, colours, hairs) for part
        strands of another tone. Returns (strands, splines)."""
        spread, pos = kw.get("spread", 0.9) * look["spread"], kw.get("pos", 0.5)
        parts = max(int(kw.get("clumps", 7) * 0.72 + 0.5), 2)
        lanes = [pos + spread * ((i + 0.5) / parts - 0.5) for i in range(parts)]
        if streaks:
            strands = three(look, seed, counts, cols, pin, **kw)
            for i, (lane, tone, n) in enumerate(streaks):
                # Above the three layers, below the loose hairs and the strays.
                strands[3:3] = streak(look, f"Streak {i + 1}", seed + 90 + 11 * i, n, tone, lanes[lane % parts],
                                      spread / parts * 1.15, pin, kw.get("tip", 86), kw.get("phase", 0.0))
            return strands, crossers(look, seed + 70, cols, rx, lanes, cross, phase=kw.get("phase"))
        return (three(look, seed, counts, cols, pin, **kw),
                crossers(look, seed + 70, cols, rx, lanes, cross, phase=kw.get("phase"),
                         **(dict(heights=(0.45, 0.55), over=(0.7, 0.85), far=False, hairs=(3, 5), width=0.09)
                            if short else {})))

    def column(name, x0, x1, y0, y1, strands, splines=()):
        return {"name": name, "frame": {"cx": (x0 + x1) / 2, "cy": (y0 + y1) / 2, "w": x1 - x0, "h": y1 - y0,
                                        "rot": 0}, "strands": strands, "splines": list(splines)}

    def row(name, y0, y1, ratio, strands, splines=()):
        """A horizontal card (root on the left) in a wide document."""
        return {"name": name, "frame": {"cx": ratio / 2, "cy": (y0 + y1) / 2, "w": y1 - y0, "h": ratio, "rot": -90},
                "strands": strands, "splines": list(splines)}

    def thin_strip(look, seed, cols, rx, phase, pin_a, pin_b):
        """The thin strip: two part strands that sway on their sides, and two thinner ones that
        leave them and change sides, so that they cross like an X around the middle of the
        length. Returns (strands, splines)."""
        kw = dict(pos=0.5, clumps=1, strength=0.5, phase=phase, contain=False)

        def part(tag, sd, counts, pin, spread, tip=86):
            out = []
            for name, n, col, mid, k in (("back", counts[0], cols[0], 1.5, 0), ("", counts[1], cols[1], 1.5, 2),
                                         ("glints", counts[2], cols[2], 1.15, 8)):
                out.append(layer(look, f"{tag} {name}".strip(), sd + k, n, col, mid, pin, spread=spread,
                                 fine=max(n // 5, 2), tip=tip, **kw))
            return out
        m = rx.choice((-1, 1))  # which of the two starts on the left
        # How far the middle of a part strand may leave the middle of the card: the part strands
        # have no Contain (it would press them flat on their curves), so their width, the wave
        # of the hair and its wandering must fit between the curve and the edge of the card.
        wave = look["wave"][0] if look["wave"] else 0.0
        reach = 0.5 - 0.04 - (0.1 + wave + look["wander"] + look["stray"] + 0.03)
        base = min(0.2, reach * 0.75)
        k = m * min((reach - base) / 0.09, 1.0)
        a = [k * rx.uniform(lo, hi) for lo, hi in ((0.02, 0.05), (0.05, 0.09), (0.02, 0.08), (-0.04, 0.03))]
        b = [k * rx.uniform(lo, hi) for lo, hi in ((0.02, 0.06), (0.0, 0.05), (-0.06, -0.01), (-0.09, -0.04))]
        ua, ub = 0.5 + m * base, 0.5 - m * base
        at = rx.uniform(0.4, 0.5)
        splines = [
            {"name": "Part A", "pts": swing(ua, *a), "strands": part("A", seed, (12, 20, 3), pin_a, 0.2)},
            {"name": "Part B", "pts": swing(ub, *b), "strands": part("B", seed + 20, (10, 18, 3), pin_b, 0.18, 80)},
            {"name": "A to B", "pts": crossing(round(ua - m * 0.01, 4), round(ub + (b[2] + b[3]) / 2, 4), at,
                                               rx.uniform(0.42, 0.55)),
             "strands": [bundle(look, "A to B", seed + 40, 9, cols[1], 1.5, 0.13, phase=phase),
                         bundle(look, "A to B glints", seed + 42, 4, cols[2], 1.2, 0.13, phase=phase)]},
            {"name": "B to A", "pts": crossing(round(ub + m * 0.01, 4), round(ua + (a[2] + a[3]) / 2, 4),
                                               at + rx.uniform(0.05, 0.14), rx.uniform(0.4, 0.55)),
             "strands": [bundle(look, "B to A", seed + 46, 6, cols[1], 1.5, 0.11, tip=78, phase=phase),
                         bundle(look, "B to A glints", seed + 48, 3, cols[2], 1.2, 0.11, tip=78, phase=phase)]},
        ]
        return [loose(look, seed + 64, 16, cols, 0.5, 0.5, phase=phase, lean=0.7),
                strays(look, seed + 60, 7, cols, 0.75, 0.5)], splines

    def open_crossings(look, seed, cols, rx, phase):
        """The thin part strands of the open strip: they change between its two halves where
        these run close, above and below the opening."""
        out = []
        for k, (side, at) in enumerate(((1, rx.uniform(0.16, 0.24)), (-1, rx.uniform(0.2, 0.3)),
                                        (rx.choice((-1, 1)), rx.uniform(0.74, 0.82)))):
            out.append({"name": f"Crossing {k + 1}",
                        "pts": crossing(round(0.5 - side * 0.09, 4), round(0.5 + side * rx.uniform(0.08, 0.11), 4), at,
                                        rx.uniform(0.26, 0.36)),
                        "strands": [bundle(look, f"Cross {k + 1}", seed + 7 * k, rx.randint(5, 8), cols[2 - k % 2], 1.3,
                                           0.12, tip=rx.choice((80, 86)), phase=phase)]})
        return out

    def strips(look, cols, seed):
        """The six kinds of strip, root on top, in a square document."""
        rng = random.Random(seed)
        rx = random.Random(seed * 31 + 7)
        s = seed * 100
        waves = [rng.random() for _ in range(4)]
        cards = [
            column("Card_Full_Strip", 0.0, 0.2, 0, 1,
                   *strip(look, s + 3, (95, 110, 34), cols, pins(rng), rx, cross=3, phase=waves[0])),
            column("Card_Open_Strip", 0.2, 0.4, 0, 1,
                   half(look, s + 11, 0.42, 0.5, cols) + half(look, s + 31, 0.58, 0.0, cols)
                   + [layer(look, "Cross", s + 47, 12, cols[1], 1.15, pins(rng, (1, 2)), spread=0.7, clumps=2,
                            phase=waves[1], fine=5),
                      open_loose(look, s + 57, cols), strays(look, s + 51, 6, cols, 0.8, 0.5)],
                   open_crossings(look, s + 81, cols, rx, waves[1])),
            column("Card_Airy_Strip", 0.4, 0.58, 0, 1,
                   *strip(look, s + 21, (45, 60, 22), cols, pins(rng, (2, 3)), rx, cross=2, spread=0.85, clumps=4,
                          strength=0.55, tip=78, phase=waves[2], fine=13)),
            column("Card_Thin_Strip", 0.58, 0.72, 0, 1,
                   *thin_strip(look, s + 41, cols, rx, waves[3], pins(rng, (1, 2)), pins(rng, (1,)))),
            column("Card_Single_Strands", 0.72, 0.86, 0, 1, singles(look, s + 53, cols, rx)),
            column("Card_Baby_Hair_A", 0.86, 1.0, 0.0, 0.34,
                   [baby(look, s + 61, 34, cols[1], 0.95), baby(look, s + 63, 10, cols[2], 0.9)]),
            column("Card_Baby_Hair_B", 0.86, 1.0, 0.34, 0.67,
                   [baby(look, s + 65, 20, cols[1], 0.8), baby(look, s + 67, 8, cols[0], 0.9)]),
            column("Card_Baby_Hair_C", 0.86, 1.0, 0.67, 1.0,
                   [baby(look, s + 69, 30, cols[1], 0.9), baby(look, s + 71, 12, cols[2], 0.7)]),
        ]
        return dict(ratio=1, orient="h", cards=cards)

    def ringlet(look, tag, seed, counts, cols, pos, phase, amp, freq, spread=0.22, length=1.0):
        """One part strand of a curl, in three layers: the hairs are drawn together to a band
        below the root and to a point at the tip, and then swing as one (the clump stands before
        the wave, and the hairs share its phase). The strand is as wide as the card, so that the
        card is the frame Contain keeps the curl in; the clump narrows it to `spread` at the
        root already and puts it at `pos` (Translate X).

        The wave counts its periods along the card (see `shared_wave`), so that the part
        strands of a curl, which differ in `length`, keep one wave length."""
        box = 0.96
        root = 1 - spread / box
        curve = [{"t": t, "v": round(root + (1 - root) * share, 3)}
                 for t, share in ((0.18, 0.5), (0.6, 0.66), (0.85, 0.78))]
        out = []
        # The three layers end one after the other, so that the part strand thins out to its point.
        for name, n, col, mid, k, cut in (("back", counts[0], cols[0], 1.5, 0, 1.0),
                                          ("", counts[1], cols[1], 1.5, 4, 0.95),
                                          ("glints", counts[2], cols[2], 1.15, 9, 0.89)):
            if not n:
                continue
            mods = [M("clump", count=1, strength=1.0, bias=1, rand=round(0.3 * spread / box, 3),
                      strengthRoot=round(root, 3),
                      strengthTip=round(root + (1 - root) * (0.7 + 0.3 * look["tips"]), 3), strengthPts=curve,
                      translateX=round((pos - 0.5) / (box / 2), 3)),
                    M("wave", amp=amp, freq=freq, phase=phase, phaseRand=look["wave_rand"] * 0.2, ampRand=0.1,
                      per=2),
                    wander(look["frizz"] * 0.25, 3.2), keep_in(0.3)]
            out.append(S(f"{tag} {name}".strip(), mods, count=max(int(n * look["density"] + 0.5), 1), seed=seed + k,
                         spread=box, length=round(length * cut, 3), rootEnd=0, tipStart=95,
                         **thickness(mid * look["thick"]), **col))
        return out

    def curl_strays(look, seed, count, cols, amp, freq, phase):
        """Loose hairs around a curl: each with its own wave length and phase, some shorter."""
        mods = [M("clump", count=1, strength=0.55, bias=1, rand=0, strengthRoot=1),
                M("wave", amp=amp, freq=freq, phase=phase, phaseRand=0.3, ampRand=0.4, freqRand=0.08, per=2),
                wander(0.02, 3.0), M("cut", amount=0.3, rand=0.9), keep_in(0.3)]
        return S("Strays", mods, count=count, seed=seed, spread=0.96, rootEnd=look["root"], tipStart=70,
                 **thickness(1.2 * look["thick"]), **cols[2])

    def curl_loose(look, seed, count, cols, amp, freq, phase, reach, top):
        """The hairs of a curl that no part strand holds: they start in the band of the curl,
        swing with it and keep a slant of their own, so that they cross its part strands."""
        box = 0.96
        mods = [M("clump", count=1, strength=round(1 - (2 * reach + 0.1) / box, 3), bias=1, rand=0, strengthRoot=1),
                slant(look["slant"] * 0.3, 0.3),
                M("wave", amp=amp, freq=freq, phase=phase, phaseRand=0.05, ampRand=0.2, per=2),
                keep_in(0.3)]
        return S("Loose", mods, count=max(int(count * look["density"] + 0.5), 1), seed=seed, spread=box,
                 length=round(top * 0.93, 3), rootEnd=0, tipStart=95, **thickness(1.1 * look["thick"]),
                 **dict(cols[2], valVar=0.3))

    def curl(look, seed, cols, rx, parts, counts, reach=0.12, strays_=5, top=1.0, tones=None):
        """A curl of a few part strands that swing together: `parts` are (place across the card
        relative to the middle in units of `reach`, phase, share of the hairs). Every part has a
        slightly different wave length and width of swing, so the part strands lie on each other
        at the root and come apart towards the tips. `tones`: colours per part strand, in turn,
        where the part strands differ in tone."""
        amp, freq = look["wave"]
        base = rx.random()
        out = []
        # Half the share of straight hair: around a curl loose hairs soon read as a veil.
        counts, free = held(dict(look, free=look["free"] / 2), counts)
        for i, (place, phase, share) in enumerate(parts):
            n = tuple(int(c * share + 0.5) for c in counts)
            out += ringlet(look, "ABCDEF"[i], seed + 20 * i, n, tones[i % len(tones)] if tones else cols,
                           0.5 + place * reach, base + phase,
                           amp * rx.uniform(0.88, 1.08), freq * rx.uniform(0.985, 1.015),
                           spread=0.14 + 0.1 * share, length=top * rx.uniform(0.86, 1.0))
        out.append(curl_loose(look, seed + 140, max(int(free * sum(p[2] for p in parts) + 0.5), 2), cols, amp,
                              freq, base + sum(p[1] for p in parts) / len(parts), reach, top))
        if strays_:
            out.append(curl_strays(look, seed + 150, strays_, cols, amp, freq, base))
        return out

    def curls(look, cols, seed):
        """The six kinds of strip for curly hair: every curl is built from a few part strands
        instead of one strand whose hairs share a wave."""
        rx = random.Random(seed * 31 + 7)
        s = seed * 100
        amp, freq = look["wave"]
        tight = (0.07, freq * 0.75)
        cards = [
            column("Card_Full_Strip", 0.0, 0.2, 0, 1,
                   curl(look, s + 3, cols, rx, ((-1, 0.0, 1.0), (0, 0.06, 0.8), (1, 0.12, 1.0)), (40, 54, 12),
                        strays_=5)),
            column("Card_Open_Strip", 0.2, 0.4, 0, 1,
                   curl(look, s + 11, cols, rx, ((-0.5, 0.0, 1.0), (0.5, 0.5, 1.0)), (36, 48, 10), strays_=4)),
            column("Card_Airy_Strip", 0.4, 0.58, 0, 1,
                   curl(look, s + 21, cols, rx, ((-0.8, 0.0, 1.0), (0.8, 0.1, 0.8)), (18, 28, 8),
                        strays_=6, top=0.94)),
            column("Card_Thin_Strip", 0.58, 0.72, 0, 1,
                   curl(look, s + 41, cols, rx, ((-0.6, 0.0, 1.0), (0.6, 0.3, 0.7)), (10, 18, 5), strays_=3)),
            column("Card_Single_Strands", 0.72, 0.86, 0, 1, singles(look, s + 53, cols, rx)),
            column("Card_Baby_Hair_A", 0.86, 1.0, 0.0, 0.34,
                   [baby(look, s + 61, 34, cols[1], 0.95, tight), baby(look, s + 63, 10, cols[2], 0.9, tight)]),
            column("Card_Baby_Hair_B", 0.86, 1.0, 0.34, 0.67,
                   [baby(look, s + 65, 20, cols[1], 0.8, tight), baby(look, s + 67, 8, cols[0], 0.9, tight)]),
            column("Card_Baby_Hair_C", 0.86, 1.0, 0.67, 1.0,
                   [baby(look, s + 69, 30, cols[1], 0.9, tight), baby(look, s + 71, 12, cols[2], 0.7, tight)]),
        ]
        return dict(ratio=1, orient="h", cards=cards)

    def rows(look, cols, seed):
        """Five strips, root on the left, in a 2:1 document: long hair with room for its length."""
        rng = random.Random(seed)
        rx = random.Random(seed * 31 + 7)
        s = seed * 100
        cards = [
            row("Card_Full_Strip", 0.0, 0.26, 2,
                *strip(look, s + 3, (110, 130, 40), cols, pins(rng), rx, cross=3, phase=rng.random())),
            row("Card_Wide_Strip", 0.26, 0.5, 2,
                *strip(look, s + 13, (80, 100, 30), cols, pins(rng, (2, 3)), rx, cross=2, spread=0.88, clumps=5,
                       phase=rng.random(), fine=20)),
            row("Card_Airy_Strip", 0.5, 0.7, 2,
                *strip(look, s + 21, (45, 60, 22), cols, pins(rng, (2, 3)), rx, cross=2, spread=0.85, clumps=4,
                       strength=0.55, tip=78, phase=rng.random(), fine=13)),
            row("Card_Thin_Strip", 0.7, 0.86, 2,
                *thin_strip(look, s + 41, cols, rx, rng.random(), pins(rng, (1, 2)), pins(rng, (1,)))),
            row("Card_Single_Strands", 0.86, 1.0, 2, singles(look, s + 53, cols, rx)),
        ]
        return dict(ratio=2, orient="h", cards=cards)

    def pieces(look, cols, seed):
        """Eight short pieces in two rows, for short and layered cuts."""
        rng = random.Random(seed)
        rx = random.Random(seed * 31 + 7)
        s = seed * 100
        cards = []
        kinds = [("Full", (70, 85, 26), 0.9, 6, 18), ("Medium", (50, 62, 20), 0.85, 4, 13),
                 ("Airy", (30, 40, 14), 0.8, 3, 9), ("Thin", (14, 22, 8), 0.5, 2, 5)]
        for r in range(2):
            for c, (name, counts, spread, clumps, fine) in enumerate(kinds):
                length = rng.uniform(0.7, 1.0)
                strands, splines = strip(look, s + 3 + 20 * (r * 4 + c), counts, cols, pins(rng, (1, 2)), rx,
                                         cross=1 if c < 2 else 0, short=True, spread=spread, clumps=clumps,
                                         tip=80, phase=rng.random(), fine=fine)
                for strand in strands + [st for sp in splines for st in sp["strands"]]:
                    strand["props"]["length"] = round(strand["props"].get("length", 1.0) * length, 3)
                cards.append(column(f"Card_{name}_{'AB'[r]}", c * 0.25, (c + 1) * 0.25, r * 0.5, (r + 1) * 0.5, strands,
                                    splines))
        return dict(ratio=1, orient="h", cards=cards)

    def through(nodes, w, h):
        """A Bezier curve through `nodes` (u, v): at every node it runs along the line between
        its neighbours, and its handles are a third of the pieces before and after. Lengths are
        measured in document units (card `w` wide and `h` long), so that a tight turn keeps
        short handles next to a long straight piece."""
        pts = [(u * w, v * h) for u, v in nodes]
        n = len(pts) - 1
        out = []
        for i, (x, y) in enumerate(pts):
            a, b = pts[max(i - 1, 0)], pts[min(i + 1, n)]
            d = ((b[0] - a[0]) ** 2 + (b[1] - a[1]) ** 2) ** 0.5 or 1.0
            tx, ty = (b[0] - a[0]) / d, (b[1] - a[1]) / d
            pt = {"u": round(x / w, 4), "v": round(y / h, 4)}
            if i > 0:
                k = ((x - a[0]) ** 2 + (y - a[1]) ** 2) ** 0.5 / 3
                pt.update(iu=round(-tx * k / w, 4), iv=round(-ty * k / h, 4))
            if i < n:
                k = ((b[0] - x) ** 2 + (b[1] - y) ** 2) ** 0.5 / 3
                pt.update(ou=round(tx * k / w, 4), ov=round(ty * k / h, 4))
            out.append(pt)
        return out

    def across(look, seed, cols, count=8):
        """A card of a few long hairs that lie across the others: each in a long bow of its own
        and on a slant, as the lost hairs on top of smooth hair."""
        def some(name, sd, n, tip):
            mods = [M("wave", amp=0.12, freq=0.5, phaseRand=1.0, ampRand=0.6, freqRand=0.35), slant(0.45, 0.7),
                    keep_in(0.5, depth=0.3)]
            return S(name, mods, count=n, seed=sd, spread=0.9, rootEnd=25, tipStart=tip,
                     **thickness(1.4 * look["thick"]), **light(cols[2], 0.4))
        return [some("Across", seed, count, 70), some("Across short", seed + 6, max(count // 2, 2), 40)]

    def sleek(look, cols, hi, lo, seed):
        """Smooth, dense hair that falls in one soft bow: two full strips with part strands of
        a lighter and a darker tone (`hi`, `lo`), an airy and a thin strip, single hairs, and a
        card of long hairs that lie across."""
        rng = random.Random(seed)
        rx = random.Random(seed * 31 + 7)
        s = seed * 100
        waves = [rng.random() for _ in range(4)]
        cards = [
            column("Card_Full_Strip", 0.0, 0.22, 0, 1,
                   *strip(look, s + 3, (125, 145, 40), cols, pins(rng), rx, cross=2, phase=waves[0], clumps=8,
                          streaks=((1, hi, 26), (4, hi, 20), (2, lo, 24)))),
            column("Card_Dense_Strip", 0.22, 0.42, 0, 1,
                   *strip(look, s + 13, (95, 115, 32), cols, pins(rng), rx, cross=2, phase=waves[1], spread=0.88,
                          clumps=6, fine=20, streaks=((0, lo, 20), (2, hi, 24)))),
            column("Card_Airy_Strip", 0.42, 0.6, 0, 1,
                   *strip(look, s + 21, (45, 60, 22), cols, pins(rng, (2, 3)), rx, cross=2, spread=0.85, clumps=4,
                          strength=0.55, tip=78, phase=waves[2], fine=13, streaks=((1, hi, 14),))),
            column("Card_Thin_Strip", 0.6, 0.74, 0, 1,
                   *thin_strip(look, s + 41, cols, rx, waves[3], pins(rng, (1, 2)), pins(rng, (1,)))),
            column("Card_Single_Strands", 0.74, 0.87, 0, 1, singles(look, s + 53, cols, rx)),
            column("Card_Hairs_Across", 0.87, 1.0, 0, 1, across(look, s + 61, cols)),
        ]
        return dict(ratio=1, orient="h", cards=cards)

    def fuzz(look, seed, cols, spread, pos, rx, groups=5, hairs=7):
        """Short hairs that stand off the surface of a strip: one strand whose roots lie all
        over its length (Root zone up to 80 %) and whose hairs are short (Length Cut, Max
        length), each on a slant and in an arc of its own, light and thin."""
        mods = [slant(0.24, 0.8), M("frizz", amp=0.012, freq=3, tipBias=1.2),
                M("cut", amount=0.0, rand=0.75, maxLen=round(rx.uniform(0.2, 0.26), 3)), keep_in(0.4)]
        return [S("Fuzz", mods, count=groups * hairs, seed=seed, pos=pos, spread=spread * look["spread"],
                  rootEnd=80, tipStart=100, **thickness(0.9 * look["thick"], 0.2, 0.08), **light(cols[2], 0.5))]

    def glossy_waves(look, cols, hi, seed):
        """Wavy hair with a surface that frays: the six kinds of strip, part strands of a
        lighter tone, and short hairs that stand off (`fuzz`); three cards of such short hairs
        instead of baby hair."""
        rng = random.Random(seed)
        rx = random.Random(seed * 31 + 7)
        s = seed * 100
        waves = [rng.random() for _ in range(4)]

        def with_fuzz(pair, sd, spread, groups, hairs):
            return pair[0] + fuzz(look, sd, cols, spread, 0.5, rx, groups, hairs), pair[1]
        tight = (0.06, 1.6)
        cards = [
            column("Card_Full_Strip", 0.0, 0.2, 0, 1,
                   *with_fuzz(strip(look, s + 3, (95, 110, 34), cols, pins(rng), rx, cross=3, phase=waves[0],
                                    streaks=((1, hi, 24), (3, hi, 18))), s + 200, 0.8, 6, 8)),
            column("Card_Open_Strip", 0.2, 0.4, 0, 1,
                   half(look, s + 11, 0.42, 0.5, cols) + half(look, s + 31, 0.58, 0.0, cols)
                   + [layer(look, "Cross", s + 47, 12, cols[1], 1.15, pins(rng, (1, 2)), spread=0.7, clumps=2,
                            phase=waves[1], fine=5),
                      open_loose(look, s + 57, cols), strays(look, s + 51, 6, cols, 0.8, 0.5)]
                   + fuzz(look, s + 240, cols, 0.6, 0.5, rx, 4, 6),
                   open_crossings(look, s + 81, cols, rx, waves[1])),
            column("Card_Airy_Strip", 0.4, 0.58, 0, 1,
                   *with_fuzz(strip(look, s + 21, (45, 60, 22), cols, pins(rng, (2, 3)), rx, cross=2, spread=0.85,
                                    clumps=4, strength=0.55, tip=78, phase=waves[2], fine=13,
                                    streaks=((0, hi, 14),)), s + 280, 0.75, 5, 6)),
            column("Card_Thin_Strip", 0.58, 0.72, 0, 1,
                   *thin_strip(look, s + 41, cols, rx, waves[3], pins(rng, (1, 2)), pins(rng, (1,)))),
            column("Card_Single_Strands", 0.72, 0.86, 0, 1, singles(look, s + 53, cols, rx)),
            column("Card_Fuzz_A", 0.86, 1.0, 0.0, 0.34,
                   [baby(look, s + 61, 30, light(cols[2], 0.3), 0.95, tight),
                    baby(look, s + 63, 12, cols[1], 0.9, tight)]),
            column("Card_Fuzz_B", 0.86, 1.0, 0.34, 0.67,
                   [baby(look, s + 65, 18, light(cols[2], 0.3), 0.8, tight),
                    baby(look, s + 67, 6, cols[1], 0.9, tight)]),
            column("Card_Fuzz_C", 0.86, 1.0, 0.67, 1.0,
                   [baby(look, s + 69, 9, light(cols[2], 0.4), 0.9, tight),
                    baby(look, s + 71, 4, cols[2], 0.7, tight)]),
        ]
        return dict(ratio=1, orient="h", cards=cards)

    def hook(top, down, start, radius, turn, side, w, shrink=0.55):
        """The nodes of a lock that hangs and rolls in at its end: from `top` (across the card)
        it sways to `down`, and at the height `start` it turns by `turn` degrees to the side
        `side` (1 = right, -1 = left) on a spiral that begins with `radius` (in document units)
        and narrows to the share `shrink` of it. `w`: width of the card."""
        from math import cos, radians, sin
        nodes = []
        for i in range(4):
            t = i / 3
            nodes.append((top + (down - top) * t * t * (3 - 2 * t), start * t))
        centre = down * w + side * radius
        steps = max(int(turn / 40 + 0.5), 2)
        for i in range(1, steps + 1):
            a = radians(turn * i / steps)
            r = radius * (1 - (1 - shrink) * i / steps)
            nodes.append(((centre - side * r * cos(a)) / w, start + r * sin(a)))
        return nodes

    def rolled(look, tag, seed, counts, cols, width, w, parts=3, halo=12, around=0.3):
        """The strands of a lock on a curve that rolls in: three layers whose hairs run together
        towards the tip, so that the lock is narrow before the curve turns tightly (a strand on
        a curve is laid out across it, and hairs further inside than the turn is wide would
        fold over); a layer of loose hairs; and a few fine hairs that follow the lock at a
        distance (`halo`). Amplitudes are in card widths: `w` scales them to the card."""
        k = 0.2 / w
        (back, body, glint), free = held(look, counts)
        out = []
        for name, n, col, mid, sd, cut in (("back", back, cols[0], 1.5, 0, 100), ("", body, cols[1], 1.5, 4, 96),
                                           ("glints", glint, cols[2], 1.15, 9, 90)):
            mods = [*join(max(n // 8, 2), look["stick"] * 0.7), *ribbons(parts, look["ribbon"]),
                    M("clump", count=1, strength=1.0, bias=1, rand=0.3, strengthRoot=0, strengthTip=0.82,
                      strengthPts=[{"t": 0.4, "v": 0.2}, {"t": 0.7, "v": 0.5}]),
                    sway(0.02 * k), wander(look["wander"] * 0.5 * k, 0.8), wander(look["frizz"] * k, 3.2)]
            out.append(S(f"{tag} {name}".strip(), mods, count=max(int(n * look["density"] + 0.5), 2), seed=seed + sd,
                         spread=width, rootEnd=look["root"], tipStart=cut - 7, length=cut / 100,
                         **thickness(mid * look["thick"]), **col))
        out.append(S(f"{tag} loose", [M("clump", count=1, strength=1.0, bias=1, rand=0.5, strengthRoot=0,
                                         strengthTip=0.8, strengthPts=[{"t": 0.45, "v": 0.2}]),
                                       slant(look["slant"] * 0.4 * min(k, 1.0))],
                     count=max(int(free * look["density"] + 0.5), 2), seed=seed + 17, spread=width,
                     rootEnd=look["root"], tipStart=74, length=0.97, **thickness(1.1 * look["thick"]),
                     **dict(light(cols[2], 0.1), valVar=0.3)))
        if halo:
            # These hairs have no Contain: in a narrow card they sway and slant less.
            kh = min(k, 1.2)
            out.append(S(f"{tag} halo", [M("wave", amp=0.04 * kh, freq=0.6, phaseRand=1.0, ampRand=0.7, freqRand=0.4),
                                         slant(0.15 * kh), M("cut", amount=0.35, rand=0.9)],
                         count=halo, seed=seed + 23, spread=around, rootEnd=30, tipStart=80,
                         **thickness(0.9 * look["thick"]), **light(cols[2], 0.35)))
        return out

    def bent(look, tag, seed, counts, cols, pos, width, w, angle, start, tighten, parts=2):
        """A lock that rolls in at its end without a custom spline: the strands of the lock in
        the card, bent by the modifier Bend from `start` to the tip by `angle` degrees, with
        `tighten` above 0 so that the turn gets tighter towards the tip. The hairs run together
        before the bend begins (a bent strand keeps its width across the arc, and hairs further
        inside than the turn is wide would fold over). Contain with the card as its frame holds
        the roll inside the card. Returns the strands."""
        k = 0.2 / w
        (back, body, glint), free = held(look, counts)
        roll = [M("bend", angle=angle, start=start, end=1.0, rand=0.06, tighten=tighten),
                keep_in(0.3, margin=0.08, frame=1)]
        out = []
        for name, n, col, mid, sd, cut in (("back", back, cols[0], 1.5, 0, 100), ("", body, cols[1], 1.5, 4, 96),
                                           ("glints", glint, cols[2], 1.15, 9, 90)):
            mods = [*join(max(n // 8, 2), look["stick"] * 0.7), *ribbons(parts, look["ribbon"], look["streaks"]),
                    M("clump", count=1, strength=1.0, bias=1, rand=0.3, strengthRoot=0, strengthTip=0.84,
                      strengthPts=[{"t": 0.4, "v": 0.2}, {"t": round(start, 3), "v": 0.55}]),
                    sway(0.02 * k), wander(look["wander"] * 0.5 * k, 0.8), wander(look["frizz"] * k, 3.2), *roll]
            out.append(S(f"{tag} {name}".strip(), mods, count=max(int(n * look["density"] + 0.5), 2), seed=seed + sd,
                         pos=pos, spread=width, rootEnd=look["root"], tipStart=cut - 7, length=cut / 100,
                         **thickness(mid * look["thick"]), **col))
        out.append(S(f"{tag} loose", [M("clump", count=1, strength=1.0, bias=1, rand=0.5, strengthRoot=0,
                                         strengthTip=0.75, strengthPts=[{"t": 0.45, "v": 0.2}]),
                                       slant(look["slant"] * 0.3 * min(k, 1.0), 0.4), *roll],
                     count=max(int(free * look["density"] + 0.5), 2), seed=seed + 17, pos=pos, spread=width,
                     rootEnd=look["root"], tipStart=74, length=0.97, **thickness(1.0 * look["thick"]),
                     **dict(between(cols[1], cols[2], 0.65), valVar=0.3)))
        return out

    def ombre_curl(look, cols, seed):
        """Locks that roll in at their ends, for hair whose colour changes towards the tips: a
        dense strip for the layers close to the head, a full lock, one that rolls in the other
        way with a wider turn, an airy one that only flicks, a thin one, and single hairs. The
        full and the thin lock lie on custom splines (`hook`, `rolled`), the other two roll in
        by the modifier Bend (`bent`)."""
        rng = random.Random(seed)
        rx = random.Random(seed * 31 + 7)
        s = seed * 100
        # name, left and right edge, the curve (see `hook`), hairs per layer, width of the lock, its
        # part strands, the fine hairs around it and the width of the band they start in
        kinds = [("Card_Full_Curl", 0.2, 0.44, (0.5, 0.7, 0.85, 0.06, 250, -1, 0.55), (85, 110, 30), 0.4, 3, 14, 0.18),
                 ("Card_Open_Curl", 0.44, 0.64, (0.5, 0.32, 0.8, 0.042, 160, 1, 0.75), (55, 70, 22), 0.4, 2, 12, 0.16),
                 ("Card_Airy_Curl", 0.64, 0.79, (0.45, 0.66, 0.85, 0.034, 110, -1, 0.8), (24, 34, 12), 0.34, 2, 9, 0.1),
                 ("Card_Thin_Curl", 0.79, 0.9, (0.55, 0.36, 0.88, 0.022, 215, 1, 0.6), (10, 16, 6), 0.3, 1, 6, 0.12)]
        # The locks that roll in by Bend: where the lock hangs across the card, the angle (above
        # 0: to the right), where the bend starts and how much it tightens.
        BENT = {"Card_Open_Curl": (0.36, 170, 0.74, 0.6), "Card_Airy_Curl": (0.62, -120, 0.78, 0.5)}
        cards = [column("Card_Base_Strip", 0.0, 0.2, 0, 1,
                        *strip(look, s + 203, (95, 110, 34), cols, pins(rng), rx, cross=2))]
        for i, (name, x0, x1, curve, counts, width, parts, halo, around) in enumerate(kinds):
            w = x1 - x0
            if name in BENT:
                # Two of the four roll in by the modifier Bend instead of on a curve.
                pos, angle, start, tighten = BENT[name]
                cards.append(column(name, x0, x1, 0, 1, bent(look, "Lock", s + 3 + 30 * i, counts, cols, pos, width,
                                                             w, angle, start, tighten, parts)))
                continue
            pts = through(hook(*curve[:6], w, curve[6]), w, 1.0)
            strands = rolled(look, "Lock", s + 3 + 30 * i, counts, cols, width, w, parts, halo, around)
            cards.append(column(name, x0, x1, 0, 1, [], [{"name": "Roll", "pts": pts, "strands": strands}]))
        cards.append(column("Card_Single_Strands", 0.9, 1.0, 0, 1, singles(look, s + 153, cols, rx, count=3)))
        return dict(ratio=1, orient="h", cards=cards)

    def soft_waves(look, tones, seed):
        """Hair in large soft waves whose part strands differ in tone: every strip is built
        from part strands that swing together (`curl`), each in one of the `tones` in turn.
        Two wide strips for the layers close to the head, then an open, an airy and a thin
        one, and single hairs."""
        rx = random.Random(seed * 31 + 7)
        s = seed * 100
        cols = tones[0]
        cards = [
            column("Card_Full_Strip", 0.0, 0.25, 0, 1,
                   curl(look, s + 3, cols, rx, ((-2, 0.0, 0.8), (-1, 0.05, 1.0), (0, 0.1, 0.9), (1, 0.15, 1.0),
                                                (2, 0.2, 0.8)), (30, 40, 10), reach=0.125, strays_=6, tones=tones)),
            column("Card_Wide_Strip", 0.25, 0.45, 0, 1,
                   curl(look, s + 61, cols, rx,
                        ((-1.5, 0.0, 0.9), (-0.5, 0.06, 1.0), (0.5, 0.12, 0.8), (1.5, 0.2, 0.9)), (30, 40, 10),
                        reach=0.11, strays_=5, tones=tones[1:] + tones[:1])),
            column("Card_Open_Strip", 0.45, 0.6, 0, 1,
                   curl(look, s + 11, cols, rx, ((-0.6, 0.0, 1.0), (0.6, 0.5, 1.0)), (36, 48, 12), strays_=5,
                        tones=tones[::-1])),
            column("Card_Airy_Strip", 0.6, 0.74, 0, 1,
                   curl(look, s + 21, cols, rx, ((-0.8, 0.0, 1.0), (0.8, 0.1, 0.8)), (18, 28, 8), strays_=6, top=0.94,
                        tones=tones[1:] + tones[:1])),
            column("Card_Thin_Strip", 0.74, 0.86, 0, 1,
                   curl(look, s + 41, cols, rx, ((-0.6, 0.0, 1.0), (0.6, 0.3, 0.7)), (10, 18, 5), strays_=3,
                        tones=tones)),
            column("Card_Single_Strands", 0.86, 1.0, 0, 1, singles(look, s + 53, tones[1], rx)),
        ]
        return dict(ratio=1, orient="h", cards=cards)

    def tail(look, tag, seed, counts, cols, width, k):
        """The strands of one pointed part strand on a curve: three layers that end one after
        the other, their hairs drawn together more and more, so that the part strand runs out
        in one long point."""
        out = []
        for name, n, col, mid, sd, cut in (("back", counts[0], cols[0], 1.5, 0, 100),
                                           ("", counts[1], cols[1], 1.5, 4, 95),
                                           ("glints", counts[2], cols[2], 1.15, 9, 88)):
            if not n:
                continue
            mods = [M("clump", count=1, strength=1.0, bias=1, rand=0.3, strengthRoot=0.1, strengthTip=0.98,
                      strengthPts=[{"t": 0.25, "v": 0.45}, {"t": 0.55, "v": 0.82}]),
                    sway(0.015 * k), wander(look["wander"] * 0.4 * k, 0.8), wander(look["frizz"] * k, 3.2)]
            out.append(S(f"{tag} {name}".strip(), mods, count=max(int(n * look["density"] + 0.5), 2), seed=seed + sd,
                         spread=width, rootEnd=look["root"], tipStart=cut - 22, length=cut / 100,
                         **thickness(mid * look["thick"]), **col))
        return out

    def fan(look, seed, cols, rx, w, count, counts, root=0.28, tips=0.86, crown=(60, 75, 20), short=0.6):
        """A lock that is closed at the root and fans out into `count` pointed part strands
        with gaps between them. Every part strand is a custom spline of its own: all start
        side by side in a band `root` wide (card widths) and run apart to places across `tips`,
        each with a sway and a length of its own and a tip that flicks to one side. A short
        strand in the card closes the lock at the root (`crown`), and a layer of loose hairs
        fans out with the part strands. Returns (strands, splines)."""
        k = 0.2 / w
        splines = []
        order = list(range(count))
        ends = [rx.uniform(short, 0.97) for _ in order]
        ends[rx.randrange(count)] = 0.97
        for i in order:
            place = (i + 0.5) / count - 0.5
            u0 = 0.5 + place * root + rx.uniform(-0.01, 0.01)
            # The tips may change places with their neighbours: part strands then cross.
            u1 = 0.5 + place * tips + rx.uniform(-0.7, 0.7) * tips / count
            end, d = ends[i], u1 - u0
            # How far a part strand sways: about 3.5 % of the document, whatever the card is wide.
            reach = min(0.035 / w, 0.16)
            bow = [rx.uniform(-reach, reach) for _ in range(3)]
            flick = rx.choice((-1, 1)) * rx.uniform(0.8, 1.6) * reach
            # Before the tip turns to one side the part strand leans to the other.
            bow[2] = -flick * rx.uniform(0.3, 0.7)
            edge = 0.07 + 0.007 / w  # room for the width of the part strand, more in a narrow card
            clip = lambda u: min(max(u, edge), 1 - edge)  # noqa: E731
            nodes = [(u0, 0.0), (u0 + 0.08 * d + bow[0] * 0.3, 0.26 * end), (clip(u0 + 0.42 * d + bow[1]), 0.56 * end),
                     (clip(u0 + 0.84 * d + bow[2]), 0.83 * end), (clip(u1 + flick), end)]
            share = rx.uniform(0.7, 1.15)
            n = tuple(int(c * share + 0.5) for c in counts)
            splines.append({"name": f"Tail {i + 1}", "pts": through(nodes, w, 1.0),
                            "strands": tail(look, f"Tail {i + 1}", seed + 13 * i, n, cols,
                                            round(root / count * rx.uniform(2.0, 2.6), 3), k)})
        strands = []
        (back, body, glint), free = held(look, crown)
        for name, n, col, mid, sd in (("back", back, cols[0], 1.5, 0), ("", body, cols[1], 1.5, 4),
                                      ("glints", glint, cols[2], 1.15, 9)):
            if not sum(crown):
                break
            mods = [*join(max(n // 6, 2), look["stick"] * 0.7), *ribbons(max(count // 2, 2), look["ribbon"] * 0.8),
                    sway(0.02 * k), wander(look["wander"] * 0.5 * k, 0.8), keep_in(0.4)]
            strands.append(S(f"Crown {name}".strip(), mods, count=max(int(n * look["density"] + 0.5), 2),
                             seed=seed + 300 + sd, spread=root + 0.06, length=0.42, rootEnd=look["root"], tipStart=30,
                             **thickness(mid * look["thick"]), **col))
        # The loose hairs fan out as the part strands do (Tip spread) and have no Contain:
        # its frame would be the narrow band they start in.
        total = sum(crown) + sum(counts) * count
        strands.append(S("Loose", [slant(look["slant"] * 0.3 * k),
                                   M("wave", amp=0.05 * k, freq=0.5, phaseRand=1.0, ampRand=0.7, freqRand=0.4),
                                   M("cut", amount=0.4, rand=0.9)],
                         count=max(int(total * look["free"] * 0.22 * look["density"] + 0.5), 2), seed=seed + 317,
                         spread=root, fan=round(tips / root * 0.9, 3), rootEnd=look["root"], tipStart=70,
                         **thickness(1.1 * look["thick"]), **dict(light(cols[2], 0.1), valVar=0.3)))
        return strands, splines

    def clump_fan(look, seed, cols, w, count, hairs, root=0.3, tips=0.86, crown=(34, 44, 12)):
        """A lock that fans out, from one strand and one clump instead of a curve per part
        strand: the strand fans out (Tip spread), and its clump has as many centres as the lock
        has part strands. A strength curve that rises to 1 gathers each part strand to a
        point; Length random ends each at its own length, Clump sway lets each sway on its own
        way, Curve random lets each gather at its own height, and Clump color gives each its
        own tone. Contain with the card as its frame holds the fan inside the card. Returns
        (strands, no splines)."""
        k = 0.2 / w
        mods = [M("clump", count=count, strength=1.0, bias=1, rand=0.3, centerRand=0.35, strengthRoot=0.1,
                  strengthTip=0.98, strengthPts=[{"t": 0.25, "v": 0.45}, {"t": 0.55, "v": 0.82}],
                  lengthRand=0.45, curveRand=0.4, wander=round(0.085 / w, 3), wanderFreq=1.7, colorVar=0.6),
                sway(0.015 * k), wander(look["frizz"] * k, 3.2), keep_in(0.4, margin=0.1, frame=1)]
        col = dict(cols[1], valVar=0.55)
        if "melanin" in col:
            col["melaninVar"] = 0.5
        strands = [S("Fan", mods, count=hairs, seed=seed, spread=root, fan=round(tips / root, 3),
                     rootEnd=look["root"], tipStart=80, **thickness(1.5 * look["thick"]), **col)]
        (back, body, glint), _ = held(look, crown)
        for name, n, c, mid, sd in (("back", back, cols[0], 1.5, 0), ("", body, cols[1], 1.5, 4),
                                    ("glints", glint, cols[2], 1.15, 9)):
            mods = [*join(max(n // 6, 2), look["stick"] * 0.7), *ribbons(max(count // 2, 2), look["ribbon"] * 0.8),
                    sway(0.02 * k), wander(look["wander"] * 0.5 * k, 0.8), keep_in(0.4)]
            strands.append(S(f"Crown {name}".strip(), mods, count=max(int(n * look["density"] + 0.5), 2),
                             seed=seed + 300 + sd, spread=root + 0.06, length=0.42, rootEnd=look["root"], tipStart=30,
                             **thickness(mid * look["thick"]), **c))
        strands.append(S("Loose", [slant(look["slant"] * 0.3 * k, 0.5), M("cut", amount=0.4, rand=0.9),
                                   keep_in(0.4, margin=0.1, frame=1)],
                         count=max(int(hairs * look["free"] * 0.3 + 0.5), 2), seed=seed + 317, spread=root,
                         fan=round(tips / root * 0.9, 3), rootEnd=look["root"], tipStart=70,
                         **thickness(1.0 * look["thick"]), **dict(between(cols[1], cols[2], 0.65), valVar=0.3)))
        return strands, []

    def fanned(look, cols, seed):
        """Hair whose ends fan out into single pointed part strands: a dense strip for the
        layers close to the head, fans of ten, six and three part strands, and single hairs.
        The full fan has a custom spline per part strand (`fan`), the other two are one strand
        with one clump each (`clump_fan`)."""
        rng = random.Random(seed)
        rx = random.Random(seed * 31 + 7)
        s = seed * 100
        cards = [
            column("Card_Base_Strip", 0.0, 0.19, 0, 1,
                   *strip(look, s + 703, (95, 110, 34), cols, pins(rng), rx, cross=2)),
            column("Card_Full_Fan", 0.19, 0.55, 0, 1, *fan(look, s + 3, cols, rx, 0.36, 10, (18, 26, 8))),
            column("Card_Medium_Fan", 0.55, 0.76, 0, 1, *clump_fan(look, s + 203, cols, 0.21, 6, 360)),
            column("Card_Thin_Fan", 0.76, 0.87, 0, 1,
                   *clump_fan(look, s + 403, cols, 0.11, 3, 150, root=0.3, tips=0.7, crown=(12, 18, 6))),
            column("Card_Single_Strands", 0.87, 1.0, 0, 1, singles(look, s + 53, cols, rx, count=4)),
        ]
        return dict(ratio=1, orient="h", cards=cards)

    # What a kind of hair changes: how far the hairs wander and fray, a wave all hairs of a
    # strip share (amplitude, frequency), how strongly the strip gathers, thickness, density,
    # the share of hairs no part strand holds (`free`) with how far they slant (`slant`), and
    # how much the part strands differ in tone (`streaks`); `bulge` is how far the halves of
    # the open strip leave to their sides.
    def look(**kw):
        base = dict(wander=0.04, frizz=0.008, stray=0.02, wave=None, wave_rand=0.08, fly=0.03, pinch=0.45, thick=1.0,
                    density=1.0, spread=1.0, root=7, ragged=4, stick=0.85, loose=1.0, tips=0.85, ribbon=0.9, step=False,
                    free=0.2, slant=0.5, streaks=0.3, bulge=0.08)
        base.update(kw)
        return base

    straight = look()
    # The tones of the five atlases, all from the pigment.
    copper_dye = "#ffd8bc"
    copper = colours(("#5a1f10", "#7a2c14"), ("#9a4a1c", "#c06a2a"), ("#c88a44", "#e8b070"), spec=0.9,
                     pigment=dict(melanin=(0.58, 0.45, 0.33), redness=1.0, root="#c4c4c4", dye=copper_dye))
    copper_hi = colours(("#9a4a1c", "#c06a2a"), ("#d09a50", "#ecc080"), ("#e4b878", "#f6dcaa"), spec=0.9,
                        pigment=dict(melanin=(0.37, 0.29, 0.23), redness=1.0, root="#dcdcdc", dye=copper_dye))
    copper_lo = colours(("#3a120a", "#56200f"), ("#5a1f10", "#7a2c14"), ("#9a4a1c", "#c06a2a"), spec=0.9,
                        pigment=dict(melanin=(0.68, 0.6, 0.48), redness=1.0, root="#c4c4c4", dye=copper_dye))
    auburn_dye = "#ffd9b8"
    auburn = colours(("#2a0f08", "#4a1c0e"), ("#5e2610", "#96481c"), ("#b06a2c", "#e0a460"), spec=1.0,
                     pigment=dict(melanin=(0.66, 0.5, 0.36), redness=1.0, variation=0.3, root="#b4b4b4",
                                  dye=auburn_dye))
    auburn_hi = colours(("#5e2610", "#96481c"), ("#b06a2c", "#e0a460"), ("#d09850", "#f0c888"), spec=1.0,
                        pigment=dict(melanin=(0.42, 0.33, 0.27), redness=1.0, variation=0.3, root="#c8c8c8",
                                     dye=auburn_dye))
    # The dark part of the ombre is a root tint on copper hair; the blend sits in the last third.
    ombre = colours(("#1c120c", "#7a3c16"), ("#33200f", "#b8692a"), ("#4a3018", "#d89a52"), spec=0.85,
                    pigment=dict(melanin=(0.5, 0.41, 0.32), redness=0.95, root="#4e4a54", dye="#ffdfc4"),
                    grad=(0.66, 0.4))
    # Brown without a red cast: the pigment with a part of its colour taken out (Saturation).
    chestnut = colours(("#1c120c", "#33211a"), ("#3a281d", "#5e4230"), ("#6a4c36", "#96745a"), spec=0.85,
                       pigment=dict(melanin=(0.77, 0.6, 0.46), redness=0.0, saturation=0.55, root="#909090"))
    chestnut_mid = colours(("#2a1b12", "#4a3224"), ("#523a2a", "#7a5a42"), ("#8a694e", "#b08e70"), spec=0.85,
                           pigment=dict(melanin=(0.63, 0.49, 0.37), redness=0.7, saturation=0.45, root="#909090"))
    caramel = colours(("#4a3020", "#6e4c30"), ("#8a6038", "#b88a56"), ("#c09868", "#e0c090"), spec=0.85,
                      pigment=dict(melanin=(0.52, 0.37, 0.27), redness=0.9, saturation=0.65, root="#a0a0a0"))
    brown = colours(("#24140c", "#40261a"), ("#4a2d1c", "#7a5036"), ("#8a5e40", "#b88e6c"), spec=0.8,
                    pigment=dict(melanin=(0.72, 0.55, 0.4), redness=0.0, saturation=0.7, root="#989898"))
    table = {
        # A light auburn with little contrast between the layers, hairs a little thicker and
        # fewer: every hair is seen, and the loose ones read as single hairs that cross.
        "Strands_Auburn_Strips": ("Auburn", strips(look(thick=1.2, density=0.85, streaks=0.4, bulge=0.11), colours(
            ("#3a2112", "#6a4022"), ("#6a3c1e", "#a86c38"), ("#9a6c3c", "#dcb680"),
            pigment=dict(melanin=(0.57, 0.46, 0.31), redness=0.9, saturation=0.85, root="#c4c4c4",
                         dye="#ffdcc0")), 12),
            "long"),
        "Strands_Natural_Blonde": ("Blonde", strips(straight, colours(
            ("#4a3519", "#806036"), ("#8a6a38", "#d2b07a"), ("#c9a970", "#f3e2bb"), spec=0.75), 1), "long"),
        "Strands_Natural_Black": ("Black", strips(look(wander=0.06, stray=0.03, fly=0.03, frizz=0.008), colours(
            ("#050404", "#17110e"), ("#0f0b09", "#33261d"), ("#2f241c", "#6a543f"), spec=1.0, var=0.25), 2), "long"),
        "Strands_Natural_Brown_Waves": ("Brown", strips(look(wave=(0.06, 1.4), spread=0.82, step=True), colours(
            ("#1c110a", "#3f2816"), ("#3f2714", "#7a5330"), ("#7a5733", "#c59f6b")), 3), "long"),
        "Strands_Natural_Ginger_Waves": ("Ginger", strips(
            look(wave=(0.09, 2.0), wave_rand=0.12, spread=0.74, frizz=0.018, fly=0.08, step=True), colours(
                ("#3a1608", "#6e2c0e"), ("#7a3410", "#c56a24"), ("#c9742c", "#f0b872")), 4), "long"),
        "Strands_Natural_Dark_Curls": ("Curls", curls(
            look(wave=(0.13, 3.4), wave_rand=0.1, spread=0.6, wander=0.05, frizz=0.02, fly=0.08, pinch=0.8), colours(
                ("#0a0706", "#22160f"), ("#1c120c", "#4a3020"), ("#4a3324", "#8a6848"), spec=0.6), 5), "medium"),
        "Strands_Natural_Grey": ("Grey", strips(look(frizz=0.022, fly=0.1, thick=1.2, wander=0.1), colours(
            ("#2b2b2c", "#55565a"), ("#6d6e72", "#b4b5b9"), ("#c9cacd", "#f4f4f5"), spec=0.55, var=0.35), 6), "medium"),
        "Strands_Natural_Platinum_Fine": ("Platinum", rows(look(thick=0.72, density=1.5, fly=0.05), colours(
            ("#8d7f68", "#b9ab90"), ("#c9bb9f", "#eee4cf"), ("#e9dfc8", "#fffaf0"), spec=0.9, var=0.22), 7), "long"),
        "Strands_Natural_Ombre": ("Ombre", rows(look(wave=(0.04, 1.2), spread=0.88), colours(
            ("#140d09", "#7a5a34"), ("#2e1d12", "#d6b47c"), ("#5a3d24", "#f6e6c0")), 8), "long"),
        "Strands_Natural_Wet": ("Wet", strips(
            look(pinch=1.3, wander=0.05, stray=0.02, frizz=0.006, fly=0.02, density=1.15, ragged=16, loose=0.5, free=0.06), colours(
                ("#070504", "#1a120c"), ("#140e0a", "#3a2a1d"), ("#33261b", "#6e563e"), spec=1.3, var=0.2), 9), "medium"),
        "Strands_Natural_Short_Layers": ("Layers", pieces(look(wave=(0.025, 0.9), wander=0.03, stray=0.015, frizz=0.008, fly=0.04, root=8, pinch=0.4, loose=0.5, slant=0.2), colours(
            ("#22140b", "#4a2e19"), ("#4a2f1a", "#8f6338"), ("#8f6840", "#d8b684")), 10), "bob"),
        "Strands_Natural_Pastel_Pink": ("Pink", strips(look(wave=(0.05, 1.3), spread=0.85, step=True), colours(
            ("#6a3350", "#a4587c"), ("#b0688c", "#eeb0cc"), ("#d9a6c4", "#f8ddf0"), spec=0.7), 11), "long"),
        # Five atlases for one head of hair each, with controls of the hair shader that suit the
        # hair: a narrow, strong highlight for smooth and glossy hair, a wide, weak one for
        # the dry ends.
        "Strands_Natural_Copper_Sleek": ("Copper", dict(sleek(
            look(wave=(0.03, 0.7), step=True, wander=0.025, stray=0.012, frizz=0.004, fly=0.02, pinch=0.3,
                 density=1.35, ragged=3, loose=1.3, slant=0.55),
            copper, copper_hi, copper_lo, 13), hair=dict(specular=0.7, roughness=0.2)), "long"),
        "Strands_Natural_Auburn_Glossy_Waves": ("Auburn", dict(glossy_waves(
            look(wave=(0.075, 2.3), wave_rand=0.1, spread=0.76, frizz=0.02, fly=0.1, stray=0.03, step=True),
            auburn, auburn_hi, 14), hair=dict(specular=0.9, roughness=0.18, backlit=1.2)), "long"),
        "Strands_Natural_Brown_Ombre_Curl": ("Ombre", dict(ombre_curl(
            look(wander=0.03, frizz=0.008, tips=0.9), ombre, 15), hair=dict(specular=0.6, roughness=0.25)),
            "long"),
        "Strands_Natural_Chestnut_Soft_Waves": ("Chestnut", dict(soft_waves(
            look(wave=(0.085, 1.25), wave_rand=0.08, spread=0.6, wander=0.04, frizz=0.012, fly=0.05),
            (chestnut, caramel, chestnut_mid), 16), hair=dict(roughness=0.28)),
            "long"),
        "Strands_Natural_Brown_Fanned_Ends": ("Fanned", dict(fanned(
            look(wander=0.03, frizz=0.008, stray=0.015), brown, 17),
            hair=dict(specular=0.4, roughness=0.35)), "long"),
    }
    return table
