// Erzeugt Referenzwerte für tests/mockup_parity.rs aus dem JavaScript des Mockups.
//
//   node crates/core/tests/data/make_reference.js
//
// Das Skript liest die Referenzfunktionen direkt aus mockup/index.html (genStrand,
// thickProfile, modEnv, sampleSpline, splAt …), erzeugt die Strands von
// samples/LongHair_A.fhs.json in der Stufe "work" und bildet sie wie drawStrandLayer ab
// (Bend-Schleife, gerade Strand-Box oder CustomSpline). Ergebnis: mockup_reference.json.
// Nur neu ausführen, wenn sich das Mockup oder die Beispieldatei ändert.
//
// Zwei Regeln des Programms weichen bewusst vom Mockup ab.
// Damit der Vergleich trotzdem jede andere Zeile von genStrand prüft, werden genau diese zwei
// Stellen im Quelltext des Mockups vor dem Auswerten ersetzt (PATCHES); findet das Skript eine
// der Stellen nicht genau einmal, bricht es ab. Das Mockup selbst bleibt, wie es abgenommen ist.
//   1. Jede Qualitätsstufe erzeugt alle Haare (Mockup: Preview 25 %, Work 60 %).
//   2. Die Welle blendet über das erste Viertel weich ein (Smoothstep; Mockup: linear, mit Ecke).
'use strict';
const fs = require('fs'), path = require('path');
const root = path.join(__dirname, '..', '..', '..', '..');
const html = fs.readFileSync(path.join(root, 'mockup', 'index.html'), 'utf8').split(/\r?\n/);
const grab = (from, to) => { const a = html.findIndex(l => l.startsWith(from)); const b = html.findIndex((l, i) => i > a && l.startsWith(to)); return html.slice(a, b).join('\n'); };
const src = [
  html.find(l => l.startsWith('const clamp=')),
  html.find(l => l.startsWith('function mulberry32')),
  html.find(l => l.startsWith('const hash1=')),
  html.find(l => l.startsWith('const hashStr=')),
  html.find(l => l.startsWith('const vnoise=')),
  grab('const MODS=', 'const COLKEYS='),
  html.find(l => l.startsWith('function sBox')),
  'const splCache=new Map();const cache=new Map();',
  grab('function splPts', 'function splNearest'),
  grab('function thickProfile', 'function genStrand'),
  grab('function genStrand', '/* colour is evaluated'),
].join('\n');
const PATCHES = [
  ['qf={preview:.25,work:.6,render:1}[q]', 'qf=1'],
  ['*Math.min(1,t*4)*modEnv(m,t)', '*(t>=.25?1:(t*4)*(t*4)*(3-2*(t*4)))*modEnv(m,t)'],
];
let patched = src;
for (const [from, to] of PATCHES) {
  if (patched.split(from).length !== 2) throw new Error('Stelle im Mockup nicht genau einmal gefunden: ' + from);
  patched = patched.replace(from, to);
}
const api = new Function(patched + '\nreturn {genStrand,sampleSpline,splAt,sBox};')();

const project = JSON.parse(fs.readFileSync(path.join(root, 'samples', 'LongHair_A.fhs.json'), 'utf8'));
const QUALITY = 'work';
const out = { quality: QUALITY, strands: [] };

function place(c, L, sp) {
  const g = api.genStrand(L, QUALITY), K = g.K, W = c.w, bends = L.mods.filter(m => m.visible && m.type === 'bend');
  let H = 0, S = null, lat0 = 0;
  if (sp) { S = api.sampleSpline(c, sp); lat0 = (L.pos - .5) * W; H = L.length * S.total; } else { H = api.sBox(c, L).h; }
  const splines = [];
  for (const s of g.list) {
    const X = [], Y = [], T = [];
    for (let k = 0; k <= K; k++) {
      let x = s.u[k] * W, y = s.v[k] * H;
      for (const m of bends) {
        const s0 = m.start * H, len = H - s0; if (y <= s0 || len < 1e-9) continue;
        const kk = m.angle * Math.PI / 180 * (1 + (s.id - .5) * 2 * m.rand) / len; if (Math.abs(kk) < 1e-9) continue;
        const ka = kk * (y - s0), cs = Math.cos(ka), sn = Math.sin(ka), nx = (1 - cs) / kk + x * cs; y = s0 + sn / kk - x * sn; x = nx;
      }
      if (S) { const q = api.splAt(S, L.offV + y / S.total), lat = lat0 + x; X.push(q[0] + q[3] * lat); Y.push(q[1] - q[2] * lat); } else { X.push(x); Y.push(y - H / 2); }
      T.push(s.th[k] * .001);
    }
    splines.push({ z: s.z, id: s.id, val: s.val, hue: s.hue, x: X, y: Y, th: T });
  }
  return { K, splines };
}

const r6 = v => +v.toFixed(7);
// Seit Formatversion 5 liegen die Cards unter der Material-ID.
const cards = project.materials ? project.materials[0].cards : project.cards;
for (const c of cards) {
  const all = c.strands.map(L => [L, null]).concat(...c.splines.map(sp => sp.strands.map(L => [L, sp])));
  for (const [L, sp] of all) {
    const { K, splines } = place(c, L, sp), n = splines.length;
    let sx = 0, sy = 0, st = 0, sz = 0;
    for (const s of splines) { for (let k = 0; k <= K; k++) { sx += s.x[k]; sy += s.y[k]; st += s.th[k]; } sz += s.z; }
    const pick = [...new Set([0, 1, n >> 1, n - 1])].filter(i => i >= 0 && i < n);
    out.strands.push({
      id: L.id, name: L.name, onSpline: !!sp, segments: K, count: n, sumX: r6(sx), sumY: r6(sy), sumTh: r6(st), sumZ: r6(sz),
      samples: pick.map(i => ({ at: i, z: r6(splines[i].z), id: r6(splines[i].id), val: r6(splines[i].val), hue: r6(splines[i].hue), x: splines[i].x.map(r6), y: splines[i].y.map(r6), th: splines[i].th.map(r6) })),
    });
  }
}
fs.writeFileSync(path.join(__dirname, 'mockup_reference.json'), JSON.stringify(out, null, 1) + '\n');
console.log(out.strands.map(s => `${s.id} ${s.name}: ${s.count} splines, K=${s.segments}`).join('\n'));
