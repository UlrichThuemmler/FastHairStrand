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

35 kleine Projekte, je eine Frisur als Textur-Atlas, und zu jedem ein Kopf mit Haarkarten
(`<Name>.glb`), deren UV-Inseln auf den Cards des Projekts liegen. 33 haben eine Material-ID;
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
`mesh_import` ein, legt die Haar-Meshes mit `mesh_shading_set` nach PBR-Hair, setzt bei den
Beispielen, die das vorsehen, die Haar-Regler mit `hair_set` und speichert noch einmal. Größere Vorschauen landen in `target/strand_samples/`. Ein zweiter Lauf ändert nichts an
den Dateien. Bake und Export eines Beispiels schreiben nach `samples/strands/export/` (nicht im
Repository).

Jedes Beispiel, auch die beiden in `samples/`, hat ein Vorschaubild `<Name>.thumb.png`
(256 × 256, die Ansicht des UV-Space) neben der Projektdatei. Das Fenster File → Select Sample
zeigt diese Bilder; es listet jede `*.fhs.json` in `samples/` und in den direkten Unterordnern.
`strands/overview.jpg` zeigt alle 37 Vorschaubilder.

### Die Köpfe

Ein Kopf ist der Beispielkopf mit weniger Segmenten und einer Nase (damit man sieht, wohin er
schaut), dazu Haarkarten in einer von zehn Grundformen (`fhs_render::hair::forms`). Jede Karte
ist ein Streifen aus Vierecken, dessen UVs eine Card des Projekts sind; die Root-Seite der Card
liegt am Ansatz der Karte. Eine Form nimmt die Cards in der Reihenfolge des Projekts: die
ersten für die dichten Lagen am Kopf, die letzten für lose Strähnen obenauf. Jede Card wird von
mindestens einer Karte benutzt, sonst bricht der Generator ab; ein Test prüft das an allen 35
Dateien. Der Kopf (`SM_Head`) bleibt PBR-Default, die Meshes `Hair_…` stehen im Projekt als
PBR-Hair. Die 35 Meshes sind zusammen 2,92 MB groß (66 bis 182 KB je Datei; zum Vergleich:
`HeadHair.glb` hat 217 KB). Jede Karte ist gleich breit, was auch immer ihre Card im UV-Space
misst: Eine breite Card (der Fächer von `Strands_Natural_Brown_Fanned_Ends`) erscheint am Kopf
deshalb schmaler als in der Textur.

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
| `Strands_Auburn_Strips` | sechs Arten von Strähnen, wie man sie für Haarkarten von Hand zeichnet, kastanienrot, Wurzel oben: volle Strähne, eine, die sich in der Mitte öffnet, eine luftige, eine dünne, Einzelhaare und Babyhaare | **Dickenkurve**: Jedes Haar beginnt dünn (Dicke an der Wurzel 0,25 ‰, Punkte der Dickenkurve im Reiter Strand), ist in der Mitte seiner Länge am dicksten (1,5 ‰) und läuft zur Spitze wieder aus; die Wurzeln beginnen versetzt (Root-Zone bis 5 %). **Haare finden zu feinen Strängen zusammen**: zwei Clumps mit vielen kleinen Bündeln (bei der vollen Strähne 24 und 14), der eine hält im oberen Teil der Länge, der andere mit anderen Zentren im unteren; Haare, die oben zusammenlaufen, trennen sich weiter unten und schließen sich anderen an. **Dünne und dicke Stellen entlang der Strähne**: zwei oder drei schwache Clumps je Strand, deren Strength curve nur um eine Höhe herum wirkt; dazwischen laufen die Haare lose, sodass die Strähne nicht von der Wurzel bis zur Spitze gleich breit ist. Jede Strähne hat eigene Höhen, damit keine Linie schmaler Stellen quer durch die Textur läuft. **Tiefe aus drei Strands je Card**: dunkle Lage hinten, Körper, wenige helle, feinere Haare vorn. **Farbe über Melanin** (`COL-7`): Die drei Lagen unterscheiden sich nur im Melanin (0,57 hinten, 0,46 im Körper, 0,31 vorn) bei Redness 0,9, Saturation 0,85, Melanin variation 0,2 und einer hellen Dye color (`#ffdcc0`); eine hellgraue Root tint (`#c4c4c4`) dunkelt die Ansätze leicht ab. Das Beispiel ist hell und hat wenig Kontrast zwischen den Lagen, die Haare sind etwas dicker und weniger (jedes ist zu sehen), und die Teilstränge unterscheiden sich im Ton (Clump color 0,4). Root color und Tip color stehen als Ersatz in der Datei, für ein Programm, das die Farbart noch nicht kennt. Die offene Strähne besteht aus zwei schmalen Hälften mit einer halben Welle (Frequency 0,5, Phase 0 und 0,5), ohne Contain, damit die Ausbuchtung bleibt; Shared noise lässt jede Strähne als Ganzes schwingen. **Teilstränge wechseln die Seite**: dünne Bündel auf CustomSplines (S-Kurve, die ihren Teilstrang in Haarrichtung verlässt und im nächsten ebenso ankommt) laufen von einem Teilstrang der Strähne in einen anderen. In der dünnen Strähne liegen die beiden Teilstränge selbst auf geschwungenen CustomSplines, und zwei Bündel tauschen die Seiten: Sie kreuzen sich als X. **Einzelhaare**: je Haar eine Strand mit einem Spline und zwei eigenen Wellen (ein langer Bogen, ein kürzerer darauf), hell. Die Strand „Strays“ jeder Strähne hat die hellsten Haare der Card, die in langen Bögen ausbrechen (ein langer Bogen und ein langsames Rauschen darauf). Einzelhaare und Strays haben etwas weniger Melanin als die vordere Lage und eine fast weiße Root tint; viel weniger Melanin ließe sie bei dieser Redness ins Khaki kippen | `long` |

#### Die Familie „Natural“

Sechzehn Beispiele nach dem Muster von `Strands_Auburn_Strips`: elf für je eine Art Haar und
fünf Atlanten für je einen bestimmten Kopf Haar (unten, „Fünf Atlanten“). Die ersten
zwölf haben dieselben Bausteine: Haare, die dünn beginnen, in der Mitte am dicksten sind und
dünn auslaufen; drei Strands je Card für die Tiefe (dunkel hinten, Körper, wenige helle Haare
vorn); wenige Teilstränge je Strähne, die über die ganze Länge zusammenhalten und dabei ihre
Breite behalten (ein Clump mit fünf Bündeln bei der vollen Strähne, Stärke über die ganze
Strength curve um 0,5); Haare, die stellenweise zu feinen Strängen zusammenfinden; schwache
Bündelstellen auf eigenen Höhen je Strähne; wenig eigenes Wandern der Haare, damit die Strähne
ruhig fällt, und dafür eine Strand „Strays“ mit wenigen hellen Haaren, die in langen
Bögen ausbrechen und die Strähne kreuzen; Spitzen, die über das letzte Viertel der Länge
verschieden lang enden und zu wenigen weichen Spitzen zusammenfinden, eine je Teilstrang (ein
Clump mit derselben Zahl an Bündeln, der erst im letzten Viertel wirkt und am Ende am stärksten
ist; er steht hinter den Modifiern, die die Haare wandern lassen). Dazu hat jede Strähne eine
eigene Lage **loser Einzelhaare** (Strand „Loose“, `loose`): etwa ein Fünftel ihrer Haare, das
kein Teilstrang erfasst (kein Clump wirkt auf sie). Es sind lange, glatte, dünne Haare in einem
Ton zwischen Körper und hellen Haaren, jedes mit eigener Schräglage und eigenem langem Bogen,
sodass sie die Teilstränge und einander in spitzem Winkel über lange Strecken kreuzen. Das
macht der Modifier **Slant** (`MOD-12`): Jedes Haar läuft gerade zu einer Stelle bis zu 0,3
Card-Breiten neben seiner eigenen (Amount), mit einem eigenen langen Bogen (Bow 0,45). Die
Haare beginnen in der Strähne und dürfen sie verlassen: **Contain mit der Card als Rahmen**
(`MOD-11`, Frame: Card, Margin 0,12) hält sie in der Card, sodass einige neben der Strähne
stehen. Die Haare dafür sind den drei Lagen entnommen, die Strähne hat so viele Haare wie zuvor. In welligem Haar
schwingen sie mit der Strähne, um eine Locke ist es die Hälfte davon mit weniger Schräglage
(sonst liegt ein Schleier um die Locke), in der offenen Strähne die Hälfte (sie laufen durch die
Öffnung, die sonst zuginge), in den kurzen Stücken ist die Schräglage kleiner, im nassen Haar
sind es 6 %. Alle siebzehn stehen in
`tools/strand_samples_natural.py`; dort legt eine Tabelle je Beispiel fest, wie weit die Haare
wandern, ob die Strähne eine gemeinsame Welle hat, wie stark sie bündelt und wie dick und dicht
sie ist.

Dazu kommen drei Bausteine:

- **Teilstränge, die die Seite wechseln** (`crossing`, `crossers`): dünne Bündel aus wenigen
  Haaren (Körperfarbe und einige helle), jedes auf einer CustomSpline, die an einer Stelle quer
  zur Card beginnt, um eine Höhe herum hinüberläuft und an einer anderen weiterläuft. Die volle
  Strähne hat drei, die luftige zwei, die offene drei zwischen ihren Hälften, die kurzen Stücke
  höchstens eins in die Nachbarbahn. Die **dünne Strähne** ist die mit dem X: zwei Teilstränge
  auf geschwungenen CustomSplines und zwei Bündel, die zwischen ihnen die Seiten tauschen
  (`thin_strip`). Strands
  auf einer solchen Kurve haben kein Contain (es drückte sie auf der Kurve platt) und deshalb
  auch keine Flyaways; die Kurven halten so viel Abstand vom Rand der Card, wie Breite, Welle
  und Wandern der Haare brauchen.
- **Einzelhaare** (`singles`): fünf Strands mit je einem Haar, gleichmäßig über die Card, jedes
  mit eigenem Bogen (zwei Wellen mit eigener Weite, Länge und Phase) und heller als die Strähnen.
  Jede dieser Strands ist so breit wie die Card, damit Contain den Rahmen der Card hält; ein
  Clump mit flacher Strength curve (Curve root 1) setzt das Haar über Translate X an seinen Platz.
- **Locken aus Teilsträngen** (`ringlet`, `curl`, in `Strands_Natural_Dark_Curls`): Eine Locke
  besteht aus zwei oder drei Teilsträngen in je drei Lagen. Der Clump steht vor der Welle und
  zieht den Teilstrang zu einem Band und an der Spitze zusammen, die Haare teilen die Phase, die
  Teilstränge haben leicht verschiedene Phase, Weite und Länge. In der offenen Locke laufen zwei
  Teilstränge mit einer halben Periode Versatz (Korkenzieher).

**Die Welle zählt ihre Perioden über die Card** (`MOD-8`, Periods per: Card): Die Locken und
die Beispiele mit deutlicher Welle (Brown Waves, Ginger Waves, Pastel Pink, Copper Sleek, Auburn
Glossy Waves, Chestnut Soft Waves) stellen das an ihrer Welle ein (`shared_wave`). Zählte die
Welle je Haar, von dort, wo es beginnt, bis dorthin, wo es endet, gerieten Haare außer Takt, die
verschieden hoch beginnen oder enden (Root-Zone, Tip-Zone, Length Cut), und aus der gemeinsamen
Welle würde ein Geflecht. Über die Card gezählt bleiben auch Strands verschiedener Länge im
Takt; die Wurzeln und Spitzen dieser Strähnen sind deshalb so versetzt wie bei glattem Haar.
Die Teilstränge einer Strähne unterscheiden sich leicht im Ton (**Clump color** 0,3, `COL-9`).

| Datei | Haar | Aufbau | Mesh |
|---|---|---|---|
| `Strands_Natural_Blonde` | glatt, blond | sechs Strähnenarten, Wurzel oben, 1:1 | `long` |
| `Strands_Natural_Black` | glatt, schwarz, glänzend, wenig Flyaways | wie oben | `long` |
| `Strands_Natural_Brown_Waves` | braun, weiche Wellen (alle Haare einer Strähne teilen die Welle) | wie oben | `long` |
| `Strands_Natural_Ginger_Waves` | kupferrot, kräftigere Wellen, mehr Frizz | wie oben | `long` |
| `Strands_Natural_Dark_Curls` | dunkelbraun, lockere Locken aus Teilsträngen: drei Teilstränge, die zusammen schwingen (volle Locke), zwei mit halber Periode Versatz (offene), je zwei dünnere (luftige, dünne) | dieselben Cards; statt der Strähnen Locken, keine CustomSplines | `medium` |
| `Strands_Natural_Grey` | grau mit weißen Haaren, dicker und krauser | wie oben | `medium` |
| `Strands_Natural_Platinum_Fine` | platinblond, sehr fein und dicht | fünf Strähnen, Wurzel links, 2:1 | `long` |
| `Strands_Natural_Ombre` | dunkler Ansatz nach blonden Spitzen, leichte Welle | fünf Strähnen, Wurzel links, 2:1 | `long` |
| `Strands_Natural_Wet` | nass: starke Bündel, kaum Flyaways, hoher Glanz | sechs Strähnenarten, Wurzel oben, 1:1 | `medium` |
| `Strands_Natural_Short_Layers` | hellbraun, kurze Stücke verschiedener Länge | acht kurze Cards in zwei Reihen | `bob` |
| `Strands_Natural_Pastel_Pink` | rosa gefärbt, weiche Wellen | sechs Strähnenarten, Wurzel oben, 1:1 | `long` |
| `Strands_Natural_Copper_Sleek` | kupferrot, fast glatt und dicht, helle und dunkle Strähnchen, wenige lange lose Haare | zwei volle Strähnen mit Teilsträngen in anderem Ton, luftige und dünne Strähne, Einzelhaare, eine Card mit Haaren, die quer liegen | `long` |
| `Strands_Natural_Auburn_Glossy_Waves` | kastanienrot, wellig, glänzend, mit abstehenden Härchen | sechs Strähnenarten mit helleren Teilsträngen und kurzen abstehenden Haaren; drei Cards kurzer Härchen statt Babyhaar | `long` |
| `Strands_Natural_Brown_Ombre_Curl` | dunkelbraun mit kupferfarbenen Spitzen, die Enden rollen sich ein | dichte Strähne, vier Locken auf CustomSplines (volle, offene, luftige, dünne), Einzelhaare | `long` |
| `Strands_Natural_Chestnut_Soft_Waves` | braun in großen weichen Wellen, Teilstränge von dunkelbraun bis karamell | fünf Strähnen aus Teilsträngen, die zusammen schwingen, Einzelhaare | `long` |
| `Strands_Natural_Brown_Fanned_Ends` | braun, die Enden fächern in einzelne spitze Strähnen auf | dichte Strähne, Fächer aus zehn, sechs und drei Teilsträngen auf CustomSplines, Einzelhaare | `long` |

##### Fünf Atlanten

Die letzten fünf sind je ein Atlas für einen bestimmten Kopf Haar. Jeder beginnt mit dichten
Strähnen für die Lagen am Kopf und hat einen eigenen Baustein:

- **Teilstränge in anderem Ton** (`streak`, Copper Sleek, Auburn Glossy Waves): eine schmale
  Strand aus zwei Lagen in der Bahn eines Teilstrangs, heller oder dunkler als die Strähne, die
  mit ihr bündelt und schwingt. Sie hat kein Contain: Ihr Rahmen wäre nur so breit wie der
  Teilstrang und drückte die Welle platt.
- **Haare, die quer liegen** (`across`, Copper Sleek, Card „Hairs Across“): wenige lange Haare,
  jedes mit eigenem langem Bogen und eigener Schräglage, für die oberste Lage.
- **Kurze abstehende Härchen** (`fuzz`, Auburn Glossy Waves): eine Strand, deren Wurzeln über
  ihre Länge verstreut liegen (Root-Zone bis 80 %) und deren Haare kurz sind (**Length Cut, Max
  length** 0,2 bis 0,26, `MOD-9`), jedes mit eigener Schräglage und eigenem Bogen (Slant), dünn
  und hell.
- **Locken, die sich am Ende einrollen** (Brown Ombre Curl), auf zwei Wegen. Die volle und die
  dünne Locke liegen auf einer CustomSpline (`hook`, `rolled`), die erst hängt und dann auf
  einer enger werdenden Spirale um bis zu 250° dreht. Die offene und die luftige Locke rollen
  über den Modifier **Bend mit Tighten** ein (`bent`, `MOD-10`: 170° und −120° ab drei Vierteln
  der Länge, Tighten 0,6 und 0,5), ohne Kurve; Contain mit der Card als Rahmen hält die Rolle in
  der Card. In beiden Fällen zieht ein Clump die Haare zur Spitze hin zusammen, damit die
  Strähne schmal ist, bevor die Biegung eng wird: Haare, die weiter innen lägen, als der Bogen
  weit ist, klappten um. Um die Locken auf den Kurven folgen feine Haare mit Abstand. Der
  **Ombré-Verlauf** kommt aus der Farbart Melanin: kupferfarbenes Haar (Melanin
  0,5 / 0,41 / 0,32 in den drei Lagen, Redness 0,95) mit einer dunklen Root tint (`#4e4a54`),
  Gradient position 0,66 und Gradient length 0,4.
- **Weiche Wellen mit Teilsträngen in mehreren Tönen** (`soft_waves`): der Aufbau der Locken
  (`curl`) mit langer Welle (Frequency 1,25); die Teilstränge einer Strähne nehmen reihum einen
  von drei Tönen. Das neutrale Braun kommt aus dem Pigment mit zurückgenommener **Saturation**
  (`COL-8`, 0,45 bis 0,65): Ohne sie macht die Farbart Melanin jedes Braun wärmer und satter,
  als dieses Haar ist.
- **Enden, die auffächern** (Brown Fanned Ends), auf zwei Wegen. Im vollen Fächer ist jeder
  Teilstrang eine eigene CustomSpline (`fan`, `tail`): Alle beginnen nebeneinander in einem
  schmalen Band und laufen auseinander, jeder mit eigenem Schwung, eigener Länge und einer
  Spitze, die zur Seite dreht; benachbarte dürfen die Plätze tauschen und kreuzen sich dann. Der
  mittlere und der dünne Fächer sind **eine Strand mit einem Clump** (`clump_fan`, `MOD-7`): Die
  Strand fächert über Tip spread auf, der Clump hat so viele Zentren, wie der Fächer Teilstränge
  hat, Length random 0,45 lässt jeden auf eigener Länge enden, Clump sway lässt jeden auf
  eigenem Weg schwingen, Curve random lässt jeden auf eigener Höhe bündeln, Clump color 0,6
  gibt jedem seinen Ton. In beiden Fällen lässt eine Strength curve von 0,1 an der Wurzel bis
  0,98 an der Spitze jeden Teilstrang in einer langen Spitze auslaufen, und eine kurze Strand in
  der Card schließt die Strähne am Ansatz.

Kupfer und Kastanienrot kommen aus dem Pigment (Melanin 0,58 / 0,45 / 0,33 bzw. 0,66 / 0,5 /
0,36, Redness 1) mit einer hellen Dye color (`#ffd8bc`, `#ffd9b8`), die den Ton von Gold nach
Orange schiebt. Die fünf Projekte setzen auch Haar-Regler des 3D-Viewports (`scene.hair`): ein
schmales, kräftiges Glanzlicht für glattes und glänzendes Haar (Specular 0,7 bis 0,9, Roughness
0,18 bis 0,2), ein breites, schwaches für die trockenen Enden des Fächers. Scatter bleibt bei
seiner Vorgabe: Der Haar-Shader hellt dunkles Haar nicht mehr auf (`3D-11`).

Wo welche Funktion zu sehen ist:

| Funktion | Beispiele |
|---|---|
| Clump: Translate X | Wet Clumps (Drips), Fringe Ash, Bangs Curtain |
| Clump: Center random (0, dazwischen, unter 0) | Straight Sleek, Wet Clumps, Fringe Ash |
| Clump: Strength curve | Layered Balayage, Curly Copper, Curly Honey, Coils Dark, Twists Dark, Wet Clumps |
| Clump: Maske | Wet Clumps (Kurve), Grey Coarse (Mask left / right) |
| Maske an einem anderen Modifier | Straight Platinum (Flyaway), Wavy Blonde (Frizz), Ombre Fantasy (Wave), Afro Kinks (Wave, Frizz), Bangs Curtain (Length Cut) |
| Frizz: Shared noise | Waves Loose Black, Auburn Strips |
| Dickenkurve: Haare beginnen dünn | Auburn Strips |
| Farbe über Melanin, Redness, Root tint | Auburn Strips, Natural Copper Sleek und Natural Auburn Glossy Waves (mit Dye color), Natural Brown Ombre Curl (Ombré über Root tint) |
| CustomSpline: Strähne rollt sich ein, Teilstränge fächern auf | Natural Brown Ombre Curl, Natural Brown Fanned Ends |
| Strand: Tip spread (auffächern) | Natural Brown Fanned Ends |
| Slant: eigene Schräglage und eigener Bogen je Haar (`MOD-12`) | alle siebzehn der Familie Natural (Strand „Loose“), Natural Auburn Glossy Waves (Fuzz), Natural Copper Sleek (Hairs Across) |
| Contain, Frame: Card (`MOD-11`) | alle siebzehn der Familie Natural (Strand „Loose“), Natural Brown Ombre Curl, Natural Brown Fanned Ends |
| Wave: Periods per Card (`MOD-8`) | Natural Brown Waves, Ginger Waves, Pastel Pink, Dark Curls, Copper Sleek, Auburn Glossy Waves, Chestnut Soft Waves |
| Length Cut: Max length (`MOD-9`) | Natural Auburn Glossy Waves (Fuzz) |
| Bend: Tighten (`MOD-10`) | Natural Brown Ombre Curl (Open Curl, Airy Curl) |
| Clump: Length random, Curve random, Clump sway (`MOD-7`) | Natural Brown Fanned Ends (Medium Fan, Thin Fan) |
| Clump color (`COL-9`) | alle siebzehn der Familie Natural (Teilstränge), Natural Brown Fanned Ends |
| Saturation des Pigments (`COL-8`) | Auburn Strips, Natural Chestnut Soft Waves, Natural Brown Fanned Ends |
| Haar-Regler im Projekt (`scene.hair`) | die fünf Atlanten der Familie Natural |
| Tiefe aus mehreren Strands (dunkel hinten, hell vorn) | Auburn Strips, Layered Balayage, Curly Honey |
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
