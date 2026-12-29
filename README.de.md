# FastHairStrand

<img src="assets/icon.png" alt="FastHairStrand" width="96" align="right">

**Deutsch** · [English](README.md)

Ein Windows-Programm, das **die Texturen für Haircards erzeugt**. Strähnen entstehen aus
prozeduralen Haar-Splines mit einem Stapel von Modifiern, werden als Cards im UV-Space
angeordnet und sind sofort am eigenen Haar-Mesh mit einem Haar-Shader zu sehen. Danach backt das
Programm Albedo, Alpha, Specular, Depth, Normal, Direction, Root-Tip, ID und Ambient Occlusion.
Kein Projekt-Setup, keine Installation, kein Konto.

Erzeugt werden **nur Texturen**. Haarkarten-Meshes werden importiert (FBX, glTF, GLB), um das
Ergebnis an einem Kopf anzusehen; sie werden nie erzeugt oder exportiert.

Neben dem Fenster gibt es einen Headless-Modus für Skripte und einen MCP-Server: Eine Pipeline
oder ein KI-Agent kann Projekte bauen, ändern, rendern und backen, ohne dass jemand die Maus
anfasst.

![FastHairStrand](docs/screenshot.png)

Die Texturen sind prozedural und deterministisch: Dasselbe Projekt ergibt dieselben Pixel, im
Fenster, im Bake und ohne Fenster.

## Download

Die aktuelle Version liegt unter **[Releases](https://github.com/UlrichThuemmler/FastHairStrand/releases/latest)**:
`FastHairStrand-<version>-win-x64.zip`. An beliebiger Stelle entpacken und `fasthairstrand.exe`
starten; die Ordner `hdri` und `samples` bleiben daneben. **File → Select Sample…** öffnet eines
der 37 Beispielprojekte.

Das Programm ist nicht signiert; Windows SmartScreen kann beim ersten Start warnen:
„Weitere Informationen“ → „Trotzdem ausführen“.

Voraussetzungen: Windows 10/11 (64 Bit) und eine Grafikkarte mit DirectX 12.

![Haar am Kopf](docs/screenshot-3d.png)

## Was das Programm kann

- **Material-IDs**: Ein Projekt enthält einen oder mehrere Textursätze. Jede *Material-ID* hat
  ihren eigenen UV-Space (Ratio 1:1 bis 8:1, horizontal oder vertikal) mit eigenen Cards, wird in
  eigene Dateien gebacken und im Material-Fenster unten im 3D-Viewport den Material-Slots der
  Haar-Meshes zugewiesen. So trägt ein Mesh zwei Texturen, zum Beispiel lange Haare und Pony.
- **UV-Space**: das Textur-Dokument der aktiven Material-ID. *Cards* sind Rechtecke, die den
  UV-Inseln der Haarkarten entsprechen. In jeder Card liegen *Strands*; eine Strand erzeugt viele
  *Splines* (einzelne Haare) und trägt einen Stack von *Modifiern* (Clump, Wave / Curl, Frizz,
  Flyaway, Length Cut, Taper, Bend, Contain, Slant). Eine *CustomSpline* ist eine Bezier-Kurve in
  einer Card, der Strands folgen können.
- **Strähnen, die auffächern, sich einrollen und kreuzen**: Jeder Clump eines Clump-Modifiers
  kann seine eigene Länge, seinen eigenen Schwung und seinen eigenen Ton haben, sodass eine
  Strand in spitze Teilstränge auffächert; *Bend* mit *Tighten* rollt eine Strähne am Ende ein;
  *Slant* gibt jedem Haar eine eigene Schräglage und einen eigenen Bogen, für die Einzelhaare,
  die eine Strähne kreuzen; eine Welle kann ihre Perioden über die Card zählen, sodass Haare
  verschiedener Länge im Takt schwingen.
- **Clumps, wo man sie haben will**: Die Clumps eines Clump-Modifiers liegen gleichmäßig über die
  Breite der Strand, ein einzelner in der Mitte. *Translate X* verschiebt sie (−1 = linker Rand
  der Strand, 0 = Mitte, 1 = rechter Rand), und eine *Strength curve* von Root nach Tip bestimmt,
  wie die Haare zusammenlaufen.
- **Eine Maske an jedem Modifier**: Ein Fenster über die Breite der Strand und eine Kurve
  bestimmen, auf welche Haare ein Modifier wie stark wirkt. So bleibt ein Clump auf einer Seite
  eng und geht zur anderen in die Breite, Frizz sitzt nur an den Rändern, eine Welle nur auf
  einer Hälfte.
- **Haare, die in ihrer Strand bleiben**: Der Modifier *Contain* hält die Haare im Rahmen der
  Strand. Er kürzt sie dort, wo sie ihn verlassen (mit einem zufälligen Anteil, damit die Enden
  keine Linie bilden), oder biegt sie so, dass sie drin bleiben.
- **Lange Haare ohne erzwungene Variation**: Die Root- und Tip-Zonen, in denen Haare zufällig
  beginnen und enden, werden in Prozent der Strand-Länge eingestellt und dürfen beide null sein.
- **Farbe pro Spline entlang ihrer UV-Länge**, pro Pixel ausgewertet: keine Abstufungen, egal wie
  viele Segmente.
- **Haarfarbe aus dem Pigment**: Neben Root- und Tip-Farbe kann eine Strand ihre Farbe aus
  Melanin (von Weiß über Blond und Braun nach Schwarz), Redness (Anteil des roten Pigments),
  einer Färbung und zwei Tönungen beziehen; Melanin variation streut das Pigment von Haar zu
  Haar, sodass hellere Haare auch ihren Farbton verschieben. Die Absorption folgt dem
  veröffentlichten Pigmentmodell der Haar-Darstellung (Eumelanin und Phäomelanin).
- **3D-Viewport**: PBR, Umgebungslicht aus HDRI, Schatten und SSAO für den Kopf; ein Haar-Shader
  (Marschner-Modell in der Karis-Näherung) für die Haarkarten. Der Haar-Shader liest die Maps live
  aus dem Projekt: Eine Änderung im UV-Space erscheint ohne Bake am Kopf.
- **Bake und Export**: 512 bis 8192 Pixel, Supersampling 1× / 2× / 4×, Padding, PNG / TGA / EXR,
  einzelne Dateien oder Depth / ID / Root-Tip / AO in eine RGBA-Datei gepackt. Viewport (Qualität
  „Render“), Bake und Headless liefern dasselbe Bild.
- **Projekte** sind eine lesbare JSON-Datei (`*.fhs.json`). Neben der Textur steht darin, was
  der 3D-Viewport zeigt: die Mesh-Datei, welche Meshes Haar sind, die Umgebung und die Regler des
  Haar-Shaders. Presets (Farben, Strand-Formen) und Einstellungen liegen neben dem Programm.

## Aufbau des Repositorys

```
crates/
  core/    fhs-core        Datenmodell, JSON, Geometrie, Strand-Erzeugung, Kommandos, Undo. Ohne GPU, ohne UI.
  render/  fhs-render      wgpu: Mesh-Import, PBR / IBL / Schatten / SSAO, Strand-Renderer, Bake, Haar-Shader.
  mcp/     fhs-mcp         MCP-Dienst (stdio, HTTP), Werkzeuge, Kommandozeile. Kennt nur den Kern.
  app/     fasthairstrand  das Fenster: UV-Editor, Outliner, Reiter, i18n, Einstellungen.
assets/    Icon (erzeugt mit `cargo run -p fhs-render --example make_icon`), eingebaute Studio-Umgebung
hdri/      Umgebungsbilder für den 3D-Viewport (CC0, Poly Haven)
samples/   Beispielprojekte (*.fhs.json) mit ihren Bildern (*.thumb.png) und Meshes; strands/ enthält 35 Frisuren, jede mit Kopf
mockup/    index.html, die klickbare Verhaltensreferenz
packaging/ Kurzanleitungen, die ins Paket kommen
tools/     build_strand_samples.py baut die Strähnen-Beispiele über den MCP-Server; third_party_licenses.py schreibt THIRD-PARTY-LICENSES.txt
docs/      Bilder für diese Seite
```

Abhängigkeiten zeigen in eine Richtung: `app → render → core` und `app → mcp → core`.

## Bedienung

`fasthairstrand.exe` starten, dann **File → Select Sample…** und eines der Bilder anklicken (die
ersten beiden sind ganze Frisuren mit Kopf, die übrigen einzelne Strähnen; Deutsch: Tools →
Language).
Das „?“ in der Kopfleiste (oder F10) zeigt alle Hotkeys. In Kurzform:

| Tasten | Wirkung |
|---|---|
| F1 / F2 / F3 | UV-Space / 3D-Viewport / Split (Trenner ziehen, Doppelklick: 50 / 50) |
| Tab | Bedienelemente aus- und einblenden |
| 1 / 2 / 3 | Cards / Strands / CustomSplines auswählen |
| Q W E R T | auswählen, verschieben, drehen, skalieren, Edit (T: Kante ziehen, Shift: beide Seiten) |
| Linke Maustaste | auswählen · Ctrl / Shift: hinzufügen oder entfernen · ziehen: verschieben · auf leerer Fläche ziehen: Auswahlrahmen |
| Mittlere Taste ziehen, Mausrad, F | verschieben, Zoom zum Cursor, Auswahl einpassen |
| H / Alt+H | Auswahl ausblenden / alles einblenden |
| Ctrl+C / X / V, Ctrl+D, Entf | Zwischenablage für Modifier, Strands, CustomSplines und Cards; duplizieren; löschen |
| Ctrl+Shift+C / Ctrl+Shift+V | Einstellungen des zuletzt gewählten Eintrags kopieren / auf alle ausgewählten Einträge desselben Typs einfügen (Strand: Form und Farbe, nicht die Platzierung; Modifier: nur auf dieselbe Art; Card: Größe, Rotation, Spiegelung; CustomSpline: der Kurvenverlauf). Material-IDs: „Copy Settings“ / „Paste Settings“ im Zahnrad-Menü |
| Ctrl+Z / Ctrl+Y | rückgängig / wiederholen (ein Slider-Zug ist ein Schritt) |
| Ctrl+S / Ctrl+Shift+S / Ctrl+O | speichern / speichern unter / öffnen |
| Ctrl+Shift+E | die angehakten Kanäle der angehakten Material-IDs backen und die Dateien exportieren, in einem Schritt (auch File → Bake & Export Textures; der Menüeintrag öffnet zusätzlich den Reiter Bake) |
| Doppelklick auf einen Namen | im Outliner umbenennen |
| CustomSpline (3) | Punkte und Griffe ziehen (Shift: nur drehen, Alt: brechen), Doppelklick auf die Kurve: Punkt einfügen, Ctrl+Klick: anhängen, Entf: löschen |
| 3D-Viewport | Alt + linke Taste: drehen · mittlere Taste: verschieben · Mausrad: Zoom · Alt + mittlere Taste: Licht und Umgebung drehen · Klick: Mesh auswählen |

Snap-Buttons oben rechts im UV-Space: **Border** (Cards rasten am Dokumentrand, Strands bleiben
in ihrer Card), **5°** (Drehen in Schritten, Ctrl kehrt um), **UV** (Cards rasten an den UV-Kanten
der ausgewählten Meshes).

Slider arbeiten relativ: langsam ziehen für feine, schnell für grobe Schritte; ein Klick springt.
Ein getippter Wert über dem Slider-Bereich wird das neue Ende dieses Sliders.

Meshes: eine FBX- / glTF- / GLB-Datei ins Fenster ziehen; sie ersetzt das geladene Mesh. Jedes
importierte Mesh liegt zuerst in **PBR-Default**; die Haarkarten zieht man in der Mesh-Liste auf
**PBR-Hair**. Die Regler oben links im 3D-Viewport (Scatter, Specular, Roughness, Tangent,
Backlit, Unlit) gehören zum Haar-Shader. Darunter verfeinert **Anti-Aliasing** (Aus, Standard,
Hoch) das Bild, sobald sich nichts mehr bewegt: Dünnes Haar wird eine saubere Linie statt
einzelner Punkte; die Stufe ist eine Einstellung des Programms und steht in der `settings.ini`.
Shading-Gruppen, Haar-Regler und die im Reiter Doc
gewählte Umgebung werden mit dem Projekt gespeichert.

Material-IDs: Die Liste links im UV-Space zeigt jede Material-ID als Leiste, darunter ihre Cards.
**+ ID** legt eine an, ein Klick macht sie zur aktiven (der UV-Space zeigt genau diese ID), ein
Doppelklick benennt sie um, das Zahnrad rechts stellt Ratio und Ausrichtung ein und bietet
Duplizieren, Verschieben und Löschen. Cards zieht man auf eine andere Leiste, um sie zu
verschieben. Ein Mesh bekommt seine Textur, indem man eine Leiste auf einen Slot im
Material-Fenster unten im 3D-Viewport zieht (oder die ID dort auswählt); Slots ohne Zuordnung
tragen den Zusatz „auto“ und zeigen die IDs der Reihe nach: das erste Material der Haar-Meshes
die erste ID, das zweite die zweite und so weiter. Ein Mesh mit zwei Materialien passt so ohne
Ziehen zu einem Projekt mit zwei IDs. Mesh-UVs und UV-Snapping richten sich nach der aktiven ID: Nur
Slots, die sie benutzen, erscheinen. Ein kleiner Pfeil am unteren Rand des Material-Fensters
klappt es ein. Bake und Export schreiben je ID einen Satz Dateien: Der Reiter Bake listet jede
Material-ID mit einem Haken (darüber „All“), gebacken werden die angehakten; die Haken werden mit
dem Projekt gespeichert. Der Name der ID steht immer im Dateinamen, auch bei nur einer ID (`{id}`
im Muster, fehlt es, wird es von selbst ergänzt): `T_LongHair_A_ID_01_A.png`. Das Löschen einer
ID, die Cards enthält, fragt vorher nach.
Das Beispiel **LongHair TwoIDs** (File → Select Sample…) zeigt das alles. Ein Beispiel öffnet als
unbenanntes Projekt: Ctrl+S fragt nach einem eigenen Namen und Ort und überschreibt das Beispiel
nie; sein Mesh bleibt, wo es ist, und wird wiedergefunden.

Im Reiter Doc lässt sich auch der Grund des UV-Space wählen (dunkles, mittleres oder helles Grau)
für die Ansichten Shaded und Albedo: Dunkles Haar ist auf hellerem Grund besser zu beurteilen. Das
ist nur eine Anzeige-Einstellung.

**Interpolation** (Reiter Doc) legt fest, wie die Haar-Splines unterteilt werden, wie die
Interpolation einer Spline in 3ds Max. Mit *Adaptiv* an (Standard) bekommt jedes Haar seine
Punkte dort, wo es dreht: viele in einer Locke, zwei auf einem geraden Haar. Locken sind damit
rund, und glattes Haar bleibt billig. Mit *Adaptiv* aus bekommt jedes Haar gleich viele,
gleichmäßig verteilte Segmente (*Steps*). Die Einstellung gehört zum Projekt und ändert die
gebackenen Texturen. Ein Bake rechnet immer in der Qualität Render, egal welche Stufe die
Kopfleiste zeigt.

Fenster schließen, File → New und das Öffnen eines Projekts fragen nach, bevor ungespeicherte
Änderungen verloren gehen. **File → Open Recent** („Zuletzt geöffnet“) zeigt die fünf zuletzt
geöffneten oder gespeicherten Projekte, das jüngste oben (neben dem Namen der Ordner, der ganze
Pfad als Hover-Text); ein Projekt, dessen Datei es nicht mehr gibt oder die sich nicht öffnen lässt, wird
gemeldet und verschwindet aus der Liste, **Clear Recent** („Liste leeren“) leert sie. Die Liste steht in der `settings.ini`.

## Ohne Fenster

```
fasthairstrand.exe --headless bake <projekt.json> --out <ordner> [--res 4096]
fasthairstrand.exe --headless render-preview <projekt.json> --channel albedo --out vorschau.png [--size 1024]
fasthairstrand.exe --headless render-3d <projekt.json> --out kopf.png [--size 1600x1000] [--view front] [--aa high]
fasthairstrand.exe --help | more
```

Kanäle: `shaded, albedo, alpha, spec, depth, normal, direction, roottip, id, ao`. Exit-Codes:
0 Erfolg, 1 der Befehl ist fehlgeschlagen, 2 falsche Kommandozeile. Der Release-Build hat kein
Konsolenfenster: Seine Ausgabe erscheint, wenn sie umgeleitet wird.

`render-preview` rendert den UV-Space einer Material-ID. `render-3d` rendert den
**3D-Viewport**: das Mesh, das das Projekt nennt, mit dem Haar-Shader und den Haaren des
Projekts, beleuchtet von seiner Umgebung, genau so, wie das Fenster es zeigt, sobald es steht
(derselbe Renderer, in der Vorgabe 16 gemittelte Bilder). Damit lässt sich der Look am Kopf
beurteilen oder mit einer anderen Engine vergleichen, ohne das Fenster zu öffnen. `--view` ist
`front`, `back`, `figure_left`, `figure_right`, `top` oder `three_quarter`; `figure_left` und
`figure_right` sind die eigenen Seiten einer Figur, die nach +Z schaut (Kamera auf +X bzw. −X;
`left` und `right` gibt es nicht, als Seiten der Welt zeigten sie die jeweils andere Seite). Die
Ansicht wird eingepasst wie
mit der Taste F im Fenster (die Meshes füllen das Bild bis auf 5 % Rand; `--no-frame` behält den
Abstand einer frisch geladenen Szene, `--focus <mesh>` passt ein Mesh ein, die anderen bleiben
sichtbar); mehrere `--view` schreiben mehrere Dateien (`kopf_front.png`, …). `--orbit-yaw`, `--orbit-pitch`
und `--distance` drehen und bewegen die Kamera von dort, `--eye x,y,z --target x,y,z --fov 30`
stellen sie frei, `--light-yaw` dreht Licht und Umgebung, `--aa off|standard|high` mittelt 1, 16
oder 64 Bilder, `--channel` zeigt einen Kanal der Haar-Maps auf den Karten, `--hair unlit` setzt
Haar-Regler für dieses Bild, `--background viewport|transparent|#rrggbb` wählt, was hinter dem
Kopf liegt, `--mesh <name>` zeigt nur dieses Mesh, `--mesh <mesh>:<slot>` nur diesen Material-Slot davon
(den Pony ohne die Seitensträhnen desselben Meshes). Ein Projekt ohne Mesh gibt eine Fehlermeldung,
die das sagt.

## MCP

Zwei Wege, einen Agenten anzubinden (Model Context Protocol, JSON-RPC 2.0):

**Ohne Fenster** startet der Client das Programm und spricht über stdio mit ihm:

```json
{
  "mcpServers": {
    "fasthairstrand": {
      "command": "C:/pfad/zu/fasthairstrand.exe",
      "args": ["--mcp"]
    }
  }
}
```

**Neben dem Fenster**, jede Änderung ist sofort zu sehen:
`fasthairstrand.exe <projekt.json> --mcp-port 47600` starten und über HTTP verbinden:

```json
{
  "mcpServers": {
    "fasthairstrand": { "type": "http", "url": "http://127.0.0.1:47600/mcp" }
  }
}
```

Der Server lauscht nur auf `127.0.0.1`; die Adresse mit `127.0.0.1` schreiben, nicht mit
`localhost`. **Tools → MCP Server & Headless** im Programm zeigt beide Konfigurationen mit dem
richtigen Pfad.

Werkzeuge: `project_new`, `project_open`, `project_save`, `get_state`, `document_set`, `card_add`,
`card_set`, `card_delete`, `card_mirror`, `spline_add`, `spline_set_points`, `spline_delete`,
`strand_add`, `strand_set`, `strand_delete`, `modifier_add`, `modifier_set`, `modifier_delete`,
`modifier_move`, `preset_list`, `preset_apply`, `preset_save`, `settings_copy`, `set_visible`,
`undo`, `redo`,
`mesh_import`, `mesh_list`, `mesh_shading_set`, `hair_set`, `mesh_uvs`, `render_preview`,
`render_3d`, `bake`, `export`, `material_list`, `material_add`, `material_set`, `material_delete`, `material_move`,
`material_duplicate`, `material_select`, `card_move`, `slot_assign` und `command` (jedes Kommando
des Kerns, zum Beispiel `scene_environment_set`). `export` ohne `out` schreibt in den Ordner, den
das Projekt nennt; ein relativer Ordner gilt relativ zur Projektdatei (ein Projekt ohne Datei
braucht einen vollständigen Pfad). Werkzeuge, die auf einem
UV-Space arbeiten (`document_set`, `card_add`, `mesh_uvs`, `render_preview`, `bake`, `export`),
nehmen wahlweise `material` (Id oder Name); ohne die Angabe gilt die aktive Material-ID, bei
`bake` und `export` gelten alle. Auf der Kommandozeile heißt dasselbe `--id <name>`.

`render_3d` liefert das Bild des 3D-Viewports (die Schalter von `--headless render-3d` oben als
Argumente: `view`, `views`, `eye`, `target`, `fov`, `frame`, `orbit_yaw`, `orbit_pitch`,
`distance`, `focus`, `light_yaw`, `aa`, `channel`, `hair`, `background`, `meshes`, `width`,
`height`, `path`, `inline`). Ein geöffnetes Projekt (`--mcp <projekt.json>`, `project_open`)
bringt das Mesh mit, das es nennt, ohne Fenster und neben dem Fenster. Neben dem Fenster rendert
`render_3d` die Szene des Fensters, auch die eines ungespeicherten
Projekts, mit `view: "current"` und `frame: false` aus der Kamera des Fensters; Fenster und
Projekt bleiben, wie sie sind. Die Antwort nennt je Bild die Kamera (`eye`, `target`, `fov`); das
genügt, um dasselbe Bild erneut zu rendern. Sie sagt außerdem in Worten, welche Seite der Figur
das Bild zeigt (`shows`). Ohne `path` ist das Bild die Antwort; mit `path` steht das Bild in der
Datei, und die Antwort trägt eine kleine Vorschau (längste Seite 512 Pixel), damit ein Agent
sein Ergebnis ansehen kann, ohne dass große Bilder seinen Kontext füllen. `inline` (`full`,
`preview`, `none`) legt es anders fest; `render_preview` folgt derselben Regel.

## Aus dem Quelltext bauen

Nötig sind [Rust](https://rustup.rs) 1.95 oder neuer (stable, MSVC, Ziel
`x86_64-pc-windows-msvc`) und die Visual Studio Build Tools mit dem C++-Workload (ufbx wird aus
C übersetzt).

```
cargo run   -p fasthairstrand --release -- samples/LongHair_A.fhs.json
cargo test  --workspace
cargo clippy --workspace --all-targets -- -D warnings
build.bat                 Release-Build: target\release\fasthairstrand.exe
build.bat package         Release-Build und Paketordner dist\FastHairStrand
```

`package.ps1` füllt `dist\FastHairStrand\` mit der Exe, `hdri\`, `samples\`, den Lizenzen und
den Kurzanleitungen (`-Zip` legt zusätzlich das Archiv an, das in ein Release kommt). Der Ordner
ist in sich vollständig und lässt sich an jede Stelle kopieren.
`python tools/third_party_licenses.py` schreibt `THIRD-PARTY-LICENSES.txt` neu, wenn sich die
Abhängigkeiten geändert haben.

Das Programm legt `settings.ini` und `presets.json` neben der Exe ab. Mit `--settings=<datei>`
benutzt ein Lauf eine andere Einstellungsdatei, damit ein Probelauf die echte Datei nicht
ändert. Ein solcher Lauf hält seine Presets in einer `presets.json` neben dieser
Einstellungsdatei; `--presets=<datei>` nennt eine andere.

Die mitgelieferten Presets (Brown, Blonde, …, Dense clumps, …) stecken im Programm.
`presets.json` enthält die Presets, die man selbst angelegt hat. Was man an einem
mitgelieferten Preset ändert („Update Preset“, Löschen), steht in `presets-overrides.json`
daneben. **Wer `presets-overrides.json` löscht, hat die mitgelieferten Presets wieder im
Original; die eigenen bleiben.** Eine `presets.json` einer älteren Version (alles in einer
Liste) wird unverändert übernommen.

Gebaut mit Rust, [egui](https://github.com/emilk/egui), [wgpu](https://wgpu.rs) (DirectX 12),
[ufbx](https://github.com/ufbx/ufbx), [gltf](https://crates.io/crates/gltf),
[mikktspace](https://crates.io/crates/mikktspace) und [rayon](https://crates.io/crates/rayon).

## Lizenz

[MIT](LICENSE) © 2026 Ulrich Thümmler

Fremde Bestandteile: Die Rust-Crates, aus denen das Programm gebaut ist, stehen unter ihren
eigenen Lizenzen (überwiegend MIT / Apache-2.0); [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt)
nennt jede mit ihrem Lizenztext und liegt dem Download bei. Die Umgebungsbilder in `hdri/`
stammen von [Poly Haven](https://polyhaven.com) (CC0, siehe `hdri/README.md`). Teile des
3D-Viewports sind aus [MeshInspector](https://github.com/UlrichThuemmler/MeshInspector)
übernommen (MIT, derselbe Autor); die Dateien nennen das in ihrem Kopf.
