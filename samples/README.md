# Beispielprojekte

- `LongHair_A.fhs.json` – das Standardprojekt des Mockups, seit 2026-12-15 in Format-Version 5
  (eine Material-ID `ID_01` mit allen Cards; `scene` nennt die vier Haar-Meshes von
  `HeadHair.glb` als PBR-Hair, das eingebaute Studio als Umgebung und die Vorgaben der
  Haar-Regler): sechs Cards, neun
  Strands, eine CustomSpline, eine Thickness-Kurve, ein Bend-Modifier, eine gesperrte Strand.
  Dient als Testdatei für Laden, Speichern und Migration. Im Mockup über File → Open ladbar.
  Abweichend vom Mockup nennt die Datei als Szene `HeadHair.glb` (`scene.meshFile`) und als
  Ausgabeordner `export/` (`bake.out`). Beide Angaben sind **relativ zur Projektdatei**: Bake und
  Export des Beispiels schreiben nach `samples/export/` und legen nichts außerhalb des Projekts
  an. (Das Mockup setzt `SK_Head_Hair.fbx` und `D:/Export/Hair/`; die Datei gibt es nicht, und der
  Ordner darf nie angelegt werden.)
- `HeadHair.glb` – das Mesh zum Beispielprojekt: ein Kopf (seit 2026-12-19 mit Nase, wie die
  Köpfe der Strähnen-Beispiele) mit Haarkarten, deren UVs auf den Cards
  von `LongHair_A.fhs.json` liegen. Die Datei wird erzeugt, nicht von Hand gepflegt:
  `cargo run -p fhs-render --example make_head_hair` schreibt sie neu. Die Haare haben zwei
  Materialien: `M_Hair` (langes Haar, Flyaways) und `M_Hair_Fringe` (Pony). Das Mesh
  `Hair_Fringe` hat beide: den Pony und zwei längere Strähnen daneben. Mit einer Material-ID
  zeigen beide Slots dieselbe Textur.
- `LongHair_TwoIDs.fhs.json` – dasselbe Haar mit **zwei Material-IDs** (`MAT-1` bis `MAT-7`):
  `Hair_Long` (2:1, vier Cards) und `Hair_Fringe` (1:1, die beiden Pony-Cards). Die Haare haben
  zwei Materialien, zuerst `M_Hair`, dann `M_Hair_Fringe`, und automatische Slots zeigen die IDs
  der Reihe nach. So zeigt `M_Hair` überall `Hair_Long`, und `M_Hair_Fringe` zeigte von selbst
  den Pony. **Ein Slot ist trotzdem fest zugewiesen**: der Pony, Mesh `Hair_Fringe`,
  Slot `M_Hair_Fringe`, auf die ID `Hair_Fringe`. Im Material-Fenster stehen damit beide Arten
  nebeneinander (das Mesh `Hair_Fringe` hat einen festen und einen automatischen Slot), und das
  Bild ist dasselbe wie ohne die Zuweisung. Der Unterschied zeigt sich, wenn man die
  Reihenfolge der IDs ändert: Die automatischen Slots folgen ihr, der Pony behält seine Textur.
  Im Programm: File → Select Sample, „LongHair TwoIDs“. Bake und
  Export schreiben je ID einen Textursatz nach `samples/export/`
  (`T_LongHair_TwoIDs_Hair_Long_A.png`, `T_LongHair_TwoIDs_Hair_Fringe_A.png`, …). Auch das
  Beispiel mit einer ID trägt ihren Namen in den Dateinamen (`T_LongHair_A_ID_01_A.png`).
- `HeadHair_TwoIDs.glb` – der Kopf dazu. Die Pony-Bänder haben hier die UVs der Cards im
  quadratischen UV-Space von `Hair_Fringe`; alles andere ist wie in `HeadHair.glb`.
  Beide Dateien schreibt `cargo run -p fhs-render --example make_head_hair -- --two-ids` aus dem
  ersten Beispiel (`fhs_render::hair::sample::two_id_project`); ein Test vergleicht sie.

## Strähnen-Beispiele (`strands/`)

18 kleine Projekte, je eine Frisur als Textur-Atlas, und zu jedem ein Kopf mit Haarkarten
(`<Name>.glb`), deren UV-Inseln auf den Cards des Projekts liegen. 16 haben eine Material-ID;
`Strands_Wisps_Hairline` und `Strands_Bangs_Curtain` haben eine zweite mit der Grundfrisur, zu der
ihre Karten gehören (unten). Die Projekte
sind über den MCP-Server des Programms gebaut, mit denselben Werkzeugen, die ein MCP-Client hat;
in den Dateien ist nichts von Hand geschrieben. Sie zeigen auch die Funktionen der Modifier:
Lage und Maske des Clumps, die Maske an jedem Modifier, Contain und weitere (Tabelle unten).

**Alles neu bauen** (Projekte, Meshes, Vorschaubilder, Übersicht), ein Befehl:

```
python tools/build_strand_samples.py
```

Er braucht `target/release/fasthairstrand.exe` (oder `--exe <andere Exe>`), `cargo` und Pillow.
Je Beispiel legt er das Projekt über den MCP-Server an und speichert es, lässt
`make_strand_mesh` den Kopf dazu schreiben (`cargo run -p fhs-render --example make_strand_mesh
-- <projekt.fhs.json>=<form>`, bei mehreren Material-IDs `=<form>+<form>`, eine Form je ID; das
Skript baut und ruft das Programm selbst), trägt das Mesh mit
`mesh_import` ein, legt die Haar-Meshes mit `mesh_shading_set` nach PBR-Hair und speichert noch
einmal. Größere Vorschauen landen in `target/strand_samples/`. Ein zweiter Lauf ändert nichts an
den Dateien. Bake und Export eines Beispiels schreiben nach `samples/strands/export/` (nicht im
Repository).

Jedes Beispiel, auch die beiden in `samples/`, hat ein Vorschaubild `<Name>.thumb.png`
(256 × 256, die Ansicht des UV-Space) neben der Projektdatei. Das Fenster File → Select Sample
zeigt diese Bilder; es listet jede `*.fhs.json` in `samples/` und in den direkten Unterordnern.
`strands/overview.jpg` zeigt alle 20 Vorschaubilder.

### Die Köpfe

Ein Kopf ist der Beispielkopf mit weniger Segmenten und einer Nase (damit man sieht, wohin er
schaut), dazu Haarkarten in einer von zehn Grundformen (`fhs_render::hair::forms`). Jede Karte
ist ein Streifen aus Vierecken, dessen UVs eine Card des Projekts sind; die Root-Seite der Card
liegt am Ansatz der Karte. Eine Form nimmt die Cards in der Reihenfolge des Projekts: die
ersten für die dichten Lagen am Kopf, die letzten für lose Strähnen obenauf. Jede Card wird von
mindestens einer Karte benutzt, sonst bricht der Generator ab; ein Test prüft das an allen 18
Dateien. Der Kopf (`SM_Head`) bleibt PBR-Default, die Meshes `Hair_…` stehen im Projekt als
PBR-Hair. Die 18 Meshes sind zusammen 1,55 MB groß (66 bis 182 KB je Datei; zum Vergleich:
`HeadHair.glb` hat 217 KB).

Hat ein Projekt mehrere Material-IDs, bekommt jede ID ihre eigene Form (`hairline+slick`): Die
Form nimmt dann nur die Cards ihrer ID, und ihre Meshes haben ein eigenes Haar-Material
(`M_Hair_<Name der ID>`), in der Reihenfolge der IDs. Die automatischen Material-Slots des
Programms zeigen so von selbst jede ID auf ihren Karten; fest zugewiesen ist nichts.

| Form | Karten |
|---|---|
| `long` | Scheitel: Streifen vom Scheitel über beide Seiten, vom Wirbel über den Hinterkopf in zwei Lagen, frei hängend bis unter die Schultern; die letzte Card als lose Strähnen obenauf |
| `medium` | dasselbe, schulterlang |
| `bob` | kurze Streifen rundum bis zum Kinn in zwei Lagen (erste Hälfte der Cards unten, zweite oben), Pony, die letzte Card als lose Enden |
| `fringe` | Pony über der Stirn in zwei Lagen; dahinter liegen dieselben Cards als kurzes Haar auf dem Kopf, damit er hinter dem Pony nicht kahl ist |
| `curtain` | breite Karten, die sich um die Stirn legen und an beiden Seiten des Gesichts bis zum Kinn hängen; allein bleibt der übrige Kopf frei (im Beispiel liegt langes Haar einer zweiten ID dahinter) |
| `coils` | Karten in Schichten auf dem Kopf, die Enden abstehend; im Nacken und über der Stirn hängen sie frei |
| `afro` | Schichten mit weit abstehenden Enden und Büschel, die gerade vom Kopf stehen |
| `hairline` | kurze Karten am Haaransatz (Stirn, Schläfen, vor den Ohren, Nacken) und einzelne Flyaways obenauf; allein hat der Kopf sonst kein Haar (im Beispiel liegt zurückgekämmtes Haar einer zweiten ID darunter) |
| `slick` | Haar, das vom Haaransatz rundum nach hinten zu einem Knoten gekämmt ist, und ein Zopf, der von dort hängt; die letzte Card für die äußeren Strähnen des Zopfs |
| `beard_brow` | die Cards in vier Gruppen: Stoppeln, Bart, kurzes krauses Haar oben, Brauen. Der Bart besteht aus kleinen Karten, die verstreut und leicht gedreht in der Bartzone liegen (Kinn, Kiefer, Wangen unter einer Linie vom Mundwinkel zum Ohr, Koteletten), die dichten Bart-Cards innen, die dünnen und die Stoppeln zum Rand; der Mund bleibt frei, der Schnurrbart hat eigene Karten, die nach außen kämmen. Die Ansätze der Karten liegen knapp unter der Haut |

### Die Beispiele

| Datei | Frisur | Gezeigte Funktionen | Mesh |
|---|---|---|---|
| `Strands_Straight_Sleek` | glatt, fast schwarz, glänzend: vier Cards von dicht bis einzelne Enden, Glanzsträhnen als zweite Strand | Clumps mit gleichmäßigen Zentren (Center random 0), auf der zweiten Card halb gewürfelt (0,4); **Contain Bend** hält die Flyaways der Card „Wisps“ im Rahmen, mit **Margin** 0,2: Sie lenken schon ein Zehntel der Strand-Breite vor dem Rand ein | `long` |
| `Strands_Straight_Platinum` | glatt, platinblond, 2:1, Wurzel links | gleichmäßige Zentren; **Maske am Flyaway**: auf der Card „Thin“ fliegen nur die Haare an den beiden Rändern; Contain Bend auf „Wisps“ mit **Bend depth** 0,6: Ein Flyaway lenkt deutlich vor dem Rand der Strand ein | `long` |
| `Strands_Layered_Balayage` | Stufenschnitt, braun mit hellen Strähnen, mehrere Strands verschiedener Länge je Card | **Strength curve**: Die Haare einer Stufe laufen lose und bündeln sich erst kurz vor ihrem Ende zu Spitzen; Contain Bend | `long` |
| `Strands_Bob_Copper` | kurzer Bob, kupfer: stumpfe und weiche Enden, nach innen und außen gebogen | **Bend mit End** (0,45 bis 0,8): Das Haar dreht ein, die Enden hängen wieder gerade; gleichmäßige Zentren | `bob` |
| `Strands_Wavy_Blonde` | Wellen, blond mit dunklem Ansatz, zwei Lagen mit versetzter Phase | **Freq random** (0,06): Die Wellen laufen zur Spitze auseinander; **Maske am Frizz**: nur die Ränder der obersten Strand fransen aus; **Contain Bend** auf „Wisps“ | `long` |
| `Strands_Waves_Loose_Black` | große lose Wellen, schwarz | **Shared noise**: Ein Frizz mit gemeinsamem, langsamem Rauschen lässt jede Strähne als Ganzes von der gleichmäßigen Welle abweichen; Contain Cut auf „Wisps“ | `long` |
| `Strands_Ombre_Fantasy` | Pink nach Türkis | **Maske am Wave**: Auf der Card „Medium“ hängt die linke Seite fast glatt, die Welle wächst nach rechts; Freq random und Contain Bend mit **Bend depth** 0 auf „Wisps“: Ein Haar, das hinausliefe, berührt den Rand der Strand | `long` |
| `Strands_Curly_Copper` | Locken, kupferrot: zwei Strands mit halber Phase Versatz ergeben eine Korkenzieher-Locke | **Strength curve** ab der Wurzel (Curve root über 0): Die Strand ist so breit wie die Card und wird vom Clump schon am Ansatz schmal; so ist ihr Rahmen der der Card, und **Contain Bend** lenkt weite Locken vor dem Rand zurück. Freq random an den losen Haaren. Card „Wisps“: **Margin** 0,3 mit **Margin at root** aus: Die Haare beginnen über die ganze Breite der Card und laufen von dort in den Abstand | `medium` |
| `Strands_Curly_Honey` | Locken, honigblond, enger, mit Glanzsträhnen | wie Curly Copper; **Contain Bend** mit Bend depth 0,8 auf „Wisps“ | `long` |
| `Strands_Coils_Dark` | kurze enge Locken, dunkelbraun, acht Cards von eng bis lose | wie Curly Copper: Die weiten Locken der unteren Reihe werden nicht mehr vom Rand der Card abgeschnitten; „Halo“ mit **Amp random** am Frizz und Freq random | `coils` |
| `Strands_Afro_Kinks` | krauses Haar | Freq random und Amp random (kein Haar wie das andere); **Maske an Wave und Frizz**: Zu den Rändern schwingen die Haare weniger, die Textur endet weich in der Card; Contain Bend mit Bend depth 0,8 für den Rest | `afro` |
| `Strands_Twists_Dark` | gedrehte Strähnen, je Strähne zwei eng gebündelte Strands mit schneller Welle | **Strength curve**: gleich unter der Wurzel gebunden, am Ende (Curve tip 0,55) öffnet sich die Strähne zu einem Büschel | `long` |
| `Strands_Wet_Clumps` | nass, zu Spitzen gebündelt | **Strength curve**: lose am Ansatz, zwischen einem Drittel und vier Fünfteln zusammengezogen, dann als Strang bis zur Spitze; **Center random** 0,5 und −0,5 (gespiegelt); Bend mit End; die Card „Drips“ zeigt einen Clump mit **Translate X** links der Mitte, der sich über die **Mask-Kurve des Clumps** nach rechts öffnet; Contain Bend | `medium` |
| `Strands_Grey_Coarse` | grau meliert, grob: drei Farben gemischt, dicke Haare | **Amp random** am Frizz (0,9): manche Haare drahtig, andere glatt; **Maske am Clump** (Mask left / right): Pfeffer und Salz bündeln je nur eine Hälfte der Strand; Contain Bend | `medium` |
| `Strands_Fringe_Ash` | Pony, aschgrau: je Card zwei CustomSplines (Schwung und S-Kurve) mit Strands darauf | **Translate X**: Die Strähne läuft zu einer Seite ihres Schwungs zusammen; **Bend mit End** am Haar dahinter, das dem Schwung folgt; Center random 0,5; Contain Bend | `fringe` |
| `Strands_Bangs_Curtain` | Curtain Bangs, kastanie: zwei CustomSplines, die sich vom Scheitel nach außen teilen. Zwei Material-IDs: `Bangs` (die drei Cards der Bangs, zeigt das Vorschaubild) und `Long` (vier Cards glattes langes Haar dahinter) | **Maske am Length Cut**: Das Haar hinter den Strähnen ist am Scheitel kurz und zu den Seiten lang; Translate X zieht jede Strähne nach außen | `curtain+long` |
| `Strands_Wisps_Hairline` | Babyhaare und Flyaways, acht Cards mit wenigen, dünnen, gebogenen Haaren. Zwei Material-IDs: `Wisps` (die acht Cards, zeigt das Vorschaubild) und `Base` (vier Cards glattes Haar, am Kopf nach hinten zum Zopf gekämmt, damit der Haaransatz frei liegt) | **Contain Cut** (ein Haar endet, wo es die Card verließe); **Bend mit End** (Bogen am Ansatz, dann gerade); Freq random | `hairline+slick` |
| `Strands_Short_Beard_Brow` | kurzes Haar: 16 kleine Cards für Stoppeln, Bart, krauses Kurzhaar und Brauen | **Contain Cut** an jeder Strand; Brauen mit **Bend mit End** (0 bis 0,45); Freq random am krausen Haar | `beard_brow` |

Wo welche Funktion zu sehen ist:

| Funktion | Beispiele |
|---|---|
| Clump: Translate X | Wet Clumps (Drips), Fringe Ash, Bangs Curtain |
| Clump: Center random (0, dazwischen, unter 0) | Straight Sleek, Wet Clumps, Fringe Ash |
| Clump: Strength curve | Layered Balayage, Curly Copper, Curly Honey, Coils Dark, Twists Dark, Wet Clumps |
| Clump: Maske | Wet Clumps (Kurve), Grey Coarse (Mask left / right) |
| Maske an einem anderen Modifier | Straight Platinum (Flyaway), Wavy Blonde (Frizz), Ombre Fantasy (Wave), Afro Kinks (Wave, Frizz), Bangs Curtain (Length Cut) |
| Frizz: Shared noise | Waves Loose Black |
| Frizz: Amp random | Grey Coarse, Afro Kinks, Coils Dark |
| Bend: End | Bob Copper, Wet Clumps, Fringe Ash, Wisps Hairline, Short Beard Brow |
| Wave: Freq random | Wavy Blonde, Curly Copper, Curly Honey, Coils Dark, Afro Kinks, Wisps Hairline, Short Beard Brow |
| Contain, Cut | Waves Loose Black, Wisps Hairline, Short Beard Brow |
| Contain, Bend | Straight Sleek, Straight Platinum, Layered Balayage, Wavy Blonde, Ombre Fantasy, Curly Copper, Curly Honey, Coils Dark, Afro Kinks, Wet Clumps, Grey Coarse, Fringe Ash |
| Contain, Margin | Straight Sleek (Card „Wisps“), Curly Copper (Card „Wisps“) |
| Contain, Margin at root aus | Curly Copper (Card „Wisps“) |
| Contain, Bend depth | Ombre Fantasy (0), Straight Platinum (0,6), Curly Honey und Afro Kinks (0,8) |

In keinem Beispiel reicht Haar noch an die Seitenränder seiner Card. Nach dem Bauen prüft das
`python tools/check_strand_sample_edges.py` an den Vorschauen in `target/strand_samples/`.

Zwei Dinge, die beim Bauen aufgefallen sind:

- **Contain misst an der Box der Strand, nicht an der Card.** Eine schmale Strand mit weitem
  Ausschlag (eine Locke) würde von Contain platt gedrückt. Die Locken-Beispiele machen die
  Strand deshalb so breit wie die Card und lassen den Clump sie schon an der Wurzel schmal
  ziehen (Strength curve mit Curve root über 0).
- **Contain Bend lenkt auch Haare weich ein, die am Rand der Strand wurzeln** und nach außen
  keinen Raum haben. Wavy Blonde, Curly Honey und Grey Coarse nehmen deshalb Bend; Afro Kinks
  und die Card „Wisps“ von Curly Copper brauchen keinen Clump, der die Strand schmaler zieht
  als ihre Box. Cut steht, wo ein Haar am Rand enden soll (Wisps Hairline, Short Beard Brow),
  und zum Vergleich in Waves Loose Black. Ein Clump mit flacher Strength curve (`gather` im
  Bauskript) steht an zwei Stellen, an denen er den losen Haaren Raum gibt: Die Strand ist so
  breit wie die Card (deren Rahmen Contain hält), die Haare beginnen in einem schmaleren Band
  (Curly Copper „Thin“, Coils Dark „Halo“). Die Maske an Wave und Frizz von Afro Kinks ist ein
  Beispiel für die Maske.

Enge Locken bleiben rund, weil das Programm adaptiv unterteilt (`doc.adaptive`, Standard): Jedes
Haar bekommt seine Punkte dort, wo es dreht. Mit festen 24 Segmenten je Haar wären sie eckig.
