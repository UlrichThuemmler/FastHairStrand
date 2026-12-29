# fhs-core

Kernbibliothek von FastHairStrand: Datenmodell, Projektdatei (JSON), Geometrie, Strand-Erzeugung,
Kommandos und Undo. Kennt weder wgpu noch egui. GUI, Headless-Modus und MCP-Server benutzen
denselben Code. Abhängigkeiten: `serde`, `serde_json`, `thiserror`, `rayon`. Kein `unsafe`
(`#![forbid(unsafe_code)]`).

Referenz für das Verhalten ist das JavaScript in `mockup/index.html`. Wo die Bibliothek bewusst
davon abweicht, steht das unten unter „Abweichungen vom Mockup“.

## Beispiel: Projekt laden → Geometrie einer Strand → Vertex-Daten

```rust
use fhs_core::generate::{generate_strand, Quality, StrandContext};
use fhs_core::ribbon::{tessellate, FLOATS_PER_VERTEX, VERTEX_LAYOUT};
use fhs_core::{geom, GeometryCache, Project, StrandColor};

let project = Project::load("samples/LongHair_A.fhs.json")?;
// Ein Projekt hat eine oder mehrere Material-IDs; jede ist ein UV-Space mit seinen Cards.
let material = project.first_material();

// (a) Eine einzelne Strand von Hand
let loc = material.find_strand("n2").unwrap();
let card = &material.cards[loc.card];
let strand = material.strand_at(loc);
let geometry = generate_strand(strand, &StrandContext::in_card(card, strand), Quality::Render);
let mesh = tessellate(&geometry);                    // Bänder als Dreiecke
let to_doc = geom::strand_local_to_doc(card, strand); // Matrix: Strand-Raum → Dokument
let color = StrandColor::from_strand(strand);        // Root/Tip-Farbe, Verlauf, Variation, Specular
assert_eq!(mesh.vertices.len(), mesh.vertex_count() * FLOATS_PER_VERTEX);

// (b) Alles Sichtbare, mit Zwischenspeicher und paralleler Erzeugung (der normale Weg)
let mut cache = GeometryCache::new();
for draw in cache.draw_list(&project, 0, Quality::Work) {   // 0 = Index der Material-ID
    let vertices: &[f32] = &draw.mesh.vertices;   // Layout: VERTEX_LAYOUT, 11 f32 je Vertex
    let indices: &[u32] = &draw.mesh.indices;
    let matrix = draw.local_to_doc.to_f32();      // 2×2-Matrix und Verschiebung für den Vertex-Shader
    let uniforms = draw.color.to_uniform();       // Farbparameter für den Fragment-Shader
    let clip = draw.clip;                         // Card-Rechteck: Splines enden an der Card-Kante
    let _ = (vertices, indices, matrix, uniforms, clip, VERTEX_LAYOUT);
}
```

Dasselbe als geprüfter Doku-Test steht in `src/lib.rs`, als lauffähiges Programm mit Zeitmessung in
`examples/draw_list.rs`:

```
cargo run -p fhs-core --release --example draw_list -- samples/LongHair_A.fhs.json [Splines je Strand]
```

## Module

| Modul | Inhalt | Wichtigste Typen und Funktionen |
|---|---|---|
| `model` | Datenmodell wie die Projektdatei | `Project`, `Doc`, `Material` (eine Material-ID: UV-Space mit Cards), `Scene`, `MeshShading`, `HairLook`, `Card`, `CustomSpline`, `SplinePoint`, `Strand`, `ThickPoint`, `Bake`, `Channel`, `NodeKind`, `NodeRef`; über Ids im ganzen Projekt: `Project::card` / `strand` / `spline` / `modifier` / `material_of`; in einer Material-ID: `Material::find_strand` / `strand_at` / `size` / `texture_size` |
| `modifier` | Modifier-Tabelle (eine Stelle für alle Typen) | `Modifier`, `ModifierKind`, `ModifierType::{ALL, tag, label, params, curves}`, `ParamInfo` (mit `missing`: Wert einer Datei ohne das Feld; `group`: eigener Regler oder Maske; `choices`: Auswahl statt Zahl), `CurveInfo` (Kurve als Parameter: Punkte zwischen zwei Zahlen-Parametern, mit den Worten für ihre Enden), `MaskParams`, `MASK_PARAMS`, `MASK_CURVE` (die Maske jedes Modifiers), `ModifierKind::{get, set, curve, set_curve, mask}`, `Modifier::{params, curves, values, set_value}` |
| `io` | Laden, Speichern, Migration | `Project::{load, save, from_json_str, from_json_str_with_info, to_json_string, to_json_value}`, `LoadInfo`, `ProjectError` |
| `ids` | Ids für neue Einträge, deterministisch | `IdAlloc` |
| `geom` | Boxen, Umrechnungen, Sperre, Gruppenrahmen | `BoxFrame`, `Aabb`, `Edge`, `Affine2`, `strand_box`, `set_strand_box`, `clamp_to_card`, `relock`, `group_box_of_frames`, `group_resize`, `group_scale`, `card_local_to_doc`, `strand_local_to_doc`, `norm_rot`, `snap_angle`, `in_poly` |
| `spline` | CustomSpline-Geometrie | `SplineSamples::{new, at, nearest, strand_outline}`, `insert_point`, `auto_tangents`, `append_point`, `reverse`, `straighten`, `drag_handle`, `transform_tangents`, `transform_points`, `move_strand_on_spline` |
| `pick` | Treffer-Tests | `pick_at`, `visible_ids`, `ids_in_rect`, `node_aabb`, `edge_at`, `spline_hit`, `drop_target_at` |
| `snap` | Snapping und UV-Inseln | `SnapTargets`, `snap_card_move`, `snap_card_edge`, `snap_group_edge`, `Guide`, `island_frame`, `nearest_island` |
| `generate` | Strand-Erzeugung | `generate_strand`, `StrandContext`, `Quality`, `StrandGeometry`, `SplineAttrs`, `ThicknessProfile`, `mod_envelope` |
| `ribbon` | Band-Tessellierung | `tessellate`, `RibbonMesh`, `RibbonVertex`, `VERTEX_LAYOUT`, `FLOATS_PER_VERTEX` |
| `color` | Farbparameter, Kanal-Formeln | `StrandColor::{from_strand, gradient, albedo, pigment, swatch, to_uniform}`, `pigment` (die Pigmentformel, `COL-7`), `DisplayChannel`, `reference_pixel`, `parse_hex_color`, `parse_hex_input` (was ein Hex-Feld annimmt: `#rrggbb`, `rrggbb`, `#rgb`, `rgb`; `COL-5`), `hex_color` |
| `scene` | Draw-Liste und Zwischenspeicher | `GeometryCache::draw_list`, `StrandDraw`, `GeometryKey`, `DrawStats`, `build_strand` |
| `commands` | Alle Projektänderungen | `Command`, `apply`, `Outcome`, `CommandError`, `Props`, `CARD_PROPS`, `STRAND_PROPS`, … |
| `editor` | Sitzung mit Undo/Redo | `Editor::{apply, apply_coalesced, begin_gesture, restart_gesture, end_gesture, undo, redo, revision}` |
| `clipboard` | Zwischenablage | `Clipboard::{copy, ids}`, `Command::Paste` (mit `moved`: Ausgeschnittenes behält Namen und Platz) |
| `naming` | Namen von Kopien: höchstens ein Kopie-Zusatz (`OBJ-13`) | `copy_name`, `material_copy_name` (eindeutig: `Hair_copy`, `Hair_copy2`, …), `split_copy_name`, `MARKER_UNDERSCORE`, `MARKER_SPACE` |
| `settings` | Einstellungen eines Eintrags kopieren (`OBJ-12`) | `Settings::{copy, copy_material, fits, kind, values}`, `SettingsKind`, `STRAND_SETTINGS`, `CARD_SETTINGS`, `SPLINE_SETTINGS`, `MATERIAL_SETTINGS`, `Command::SettingsPaste` |
| `presets` | Farb- und Strand-Presets | `PresetLibrary` (`add_color`, `update_color`, `update_strand`: ein Preset an seinem Platz überschreiben, `COL-4`), `ColorValues` und `StrandShape` (`differs_from`: würde das Preset die Strand ändern?). Ein Farb-Preset hält die Werte einer Farbart (`ColorValues::mode`: die genannte, sonst `colors`, wenn es Root- oder Tip-Farbe hält; `ColorValues::pigment` baut ein Pigment-Preset, `swatch` die Farben für den Chip, `check` prüft Farben und Bereiche). Ablage in zwei Dateien (`OBJ-11`): `load_or_default` / `load_lenient` / `save` nehmen den Pfad von `presets.json` (eigene Presets) und lesen und schreiben daneben `overrides_path` (`presets-overrides.json`: Änderungen an mitgelieferten); `from_documents` / `to_documents` dasselbe ohne Dateien; `ColorPreset::builtin` / `StrandPreset::builtin` nennen das mitgelieferte Preset, das ein Eintrag ist |
| `ranges` | Slider-Bereiche und Beschriftungen | `CARD_PARAMS`, `STRAND_SHAPE_PARAMS`, `STRAND_IN_CARD_PARAMS`, `STRAND_ON_SPLINE_PARAMS`, `COLOR_PARAMS`, `POINT_PARAMS` |
| `rng` | Zufall und Rauschen des Mockups | `Mulberry32`, `hash1`, `hash_str`, `vnoise` |

Die häufig gebrauchten Typen sind im Crate-Wurzelmodul re-exportiert (`fhs_core::Project`,
`Editor`, `Command`, `GeometryCache`, `Quality`, `BoxFrame`, …).

## Einheiten und Koordinatenräume

- **Dokument**: kurze Seite der Textur = 1, lange Seite = Ratio (`Material::size`; jede
  Material-ID hat ihr eigenes). y zeigt nach unten.
  Winkel in Grad, im Uhrzeigersinn positiv.
- **Card** (`BoxFrame` im Dokument): Mittelpunkt `cx`, `cy`, Breite `w` quer zum Haar, Länge `h`
  von Root nach Tip, `rot`, `mirror`. Box-Koordinaten `u`, `v` laufen 0–1, Root ist `v = 0`.
- **Card-lokale Einheiten**: Ursprung in der Card-Ecke an der Root-Seite, x quer, y längs,
  Maßstab des Dokuments. Darin liegen Strand-Boxen (`geom::strand_box`) und Spline-Abtastungen.
- **Strand-Raum**: Ursprung in der Mitte der Strand-Box, x quer, y von Root nach Tip. Darin liegt
  die erzeugte Geometrie einer geraden Strand (`GeometrySpace::StrandBox`). Strands auf einer
  CustomSpline liegen in Card-lokalen Einheiten (`GeometrySpace::CardLocal`).
- Alle diese Räume haben den Maßstab des Dokuments; die Abbildungen sind Drehung, Verschiebung
  und Spiegelung (`geom::strand_local_to_doc`, `geom::card_local_to_doc`).
- Dicke in der Projektdatei in ‰ der kurzen Dokumentseite; in `StrandGeometry::thickness` und im
  Vertex bereits in Dokument-Einheiten.

## Für den GPU-Renderer

`GeometryCache::draw_list(&project, material, quality)` liefert je sichtbarer Strand der
Material-ID mit dem Index `material` einen `StrandDraw` in Zeichenreihenfolge (Cards der Reihe
nach; je Card erst die direkten Strands, dann die auf Splines). Ein Cache dient allen
Material-IDs: Einträge fallen erst weg, wenn es die Strand im ganzen Projekt nicht mehr gibt.

| Feld | Bedeutung |
|---|---|
| `mesh: Arc<RibbonMesh>` | `vertices: Vec<f32>` und `indices: Vec<u32>` (Dreiecksliste). Hochladen mit `bytemuck::cast_slice(&mesh.vertices)`. |
| `generation: u64` | ändert sich nur, wenn das Mesh dieser Strand neu gebaut wurde. Solange die Zahl gleich bleibt, den Vertex-Puffer behalten. |
| `local_to_doc: Affine2` | Matrix Mesh-Raum → Dokument (`to_f32()`: zwei Spalten und Verschiebung). Verschieben und Drehen ändert nur diese Matrix. |
| `clip: BoxFrame` | Card-Rechteck im Dokument (Scissor/Clip). |
| `color: StrandColor` | Farbparameter (`to_uniform()`). Farbänderungen bauen kein Mesh neu. |
| `geometry: Arc<StrandGeometry>` | die Punktfolgen selbst, falls gebraucht (z. B. für Normal/AO aus der Geometrie). |

**Vertex** (`ribbon::VERTEX_LAYOUT`, 11 × `f32`, 44 Bytes):

| Offset | Name | Inhalt |
|---|---|---|
| 0 | `position` (2) | Punkt auf der Mittellinie der Spline |
| 2 | `normal` (2) | Einheitsvektor zur Bandkante mit `side = +1` |
| 4 | `t` | UV-Länge: 0 an der Root der Spline, 1 an ihrer Spitze |
| 5 | `side` | +1 oder −1 (Querkoordinate) |
| 6 | `width` | volle Haarbreite in Dokument-Einheiten |
| 7 | `spline` (4) | `z` (Tiefe 0–1, größer = vorn), `id`, `val` (Helligkeit −1…1), `hue` (Farbton −1…1) |

Vertex-Shader: `kante = position + normal * side * max(width, mindestbreite) / 2`, dann
`local_to_doc`. So lässt sich die Mindestbreite in Pixeln ohne neue Tessellierung einhalten.
Gespiegelte Cards haben eine Matrix mit negativer Determinante (Dreiecke drehen ihren Umlaufsinn):
ohne Back-Face-Culling zeichnen. Die Splines sind von hinten nach vorn sortiert (`z` aufsteigend),
`z` taugt direkt als Tiefenwert.

**Farbe pro Pixel** (`COL-2`), Referenz ist `StrandColor::albedo`:

```text
k    = clamp((t - (grad_pos - grad_len / 2)) / max(grad_len, 0.001), 0, 1)
k    = k * k * (3 - 2 * k)
base = mix(root, tip, k) * (1 + val * val_var) * shade
rgb  = base * (1 + hue * hue_var, 1, 1 - hue * hue_var)
```

**Farbe über das Pigment** (`COL-7`): Eine Strand gibt ihre Farbe auf eine von zwei Arten an
(`Strand::color_mode`, in der Datei `colorMode`): `colors` (Root- und Tip-Farbe, die Vorgabe)
oder `melanin`. In der Art Melanin sind `root` und `tip` der Formel oben die beiden Tönungen
(`tintRoot`, `tintTip`), und das Ergebnis wird mit der Pigmentfarbe des Haars multipliziert
(`StrandColor::pigment(val)`):

```text
m       = clamp(melanin - val * melanin_var * 0.25, 0, 1)        je Haar
c       = 8 * m²                                                  Konzentration
sigma_a = c * ((1 - redness) * EUMELANIN + redness * (0.419 / 0.187) * PHEOMELANIN)
linear  = 0.008 + 0.992 * exp(-2 * sigma_a)
pigment = srgb(linear) * dye
```

Konstanten, Quellen und Begründung stehen im Modul `color::pigment` (`EUMELANIN`,
`PHEOMELANIN`, `absorption`, `color`, `melanin_of_hair`, `srgb_encode`). Die Felder `melanin`,
`redness`, `dye`, `tintRoot`, `tintTip`, `melaninVar` behalten ihre Werte, während die Art
`colors` gilt, und umgekehrt. Die Projektdatei lässt jedes dieser Felder weg, solange es seinen
Anfangswert hat (`START_MELANIN` 0,5, `START_REDNESS` 0,2, `START_MELANIN_VAR` 0,2, `NO_TINT`
Weiß; diese Werte gehören damit zum Dateiformat und dürfen sich nicht ändern). Wer eine
Eigenschaft einer Strand über ihren Namen liest, nimmt deshalb `Strand::to_full_value()` statt
`serde_json::to_value`. Die Kommandos lehnen `melanin`, `redness` und `melaninVar` außerhalb
von 0–1 ab (`ranges::PIGMENT_PARAMS` sind Grenzen, anders als die übrigen Tabellen).
`cargo run -p fhs-core --example pigment_table` druckt die Farben für Melanin × Redness.

`root`, `tip` sind sRGB-Werte 0–1, gerechnet wird wie im Mockup auf den kodierten Werten.
`shade` ist 1 für Albedo und `0.58 + 0.42 * z` für die Ansicht „Shaded“. Die übrigen Kanäle stehen
in `color::reference_pixel` (Alpha 1, Root-Tip `t`, ID `0.12 + 0.88 * id`, Specular
`spec * (0.5 + 0.5 * z) * (1 + 0.3 * val)`, Direction aus der Tangente im Dokument). Depth, Normal
und AO sind dort nur die groben Näherungen des Mockups; die App soll sie aus der Geometrie rechnen.
Hintergrundfarbe je Kanal: `DisplayChannel::background`.

**Qualität** (`Quality`): Preview, Work und Render erzeugen alle Splines (`UV-11`;
früher 25 %, 60 %, 100 %) und unterscheiden sich nur in der Unterteilung: grob, mittel, fein.
Die Splines haben in allen Stufen dieselbe Form und dieselben Attribute
(`SplineAttrs::index` ist stabil). Render ist die Stufe für den Bake. Der Cache hält die Stufen
nebeneinander.

**Interpolation** (`Interpolation`, im Projekt als `doc.adaptive` und `doc.steps`, `DOC-6`):

- Adaptiv (Standard): Jedes Haar hat seine eigenen Punkte, viele in einer Locke, zwei auf einem
  geraden Haar. `StrandGeometry::starts` nennt den ersten Punkt jedes Haars (ein Eintrag mehr
  als Haare), `spline_range(s)`, `spline_points(s)`, `spline_thickness(s)` und `spline_t(s)`
  geben seine Punkte, Dicken und UV-Längen, `spline_segments(s)` und `segment_count()` zählen.
  Die Feinheit steht in `Quality::tolerance()`: `max_angle` (Grad je Gelenk: 24 / 16 / 12) und
  `chord` (Abstand zwischen Segment und Kurve in Dokument-Einheiten: 2e-4 / 1e-4 / 5e-5).
  Obergrenzen: `MAX_SEGMENTS_PER_SPLINE` (1024) und `MAX_SEGMENTS_PER_STRAND` (1 Million).
- Fest (`Interpolation::fixed(steps)`): jedes Haar `Quality::fixed_segments(steps)` gleichmäßige
  Segmente (Render: Steps, Work: die Hälfte, Preview: ein Viertel); `uniform_segments()` gibt
  die Zahl. Mit 24 Steps ist das das Raster des Mockups (6 / 12 / 24).
- `StrandContext::with_interpolation(..)` setzt sie für einen einzelnen Aufruf von
  `generate_strand`; `GeometryCache::draw_list` nimmt die des Projekts. Der Schlüssel des Caches
  kennt sie: Umschalten erzeugt alle Strands neu.
- Mehr Punkte verschieben ein Haar nicht: Jeder Punkt ist das Haar an seiner UV-Länge.
  `RibbonMesh::starts` trägt dieselben Anfänge; `spline_vertices(s)` und `spline_indices(s)`
  rechnen damit. Das Beispiel `strand_stats` zeigt Segmente, Knickwinkel und Zeiten eines
  Projekts.

**Was neu erzeugt**: Form-Felder der Strand, sichtbare Modifier (auch ihre Reihenfolge und Ids),
Card-Breite, absolute Strand-Länge, die Interpolation des Dokuments (alle Strands); bei Strands
auf Splines zusätzlich Kurve, `pos`, `offV`.
**Was nicht**: Position und Rotation von Card und gerader Strand, Spiegelung, Farben, Namen,
Sichtbarkeit. `cache.last_rebuilt()` sagt, wie viele Strands der letzte Aufruf erzeugt hat;
`Editor::revision()` ändert sich bei jeder Projektänderung.

Geschwindigkeit (Release, `examples/draw_list.rs`, Beispielprojekt): alle neun Strands in unter
1 ms; mit 4500 Splines je Strand (40 500 Splines, 2 Mio. Vertices) etwa 12 ms.

## Für den UV-Editor

**Sitzung**: `Editor` hält das Projekt und den Undo-Stapel (Standard 100 Schritte).

```rust
use fhs_core::{Command, Editor, NodeKind};

let mut editor = Editor::new(project);
editor.apply(&Command::strand_set(&["n2"], "count", 300))?;           // ein Undo-Schritt
editor.apply_coalesced("strand:count", &cmd)?;                        // Slider: gleicher Schlüssel = ein Schritt
editor.break_coalescing();                                            // Maustaste los / Feld verlassen
editor.begin_gesture();                                               // Maus-Zug
editor.restart_gesture(); editor.apply(&cmd_mit_gesamter_bewegung)?;  // je Mausbewegung
editor.end_gesture();                                                 // = ein Undo-Schritt
editor.undo(); editor.redo();
```

- Schlägt ein Kommando fehl, bleibt das Projekt unverändert. Ändert es nichts, entsteht kein
  Undo-Schritt.
- `Editor::gesture_origin()` ist das Projekt beim Beginn des Zugs; die Geometriefunktionen rechnen
  von dort (`BoxFrame::resize_edge`, `group_resize`, `group_scale`, `snap_card_move`, …).
- Auswahl, Modus und Ansicht liegen nicht im Kern. `Outcome::selection` nennt die Auswahl, die das
  Mockup nach dem Kommando setzt (neue Einträge, Eltern-Strands nach dem Löschen von Modifiern).
- `Editor::set_open` klappt Outliner-Zeilen auf oder zu, ohne Undo-Schritt.

**Kommandos** (`commands::Command`, JSON-Name in Klammern):

| Bereich | Kommandos |
|---|---|
| Dokument | `DocumentSet` (`document_set`; `ratio` und `orient` gehen an die genannte oder die erste Material-ID; `grid`, `adaptive` und `steps` gelten für das Projekt), `BakeSet`, `ProjectReplace` |
| Material-IDs | `MaterialAdd` (`material_add`), `MaterialSet` (Name, Ratio, Orientation), `MaterialDelete`, `MaterialMove`, `MaterialDuplicate`, `CardMove` (`card_move`: Cards in eine Material-ID oder an eine andere Stelle), `SlotAssign` (`slot_assign`: Material-ID je Mesh- und Material-Name) |
| Szene (3D-Viewport) | `SceneSet` (`scene_set`, Mesh-Datei), `SceneEnvironmentSet` (`scene_environment_set`, HDRI), `MeshShadingSet` (`mesh_shading_set`, Gruppe je Mesh-Name), `HairSet` (`hair_set`, Haar-Regler) |
| Cards | `CardAdd`, `CardSet`, `CardMirror`, `CardRotate`, `CardFitToIsland`, `CardTransform`, `CardScaleGroup`, `CardResize` |
| CustomSplines | `SplineAdd`, `SplineSet`, `SplineSetPoints`, `SplineInsertPoint`, `SplineAppendPoint`, `SplineDeletePoints`, `SplineSetPointProps`, `SplineAutoTangents`, `SplineStraighten`, `SplineReverse`, `SplineTranslate` |
| Strands | `StrandAdd`, `StrandSet`, `StrandMove`, `StrandCenter`, `StrandFitU`, `StrandFitV`, `StrandSetBoxes` |
| Modifier | `ModifierAdd`, `ModifierSet`, `ModifierMove` |
| Alle Arten | `Delete`, `Duplicate`, `Rename`, `SetVisible`, `ShowAll` |
| Zwischenablage, Presets | `Paste`, `PresetApplyColor`, `PresetApplyStrand` |
| Einstellungen (`OBJ-12`) | `SettingsPaste` (`settings_paste`: kopierte Einstellungen auf Einträge desselben Typs) |

Eigenschaften werden als JSON-Objekt mit den Feldnamen der Projektdatei gesetzt und gelten für
alle angegebenen Ziele (`IN-4`): `Command::StrandSet { ids, props, clamp_to_card }`. Erlaubte
Schlüssel: `CARD_PROPS` (zusätzlich `u`, `v` = Location in UV), `STRAND_PROPS`, `SPLINE_PROPS`,
`POINT_PROPS` (zusätzlich `tangentAngle`, `tangentIn`, `tangentOut`), `DOC_PROPS`,
`MATERIAL_PROPS`, `BAKE_PROPS`;
Modifier: die Schlüssel ihres Typs und `visible`. Werte über dem Slider-Maximum sind erlaubt.
Eine Kurve eines Modifiers (`curvePts` des Clumps) ist eine Liste von Punkten
`[{"t": 0–1, "v": 0–1}]`, leer = Gerade zwischen ihren beiden Enden (`curveLeft`, `curveRight`).

**Sperre** (`OBJ-5`): `CardSet` mit neuer Größe lässt gesperrte Strands Größe und Abstand zur
Card-Mitte behalten (sie folgen einer gleichzeitigen Verschiebung). `CardTransform`,
`CardScaleGroup` und `CardResize` (Züge mit E/R/T) halten gesperrte Strands an ihrer Stelle im
Dokument, wie das Mockup. `ampK` wird in beiden Fällen mitgeführt.

**Material-IDs** (`MAT-1` bis `MAT-5`): Ein Projekt hat immer mindestens eine
(`Project::first_material`). Kommandos, die eine brauchen (`card_add`, `paste` von Cards,
`document_set` mit Layout), nehmen sie als optionales `material` (Id oder Name) und arbeiten
sonst auf der ersten. Namen sind eindeutig (`MaterialSet` mit einem vergebenen Namen schlägt
fehl); die letzte Material-ID lässt sich nicht löschen. `MaterialDelete` nimmt die Cards mit und
löst die Slots, die sie zeigten. `CardMove` in einen UV-Space anderer Größe behält die Stelle
in UV. `Outcome::materials` nennt die Ids neu angelegter Material-IDs. Auf- und Zuklappen:
`Editor::set_material_open` (kein Undo-Schritt). Welche Material-ID ein Slot zeigt:
`Project::shown_materials(hair_slots)` → je Slot Index und ob zugewiesen. Die Liste sind die
Slots der Meshes unter PBR-Hair als (Mesh-Name, Material-Name) in der Reihenfolge des
Material-Fensters; automatische Slots zeigen die IDs der Reihe nach (A2). Nur ob etwas fest
zugewiesen ist: `Project::assigned_material(mesh, slot)`.

**Treffer-Tests und Snapping** arbeiten auf einer Material-ID und in Dokument-Einheiten;
Toleranzen gibt der Editor in Dokument-Einheiten an (Mockup: 7 px ÷ Zoom, Snapping 8 px ÷ Zoom):
`pick::pick_at(material, p, NodeKind::Card | Strand)` (vorn zuerst), `pick::edge_at`,
`pick::spline_hit`, `pick::ids_in_rect` (Auswahlrahmen), `pick::node_aabb` (Einpassen mit F).
`SnapTargets::new(Some(material.size()), &uv_punkte)` nimmt den Dokumentrand und die UV-Punkte der
gewählten Meshes (in Dokument-Einheiten); `snap_card_move` und `snap_card_edge` liefern die
korrigierte Bewegung und die Hilfslinien (`Guide`). 5°-Raster: `geom::snap_angle`.

**Slider und Kurven**: Bereiche, Schrittweiten und englische Beschriftungen stehen in `ranges` und
`ModifierType::params()`. Thickness-Kurve: `ThicknessProfile::for_strand(&strand).at(t)`.
Root/Tip-Zonen: Felder `rootEnd`, `tipStart`, `rootBias`, `tipBias` der Strand.

**Zwischenablage**: `Clipboard::copy(project, kind, &ids)`, einfügen mit `Command::Paste { clipboard,
targets }`; Ausschneiden = kopieren und `Command::Delete`. `Clipboard::to_json_string` für die
System-Zwischenablage.

**Einstellungen kopieren** (`OBJ-12`, Modul `settings`): `Settings::copy(project, &node)` nimmt
die Einstellungen einer Card, Strand, CustomSpline oder eines Modifiers, `Settings::copy_material`
die einer Material-ID; das Projekt bleibt unberührt. Was zählt, steht an einer Stelle in den
Listen `STRAND_SETTINGS` (Form und Farbe: die Felder eines Strand-Presets ohne Modifier und die
eines Farb-Presets; keine Platzierung, kein `lock`, kein `ampK`), `CARD_SETTINGS` (`w`, `h`,
`rot`, `mirror`), `SPLINE_SETTINGS` (`pts`), `MATERIAL_SETTINGS` (`ratio`, `orient`); ein
Modifier gibt alle Parameter seines Typs, Zahlen und Kurven (`Modifier::values`). Die Werte liegen unter den Feldnamen der Projektdatei
(`Settings::values`), als JSON `{"of": "strand", "values": {…}}` bzw. `{"of": "modifier",
"type": "wave", "values": {…}}`; die Zwischenablage für ganze Einträge liest diese Form nicht
und umgekehrt. Einfügen: `Command::SettingsPaste { settings, targets, materials }`, ein
Undo-Schritt. Passende Ziele (`Settings::fits`: gleiche Art, bei Modifiern gleicher Typ)
bekommen die Werte und werden wie von `StrandSet`, `CardSet` usw. geprüft (eine neue Card-Größe
hält gesperrte Strands); unpassende bleiben unverändert und stehen in `Outcome::skipped`. Passt
keines, schlägt das Kommando fehl und nennt die Herkunft. `materials` (Ids oder Namen) ist nur
für die Einstellungen einer Material-ID. Felder, die keine Einstellung sind (`name`, `pos`, …),
weist das Kommando ab. Ein Modifier unbekannten Typs hat keine Einstellungen (`copy` gibt
`None`).

**Presets**: `PresetLibrary::load_or_default(pfad)` / `save(pfad)`; `add_color`, `add_strand`;
anwenden mit `Command::PresetApplyColor { values, targets }` und
`Command::PresetApplyStrand { name, shape, targets }`. Wo die Datei liegt, entscheidet die App.

## Für Headless und MCP

`Command` ist `serde`-fähig: `{"cmd": "strand_set", "ids": ["n2"], "props": {"count": 300}}`.
Die Namen folgen der Anforderung `MCP-3`: `card_add`, `card_set`, `card_mirror`,
`strand_add`, `strand_set`, `modifier_add`, `modifier_set`, `modifier_move`, `spline_add`,
`spline_set_points`, `set_visible`, `document_set`, `material_add`, `material_set`,
`material_delete`, `material_move`, `material_duplicate`, `card_move`, `slot_assign`; Löschen
von Cards, Strands, Splines und Modifiern ist ein gemeinsames `delete` mit `kind`. `Outcome` (neue Ids) und `Project::to_json_value()` (`get_state`) sind ebenfalls JSON.
Ids werden deterministisch vergeben (`n33`, `n34`, …; Material-IDs für sich `m2`, `m3`, …):
dasselbe Kommando auf demselben Projekt ergibt dieselben Ids.

## Projektdatei

- Format des Mockups mit Erweiterungen, **Version 5** (seit 2026-12-15).
  `Project::to_json_string()` schreibt dasselbe Layout wie `JSON.stringify(state, null, 1)`:
  `samples/LongHair_A.fhs.json` kommt byte-gleich wieder heraus.
- **`materials`** ist die Liste der Material-IDs (`MAT-8`); die Cards liegen darunter, `doc` hält
  das Raster und die Interpolation der Haar-Splines (`DOC-6`; ohne die beiden Felder
  gilt `adaptive: true`, `steps: 24`, die Formatversion bleibt 5):

  ```json
  "doc": { "grid": true, "adaptive": true, "steps": 24 },
  "materials": [
   { "id": "m1", "name": "Hair_Long", "ratio": 2, "orient": "h", "open": true, "cards": [ … ] },
   { "id": "m2", "name": "Hair_Fringe", "ratio": 1, "orient": "h", "open": true, "cards": [ … ] }
  ]
  ```

  | Feld | Bedeutung |
  |---|---|
  | `id` | `m<n>`, eindeutig; darauf zeigen die Slots. Fehlende oder doppelte Ids werden beim Laden repariert |
  | `name` | steht im Outliner und in den Dateinamen des Exports (`{id}`); eindeutig im Projekt |
  | `ratio`, `orient` | Layout des UV-Space dieser Material-ID (`Material::size`, `texture_size`) |
  | `open` | Abschnitt im Outliner aufgeklappt |
  | `bake` | im Reiter Bake angehakt (`Project::baked_materials`); fehlt das Feld, gilt `true` |
  | `cards` | die Cards wie bisher |

  Eine Datei ohne `materials` (Version 4 und älter) lädt als **eine** Material-ID `m1` namens
  `ID_01` mit allen Cards und `doc.ratio` / `doc.orient`; `LoadInfo::migrated` ist gesetzt. Eine
  leere Liste bekommt eine Material-ID. Ein Programmstand ohne Material-IDs kann Version 5
  nicht lesen (er findet keine `cards`). `crates/core/tests/data/LongHair_A.v4.fhs.json` ist
  das Beispiel in Version 4; `cargo run -p fhs-core --example resave -- <datei>` schreibt eine Datei im
  aktuellen Format neu.
- **`scene`** hält, was der 3D-Viewport zeigt (`3D-3`, `3D-6`, `DOC-3`):

  ```json
  "scene": {
   "meshFile": "HeadHair.glb",
   "hdri": "city.exr",
   "shading": { "Hair_Fringe": "pbr_hair", "Hair_Long_Back": "pbr_hair" },
   "slots": { "Hair_Fringe": { "M_Hair_Fringe": "m2" } },
   "hair": { "scatter": 0.6, "specular": 0.5, "roughness": 0.3, "tangent": 0, "backlit": 1, "unlit": false }
  }
  ```

  | Feld | Bedeutung | Fehlt das Feld |
  |---|---|---|
  | `meshFile` | Szenendatei; relativ zur Projektdatei oder absolut | keine Szene |
  | `hdri` | Dateiname im Ordner `hdri`, leer = eingebautes Studio (`Scene::hdri: Option<String>`) | das Programm behält die Umgebung, die es gerade zeigt |
  | `shading` | Mesh-Name → `"pbr_hair"`. Nur Meshes außerhalb von PBR-Default stehen drin (`Scene::shading_of`, `set_shading`); Namen sind innerhalb der Szene eindeutig („Mesh“, „Mesh #2“) | alle Meshes in PBR-Default |
  | `slots` | Mesh-Name → Material-Name → Id der Material-ID, die dieser Material-Slot zeigt (`MAT-5`; `Scene::slot`, `set_slot`). Nur zugewiesene Slots stehen drin | jeder Slot ist „automatisch“: die Material-IDs der Reihe nach (`Project::shown_materials`) |
  | `hair` | Regler des Haar-Shaders (`HairLook`), Bereiche in `ranges::HAIR_PARAMS` | Vorgaben 0,6 / 0,5 / 0,3 / 0 / 1 / aus |

  Ein unbekannter Wert in `shading` (eine Gruppe einer späteren Version) zählt als PBR-Default.
  `SceneSet` mit einem anderen Dateinamen leert `shading` und `slots`: Ein neu importiertes Mesh
  liegt ganz in PBR-Default und hat keine Zuweisungen. Ein Slot, der auf eine Material-ID zeigt,
  die es nicht gibt, zählt als nicht zugewiesen. Derselbe Dateiname, auch mit anderem Ordner davor, behält die Gruppen.
  `HairSet` klemmt Zahlen auf ihren Bereich (anders als die übrigen `*Set`-Kommandos, weil der
  Shader es auch tut).
- **Version 3** (Mockup und frühe Programmstände) hat in `scene` nur `meshFile`. Solche Dateien
  laden mit den Vorgaben aus der Tabelle; `LoadInfo::migrated` ist dann gesetzt, die Datei wird
  in der aktuellen Version geschrieben.
- **Dateinamen des Exports**: `Bake::file_stem(project, id, channel)` füllt `{project}`, `{id}`
  und `{suffix}`. `id` ist der Name der Material-ID (`Project::material_file_ids`, ein Name je
  ID, auch bei nur einer) und steht immer im Namen: Ein Muster ohne `{id}` bekommt `_{id}` vor
  `{suffix}`, damit zwei Textursätze einander nie überschreiben (`MAT-7`, seit 2026-12-15 auch
  bei einer ID). Das Muster neuer Projekte ist `T_{project}_{id}{suffix}`. Ein leerer `id`
  (Aufrufer ohne Projekt) lässt `{id}` samt Trennstrich weg.
- **Haken für den Bake**: `Material::bake` (Schlüssel `bake` in `MATERIAL_PROPS`, gesetzt mit
  `MaterialSet`, ein Undo-Schritt). `Project::baked_materials()` nennt die angehakten.
- Fehlende Felder bekommen Standardwerte. `null` zählt als fehlend.
- Unbekannte Felder bleiben in `extra` jedes Structs erhalten, unbekannte Modifier-Typen als
  `ModifierKind::Unknown` (werden nicht angewendet).
- Migration: `orient` außer `"v"` wird `"h"`; `rootRand` / `tipRand` werden zu `rootEnd` /
  `tipStart`; fehlende Modifier-Parameter kommen aus der Modifier-Tabelle (`ParamInfo::missing`:
  die Vorgabe, außer bei `centerRand` des Clumps, das in einer Datei ohne das Feld 1 ist, damit
  ältere Projekte ihre gewürfelten Clump-Zentren behalten); fehlende oder doppelte
  Ids und Cards mit Größe 0 werden repariert. `LoadInfo` sagt, ob migriert wurde.
- Defekte Dateien ergeben einen `ProjectError`, keinen Absturz.

## Erzeugung

- Deterministisch: Zufall hängt nur von `seed`, Spline-Index und Modifier-Id ab. `sin`, `cos` und
  `pow` kommen aus der Mathe-Bibliothek der Plattform; zwischen Rechnern können sich deshalb die
  letzten Bits unterscheiden (nicht gemessen).
- Modifier wirken in Stack-Reihenfolge, auch Bend. Die Punkte laufen in absoluten
  Strand-Koordinaten durch den Stack (x quer, y längs). Clump, Wave, Frizz und Flyaway verschieben
  entlang x, Bend bildet (x, y) auf einen Kreisbogen ab. Ein Modifier nach einem Bend wirkt deshalb
  entlang der Querachse der Strand, nicht entlang der gebogenen Kurve. Steht Bend am Ende, ist das
  Ergebnis dasselbe wie im Mockup.
- Ein neuer Modifier: ein Eintrag in `modifier_types!` (`modifier.rs`) und ein Zweig in
  `generate_strand`. JSON, Standardwerte, Parameterliste und `ModifierSet` folgen aus der Tabelle.
  Eine Kurve als Parameter ist eine Zeile `@curve feld: "schlüssel", "Label", "start", "ende";`
  in der Tabelle; Datei, Kommandos, Einstellungen kopieren, Cache-Schlüssel, MCP-Beschreibung
  und der Editor im Reiter Mods folgen daraus.
- Clump (`MOD-3`): Zentrum *j* von *n* liegt bei `((j + 0.5) / n − 0.5) · spread`, mit
  `centerRand` *r* zwischen dieser Stelle und der gewürfelten
  `(hash1(j · 13.37 + seed + hs) − 0.5) · spread` (bei *r* = 1 genau dort; *r* unter 0 führt
  gleich weit zur anderen Seite der gleichmäßigen Stelle, der Regler reicht von −1 bis 1), dazu
  `translateX · |spread| / 2`. Ein Haar mit Wurzel bei *u* quer zur Strand (0 links, 1 rechts)
  wird mit `strength · form(t)^bias · (1 − rand · b) · maske(u)` zum nächsten Zentrum gezogen.
  `form` ist die Strength curve von `strengthRoot` über `strengthPts` nach `strengthTip`;
  die Vorgabe, die Gerade von 0 nach 1, ist `t` selbst.
- Maske (`MOD-4`, an jedem Modifier, `MaskParams` in jedem Parameter-Struct, die
  Tabelle hängt `MASK_PARAMS` und `MASK_CURVE` an jeden Typ an): `maske(u)` ist 0 außerhalb
  von `maskLeft … maskRight`, sonst die Mask-Kurve an der Stelle
  `(u − maskLeft) / (maskRight − maskLeft)`, begrenzt auf 0–1; die Kurve rechnet
  `ThicknessProfile::new(curveLeft, curveRight, &curvePts)`. Sie ist ein Faktor auf dem
  Ausschlag (Clump, Wave, Frizz, Flyaway), dem Winkel (Bend), `amount` (Length Cut), der
  Verdünnung (Taper) und der Wirkung von Contain. Mit der Vorgabe wird sie nicht gerechnet.
- Frizz: `shared` mischt das eigene Rauschen eines Haars mit einem, das alle Haare des
  Modifiers teilen (`vnoise(s · freq + hs + 0.37)`); `ampRand` und bei Wave `freqRand` nehmen
  die zweite bzw. dritte Zufallszahl des Modifiers je Haar. Bend: Zwischen `start` und `end`
  ein Kreisbogen, danach die Tangente.
- Contain (`MOD-5`): Modus Bend sieht sich jedes Haar vor dem Auswerten als Ganzes an
  (`Hair::bend_table`): Es tastet das Haar, wie die Modifier darüber es hinterlassen,
  an 64 bis 1024 festen Stellen ab (unabhängig von Qualität und Interpolation), bildet je Seite
  des Rahmens den Überstand und daraus eine glatte Hüllkurve (`envelope`: größter Überstand
  innerhalb der Reichweite, dann zweimal gemittelt; zur Wurzel hin schrumpfen die Fenster auf
  null, die Wurzel bleibt). Im Stack bildet `BendTable::hold` das Band „Rahmen plus Hüllkurven“
  auf den Rahmen ab. Die Reichweite ist `soft`: 2 % bis 25 % der Strand-Länge
  (`BEND_REACH`). Haare mit Hüllkurve bekommen eigene Startpunkte für die adaptive
  Unterteilung (`BendTable::marks`). `depth` hebt die Hüllkurve um diesen Anteil an (0 = das
  Haar berührt den Rand an seiner weitesten Stelle; Vorgabe 0,15). `margin` staucht danach
  quer um `1 − margin` (in beiden
  Modi; Stauchen nach dem Halten oder Kürzen am vollen Rahmen ist dasselbe wie Halten oder
  Kürzen am eingerückten). Mit `rootMargin` 0 wächst der Anteil des Abstands von 0 an der
  Wurzel des Haars weich (Smoothstep) auf 1, über das Doppelte der Reichweite (`margin_run`,
  `MARGIN_RUN`); solche Haare bekommen vier Startpunkte auf dieser Strecke. Modus Cut
  wirkt vor dem Auswerten: `Hair::exit` sucht an 48 Stellen und mit Bisektion, wo das Haar nach
  den Modifiern über Contain den Rahmen verlässt; `Hair::trim` ist der Anteil, der bleibt. Das
  Haar wird dann mit `s = t · trim` für den Verlauf und `t` für die Dicke ausgewertet
  (`Hair::stack`), liegt also genau auf seinem alten Verlauf.
- Contain mit der Card als Rahmen (`MOD-11`, `frame` 1): `Hair::card_frame` gibt die Grenzen in
  Strand-Koordinaten. In der Card sind sie überall gleich (die Ränder der Card von der Mitte
  der Strand aus gesehen), auf einer CustomSpline die Schnittpunkte der Linie quer zur Kurve
  mit den Rändern der Card an der Stelle des Punkts; `bend_table` misst dort jeden Abtastpunkt
  gegen seine eigenen Grenzen (`BendTable::beyond`). `margin` rückt die langen Ränder ein, es
  wird nicht gestaucht. Eine gedrehte Strand in der Card behält ihre Box (`Hair::card_framed`).
- Clump je Bündel (`MOD-7`, `COL-9`): Beim Zuordnen eines Haars zu seinem nächsten Zentrum
  entstehen aus Seed, Modifier und Nummer des Zentrums die Zufallswerte des Bündels (`own`):
  `lengthRand` kürzt `tip_v`, `curveRand` ist eine Potenz auf der Stelle, an der die Strength
  curve gelesen wird (`curve_power`, Wurzel und Spitze bleiben), `wander` addiert zum Zentrum
  `wander · w · s · (vnoise(s · wanderFreq + sway) − 0,5) · 2`, `colorVar` mischt `val` und
  `hue` des Haars mit denen des Bündels.
- Wave `per` (`MOD-8`): Die Phase zählt über `s` (Haar), `along / h` (Strand) oder
  `offV + along / h · length` (Card). Length Cut `maxLen` (`MOD-9`): `tip_v` höchstens
  `root_v + maxLen · (1 − rand · c)`. Bend `tighten` (`MOD-10`): statt des Kreisbogens die
  Spirale mit dem Winkel `A · ((1 − t) · u + t · u²)`, ihr Ort numerisch integriert (`spiral`,
  Simpson in Schritten von höchstens 0,2 rad); bei 0 der alte Zweig, bitgleich. Slant
  (`MOD-12`): `amount · w · ((2a − 1) · s + bow · (2b − 1) · 4 · s · (1 − s))`.
- Saturation des Pigments (`COL-8`): `pigment::saturate`, dieselbe Zeile im Shader
  `strand.wgsl`; der Wert reist im freien vierten Platz von `pigment` der Uniforms.

### Abweichungen vom Mockup

- Bend in Stack-Reihenfolge (bewusst so festgelegt).
- `range = 0` bei Wave/Frizz schaltet den Modifier ganz ab; das Mockup verschiebt dann noch den
  einen Punkt, der genau auf `pos` liegt.
- Strands ohne `tipStart` und ohne die alten Felder `tipRand`/`rootRand` bekommen die Werte einer
  neuen Strand (0 / 95) statt 0 / 100.
- Ids und der Seed neuer Strands sind deterministisch statt zufällig.

## Tests

```
cargo test   -p fhs-core --target-dir target/ap1
cargo clippy -p fhs-core --target-dir target/ap1 --all-targets -- -D warnings
```

`tests/mockup_parity.rs` vergleicht alle Strands der Beispieldatei mit Werten, die das JavaScript
des Mockups liefert. Die Werte liegen in `tests/data/mockup_reference.json` und werden mit
`node crates/core/tests/data/make_reference.js` neu erzeugt (nur nötig, wenn sich Mockup oder
Beispieldatei ändern).
