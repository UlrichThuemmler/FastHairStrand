# FastHairStrand

<img src="assets/icon.png" alt="FastHairStrand" width="96" align="right">

[Deutsch](README.de.md) · **English**

A Windows program that **generates the textures for hair cards**. You build strands from
procedural hair splines with a stack of modifiers, arrange them as cards in the UV-Space, and
see the result at once on your own hair mesh with a hair shader. Then bake albedo, alpha,
specular, depth, normal, direction, root-tip, ID and ambient occlusion. No project setup, no
installation, no account.

It creates **textures only**. Hair card meshes are imported (FBX, glTF, GLB) to look at the
result on a head; they are never created or exported.

Besides the window there is a headless mode for scripts and an MCP server, so that a pipeline or
an AI agent can build, change, render and bake projects without a hand on the mouse.

![FastHairStrand](docs/screenshot.png)

The textures are procedural and deterministic: the same project gives the same pixels, in the
window, in a bake and without a window.

## Download

Get the latest version from **[Releases](https://github.com/UlrichThuemmler/FastHairStrand/releases/latest)**:
`FastHairStrand-<version>-win-x64.zip`. Unzip anywhere and run `fasthairstrand.exe`; keep the
`hdri` and `samples` folders next to it. **File → Select Sample…** opens one of the 37 sample
projects.

The program is not code-signed, so Windows SmartScreen may warn on first start:
"More info" → "Run anyway".

Requirements: Windows 10/11 (64-bit) and a graphics card with DirectX 12.

![Hair on the head](docs/screenshot-3d.png)

## What it does

- **Material IDs**: a project holds one or more texture sets. Each *material ID* has its own
  UV-Space (ratio 1:1 to 8:1, horizontal or vertical) with its own cards, is baked into its own
  files and is assigned to the material slots of the hair meshes in the material window at the
  bottom of the 3D viewport. One mesh can so carry two textures, for example long hair and fringe.
- **UV-Space**: the texture document of the active material ID. *Cards* are rectangles that match the
  UV islands of the hair cards. Each card holds *strands*; a strand generates many *splines*
  (single hairs) and carries a stack of *modifiers* (clump, wave / curl, frizz, flyaway, length
  cut, taper, bend, contain, slant). A *custom spline* is a Bezier curve inside a card that
  strands can follow.
- **Locks that fan out, roll in and cross**: each clump of a Clump modifier can have its own
  length, its own sway and its own tone, so a strand fans out into pointed tails; *Bend* with
  *Tighten* rolls a lock in at its end; *Slant* gives every hair a slant and an arc of its own,
  for the single hairs that cross a lock; a wave can count its periods along the card, so that
  hairs of different length swing in step.
- **Clumps where you want them**: the clumps of a Clump modifier lie evenly across the strand, a
  single one in the middle. *Translate X* moves them (-1 = left edge of the strand, 0 = middle,
  1 = right edge), and a *strength curve* from root to tip says how the hairs come together.
- **A mask on every modifier**: a window across the width of the strand and a curve say which
  hairs a modifier acts on and how much. A clump stays tight on one side and widens to the
  other, frizz sits only at the edges, a wave only on one half.
- **Hair that stays in its strand**: the modifier *Contain* keeps the hairs inside the box of
  the strand, either by cutting them where they leave it (with a random share, so the ends do
  not line up) or by bending them so that they stay inside.
- **Long hair without forced variation**: the root and tip zones in which hairs start and end at
  random are set in percent of the strand length, and both may be zero.
- **Colour per spline along its UV length**, evaluated per pixel: no banding, whatever the
  segment count.
- **Hair colour from pigment**: besides a root and a tip colour, a strand can take its colour
  from Melanin (white over blonde and brown to black), Redness (the share of the red pigment), a
  dye colour and two tints; Melanin variation spreads the pigment from hair to hair, so lighter
  hairs also shift their hue. The absorption follows the published pigment model of hair
  rendering (eumelanin and pheomelanin).
- **3D viewport**: PBR, image-based lighting, shadows and SSAO for the head; a hair shader
  (Marschner model in the Karis approximation) for the hair cards. The hair shader reads the maps
  live from the project, so a change in the UV-Space shows on the head without baking.
- **Bake and export**: 512 to 8192 pixels, 1× / 2× / 4× supersampling, padding, PNG / TGA / EXR,
  separate files or depth / ID / root-tip / AO packed into one RGBA file. Viewport (quality
  "Render"), bake and headless produce the same picture.
- **Projects** are one readable JSON file (`*.fhs.json`). Besides the texture it holds what the
  3D viewport shows: the mesh file, which meshes are hair, the environment and the hair shader
  controls. Presets (colours, strand shapes) and settings live next to the program.

## Layout of the repository

```
crates/
  core/    fhs-core        data model, JSON, geometry, strand generation, commands, undo. No GPU, no UI.
  render/  fhs-render      wgpu: mesh import, PBR / IBL / shadows / SSAO, strand renderer, bake, hair shader.
  mcp/     fhs-mcp         MCP service (stdio, HTTP), tools, command line. Knows only the core.
  app/     fasthairstrand  the window: UV editor, outliners, tabs, i18n, settings.
assets/    icon (written by `cargo run -p fhs-render --example make_icon`), built-in studio environment
hdri/      environment images for the 3D viewport (CC0, Poly Haven)
samples/   sample projects (*.fhs.json) with their pictures (*.thumb.png) and meshes; strands/ holds 35 hairstyles, each with a head
mockup/    index.html, the clickable reference for the behaviour
packaging/ short instructions that go into the package
tools/     build_strand_samples.py builds the strand samples through the MCP server; third_party_licenses.py writes THIRD-PARTY-LICENSES.txt
docs/      pictures for this page
```

Dependencies point one way: `app → render → core` and `app → mcp → core`.

## Using it

Start `fasthairstrand.exe`, then **File → Select Sample…** and click one of the pictures (the
first two are whole heads of hair, the others single strands). The "?" in the top bar (or F10)
lists every hotkey. In short:

| Keys | Action |
|---|---|
| F1 / F2 / F3 | UV-Space / 3D viewport / split (drag the divider, double-click: 50 / 50) |
| Tab | hide and show the user interface |
| 1 / 2 / 3 | select cards / strands / custom splines |
| Q W E R T | select, move, rotate, scale, edit (T: drag an edge, Shift: both sides) |
| LMB | select · Ctrl / Shift: add or remove · drag: move · drag on empty space: box select |
| MMB drag, wheel, F | pan, zoom towards the cursor, frame the selection |
| H / Alt+H | hide the selection / show everything |
| Ctrl+C / X / V, Ctrl+D, Del | clipboard for modifiers, strands, custom splines and cards; duplicate; delete |
| Ctrl+Shift+C / Ctrl+Shift+V | copy the settings of the last selected entry / paste them to all selected entries of the same type (strand: shape and colour, not the placement; modifier: only to the same kind; card: size, rotation, mirror; custom spline: the curve). Material IDs: “Copy Settings” / “Paste Settings” in the gear menu |
| Ctrl+Z / Ctrl+Y | undo / redo (a slider drag is one step) |
| Ctrl+S / Ctrl+Shift+S / Ctrl+O | save / save as / open |
| Ctrl+Shift+E | bake the ticked channels of the ticked material IDs and export the files in one step (also File → Bake & Export Textures, which opens the Bake tab as well) |
| Double-click a name | rename in the outliner |
| Custom spline (3) | drag points and handles (Shift: rotate only, Alt: break), double-click the curve: insert a point, Ctrl+click: append, Del: remove |
| 3D viewport | Alt + LMB: orbit · MMB: pan · wheel: zoom · Alt + MMB: rotate light and environment · click: select a mesh |

Snap buttons at the top right of the UV-Space: **Border** (cards snap to the document edge,
strands stay inside their card), **5°** (rotation steps, Ctrl inverts), **UV** (cards snap to the
UV edges of the selected meshes).

Sliders are relative: drag slowly for fine steps, quickly for coarse ones; a click jumps. A value
typed above the slider range becomes the new end of that slider.

Meshes: drag an FBX / glTF / GLB file into the window; it replaces the loaded mesh. Every
imported mesh starts in **PBR-Default**; drag the hair cards onto **PBR-Hair** in the mesh list.
The controls at the top left of the 3D viewport (Scatter, Specular, Roughness, Tangent, Backlit,
Unlit) belong to the hair shader. Below them, **Anti-aliasing** (Off, Standard, High) refines the
picture once nothing moves: thin hair becomes a clean line instead of dots; it is a setting of
the program, kept in `settings.ini`. Shading groups, hair controls and the environment chosen in
the tab Doc are saved with the project.

Material IDs: the list at the left of the UV-Space shows every material ID as a bar with its
cards below. **+ ID** adds one, a click makes it the active one (the UV-Space shows exactly that
ID), a double-click renames it, the gear at its right sets ratio and orientation and offers
duplicate, move and delete. Drag cards onto another bar to move them. To give a mesh a texture,
drag a bar onto a slot in the material window at the bottom of the 3D viewport (or pick the ID
there); slots without an assignment are marked "auto" and show the IDs in turn: the first
material of the hair meshes the first ID, the second the second, and so on, so a mesh with two
materials fits a project with two IDs without a drag. Mesh UVs and UV snapping follow
the active ID: only slots that use it show up. A small arrow at the lower edge of the material
window folds it away. Bake and export write one set of files per ID: the tab Bake lists every
material ID with a tick box (and "All" above them), and the ticked ones are baked; the ticks are
saved with the project. The name of the ID is always part of the file name, also with a single ID
(`{id}` in the pattern, added by itself if it is missing): `T_LongHair_A_ID_01_A.png`. Deleting
an ID that holds cards asks first.
The sample **LongHair TwoIDs** (File → Select Sample…) shows all of this. A sample opens as an
untitled project: Ctrl+S asks for a name and a place of your own and never writes over the
sample; its mesh stays where it is and is found again.

The tab Doc also sets the ground of the UV-Space (dark, mid or light grey) for the views Shaded
and Albedo: dark hair is easier to judge on a lighter ground. It is a display setting only.

**Interpolation** (tab Doc) decides how the hair splines are segmented, like the interpolation
of a spline in 3ds Max. With *Adaptive* on (the default) every hair gets its points where it
turns: many in a curl, two on a straight hair, so curls are smooth and straight hair is cheap.
With *Adaptive* off every hair gets the same number of evenly spaced segments (*Steps*). The
setting belongs to the project and changes the baked textures. A bake always uses the quality
Render, whatever level the top bar shows.

Closing the window, File → New and opening a project ask before unsaved changes are lost.
**File → Open Recent** lists the five projects opened or saved last, the newest on top (the
folder beside the name, the whole path as hover text); a project whose file is gone or
cannot be opened is reported and leaves the list, and **Clear Recent** empties it. The list is kept in `settings.ini`.

## Without a window

```
fasthairstrand.exe --headless bake <project.json> --out <folder> [--res 4096]
fasthairstrand.exe --headless render-preview <project.json> --channel albedo --out preview.png [--size 1024]
fasthairstrand.exe --headless render-3d <project.json> --out head.png [--size 1600x1000] [--view front] [--aa high]
fasthairstrand.exe --help | more
```

Channels: `shaded, albedo, alpha, spec, depth, normal, direction, roottip, id, ao`. Exit codes:
0 success, 1 the command failed, 2 wrong command line. The release build has no console window:
its output arrives when it is piped or redirected.

`render-preview` renders the UV-Space of a material ID. `render-3d` renders the **3D viewport**:
the mesh the project names with the hair shader and the hair of the project, lit by its
environment, exactly as the window shows it once it stands still (the same renderer, 16 pictures
averaged by default). Use it to judge the look on the head or to compare it with another engine
without opening the window. `--view` is `front`, `back`, `figure_left`, `figure_right`,
`top` or `three_quarter`; `figure_left` and `figure_right` are the own sides of a figure that
faces +Z (the camera on +X and on -X; there is no `left` or `right`, which as sides of the world
showed the opposite side). The view is fitted to the meshes as the key F does in the window (they fill the
picture up to a margin of 5 %; `--no-frame` keeps the distance of a freshly loaded scene,
`--focus <mesh>` fits one mesh while the others stay visible); several `--view` write several files
(`head_front.png`, …). `--orbit-yaw`, `--orbit-pitch` and `--distance` turn and move the camera
from there, `--eye x,y,z --target x,y,z --fov 30` place it freely, `--light-yaw` turns light and
environment, `--aa off|standard|high` averages 1, 16 or 64 pictures, `--channel` shows a channel
of the hair maps on the cards, `--hair unlit` sets hair controls for this picture,
`--background viewport|transparent|#rrggbb` chooses what lies behind the head, `--mesh <name>`
shows only that mesh, `--mesh <mesh>:<slot>` only that material slot of it (the fringe without
the side strands of the same mesh). A project without a mesh is an error that says so.

## MCP

Two ways to connect an agent (Model Context Protocol, JSON-RPC 2.0):

**Without a window**, the client starts the program and talks to it over stdio:

```json
{
  "mcpServers": {
    "fasthairstrand": {
      "command": "C:/path/to/fasthairstrand.exe",
      "args": ["--mcp"]
    }
  }
}
```

**Next to the window**, with every change showing up at once: start
`fasthairstrand.exe <project.json> --mcp-port 47600` and connect over HTTP:

```json
{
  "mcpServers": {
    "fasthairstrand": { "type": "http", "url": "http://127.0.0.1:47600/mcp" }
  }
}
```

The server listens on `127.0.0.1` only; write the address with `127.0.0.1`, not `localhost`.
**Tools → MCP Server & Headless** in the program shows both configurations with the right path.

Tools: `project_new`, `project_open`, `project_save`, `get_state`, `document_set`, `card_add`,
`card_set`, `card_delete`, `card_mirror`, `spline_add`, `spline_set_points`, `spline_delete`,
`strand_add`, `strand_set`, `strand_delete`, `modifier_add`, `modifier_set`, `modifier_delete`,
`modifier_move`, `preset_list`, `preset_apply`, `preset_save`, `settings_copy`, `set_visible`,
`undo`, `redo`,
`mesh_import`, `mesh_list`, `mesh_shading_set`, `hair_set`, `mesh_uvs`, `render_preview`,
`render_3d`, `bake`, `export`, `material_list`, `material_add`, `material_set`, `material_delete`, `material_move`,
`material_duplicate`, `material_select`, `card_move`, `slot_assign`, and `command` (any command of
the core, for example `scene_environment_set`). `export` without `out` writes into the folder the
project names; a relative folder counts from the project file (a project without a file needs a
full path). Tools that work on one UV-Space
(`document_set`, `card_add`, `mesh_uvs`, `render_preview`, `bake`, `export`) take an optional
`material` (id or name); without it they use the active material ID, `bake` and `export` all of
them. On the command line the same is `--id <name>`.

`render_3d` returns the picture of the 3D viewport (the options of `--headless render-3d` above
as arguments: `view`, `views`, `eye`, `target`, `fov`, `frame`, `orbit_yaw`, `orbit_pitch`,
`distance`, `focus`, `light_yaw`, `aa`, `channel`, `hair`, `background`, `meshes`, `width`,
`height`, `path`, `inline`). A project that is opened (`--mcp <project.json>`, `project_open`)
brings the mesh it names, without a window and next to it. Next to the window `render_3d`
renders the scene of the window, also of an unsaved project,
`view: "current"` with `frame: false` from the window's own camera; the window and the project
stay as they are. The answer names the camera of every picture (`eye`, `target`, `fov`), which
is enough to render the same picture again, and says in words which side of the figure it shows
(`shows`). Without `path` the picture is the answer; with `path` the file has the picture and
the answer carries a small preview (longest side 512 px), so that an agent can look at its
result without large pictures filling its context. `inline` (`full`, `preview`, `none`) says
otherwise; `render_preview` follows the same rule.

## Building from source

Requires [Rust](https://rustup.rs) 1.95 or newer (stable, MSVC, target
`x86_64-pc-windows-msvc`) and the Visual Studio Build Tools with the C++ workload (ufbx is
compiled from C).

```
cargo run   -p fasthairstrand --release -- samples/LongHair_A.fhs.json
cargo test  --workspace
cargo clippy --workspace --all-targets -- -D warnings
build.bat                 release build: target\release\fasthairstrand.exe
build.bat package         release build and the package folder dist\FastHairStrand
```

`package.ps1` fills `dist\FastHairStrand\` with the exe, `hdri\`, `samples\`, the licences and
the short instructions (`-Zip` adds the archive that goes into a release). The folder is
self-contained: copy it anywhere. `python tools/third_party_licenses.py` writes
`THIRD-PARTY-LICENSES.txt` anew after a change of the dependencies.

The program stores `settings.ini` and `presets.json` next to the exe. `--settings=<file>` makes
one run use another settings file, so that a test run does not change the real one. Such a run
keeps its presets in a `presets.json` next to that settings file; `--presets=<file>` names
another one.

The presets that come with the program (Brown, Blonde, …, Dense clumps, …) are built in.
`presets.json` holds the presets you made yourself. What you change about a built-in preset
("Update Preset", deleting one) goes to `presets-overrides.json` next to it. **Delete
`presets-overrides.json` to get the original presets back; your own presets stay.** A
`presets.json` written by an older version (everything in one list) is taken over as it is.

Built with Rust, [egui](https://github.com/emilk/egui), [wgpu](https://wgpu.rs) (DirectX 12),
[ufbx](https://github.com/ufbx/ufbx), [gltf](https://crates.io/crates/gltf),
[mikktspace](https://crates.io/crates/mikktspace) and [rayon](https://crates.io/crates/rayon).

## License

[MIT](LICENSE) © 2026 Ulrich Thümmler

Third-party components: the Rust crates the program is built from are used under their own
terms (mostly MIT / Apache-2.0); [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt) lists
every one of them with its licence text and comes with the download. The environment images in
`hdri/` are from [Poly Haven](https://polyhaven.com) (CC0, see `hdri/README.md`). Parts of the
3D viewport are taken over from [MeshInspector](https://github.com/UlrichThuemmler/MeshInspector)
(MIT, same author); the files say so in their head.
