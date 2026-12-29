# fhs-mcp

FastHairStrand als MCP-Server und auf der Kommandozeile. Das Crate
kennt nur `fhs-core`. Alles, was eine GPU oder Mesh-Dateien braucht, hängt am Trait `Backend`, den
die App mit `fhs-render` füllt. Abhängigkeiten: `fhs-core`, `serde`, `serde_json`, `thiserror`,
`base64`, `log`. Kein MCP-SDK, kein `unsafe`.

Die Werkzeuge mit ihren Parametern nennt `tools/list` (die Beschreibungen stehen in
`src/tools/schema.rs`); den Einbau in die Exe zeigen `crates/app/src/mcp_backend.rs` und
`crates/app/src/main.rs`.

## Module

| Modul | Inhalt |
|---|---|
| `rpc` | `McpService::handle_text(nachricht, &mut Session, &mut dyn Backend) -> Option<String>`: JSON-RPC 2.0 mit `initialize`, `ping`, `tools/list`, `tools/call` |
| `tools` | 45 Werkzeuge (`MCP-3`, `MCP-4`, dazu `undo`, `redo`, `command`), aufgebaut auf `fhs_core::Command` und `Editor`; ein Aufruf = ein Undo-Schritt |
| `backend` | `Backend` (Vorschau, Bild des 3D-Viewports, Bake und Export je Material-ID, Meshes mit ihren Material-Slots), `MockBackend` (zeichnet Aufrufe auf), `UnavailableBackend` |
| `session` | `Session`: `Editor`, Projektpfad, Presets, aktive Material-ID |
| `stdio` | `serve(…, BufRead, Write)`: eine Nachricht je Zeile (`--mcp`) |
| `http` | `HttpServer`: lokaler HTTP-Server (`--mcp-port`), dessen Anfragen der GUI-Thread abarbeitet |
| `cli` | `parse_args` → `StartMode`; `run_without_window` für `--headless bake`, `--headless render-preview`, `--headless render-3d`, `--mcp`, `--help` |

## Material-IDs (`MAT-9`)

Eine Material-ID ist ein Textursatz mit eigenem UV-Space, eigenen Cards und eigenen Dateien.
Ihre Werkzeuge:

| Werkzeug | Zweck |
|---|---|
| `material_list` | alle Material-IDs mit Layout, Texturgröße, Cards, den Slots, die sie zeigen, welche aktiv ist, `bake` (für den Bake angehakt) und `file_id` (Name in den Dateinamen) |
| `material_add` | anlegen (`name`, `ratio`, `orient`, `index`; `select: false` lässt die aktive, wie sie ist) |
| `material_set` | Name, Layout und Bake-Haken (`ids`, `props`; `{"bake": false}` hakt ab) |
| `material_delete` | löschen samt Cards; die letzte bleibt; `undo` holt alles zurück |
| `material_move`, `material_duplicate` | umsortieren, duplizieren |
| `material_select` | die aktive Material-ID setzen (ändert das Projekt nicht) |
| `card_move` | Cards in eine Material-ID oder an eine andere Stelle (`ids`, `material`, `index`) |
| `slot_assign` | einem Material-Slot eines Meshes eine Material-ID zuweisen (`mesh`, `slot`, `material`); ohne `material` lösen, ohne `slot` alle Slots des Meshes |

Bestehende Werkzeuge nehmen optional `material` (Id oder Name): `document_set`, `card_add`,
`mesh_uvs`, `render_preview` arbeiten ohne die Angabe auf der **aktiven** Material-ID, `bake` und
`export` auf den **angehakten** (mit `material` auf genau dieser, auch ohne Haken; ist nichts
angehakt, antworten sie mit einer Fehlermeldung). Aktiv ist die erste, bis `material_select` oder `material_add` eine
andere wählt; neben dem Fenster ist es die, die der UV-Space zeigt. Alte Aufrufe gehen damit
unverändert. `get_state` (Outline) listet unter `materials` jede Material-ID mit ihren Cards;
`active` markiert die aktive, `doc` und `doc_size` auf oberster Ebene sind ihre. Die Cards stehen
nur dort (früher standen die der aktiven Material-ID ein zweites Mal auf oberster Ebene; das
las sich wie mehr Cards). Ist ein Mesh geladen, nennt jede Card unter `meshes` die Haar-Meshes
und Material-Slots, deren UVs auf ihr liegen, mit der Zahl der Dreiecke (leer: Die Card ist am
Kopf nicht zu sehen). `mesh_list` nennt je Mesh
seine `slots`, für Meshes in `pbr_hair` mit der gezeigten Material-ID (`automatic`, wenn nichts
zugewiesen ist; automatische Slots zeigen die Material-IDs der Reihe nach, dieselbe Regel wie im
Fenster: `Project::shown_materials`) und unter `cards` mit den Cards dieser Material-ID, die der
Slot in der Textur benutzt (`Backend::slot_uvs` liefert je Slot die Mitten seiner Dreiecke im
UV-Raum; eine Card zählt, wenn ihr Rechteck solche Mitten enthält). So findet man zu einer Stelle
am Kopf die Strand: Slot, seine Cards, deren Strands. `bake` antwortet mit einem Eintrag je Material-ID unter `materials` (der erste
steht zusätzlich wie bisher auf oberster Ebene); `export` nennt je Datei ihre Material-ID.

Kommandozeile: `--headless bake … [--id <name>]` (ohne `--id` die angehakten Material-IDs) und
`--headless render-preview … [--id <name>]` (ohne die erste). Im Dateinamen steht der Name der
Material-ID, sobald das Projekt mehr als eine hat (`{id}` im Muster, sonst vor dem Suffix).

Der Trait `Backend` hat sich dafür geändert: `PreviewRequest::material`, `bake(project,
materials)` → eine Zusammenfassung je Material-ID, `export(project, name, materials)`,
`MeshInfo::slots`.

## Clump: Lage und Maske (`MOD-3`)

`modifier_add` und `modifier_set` kennen für `clump` neben `count`, `strength`, `bias` und `rand`:
`centerRand` (0 = Zentren in gleichen Abständen, 1 = gewürfelt wie in älteren Projekten,
unter 0 = die gewürfelten Stellen gespiegelt; Regler −1 bis 1),
`translateX` (verschiebt alle Zentren: −1 = linker Rand der Strand, 0 = Mitte, 1 = rechter Rand),
`maskLeft` / `maskRight` (nur Haare, deren Wurzel quer zur Strand dazwischen liegt, werden
gezogen; 0 = linker Rand, 1 = rechter Rand) und die Mask-Kurve: `curveLeft` und `curveRight` sind
ihre Werte am linken und rechten Ende des Fensters (1 = ganz gezogen, 0 = gar nicht), `curvePts`
die Punkte dazwischen als Liste `[{"t": 0.4, "v": 0.8}]` (`[]` = Gerade). Ein neuer Clump liegt
gleichmäßig (`centerRand` 0); die Clumps der Beispiele tragen 1. Beispiel, ein Clump am linken
Rand, der sich nach rechts öffnet:
`{"kind": "clump", "strands": ["n2"], "props": {"count": 1, "translateX": -1, "curveLeft": 1, "curveRight": 0.2}}`.
`settings_copy` überträgt die Kurve mit. Die Beschreibung von `modifier_add` nennt alle Parameter
mit ihren Bereichen; sie kommt aus der Tabelle des Kerns.

## Maske, Contain und weitere Regler (`MOD-4` bis `MOD-6`)

- **Maske an jedem Modifier:** `maskLeft`, `maskRight`, `curveLeft`, `curveRight`, `curvePts`
  gelten jetzt für jeden Typ, nicht nur für `clump`. Beispiel, Frizz nur an den Rändern:
  `{"kind": "frizz", "strands": ["n2"], "props": {"amp": 0.05, "curvePts": [{"t": 0.5, "v": 0}]}}`.
  Die Beschreibung von `modifier_add` nennt die Maske einmal, nicht je Typ.
- **Clump:** `strengthRoot`, `strengthTip` und `strengthPts` sind die Strength curve von Root
  nach Tip (Vorgabe 0, 1 und `[]`: eine Gerade); `bias` ist die Potenz darauf.
- **Frizz:** `shared` (0 = jedes Haar eigenes Rauschen, 1 = alle dasselbe), `ampRand`.
  **Bend:** `end`. **Wave:** `freqRand`.
- **Neuer Typ `contain`:** hält die Haare im Rahmen der Strand. `mode` 0 = Cut (kürzt dort,
  wo ein Haar den Rahmen verlässt, mit `rand` um einen zufälligen Anteil früher), `mode` 1 =
  Bend (lenkt das Haar, `soft` = wie früh). Ans Ende des Stacks setzen:
  `{"kind": "contain", "strands": ["n2"], "props": {"mode": 1, "soft": 0.5}}`.
- Ein Schlüssel, den ein Typ nicht hat, gibt die Meldung mit der Liste der bekannten Schlüssel
  (auch wenn der Wert eine Liste ist).

## Fächer, Einrollen, Schräglage, Welle je Card, Sättigung (`MOD-7` bis `MOD-12`, `COL-8`, `COL-9`)

Alle neuen Parameter haben Vorgaben, mit denen ein Projekt aussieht wie zuvor; die Beschreibung
von `modifier_add` nennt sie mit ihren Bereichen.

- **Clump je Bündel:** `lengthRand` (eigene Länge), `curveRand` (bündelt auf eigener Höhe),
  `wander` und `wanderFreq` (eigener Schwung), `colorVar` (eigener Ton, Strähnchen). Eine
  Strähne, die in spitze Teilstränge auffächert:
  `strand_set` mit `{"fan": 2.8, "spread": 0.3}`, dann
  `{"kind": "clump", "strands": ["n2"], "props": {"count": 6, "strength": 1, "bias": 1, "strengthRoot": 0.1, "strengthTip": 0.98, "lengthRand": 0.45, "wander": 0.4, "colorVar": 0.6}}`.
- **Wave:** `per` 0 = Perioden je Haar, 1 = über die Strand, 2 = über die Card (Haare und Strands
  verschiedener Länge bleiben im Takt).
- **Length Cut:** `maxLen` begrenzt die Haarlänge (Anteil der Strand-Länge). Kurze Härchen über
  die Länge verstreut: `strand_set` mit `{"rootEnd": 80, "tipStart": 100}`, dann
  `{"kind": "cut", "strands": ["n2"], "props": {"amount": 0, "maxLen": 0.22}}`.
- **Bend:** `tighten` über 0 rollt die Strähne zum Ende hin ein:
  `{"kind": "bend", "strands": ["n2"], "props": {"angle": 200, "start": 0.75, "tighten": 0.6}}`.
- **Contain:** `frame` 1 nimmt die Card als Rahmen (auch für Strands auf einer CustomSpline).
- **Neuer Typ `slant`:** eigene Schräglage (`amount`, Card-Breiten) und eigener Bogen (`bow`) je
  Haar, für die Einzelhaare, die eine Strähne kreuzen. Unter die Clumps des Stacks setzen.
- **Strand:** `saturation` (0–1, Art Melanin) nimmt Farbe aus dem Pigment: 0,5 macht aus dem
  warmen Braun ein neutrales. Die Outline von `get_state` nennt es.

## Presets überschreiben und Namen von Kopien

`preset_save` nimmt `overwrite: true` (`COL-4`, „Update Preset“ im Reiter Color): Das Preset mit
dem Namen `name` bekommt die Werte der Strand und behält Namen und Platz; gibt es keines dieses
Namens, entsteht ein neues. Die Antwort sagt unter `updated`, was geschah. Ohne `overwrite`
entsteht wie bisher immer ein neues Preset, auch wenn es den Namen schon gibt. `overwrite`
verlangt `name`. Dasselbe gilt für Strand-Presets (`kind: "strand"`, `OBJ-14`, „Update Preset“
im Reiter Strand).

Die Presets liegen in zwei Dateien (`OBJ-11`): die eigenen in `presets.json`, die
Änderungen an mitgelieferten in `presets-overrides.json` daneben. `preset_list` nennt je Preset
`builtin` (mitgeliefert oder nicht) und die beiden Dateien (`file`, `overrides_file`). Die
Antwort von `preset_save` nennt `builtin` und unter `file` die Datei, in der dieses Preset
steht. Wer `overrides_file` löscht, hat die mitgelieferten Presets wieder im Original.

Kopien tragen höchstens einen Kopie-Zusatz (`OBJ-13`): `material_duplicate` nennt die Kopien
`Hair_copy`, `Hair_copy2`, `Hair_copy3` (eindeutig, auch wenn eine Kopie kopiert wird);
`duplicate` und `paste` über `command` nennen eine Card `Card_01_copy`, auch wenn `Card_01_copy`
kopiert wird. `paste` nimmt `"moved": true` für Ausgeschnittenes: Cards behalten Namen und Platz.

## Das Bild des 3D-Viewports (`MCP-4`)

`render_3d` liefert den 3D-Viewport als PNG: das Mesh des Projekts mit Haar-Shader und den
Haaren des Projekts, wie das Fenster es zeigt, sobald es steht.
`render_preview` zeigt dagegen den UV-Space einer Material-ID.

| Argument | Bedeutung |
|---|---|
| `path` | PNG-Datei. Ohne `path` kommen die Bilder als Bildblöcke im Ergebnis; mit `path` als Dateien, dazu je Bild eine kleine Vorschau im Ergebnis (siehe `inline`); bei mehreren Ansichten steht der Name der Ansicht im Dateinamen (`shot_front.png`) |
| `inline` | was das Ergebnis als Bild trägt: `full` (das ganze Bild, Vorgabe ohne `path`), `preview` (längste Seite 512 Pixel, Vorgabe mit `path`), `none` (nur die Datei, braucht `path`). Dieselbe Regel bei `render_preview` (`tools::inline`) |
| `width`, `height` | 16 bis 4096, Vorgabe 1600 × 1000 |
| `view` | `figure_left`, `figure_right` (die linke bzw. rechte Seite einer Figur, die nach +Z schaut), `front` (Kamera auf +Z), `back` (−Z), `top`, `three_quarter` (Vorgabe), `current` (Richtung der Kamera des Fensters) |
| `frame` | Vorgabe `true`: die sichtbaren Meshes einpassen wie die Taste F (`3D-10`): Sie füllen das Bild bis auf 5 % Rand an der begrenzenden Seite. `false` behält Zielpunkt und Abstand der Kamera des Fensters (ohne Fenster: einer frisch geladenen Szene) |
| `focus` | diese Meshes einpassen statt alles Sichtbaren; gezeichnet werden weiter alle. Ein Eintrag ist ein Mesh-Name oder ein Material-Slot eines Meshes (`{"mesh": "Hair_Fringe", "slot": "M_Hair_Fringe"}`): Ein Mesh enthält oft mehr, als sein Name sagt. Für eine Nahaufnahme eines Teils, zusammen mit `distance` |
| `orbit_yaw`, `orbit_pitch`, `distance` | Grad um die Hochachse und nach oben, von `view` aus; Faktor auf den eingepassten Abstand (0,5 = halb so weit: eine Nahaufnahme der Mitte dessen, was eingepasst wurde) |
| `eye`, `target`, `fov` | freie Kamera als `[x, y, z]` in den Einheiten des Meshes, y oben (`bounds` in der Antwort und in `mesh_list` nennen den Raum); `fov` senkrecht in Grad (Vorgabe 45). Nicht zusammen mit `view`, `frame`, `focus`, `orbit_*`, `distance` |
| `light_yaw` | Drehung von Licht und Umgebung in Grad; Vorgabe die des Fensters, ohne Fenster 0 |
| `views` | bis zu 16 Ansichten: je Eintrag ein Name (`"front"`) oder ein Objekt mit `name`, `view`, `frame`, `orbit_yaw`, `orbit_pitch`, `distance` oder `eye` und `target`, dazu `fov`, `light_yaw`. Was ein Eintrag nicht sagt, kommt aus den Argumenten des Aufrufs |
| `aa` | `off` (1 Bild), `standard` (16 gemittelt, Vorgabe), `high` (64): die Stufen des Viewports (`3D-9`) |
| `channel` | `shaded` (Vorgabe) oder ein Kanal der Haar-Maps auf den Haarkarten: `albedo`, `alpha`, `spec`, `depth`, `direction`, `roottip`, `id` |
| `hair` | Haar-Regler nur für diesen Aufruf, z. B. `{"unlit": true}`; das Projekt behält seine |
| `background` | `viewport` (grauer Verlauf des Fensters, Vorgabe), `transparent`, `#rrggbb` |
| `meshes` | nur diese zeigen, der Rest wird nicht gezeichnet. Ein Eintrag ist ein Mesh-Name (aus `mesh_list`) oder ein Material-Slot eines Meshes (`{"mesh": "Hair_Fringe", "slot": "M_Hair_Fringe"}`); von einem Mesh, das nur mit Slots genannt ist, fehlen die übrigen Slots. `frame` passt ein, was gezeichnet wird; `bounds` in der Antwort ist der Kasten darum |

`left` und `right` gibt es als `view` nicht mehr (seit 2026-12-22): Als Seiten
der Welt zeigten sie die jeweils andere Seite der Figur. Wer sie nennt, bekommt eine
Fehlermeldung, die auf `figure_right` bzw. `figure_left` zeigt (`ViewDirection::removed`).

Die Antwort nennt je Bild unter `images` Name, Größe, `path` (wenn geschrieben, mit `/`),
`inline` (was als Bild mitkam, bei einer Vorschau dazu `inline_size`), `shows` (in Worten, welche
Seite einer Figur, die nach +Z schaut, das Bild zeigt: „the left side of a figure that faces
+Z“), die verwendete Kamera (`camera`: `eye`, `target`, `fov`, dazu `yaw`, `pitch`, `distance`
der Orbit-Kamera, `yaw` 0 = von vorn, 90 = von +X) und `light_yaw`. `eye`, `target` und `fov`
genügen, um dasselbe Bild erneut zu bekommen. Außerdem: `bounds` (kleinste und größte Ecke der
sichtbaren Meshes), `aa_pictures` (gemittelte Bilder: 1, 16 oder 64), `environment` (Name der
HDRI-Datei oder `built-in studio`), `mesh_file` (wie das Projekt sie nennt), `mesh_path` (wo sie
gefunden wurde), `meshes` (die sichtbaren), `hair`, `setup_ms`, `render_ms`, bei Bedarf
`notices` und `note` (wenn das Bild im Ergebnis nur eine Vorschau ist).

Für eine KI gebaut (Probe mit einem Agenten ohne Kenntnis des Codes):
`project_open` nennt `mesh_file` und die Meshes; `card_set`, `strand_set` und
`modifier_set` antworten unter `previous` mit den Werten, die sie ersetzt haben; die Outline
von `get_state` nennt je Strand `colorMode` und die Farbwerte dieser Art (`colRoot` und
`colTip`, oder `melanin`, `redness`, `dye`, `tintRoot`, `tintTip`, `melaninVar`); `mesh_list`
nennt je Mesh `bounds` und `slot_bounds`, bei Haar-Meshes je Slot `bounds`.

Farbe über das Pigment (`COL-7`): `strand_set` und `strand_add` nehmen `colorMode`
(`"colors"` oder `"melanin"`), `melanin`, `redness`, `melaninVar` (je 0–1, ein Wert außerhalb
ist ein Fehler, der Feld und Bereich nennt), `dye`, `tintRoot` und `tintTip` (`"#rrggbb"`,
Weiß = keine). Jede Art behält ihre Werte, während die andere gilt. `preset_apply` setzt mit
einem Farb-Preset auch die Art (ein Preset aus Root- und Tip-Farbe schaltet auf `colors`, ein
Pigment-Preset wie `Auburn` auf `melanin`), `preset_save` speichert die Werte der Art der
Strand, `preset_list` nennt sie unter `values`. Eine Beschreibung der Regler steht bei
`strand_set`.

Die Szene ist neben dem Fenster die des Fensters. Ohne Fenster ist es die Mesh-Datei, die das
Projekt nennt (nach `mesh_import` oder aus der Projektdatei), gesucht wie im Fenster: wie
geschrieben, sonst neben der Projektdatei. Der Server ohne Fenster lädt sie schon beim Öffnen
eines Projekts (`--mcp <projekt.json>`, `project_open`), wie das Fenster: Der Trait `Backend` hat
dafür `project_opened(project, project_file)`; das Backend der Exe lädt die Datei und nennt
ihre Meshes (`OpenedScene`). Fehlt die Datei, öffnet das Projekt ohne Szene und `project_open`
sagt es unter `mesh_note`. Neben dem Fenster lädt die App das Mesh wie bei File → Open
(`App::answer_mcp`); die Antwort sagt dann unter `mesh_note`, dass es lädt, und die Aufrufe
danach warten, bis es da ist. Beide Server verhalten sich gleich. Ohne Mesh, mit einer
Mesh-Datei, die fehlt, mit `eye` =
`target` oder mit Werten außerhalb der Bereiche antwortet das Werkzeug mit einer Meldung, die
sagt, was fehlt.

Das Werkzeug liest nur: kein Undo-Schritt, das Projekt gilt nicht als geändert, die Kamera des
Fensters bleibt. Es steht in `tools::BACKGROUND_TOOLS`; die App gibt dem Thread eine Kopie ihrer
Szene mit (`SceneView::twin`).

Kommandozeile: `--headless render-3d <projekt.json> --out bild.png` mit den Schaltern `--size
1600x1000`, `--view` (mehrfach = mehrere Dateien), `--orbit-yaw`, `--orbit-pitch`, `--distance`,
`--no-frame`, `--eye x,y,z`, `--target x,y,z`, `--fov`, `--light-yaw`, `--aa`, `--channel`,
`--hair unlit,roughness=0.2`, `--background`, `--mesh` (mehrfach), `--focus` (mehrfach).
`cli::parse_args` übersetzt
sie in die Argumente des Werkzeugs, `cli::run_render_3d` ruft das Werkzeug auf: Kommandozeile
und MCP sind derselbe Code.

Der Trait `Backend` hat dafür die Methode `render_3d(project, project_file, request)`
(`Render3dRequest`, `View3d`, `Camera3d`, `Rendered3d`).

## Einstellungen kopieren (`OBJ-12`)

`settings_copy` überträgt die Einstellungen eines Eintrags auf andere desselben Typs, ohne
Zwischenablage und als ein Undo-Schritt: `from` und `to` sind Einträge `{"kind", "id"}` mit
`kind` = `card`, `strand`, `spline`, `modifier` oder `material` (bei `material` ist `id` die Id
oder der Name). Strand → Strands: Form und Farbe, nicht Platzierung, Schloss und Modifier;
Modifier → Modifier desselben Typs; Card → Cards: `w`, `h`, `rot`, `mirror`; CustomSpline →
CustomSplines: die Punkte; Material-ID → Material-IDs: `ratio`, `orient`. Die Antwort nennt
unter `settings` die übertragenen Werte, unter `applied` die Zahl der geänderten Einträge und
unter `skipped` die Ziele anderen Typs, die unverändert blieben. Passt kein Ziel, ist der
Aufruf ein Fehler und ändert nichts. Eigene Werte (auch nur einen Teil der Felder) schreibt das
Kern-Kommando über `command`:
`{"cmd": "settings_paste", "settings": {"of": "modifier", "type": "wave", "values": {"amp": 0.2}}, "targets": [{"kind": "modifier", "id": "n6"}]}`.

## Ausprobieren ohne Renderer

```
cargo run -p fhs-mcp --target-dir target/ap6 --example mock_server -- --mcp samples/LongHair_A.fhs.json
cargo run -p fhs-mcp --target-dir target/ap6 --example mock_server -- --mcp-port 8765
cargo run -p fhs-mcp --target-dir target/ap6 --example mock_server -- --headless bake samples/LongHair_A.fhs.json --out target/ap6/tmp/bake
```

Die Attrappe liefert einfarbige Vorschaubilder und kleine Platzhalter-Dateien.

## Tests

```
cargo test   -p fhs-mcp --target-dir target/ap6
cargo clippy -p fhs-mcp --target-dir target/ap6 --all-targets -- -D warnings
```

Die Tests schreiben nur unter `target/ap6/tmp/fhs-mcp/`.
