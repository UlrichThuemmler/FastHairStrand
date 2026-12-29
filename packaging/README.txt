FastHairStrand
==============

Hair texture generator for hair cards. It creates textures only (albedo, alpha, specular,
depth, normal, direction, root-tip, ID, ambient occlusion); hair card meshes are imported
as FBX / glTF / GLB to look at the result, never created or exported.

Start
-----
Double-click fasthairstrand.exe. Nothing is installed. The program writes two small files
next to itself when you change something: settings.ini (language, the environment used
last, the ground of the UV-Space, the opacity of the mesh UVs, the projects opened last)
and presets.json (your colour and strand presets). If you change or delete one of the
presets that came with the program, that goes to a third file, presets-overrides.json:
delete it to get the original presets back; your own presets stay.
File > Open Recent lists the five projects you opened or saved last, the newest on top;
"Clear Recent" at its end empties the list.

First steps
-----------
1. File > Select Sample opens a window with all sample projects as pictures; a click on
   a picture opens that sample. Take the first one, "LongHair A": it shows the project
   samples\LongHair_A.fhs.json with its head (samples\HeadHair.glb). Left: the texture
   (UV-Space). Right: the head with the hair shader, which uses the texture live, without
   baking. The samples from the third on are single hairstyles (straight, wavy, curly,
   coils, a bob, a fringe, a beard, ...), each with a head of its own that wears its cards:
   starting points for your own cards. They use the newer modifier controls (Translate X,
   Strength curve, masks, Contain); the tab Mods shows how.
2. Press 2 and click a strand in the UV-Space. The tabs on the right (Strand, Mods, Color)
   change it; the head follows. In the tab Mods, "Translate X" of a Clump places the
   clumps across the strand (-1 = left edge, 0 = middle, 1 = right edge). Every modifier
   has a "Mask" that opens: it says which hairs across the strand the modifier acts on.
   The modifier "Contain" at the end of the stack keeps the hairs inside the box of the
   strand (Cut shortens them at the border, Bend turns them back). In the tab Color,
   "Color by" switches between two colours (Colors) and the pigment of the hair
   (Melanin: Melanin 0 = white, 0.25 = blonde, 0.5 = brown, 1 = black; Redness turns
   brown towards copper and red; Dye color and the two tints lie over it).
3. A sample opens as an untitled project, so that it is never written over: Ctrl+S asks
   for a name and a place of your own (the head stays where it is and is found again).
4. Tab "Bake": "Bake 9 maps", then "Export files". The files go into the folder "export"
   next to your saved project; an unsaved project asks you to save first.

The most important keys ("?" in the top bar shows all of them)
--------------------------------------------------------------
F1 / F2 / F3          UV-Space / 3D viewport / both
Tab                   hide and show the user interface
1 / 2 / 3             select cards / strands / custom splines
Q W E R T             select, move, rotate, scale, edit (drag an edge)
Left mouse button     select; drag: move; drag on empty space: box select
Middle mouse button   pan; mouse wheel: zoom; F: frame the selection
H / Alt+H             hide the selection / show everything
Ctrl+C / X / V / D    copy, cut, paste, duplicate; Del deletes
Ctrl+Shift+C / V      copy the settings of an entry / paste them to the selected
                      entries of the same type (strand: shape and colour; modifier:
                      same kind only); name and place stay
Ctrl+Z / Ctrl+Y       undo / redo
Ctrl+S / Ctrl+O       save / open a project (*.fhs.json)
Ctrl+Shift+E          bake and export in one step (what the Bake tab has ticked)
3D viewport           Alt + left button: orbit; middle button: pan; wheel: zoom;
                      Alt + middle button: rotate light and environment

Meshes
------
Drag an FBX, glTF or GLB file into the window (or File > Import Mesh). It replaces the
mesh that is loaded. Every imported mesh starts in "PBR-Default"; in the mesh list, drag
the hair cards onto "PBR-Hair" to give them the hair shader. The project remembers that,
together with the hair controls and the environment. Below the hair controls,
"Anti-aliasing" (Off, Standard, High) refines the picture once nothing moves: thin hair
shows as a clean line instead of single dots. Selected meshes show their UVs in
the UV-Space; with the "UV" snap button cards snap to them.

Material IDs (several textures in one project)
----------------------------------------------
A project holds one or more material IDs. Each one is a texture set with its own UV-Space
and its own cards. The list at the left of the UV-Space shows every ID as a bar with its
cards below:
  "+ ID"            adds an ID (with the layout of the active one)
  click a bar       makes it the active ID; the UV-Space shows exactly this ID
  double-click      rename
  gear at the right ratio and orientation of this ID; duplicate, move, delete
  drag a card       onto another bar: the card moves to that ID
To give a mesh a texture, drag a bar onto a slot in the material window at the bottom of
the 3D viewport, or click the chip in the slot and pick an ID. The cross releases it.
Slots without an assignment are marked "auto" and show the IDs in turn: the first material
of the hair meshes the first ID, the second material the second, and so on (the same
material shows the same ID on every mesh; with more materials than IDs the rest shows the
first). A mesh with two materials so fits a project with two IDs without a drag. Reordering
the IDs changes what the "auto" slots show. Mesh UVs and UV snapping
show only the slots that use the active ID. The small arrow at the lower edge of the
material window folds it away and brings it back.
The tab "Bake" lists every material ID with a tick box, and "All" above them: the ticked
ones are baked, and the ticks are saved with the project. The name of the ID is always part
of the file names, also with one ID (T_LongHair_A_ID_01_A.png).
Deleting an ID that holds cards asks first; Ctrl+Z brings it back in any case.
The sample "LongHair TwoIDs" (File > Select Sample) is samples\LongHair_TwoIDs.fhs.json:
long hair and fringe as two IDs on one head. Ratio and orientation are no longer in the
tab "Doc".

Dark hair on a dark ground is hard to see: the tab "Doc" offers a mid and a light grey
ground for the UV-Space ("Background"). Bake and export are not affected. The slider
"Mesh UV opacity" below it sets how strongly the mesh UVs show (30 % by default); cards
snap to them at any value.

Smooth curls: the tab "Doc" has the section "Interpolation", like the interpolation of a
spline in 3ds Max. With "Adaptive" on (the default) every hair gets its points where it
turns: many in a curl, two on a straight hair. With "Adaptive" off every hair gets the same
number of evenly spaced segments ("Steps"); few steps make curls angular. The setting is
saved with the project and changes the baked textures. A bake always uses the quality
"Render", whatever level (Preview, Work, Render) the top bar shows.

Environments
------------
The folder hdri holds the environment images for the 3D viewport (CC0, from Poly Haven,
see hdri\README.md). Add your own .hdr or .exr files there; choose one in the tab "Doc".

Without a window
----------------
fasthairstrand.exe --headless bake <project.json> --out <folder> --res 4096
fasthairstrand.exe --headless render-preview <project.json> --channel albedo --out preview.png
fasthairstrand.exe --headless render-3d <project.json> --out head.png --view front
                                         the 3D viewport (head with hair) as a picture
fasthairstrand.exe --mcp                 MCP server over stdio for an AI agent
fasthairstrand.exe <project.json> --mcp-port 47600    MCP next to the window (live)
fasthairstrand.exe --help | more         all options

The program has no console window. Its text output appears when it is piped or
redirected (as an MCP client or a script does, or with "| more").
Tools > MCP Server & Headless in the program shows a ready-made client configuration.

Windows warning
---------------
The program is not digitally signed. On first start Windows may show
"Windows protected your PC": click "More info", then "Run anyway".

Requirements
------------
Windows 10/11 (64-bit), graphics card with DirectX 12.

Licence
-------
FastHairStrand is released under the MIT licence, see LICENSE.
Copyright (c) 2026 Ulrich Thümmler.
The environment images in the folder hdri come from Poly Haven and are CC0.
THIRD-PARTY-LICENSES.txt lists the libraries the program is built from, with their
licence texts.

Source code and new versions:
  https://github.com/UlrichThuemmler/FastHairStrand
