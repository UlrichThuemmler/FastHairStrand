// Source: MeshInspector, src/i18n.rs (MIT, same author).
// Adapted for FastHairStrand: same mechanism (macro, `const` tables, `tr()`), new texts.
// The language itself lives in `fhs_render::i18n`, because import, texture and HDRI
// threads of the render crate word their messages in the same language.

//! All texts the application draws, in English and German. English is the default and
//! the fallback for every unknown language value.
//!
//! Fixed texts are fields of [`Texts`], texts with placeholders are methods with a `match`
//! over the language. `EN` and `DE` are `const`: if a language lacks a field or a branch
//! the project does not build — a forgotten translation shows up at compile time.
//!
//! Read through [`tr`] **every frame** and never keep the result across frames, otherwise
//! switching the language does not take effect at once. `log::` lines are not translated.

pub use fhs_render::i18n::{language, set_language, Language};

use fhs_core::{ModifierType, NodeKind, SettingsKind};

use crate::session::{Mode, Tool};

/// Texts of the active language. Do not hold on to it across frames.
pub fn tr() -> &'static Texts {
    texts(language())
}

pub fn texts(language: Language) -> &'static Texts {
    match language {
        Language::En => &EN,
        Language::De => &DE,
    }
}

/// Builds `Texts` with one `&'static str` per name and (for tests) a list of all fields, so
/// that "no text is empty" can be checked without listing them by hand.
macro_rules! texts {
    ($($(#[$meta:meta])* $name:ident),* $(,)?) => {
        pub struct Texts {
            pub lang: Language,
            /// Hotkey list of the help overlay: (key, effect).
            pub controls: &'static [(&'static str, &'static str)],
            $($(#[$meta])* pub $name: &'static str,)*
        }

        impl Texts {
            #[cfg(test)]
            pub fn fields(&self) -> Vec<(&'static str, &'static str)> {
                vec![$((stringify!($name), self.$name),)*]
            }
        }
    };
}

texts! {
    /// Thousands separator of the counters (mesh outliner).
    thousands_separator,
    untitled_project,
    file_filter_models,

    // Menus
    menu_file,
    menu_edit,
    menu_view,
    menu_tools,
    file_new,
    file_open,
    file_save,
    file_import_mesh,
    file_import_hint,
    file_bake,
    edit_undo,
    edit_redo,
    edit_cut,
    edit_copy,
    edit_paste,
    edit_copy_settings,
    edit_paste_settings,
    edit_duplicate,
    edit_delete,
    edit_mode_cards,
    edit_mode_strands,
    edit_mode_splines,
    edit_select_all,
    edit_mirror,
    edit_toggle_visible,
    edit_unhide_all,
    view_uv,
    view_3d,
    view_split,
    view_frame,
    view_only,
    tools_mcp,
    tools_language,


    // Centre of the top bar
    seg_uv,
    seg_3d,
    seg_split,
    quality_preview,
    quality_work,
    quality_render,
    quality_preview_tip,
    quality_work_tip,
    quality_render_tip,
    render_view_tip,
    channel_shaded,
    channel_albedo,
    channel_alpha,
    channel_specular,
    channel_depth,
    channel_normal,
    channel_direction,
    channel_root_tip,
    channel_id,
    channel_ao,
    mesh_uvs,
    mesh_uvs_tip,
    help_tip,

    // Left panel
    cards_heading,
    add_card,
    add_spline,
    add_strand,

    // Right panel
    tab_doc,
    tab_card,
    tab_spline,
    tab_strand,
    tab_mods,
    tab_color,
    tab_bake,
    doc_heading_uv,
    doc_ratio,
    doc_ratio_tip,
    doc_orientation,
    doc_horizontal,
    doc_vertical,
    doc_document,
    doc_note,
    doc_grid,
    doc_grid_check,
    doc_heading_interpolation,
    doc_adaptive,
    doc_adaptive_check,
    doc_adaptive_tip,
    doc_steps,
    doc_steps_tip,
    doc_interpolation_note,
    doc_heading_detail,
    doc_detail_preview,
    doc_detail_work,
    doc_detail_render,
    doc_detail_note,
    doc_heading_scene,
    doc_mesh_file,
    doc_no_mesh,
    doc_scene_note,
    doc_heading_environment,
    environment_builtin_hint,
    environment_scanning,
    environment_no_dir,
    environment_empty_dir,
    environment_computing,

    // Mesh outliner
    meshes_heading,
    meshes_collapse_tip,
    meshes_empty,
    group_empty,
    group_default_tip,
    group_hair_tip,
    eye_tip,

    // Viewports
    viewport_empty_hint,
    drop_overlay,
    uv_label_name,
    label_3d_controls,
    splitter_tip,

    // Status bar
    status_mcp_off,

    // Help
    help_title,

    // UV editor
    file_save_as,
    file_filter_projects,
    key_delete,
    unsaved_title,
    button_save,
    button_dont_save,
    doc_background,
    doc_background_tip,
    doc_mesh_uv_opacity,
    doc_mesh_uv_opacity_tip,
    background_dark,
    background_mid,
    background_light,
    add_mod,
    add_material,
    add_material_tip,
    material_gear_tip,
    material_rename,
    material_duplicate,
    material_move_up,
    material_move_down,
    material_delete_last_tip,
    material_paste_settings_tip,
    slot_drop_hint,
    slot_card_tip,
    slot_chip_tip,
    slot_automatic_tip,
    slot_release_tip,
    slot_menu_automatic,
    doc_material,
    doc_layout_note,
    bake_scope,
    bake_scope_all,
    bake_none_ticked,
    bake_scope_tip,
    add_card_tip,
    add_spline_tip,
    add_strand_tip,
    add_mod_tip,
    cards_empty,
    lock_on_tip,
    lock_off_tip,
    snap_border_tip,
    snap_rot_tip,
    snap_uv_tip,
    card_mirrored,
    stats_segments,
    card_empty,
    heading_card,
    heading_transform,
    heading_strands,
    field_name,
    what_cards,
    what_strands,
    what_splines,
    card_size_at_bake,
    card_length_to_width,
    card_root_side,
    button_mirror,
    button_fit_island,
    fit_island_tip,
    locked_short,
    no_strand_yet,
    card_lock_note,
    add_custom_spline,
    strand_empty,
    heading_strand,
    field_seed,
    button_random,
    heading_placement_in_card,
    button_center,
    button_fit_spline,
    button_fit_u,
    button_fit_v,
    center_on_spline_tip,
    fit_spline_tip,
    center_in_card_tip,
    fit_u_tip,
    fit_v_tip,
    field_lock,
    lock_check,
    border_note,
    heading_root_tip,
    zone_curve_tip,
    zones_at_bake,
    zone_note,
    heading_thickness,
    thickness_curve_tip,
    goto_color,
    heading_strand_presets,
    heading_color_presets,
    strand_preset_tip,
    color_preset_tip,
    no_presets,
    preset_delete_tip,
    preset_name_hint,
    save_strand_preset,
    save_color_preset,
    strand_presets_note,
    color_presets_note,
    spline_empty,
    spline_help,
    heading_spline,
    spline_points,
    spline_length_at_bake,
    add_strand_on_spline,
    button_auto_tangents,
    auto_tangents_tip,
    button_straighten,
    straighten_tip,
    button_reverse,
    reverse_tip,
    heading_point,
    field_corner,
    corner_check,
    button_auto_tangent,
    button_delete_point,
    point_hint,
    heading_strands_on_spline,
    no_strand_on_spline,
    button_delete_spline,
    mods_empty,
    mods_note,
    move_up,
    move_down,
    modifier_unknown,
    modifier_bend_note,
    modifier_clump_note,
    mask_curve_tip,
    mask_curve_linear,
    mask_curve_linear_tip,
    mask_curve_reset,
    mask_curve_reset_tip,
    strength_curve_tip,
    modifier_contain_note,
    modifier_slant_note,
    mask_heading,
    mask_active,
    mask_off,
    mask_tip,
    mask_note,
    no_modifiers,
    add_modifier,
    choose,
    color_empty,
    heading_color,
    /// `COL-7`: the switch between the two ways of giving the colour, and its rows.
    field_color_mode,
    color_mode_colors,
    color_mode_melanin,
    color_mode_colors_tip,
    color_mode_melanin_tip,
    field_dye,
    field_root_tint,
    field_tip_tint,
    dye_tip,
    root_tint_tip,
    tip_tint_tip,
    field_root_color,
    field_tip_color,
    gradient_root,
    gradient_tip,
    heading_variation,
    heading_specular,
    color_note,
    /// `COL-4`: the button that writes the colours of the tab back into the current preset.
    button_update_preset,
    update_preset_none_tip,
    note_no_current_preset,
    /// `OBJ-14`: the same button in the Strand tab, for strand presets.
    update_strand_preset_none_tip,
    note_no_current_strand_preset,
    /// `COL-5`, `COL-6`: the hex fields and the colour popup.
    color_old,
    color_current,
    color_hex,
    color_hex_tip,
    color_button_tip,
    heading_bake,
    field_resolution,
    resolution_tip,
    field_supersampling,
    heading_channels,
    heading_export,
    field_packing,
    packing_separate,
    packing_unreal,
    field_format,
    field_folder,
    field_file_name,
    bake_example,
    button_export,

    doc_texture_at_bake,
    note_new_project,
    note_nothing_to_undo,
    note_nothing_to_redo,
    note_card_added,
    note_select_card_first,
    note_spline_added,
    note_nothing_selected,
    note_clipboard_empty,
    note_settings_none,
    note_settings_unknown_modifier,
    note_settings_material_hint,
    note_no_islands,
    note_fitted,
    note_preset_needs_selection,
    note_drop_preset_on_card,
    note_nothing_hidden,
    hint_common,
    hint_spline_mode,
    tool_select,
    tool_move,
    tool_rotate,
    tool_scale,
    tool_edit,
    mode_cards,
    mode_strands,
    mode_splines,
    mode_cards_tip,
    mode_strands_tip,
    mode_splines_tip,
    selecting,

    // Bake, export and MCP
    bake_preparing,
    bake_finishing,
    bake_no_channel,
    bake_no_folder,
    bake_relative_folder,
    bake_cancelled,
    bake_cancelling,
    button_cancel,
    export_running,
    bake_tip,
    export_tip,
    /// `BAKE-5`: the note under the two buttons of the Bake tab, and Ctrl+Shift+E while a
    /// bake or export is running.
    bake_export_hint,
    bake_export_busy,
    heading_result,
    bake_outdated,
    bake_thumb_tip,
    heading_written,
    button_copy,
    status_mcp_tip,
    mcp_title,
    mcp_intro,
    mcp_window_heading,
    mcp_not_running,
    mcp_stdio_heading,
    mcp_stdio_note,
    mcp_headless_heading,
    mcp_console_note,

    // Hair controls of the 3D viewport
    hair_bar_title,
    hair_bar_tip,
    hair_unlit,
    hair_unlit_tip,
    hair_reset,
    hair_reset_tip,
    hair_no_mesh,
    hair_scatter,
    hair_scatter_tip,
    hair_specular,
    hair_specular_tip,
    hair_roughness,
    hair_roughness_tip,
    hair_tangent,
    hair_tangent_tip,
    hair_backlit,
    hair_backlit_tip,
    /// Anti-aliasing of the 3D viewport (`3D-9`), a row of the hair controls.
    hair_aa,
    hair_aa_tip,
    hair_aa_off,
    hair_aa_off_tip,
    hair_aa_standard,
    hair_aa_standard_tip,
    hair_aa_high,
    hair_aa_high_tip,
    /// File → Select Sample (`FILE-5`).
    file_select_sample,
    samples_title,
    samples_loading,
    samples_missing,
    samples_hint,
    button_close,
    /// File → Open Recent (`FILE-4`).
    file_open_recent,
    file_recent_empty,
    file_recent_clear,
    /// The question before a material ID with cards is deleted.
    delete_id_title,
    button_delete,
    /// The arrow at the lower edge of the material window.
    slots_fold_tip,
}

pub const EN: Texts = Texts {
    lang: Language::En,
    controls: &[
        (
            "F1 / F2 / F3",
            "UV-Space / 3D viewport / split – drag the divider to resize, double-click: 50 / 50",
        ),
        (
            "Tab",
            "Viewport only – hide all UI, Tab again shows it · in a text field: ends the input",
        ),
        (
            "1 / 2 / 3",
            "Select cards / strands / custom splines (sub-object modes)",
        ),
        (
            "Q  W  E  R  T",
            "Select · Location · Rotation · Scale · Edit – act on the selected cards (1) or strands (2)",
        ),
        (
            "LMB",
            "Select · Ctrl / Shift+click: add or remove · drag on empty space: box select · click empty space: deselect",
        ),
        (
            "LMB drag",
            "Move the selection · click the same spot again: next item underneath",
        ),
        (
            "T + drag edge",
            "Resize a card or strand · several cards: their common frame is resized, the cards follow as a group · several strands: each one on its own · Shift: both sides from the centre",
        ),
        (
            "E / R + drag",
            "Rotate: every item about its own centre, in 5° steps (Ctrl inverts the snap) · Scale: several cards as a group about their common centre, strands each about their own",
        ),
        (
            "Snap buttons (top right)",
            "Border: cards snap to the document edge, strands and spline points stay inside their card · 5°: rotation in steps · UV: cards snap to the UV edges of the selected meshes · snap lines show while dragging",
        ),
        (
            "Custom spline (3)",
            "Click / drag points · drag a handle: tangent (Shift: rotate only, Alt: break) · E / R: rotate / scale tangents of selected points · double-click the curve: add point · Ctrl+click: append · Del: remove points",
        ),
        (
            "Strands on a spline",
            "“+ Strand” with a spline selected, drag a strand row onto the spline in the outliner, or paste with Ctrl+V",
        ),
        (
            "Curves in the Strand tab",
            "Root / tip random: drag the handles (Shift: fine) · Thickness: drag points, double-click to add, double-click / right-click a point to remove",
        ),
        (
            "MMB drag",
            "Pan the UV-Space (3D: pan the camera)",
        ),
        (
            "Wheel",
            "Zoom in / out (UV-Space: towards the cursor)",
        ),
        (
            "F",
            "Frame the selection, otherwise everything (3D: the meshes fill the viewport)",
        ),
        (
            "H / Alt+H",
            "Show / hide the selected entries or meshes (hidden modifier = not applied) / unhide everything",
        ),
        (
            "Ctrl+X / Ctrl+C / Ctrl+V",
            "Cut / copy / paste: modifiers into the selected strands, strands into the selected cards or splines, splines into cards, cards as new cards",
        ),
        (
            "Ctrl+Shift+C / Ctrl+Shift+V",
            "Copy the settings of the last selected entry / paste them to every selected entry of the same type · strands: shape and colour (placement, name and modifiers stay) · modifiers: all values, only between modifiers of the same kind · cards: size, rotation, mirror (not the position) · custom splines: the curve · material IDs: “Copy Settings” / “Paste Settings” in the gear menu",
        ),
        (
            "Ctrl+D / Del / Ctrl+A",
            "Duplicate / delete / select all",
        ),
        (
            "Double-click a name",
            "Rename a material ID, card, strand or custom spline in the outliner",
        ),
        (
            "Material IDs (outliner)",
            "A bar per material ID: its own texture set with its own UV-Space · + ID adds one · click a bar: show it in the UV-Space · gear: ratio, orientation, duplicate, move, delete (asks first if it holds cards) · drag cards onto a bar or another card: move them · drag a bar onto another bar: reorder",
        ),
        (
            "Material window (3D viewport)",
            "Lists the material slots of the meshes under PBR-Hair · drag the bar of a material ID onto a slot (or click the chip): assign · cross: release · “auto”: nothing is assigned, the slots show the material IDs in turn (first material: first ID, second material: second ID, …) · arrow at its lower edge: fold and unfold",
        ),
        (
            "Esc",
            "Step up: points > spline, modifier > strand > card > nothing; cancels a running drag",
        ),
        (
            "Ctrl+Z / Ctrl+Y",
            "Undo / redo",
        ),
        (
            "Ctrl+S / Ctrl+Shift+S / Ctrl+O",
            "Save / save as / open project (.json)",
        ),
        (
            "Ctrl+Shift+E",
            "Bake and export in one step: the channels and material IDs ticked in the Bake tab, with its settings (also in the File menu, which opens the Bake tab as well) · a new project has to be saved first if the folder is relative",
        ),
        (
            "Drag & drop a file",
            "FBX / glTF / GLB replaces the mesh in the scene · .json opens a project",
        ),
        (
            "Drag a preset",
            "Colour or strand preset onto a strand, card or custom spline (UV-Space or outliner)",
        ),
        (
            "Sliders",
            "Drag slowly for fine steps, quickly for large steps · type any value into the number field – a value above the slider range becomes the new end of that slider",
        ),
        (
            "3D: Alt + LMB drag",
            "Orbit the camera",
        ),
        (
            "3D: Alt + MMB drag",
            "Rotate light and environment",
        ),
        (
            "3D: Ctrl + wheel",
            "Zoom speed",
        ),
        (
            "3D: Hair (top left)",
            "Sliders of the hair shader for meshes in PBR-Hair · double-click a label: default · Unlit: black silhouette · click “Hair”: fold the sliders away · Tab hides the bar",
        ),
        (
            "3D: Anti-aliasing",
            "Under the hair sliders: Off, Standard, High · refines the standing picture (thin hair, edges); while something moves the viewport shows the plain picture",
        ),
        (
            "3D: click",
            "Select a mesh (Ctrl: add or remove) and show its UVs",
        ),
        (
            "Mesh outliner",
            "Click: select · Ctrl: toggle · Shift: range · drag a mesh onto PBR-Default / PBR-Hair",
        ),
        (
            "Top bar",
            "Preview / Work / Render: detail of the strands (Render = the bake) · render view: Shaded or a single bake channel · Mesh UVs: overlay the UVs of the selected meshes (their opacity: tab Doc)",
        ),
        (
            "Bake tab",
            "Bake renders the checked maps, Cancel stops it · click a result to see that channel in the viewports · Export files writes PNG / TGA / EXR into the folder, separate or packed",
        ),
        (
            "MCP / headless",
            "Tools > MCP Server & Headless lists the start modes: --mcp, --mcp-port <n>, --headless bake, --headless render-preview · the status bar shows the address while a server runs",
        ),
        (
            "F10 / ?",
            "This list",
        ),
    ],
    thousands_separator: ",",
    untitled_project: "Untitled.fhs.json",
    file_filter_models: "3D models",

    menu_file: "File",
    menu_edit: "Edit",
    menu_view: "View",
    menu_tools: "Tools",
    file_new: "New Project",
    file_open: "Open Project (.json)…",
    file_save: "Save Project (.json)",
    file_import_mesh: "Import Mesh (FBX / glTF)…",
    file_import_hint: "or drag & drop",
    file_bake: "Bake & Export Textures",
    edit_undo: "Undo",
    edit_redo: "Redo",
    edit_cut: "Cut",
    edit_copy: "Copy",
    edit_paste: "Paste",
    edit_copy_settings: "Copy Settings",
    edit_paste_settings: "Paste Settings",
    edit_duplicate: "Duplicate",
    edit_delete: "Delete",
    edit_mode_cards: "Select Cards",
    edit_mode_strands: "Select Strands",
    edit_mode_splines: "Select Custom Splines",
    edit_select_all: "Select all",
    edit_mirror: "Mirror Card",
    edit_toggle_visible: "Show / Hide",
    edit_unhide_all: "Unhide all",
    view_uv: "UV-Space",
    view_3d: "3D Viewport",
    view_split: "Split (UV | 3D)",
    view_frame: "Frame selection / all",
    view_only: "Viewport only",
    tools_mcp: "MCP Server & Headless…",
    tools_language: "Language",

    seg_uv: "UV-Space",
    seg_3d: "3D",
    seg_split: "Split",
    quality_preview: "Preview",
    quality_work: "Work",
    quality_render: "Render",
    quality_preview_tip: "All splines, coarse interpolation – for weak hardware",
    quality_work_tip: "All splines, medium interpolation",
    quality_render_tip: "All splines, fine interpolation – identical to the bake",
    render_view_tip: "Render view shown in the viewports",
    channel_shaded: "Shaded",
    channel_albedo: "Albedo (Color)",
    channel_alpha: "Alpha (Opacity)",
    channel_specular: "Specular",
    channel_depth: "Depth (Height)",
    channel_normal: "Normal",
    channel_direction: "Direction (Flow)",
    channel_root_tip: "Root-Tip",
    channel_id: "ID",
    channel_ao: "Ambient Occlusion",
    mesh_uvs: "Mesh UVs",
    mesh_uvs_tip: "Show the UVs of the selected meshes in the UV-Space",
    help_tip: "Hotkeys (F10)",

    cards_heading: "CARDS",
    add_card: "+ Card",
    add_spline: "+ Spline",
    add_strand: "+ Strand",

    tab_doc: "Doc",
    tab_card: "Card",
    tab_spline: "Spline",
    tab_strand: "Strand",
    tab_mods: "Mods",
    tab_color: "Color",
    tab_bake: "Bake",
    doc_heading_uv: "UV-SPACE",
    doc_ratio: "Ratio",
    doc_ratio_tip: "Aspect ratio of the texture",
    doc_orientation: "Orientation",
    doc_horizontal: "Horizontal",
    doc_vertical: "Vertical",
    doc_document: "Document",
    doc_note: "UVs stay 0–1; the ratio only defines the pixel aspect of the texture.",
    doc_grid: "Grid",
    doc_grid_check: "Show 1/8 grid",
    doc_heading_interpolation: "INTERPOLATION (HAIR SPLINES)",
    doc_adaptive: "Adaptive",
    doc_adaptive_check: "Points where the hair turns",
    doc_adaptive_tip: "On: every hair gets its points where it turns – many in a curl, two on a straight hair. Off: every hair gets the same number of evenly spaced segments (Steps).",
    doc_steps: "Steps",
    doc_steps_tip: "Segments per hair in Render and in the bake while Adaptive is off (Work: half, Preview: a quarter). Few steps make curls angular, many cost time everywhere.",
    doc_interpolation_note: "Part of the project: it changes the baked textures. Adaptive keeps \
                             curls smooth without wasting segments on straight hair.",
    doc_heading_detail: "VIEWPORT DETAIL (TOP BAR)",
    doc_detail_preview: "All splines, as in every level; for weak hardware. Adaptive: kinks up to 24°, four times the tolerance of Render. Steps: a quarter.",
    doc_detail_work: "All splines. Adaptive: kinks up to 16°, twice the tolerance of Render. Steps: half.",
    doc_detail_render: "All splines. Adaptive: no kink above 12° and no segment further than 1/20000 of the short side from the curve (0.1 px at 4096 × 2048). Identical to the bake: a bake always uses this level, whatever is selected here.",
    doc_detail_note: "Colour gradients are evaluated per pixel along the UV length of each \
                      spline, so they look the same in all three levels.",
    doc_heading_scene: "SCENE",
    doc_mesh_file: "Mesh file",
    doc_no_mesh: "none",
    doc_scene_note: "Drag & drop an FBX / glTF file into the window to load it. A mesh that is \
                     already in the scene is replaced.",
    doc_heading_environment: "ENVIRONMENT (3D VIEWPORT)",
    environment_builtin_hint: "Embedded studio HDRI, needs no folder",
    environment_scanning: "Reading folder…",
    environment_no_dir: "No \"hdri\" folder found. Put HDR and EXR files in:",
    environment_empty_dir: "No HDR or EXR files in:",
    environment_computing: "Computing lighting…",

    meshes_heading: "MESHES",
    meshes_collapse_tip: "Collapse / expand the mesh outliner",
    meshes_empty: "No mesh loaded",
    group_empty: "drag meshes here",
    group_default_tip: "Standard PBR shading. Drag meshes here to assign it.",
    group_hair_tip: "Hair shader with the texture of the project, live. Drag the hair meshes here; the project remembers them.",
    eye_tip: "Show / hide (H)",

    viewport_empty_hint: "Drop an FBX, glTF or GLB file here",
    drop_overlay: "Drop FBX / glTF – replaces the mesh in the scene · drop .json – opens a project",
    uv_label_name: "UV-Space",
    label_3d_controls: "Alt+drag: orbit · MMB: pan · wheel: zoom · click: select",
    splitter_tip: "Drag to resize · double-click: 50 / 50",

    status_mcp_off: "MCP off",

    help_title: "Hotkeys",

    file_save_as: "Save Project As…",
    file_filter_projects: "FastHairStrand project (*.json)",
    key_delete: "Del",
    unsaved_title: "Unsaved changes",
    button_save: "Save",
    button_dont_save: "Don't save",
    doc_background: "Background",
    doc_background_tip: "Ground under the hair in the views Shaded and Albedo, to judge dark hair on a lighter ground. Only the display: bake and export are not affected.",
    doc_mesh_uv_opacity: "Mesh UV opacity",
    doc_mesh_uv_opacity_tip: "Opacity of the mesh UVs in the UV-Space in percent (default 30; double-click the label to reset). Only the lines: snapping to the mesh UVs works at 0 % as well. Saved with the program, not with the project.",
    background_dark: "Dark",
    background_mid: "Mid",
    background_light: "Light",
    add_mod: "+ Mod",
    add_material: "+ ID",
    add_material_tip: "New material ID: a texture set with its own UV-Space, its own cards and its own files",
    material_gear_tip: "Layout of this material ID (ratio, orientation) · rename, duplicate, move, delete",
    material_rename: "Rename",
    material_duplicate: "Duplicate",
    material_move_up: "Move up",
    material_move_down: "Move down",
    material_delete_last_tip: "A project needs at least one material ID.",
    material_paste_settings_tip: "Copy the settings of a material ID first (“Copy Settings” in its gear menu).",
    slot_drop_hint: "Drop the material ID onto a slot",
    slot_card_tip: "Material slot of a mesh under PBR-Hair. Click: show its material ID in the UV-Space. Drag the bar of a material ID from the outliner onto the card to assign it.",
    slot_chip_tip: "Assigned material ID – click to choose another one",
    slot_automatic_tip: "Nothing is assigned: automatic slots show the material IDs in turn (the first material the first ID, the second the second, …; the same material shows the same ID on every mesh). Click to choose one.",
    slot_release_tip: "Release the assignment: the slot is automatic again",
    slot_menu_automatic: "Automatic (in turn)",
    doc_material: "Material ID",
    doc_layout_note: "Ratio and orientation belong to each material ID: the gear on its bar in the outliner sets them.",
    bake_scope: "Material IDs",
    bake_scope_all: "All",
    bake_none_ticked: "Tick at least one material ID to bake.",
    bake_scope_tip: "The ticked material IDs are baked, each as a texture set of its own. “All” ticks or unticks every one. The ticks are saved with the project; the other bake settings apply to all material IDs.",
    add_card_tip: "New card in the UV-Space",
    add_spline_tip: "New custom spline (Bezier curve) in the selected card",
    add_strand_tip: "New strand in the selected card or on the selected custom spline",
    add_mod_tip: "Add a modifier to the selected strand(s)",
    cards_empty: "No cards yet.\n“+ Card” adds one to the active material ID.",
    lock_on_tip: "Locked: keeps its size and shape when the card is resized",
    lock_off_tip: "Unlocked: scales with the card",
    snap_border_tip: "Border snapping: cards snap to the UV-Space border, strands stay inside their card",
    snap_rot_tip: "Rotation snapping in 5° steps (hold Ctrl to invert)",
    snap_uv_tip: "Snap cards to the UV edges of the selected meshes",
    card_mirrored: "mirrored",
    stats_segments: "Segments",
    card_empty: "No card selected.\nPress 1 and click a card in the UV-Space or in the outliner, or create one with “+ Card”.",
    heading_card: "CARD",
    heading_transform: "TRANSFORM",
    heading_strands: "STRANDS",
    field_name: "Name",
    what_cards: "cards",
    what_strands: "strands",
    what_splines: "splines",
    card_size_at_bake: "Size @ bake resolution",
    card_length_to_width: "Length : width",
    card_root_side: "Root side",
    button_mirror: "Mirror",
    button_fit_island: "Fit to mesh UV island",
    fit_island_tip: "Places the card exactly on the nearest UV island of the selected meshes",
    locked_short: "locked",
    no_strand_yet: "No strand yet.",
    card_lock_note: "Strands scale with the card. A locked strand (lock in the outliner) keeps its size, position and shape when the card is resized.",
    add_custom_spline: "+ Custom spline",
    strand_empty: "No strand selected.\nPress 2 and click a strand in the UV-Space, or select one in the outliner.",
    heading_strand: "STRAND",
    field_seed: "Seed",
    button_random: "Random",
    heading_placement_in_card: "PLACEMENT IN CARD",
    button_center: "Center",
    button_fit_spline: "Fit to spline",
    button_fit_u: "Fit U",
    button_fit_v: "Fit V",
    center_on_spline_tip: "Centre the strand on the spline",
    fit_spline_tip: "Use the whole spline",
    center_in_card_tip: "Centre the strand in its card",
    fit_u_tip: "Fill the card width",
    fit_v_tip: "Fill the card length",
    field_lock: "Lock",
    lock_check: "Keep size on card resize",
    border_note: "With Border snapping on, a strand cannot be moved outside its card.",
    heading_root_tip: "ROOT / TIP RANDOM (LONG HAIR)",
    zone_curve_tip: "Drag the two handles: where the random root zone ends and where the random tip zone starts · hold Shift for fine steps",
    zones_at_bake: "Zones @ bake",
    zone_note: "The curve shows how many splines exist along the strand. Both zones can be limited to a small range or switched off (0 % / 100 %) – nothing is forced, so long strands keep their full texture length.",
    heading_thickness: "THICKNESS",
    thickness_curve_tip: "Thickness along the strand (root left, tip right) · drag a point (Shift: fine) · double-click: add a point · double-click or right-click a point: remove it",
    goto_color: "Color »",
    heading_strand_presets: "STRAND PRESETS",
    heading_color_presets: "COLOR PRESETS",
    strand_preset_tip: "Click: apply to the selection · drag onto a strand (replace) or onto a card (add as new strand)",
    color_preset_tip: "Click: apply to the selection · drag onto a strand or a card",
    no_presets: "No presets yet.",
    preset_delete_tip: "Delete preset",
    preset_name_hint: "Preset name",
    save_strand_preset: "+ Save strand as preset",
    save_color_preset: "+ Save colour as preset",
    strand_presets_note: "A strand preset stores shape and modifiers (splines, spread at the tip, root / tip random, thickness, modifier stack) – not placement and not colour.",
    color_presets_note: "Drag a preset onto a strand or a card (UV-Space or outliner). Dropped onto a selected item it is applied to the whole selection.",
    spline_empty: "No custom spline selected.\nPress 3 and click a spline in the UV-Space, or create one in the selected card.",
    spline_help: "Custom spline – a Bezier curve inside a card. Strands placed on it follow the curve instead of a straight line.\n3: spline mode · click a point: select · drag: move\nDrag a handle: rotate + scale the tangent (Shift: rotate only · Alt: break)\nE / R with points selected: rotate / scale their tangents\nDouble-click the curve: add a point · Ctrl+click: append a point at the tip\nDel: remove the selected points",
    heading_spline: "CUSTOM SPLINE",
    spline_points: "Points",
    spline_length_at_bake: "Length @ bake",
    add_strand_on_spline: "+ Strand on spline",
    button_auto_tangents: "Auto tangents",
    auto_tangents_tip: "Smooth tangents for all points",
    button_straighten: "Straighten",
    straighten_tip: "Straight line from the first to the last point",
    button_reverse: "Reverse",
    reverse_tip: "Swap root and tip",
    heading_point: "POINT",
    field_corner: "Corner",
    corner_check: "Break tangent",
    button_auto_tangent: "Auto tangent",
    button_delete_point: "Delete point",
    point_hint: "Click a point of the spline in the UV-Space to edit it.",
    heading_strands_on_spline: "STRANDS ON THIS SPLINE",
    no_strand_on_spline: "No strand yet – use “+ Strand on spline”, drag a strand onto the spline in the outliner, or paste one with Ctrl+V.",
    button_delete_spline: "Delete spline",
    mods_empty: "Select a strand to edit its modifier stack.",
    mods_note: "Applied from top to bottom. A hidden modifier is not applied (eye or H). Copy with Ctrl+C, paste into other strands with Ctrl+V; Ctrl+Shift+C / Ctrl+Shift+V carry only the values over to a modifier of the same kind.",
    move_up: "Move up",
    move_down: "Move down",
    modifier_unknown: "This modifier type is not known to this version. It is kept and not applied.",
    modifier_bend_note: "Bends the strand into an arc. It is applied at its place in the stack; modifiers below it act along the original cross axis of the strand.",
    modifier_clump_note: "Translate X moves the clumps across the strand: -1 = left edge, 0 = middle, 1 = right edge. The strength curve says how far the hairs have come together along the strand, from root to tip; Root-Tip bias raises it to a power (1 = as drawn).",
    mask_curve_tip: "How much the modifier acts on the hairs, from the left end of the mask to the right end (top = fully, bottom = not at all) · drag a point (Shift: fine) · double-click: add a point · double-click or right-click a point: remove it",
    strength_curve_tip: "How far the hairs have come together, from root (left) to tip (right): bottom = open, top = at the centre of the clump · drag a point (Shift: fine) · double-click: add a point · double-click or right-click a point: remove it",
    modifier_slant_note: "Every hair runs straight to a place beside its own, to either side, and in a long arc on the way (Bow). For the hairs of a lock that belong to no clump and cross the others: a strand of its own with few hairs. Put it below the clumps of the stack, or they pull the hairs back.",
    modifier_contain_note: "Keeps the hairs inside the box of the strand (its width and length). Cut ends a hair where it leaves the box, and earlier by a random share. Bend turns it in before the border, so that it stays inside; Bend depth is how far it stays off the border. Margin keeps a strip along both edges free, from the root on or, with the box unticked, from where the hairs have run in. It sees the hairs as the modifiers above it left them: put it at the bottom of the stack.",
    mask_heading: "Mask",
    mask_active: "in use",
    mask_off: "all hairs",
    mask_tip: "Which hairs this modifier acts on, across the width of the strand",
    mask_note: "Only hairs whose roots lie between Mask left and Mask right (0 = left edge of the strand, 1 = right edge), and as much as the curve says from the left end of that window to the right end.",
    mask_curve_linear: "Linear",
    mask_curve_linear_tip: "Removes the points in between: a straight line from left to right",
    mask_curve_reset: "Reset",
    mask_curve_reset_tip: "Back to the curve a new modifier has, without points",
    no_modifiers: "No modifiers yet.",
    add_modifier: "Add modifier",
    choose: "Choose…",
    color_empty: "Select a card (all its strands) or one or more strands to edit the colour.",
    heading_color: "COLOR",
    field_color_mode: "Color by",
    color_mode_colors: "Colors",
    color_mode_melanin: "Melanin",
    color_mode_colors_tip: "A root color and a tip color, chosen directly",
    color_mode_melanin_tip: "The color follows from the pigment of the hair: melanin, redness and a dye",
    field_dye: "Dye color",
    field_root_tint: "Root tint",
    field_tip_tint: "Tip tint",
    dye_tip: "Dye over the whole hair, multiplied with the pigment color · white = none",
    root_tint_tip: "Tint over the pigment color at the root · white = none",
    tip_tint_tip: "Tint over the pigment color at the tip · white = none",
    field_root_color: "Root color",
    field_tip_color: "Tip color",
    gradient_root: "Root · UV length 0",
    gradient_tip: "Tip · 1",
    heading_variation: "VARIATION PER SPLINE",
    heading_specular: "SPECULAR",
    color_note: "Every spline carries its own UV length (0 at its root, 1 at its tip). The gradient is evaluated per pixel on that UV – not per segment – so it has no steps, whatever the segment count is.",
    button_update_preset: "Update Preset",
    update_preset_none_tip: "Click a colour preset first: it becomes the current preset of this strand, and this button then writes the colours shown here back into it.",
    note_no_current_preset: "No current colour preset – click one first.",
    update_strand_preset_none_tip: "Click a strand preset first: it becomes the current preset of this strand, and this button then writes shape and modifiers of the strand back into it.",
    note_no_current_strand_preset: "No current strand preset – click one first.",
    color_old: "Old",
    color_current: "Current",
    color_hex: "Hex",
    color_hex_tip: "Colour as #rrggbb: copy it with Ctrl+C, or type or paste a value (#rrggbb, rrggbb or the short form #rgb) and press Enter",
    color_button_tip: "Click to choose a colour",
    heading_bake: "BAKE",
    field_resolution: "Resolution",
    resolution_tip: "Long side of the texture",
    field_supersampling: "Supersampling",
    heading_channels: "CHANNELS",
    heading_export: "EXPORT",
    field_packing: "Packing",
    packing_separate: "Separate files",
    packing_unreal: "Packed: Depth / ID / Root-Tip / AO in RGBA",
    field_format: "Format",
    field_folder: "Folder",
    field_file_name: "File name",
    bake_example: "Example",
    button_export: "Export files",
    doc_texture_at_bake: "Texture @ bake resolution",
    note_new_project: "New empty project.",
    note_nothing_to_undo: "Nothing to undo",
    note_nothing_to_redo: "Nothing to redo",
    note_card_added: "New card created in the centre of the UV-Space – drag it or use “Fit to mesh UV island”.",
    note_select_card_first: "Select a card first.",
    note_spline_added: "Custom spline created – drag its points and handles, double-click the curve to add points, then add strands with “+ Strand”.",
    note_nothing_selected: "Nothing selected.",
    note_clipboard_empty: "Clipboard is empty – copy a card, spline, strand or modifier first (Ctrl+C).",
    note_settings_none: "No settings copied yet – select an entry and press Ctrl+Shift+C first.",
    note_settings_unknown_modifier: "This modifier type is not known to this version; it has no settings to copy.",
    note_settings_material_hint: "The copied settings come from a material ID – paste them with the gear of a material ID (Paste Settings).",
    note_no_islands: "Select a mesh with “Mesh UVs” enabled first.",
    note_fitted: "Card fitted to the nearest UV island.",
    note_preset_needs_selection: "Select strands or a card first – or drag the preset onto one.",
    note_drop_preset_on_card: "Drop the preset onto a card or a strand.",
    note_nothing_hidden: "Nothing is hidden.",
    hint_common: "1 / 2 / 3: cards / strands / splines · MMB: pan · Wheel: zoom · F: frame · H / Alt+H: hide / unhide all",
    hint_spline_mode: "Custom splines · click a point: select · drag: move · drag a handle: tangent (Shift: rotate only · Alt: break) · E / R: rotate / scale tangents of the selected points · double-click the curve: add point · Ctrl+click: append · Del: remove",
    tool_select: "Select",
    tool_move: "Location",
    tool_rotate: "Rotation",
    tool_scale: "Scale",
    tool_edit: "Edit",
    mode_cards: "Cards",
    mode_strands: "Strands",
    mode_splines: "Splines",
    mode_cards_tip: "Select and edit cards (1)",
    mode_strands_tip: "Select and edit strands (2)",
    mode_splines_tip: "Select and edit custom splines (3)",
    selecting: "selecting",

    bake_preparing: "Preparing …",
    bake_finishing: "Finishing …",
    bake_no_channel: "No channel is switched on.",
    bake_no_folder: "Set an output folder first.",
    bake_relative_folder: "The folder is relative: save the project first, or enter a full path.",
    bake_cancelled: "The bake was cancelled.",
    bake_cancelling: "Cancelling …",
    button_cancel: "Cancel",
    export_running: "Exporting …",
    bake_tip: "Renders every channel that is switched on at the bake resolution and keeps the maps in memory",
    export_tip: "Writes the baked maps with the format, packing, names and folder set above",
    bake_export_hint: "Ctrl+Shift+E: bake and export in one step.",
    bake_export_busy: "A bake or export is already running.",
    heading_result: "RESULT",
    bake_outdated: "The project has changed since this bake. Export writes the maps as they were baked.",
    bake_thumb_tip: "Click a map to show it in the viewports.",
    heading_written: "WRITTEN FILES",
    button_copy: "Copy",
    status_mcp_tip: "MCP server next to this window (start with --mcp-port <n>). Details: Tools menu.",
    mcp_title: "MCP Server & Headless",
    mcp_intro: "The window is only one front end. The same core runs without a window and can be driven by an agent or a script.",
    mcp_window_heading: "Next to this window (live)",
    mcp_not_running: "Not running. Start the program with a port; changes made by an agent then show up here at once:",
    mcp_stdio_heading: "Without a window (stdio)",
    mcp_stdio_note: "The client starts the program itself and talks to it over its standard streams.",
    mcp_headless_heading: "Command line",
    mcp_console_note: "The release build has no console: its output arrives when it is redirected or piped (as an MCP client or a script does), not in a plain console window.",

    hair_bar_title: "Hair",
    hair_bar_tip: "Hair shader of all meshes in PBR-Hair. Click folds the sliders away or brings them back",
    hair_unlit: "Unlit",
    hair_unlit_tip: "Hair black and without light: shows the silhouette the alpha of the texture gives",
    hair_reset: "Reset",
    hair_reset_tip: "All five sliders back to their defaults. Double-click a label: only that slider",
    hair_no_mesh: "No mesh in PBR-Hair",
    hair_scatter: "Scatter",
    hair_scatter_tip: "Light scattered between the hairs: the soft, diffuse-looking part. 0 leaves only highlights and back light",
    hair_specular: "Specular",
    hair_specular_tip: "Strength of the white highlight. The specular map of the texture scales it per hair",
    hair_roughness: "Roughness",
    hair_roughness_tip: "Width of the highlights along the hair: small = narrow and glossy",
    hair_tangent: "Tangent",
    hair_tangent_tip: "Moves the highlights along the hair: negative towards the root, positive towards the tip",
    hair_backlit: "Backlit",
    hair_backlit_tip: "Light that passes through the hair: the glow of hair lit from behind",
    hair_aa: "Anti-aliasing",
    hair_aa_tip: "Refines the picture of the 3D viewport once nothing moves: further pictures with the camera shifted by fractions of a pixel are averaged. Thin hair becomes a clean line instead of dots. While something moves the viewport shows the plain picture",
    hair_aa_off: "Off",
    hair_aa_off_tip: "The plain picture: thin and half transparent hair stays grainy",
    hair_aa_standard: "Standard",
    hair_aa_standard_tip: "16 pictures (64 samples per pixel): smooth a third of a second after the last change",
    hair_aa_high: "High",
    hair_aa_high_tip: "64 pictures (256 samples per pixel): also the last noise in soft transitions goes, after a good half second",
    file_select_sample: "Select Sample…",
    samples_title: "Select Sample",
    samples_loading: "Reading the samples …",
    samples_missing: "The folder “samples” was not found. It belongs next to the program (fasthairstrand.exe) and holds the sample projects (*.fhs.json) with their pictures.",
    samples_hint: "Click a sample to open it.",
    button_close: "Close",
    file_open_recent: "Open Recent",
    file_recent_empty: "No recent projects",
    file_recent_clear: "Clear Recent",
    delete_id_title: "Delete material ID",
    button_delete: "Delete",
    slots_fold_tip: "Fold or unfold the material window",
};

pub const DE: Texts = Texts {
    lang: Language::De,
    controls: &[
        (
            "F1 / F2 / F3",
            "UV-Space / 3D-Viewport / Split – Trenner ziehen ändert die Aufteilung, Doppelklick: 50 / 50",
        ),
        (
            "Tab",
            "Nur Viewport – alle Bedienelemente ausblenden, nochmal Tab blendet sie ein · in einem Textfeld: beendet die Eingabe",
        ),
        (
            "1 / 2 / 3",
            "Cards / Strands / CustomSplines auswählen (Unterobjekt-Modi)",
        ),
        (
            "Q  W  E  R  T",
            "Select · Location · Rotation · Scale · Edit – wirken auf die ausgewählten Cards (1) oder Strands (2)",
        ),
        (
            "Linke Maustaste",
            "Auswählen · Ctrl / Shift+Klick: hinzufügen oder entfernen · auf leerer Fläche ziehen: Auswahlrahmen · Klick ins Leere: Auswahl aufheben",
        ),
        (
            "Linke Maustaste ziehen",
            "Auswahl verschieben · erneuter Klick auf dieselbe Stelle: das Element darunter",
        ),
        (
            "T + Kante ziehen",
            "Größe einer Card oder Strand ändern · mehrere Cards: ihr gemeinsamer Rahmen, die Cards folgen als Gruppe · mehrere Strands: jede für sich · Shift: beide Seiten von der Mitte",
        ),
        (
            "E / R + ziehen",
            "Drehen: jedes Element um seine eigene Mitte, in 5°-Schritten (Ctrl kehrt das Raster um) · Skalieren: mehrere Cards als Gruppe um ihre gemeinsame Mitte, Strands jede um ihre eigene",
        ),
        (
            "Snap-Buttons (oben rechts)",
            "Border: Cards rasten am Dokumentrand, Strands und Spline-Punkte bleiben in ihrer Card · 5°: Drehen in Schritten · UV: Cards rasten an den UV-Kanten der ausgewählten Meshes · beim Ziehen erscheinen Einrastlinien",
        ),
        (
            "CustomSpline (3)",
            "Punkte anklicken / ziehen · Griff ziehen: Tangente (Shift: nur drehen, Alt: brechen) · E / R: Tangenten der ausgewählten Punkte drehen / skalieren · Doppelklick auf die Kurve: Punkt einfügen · Ctrl+Klick: anhängen · Entf: Punkte löschen",
        ),
        (
            "Strands auf einer Spline",
            "„+ Strand“ bei ausgewählter Spline, eine Strand-Zeile im Outliner auf die Spline ziehen oder mit Ctrl+V einfügen",
        ),
        (
            "Kurven im Reiter Strand",
            "Root / Tip Random: Griffe ziehen (Shift: fein) · Dicke: Punkte ziehen, Doppelklick fügt hinzu, Doppelklick / Rechtsklick auf einen Punkt entfernt ihn",
        ),
        (
            "Mittlere Maustaste ziehen",
            "UV-Space verschieben (3D: Kamera verschieben)",
        ),
        (
            "Mausrad",
            "Zoomen (UV-Space: zum Cursor)",
        ),
        (
            "F",
            "Auswahl einpassen, sonst alles (3D: die Meshes füllen den Viewport)",
        ),
        (
            "H / Alt+H",
            "Ausgewählte Einträge oder Meshes ein-/ausblenden (ausgeblendeter Modifier = nicht angewendet) / alles einblenden",
        ),
        (
            "Ctrl+X / Ctrl+C / Ctrl+V",
            "Ausschneiden / Kopieren / Einfügen: Modifier in die ausgewählten Strands, Strands in die ausgewählten Cards oder Splines, Splines in Cards, Cards als neue Cards",
        ),
        (
            "Ctrl+Shift+C / Ctrl+Shift+V",
            "Einstellungen des zuletzt gewählten Eintrags kopieren / auf alle ausgewählten Einträge desselben Typs einfügen · Strands: Form und Farbe (Platzierung, Name und Modifier bleiben) · Modifier: alle Werte, nur zwischen Modifiern derselben Art · Cards: Größe, Rotation, Spiegelung (nicht die Position) · CustomSplines: der Kurvenverlauf · Material-IDs: „Einstellungen kopieren“ / „Einstellungen einfügen“ im Zahnrad-Menü",
        ),
        (
            "Ctrl+D / Entf / Ctrl+A",
            "Duplizieren / löschen / alles auswählen",
        ),
        (
            "Doppelklick auf einen Namen",
            "Material-ID, Card, Strand oder CustomSpline im Outliner umbenennen",
        ),
        (
            "Material-IDs (Outliner)",
            "Ein Balken je Material-ID: eigener Textursatz mit eigenem UV-Space · + ID legt eine an · Klick auf einen Balken: im UV-Space zeigen · Zahnrad: Ratio, Ausrichtung, duplizieren, verschieben, löschen (fragt nach, wenn sie Cards enthält) · Cards auf einen Balken oder eine andere Card ziehen: verschieben · Balken auf einen anderen Balken ziehen: umsortieren",
        ),
        (
            "Material-Fenster (3D-Viewport)",
            "Listet die Material-Slots der Meshes unter PBR-Hair · Balken einer Material-ID auf einen Slot ziehen (oder den Chip anklicken): zuweisen · Kreuz: lösen · „auto“: nichts zugewiesen, die Slots zeigen die Material-IDs der Reihe nach (erstes Material: erste ID, zweites Material: zweite ID, …) · Pfeil am unteren Rand: ein- und ausklappen",
        ),
        (
            "Esc",
            "Eine Ebene hoch: Punkte > Spline, Modifier > Strand > Card > nichts; bricht einen laufenden Zug ab",
        ),
        (
            "Ctrl+Z / Ctrl+Y",
            "Rückgängig / Wiederholen",
        ),
        (
            "Ctrl+S / Ctrl+Shift+S / Ctrl+O",
            "Projekt speichern / speichern unter / öffnen (.json)",
        ),
        (
            "Ctrl+Shift+E",
            "Backen und exportieren in einem Schritt: die im Reiter Bake angehakten Kanäle und Material-IDs mit dessen Einstellungen (auch im Menü Datei, das zusätzlich den Reiter Bake öffnet) · ein neues Projekt muss vorher gespeichert sein, wenn der Ordner relativ ist",
        ),
        (
            "Datei hineinziehen",
            "FBX / glTF / GLB ersetzt das Mesh in der Szene · .json öffnet ein Projekt",
        ),
        (
            "Preset ziehen",
            "Farb- oder Strand-Preset auf eine Strand, Card oder CustomSpline (UV-Space oder Outliner)",
        ),
        (
            "Slider",
            "Langsam ziehen für feine, schnell für grobe Schritte · im Zahlenfeld ist jeder Wert möglich – ein Wert über dem Bereich wird das neue Ende dieses Sliders",
        ),
        (
            "3D: Alt + linke Taste ziehen",
            "Kamera drehen",
        ),
        (
            "3D: Alt + mittlere Taste ziehen",
            "Licht und Umgebung drehen",
        ),
        (
            "3D: Ctrl + Mausrad",
            "Zoom-Geschwindigkeit",
        ),
        (
            "3D: Haar (oben links)",
            "Regler des Haar-Shaders für Meshes in PBR-Hair · Doppelklick auf eine Beschriftung: Vorgabe · Unlit: schwarze Silhouette · Klick auf „Haar“: Regler wegklappen · Tab blendet die Leiste aus",
        ),
        (
            "3D: Anti-Aliasing",
            "Unter den Haar-Reglern: Aus, Standard, Hoch · verfeinert das stehende Bild (dünnes Haar, Kanten); solange sich etwas bewegt, zeigt der Viewport das einfache Bild",
        ),
        (
            "3D: Klick",
            "Mesh auswählen (Ctrl: hinzufügen oder entfernen) und seine UVs zeigen",
        ),
        (
            "Mesh-Outliner",
            "Klick: auswählen · Ctrl: umschalten · Shift: Bereich · Mesh auf PBR-Default / PBR-Hair ziehen",
        ),
        (
            "Kopfleiste",
            "Preview / Work / Render: Detailstufe der Strands (Render = der Bake) · Renderansicht: Shaded oder ein einzelner Bake-Kanal · Mesh-UVs: UVs der ausgewählten Meshes überlagern (Deckkraft: Reiter Doc)",
        ),
        (
            "Reiter Bake",
            "Backen rendert die angehakten Maps, Abbrechen stoppt · Klick auf ein Ergebnis zeigt den Kanal in den Viewports · Dateien exportieren schreibt PNG / TGA / EXR in den Ordner, einzeln oder gepackt",
        ),
        (
            "MCP / Headless",
            "Werkzeuge > MCP-Server und Headless nennt die Startarten: --mcp, --mcp-port <n>, --headless bake, --headless render-preview · die Statusleiste zeigt die Adresse, solange ein Server läuft",
        ),
        (
            "F10 / ?",
            "Diese Liste",
        ),
    ],
    thousands_separator: ".",
    untitled_project: "Unbenannt.fhs.json",
    file_filter_models: "3D-Modelle",

    menu_file: "Datei",
    menu_edit: "Bearbeiten",
    menu_view: "Ansicht",
    menu_tools: "Werkzeuge",
    file_new: "Neues Projekt",
    file_open: "Projekt öffnen (.json)…",
    file_save: "Projekt speichern (.json)",
    file_import_mesh: "Mesh importieren (FBX / glTF)…",
    file_import_hint: "oder Drag & Drop",
    file_bake: "Texturen backen und exportieren",
    edit_undo: "Rückgängig",
    edit_redo: "Wiederholen",
    edit_cut: "Ausschneiden",
    edit_copy: "Kopieren",
    edit_paste: "Einfügen",
    edit_copy_settings: "Einstellungen kopieren",
    edit_paste_settings: "Einstellungen einfügen",
    edit_duplicate: "Duplizieren",
    edit_delete: "Löschen",
    edit_mode_cards: "Cards auswählen",
    edit_mode_strands: "Strands auswählen",
    edit_mode_splines: "CustomSplines auswählen",
    edit_select_all: "Alles auswählen",
    edit_mirror: "Card spiegeln",
    edit_toggle_visible: "Ein-/ausblenden",
    edit_unhide_all: "Alles einblenden",
    view_uv: "UV-Space",
    view_3d: "3D-Viewport",
    view_split: "Split (UV | 3D)",
    view_frame: "Auswahl / alles einpassen",
    view_only: "Nur Viewport",
    tools_mcp: "MCP-Server und Headless…",
    tools_language: "Sprache",

    seg_uv: "UV-Space",
    seg_3d: "3D",
    seg_split: "Split",
    quality_preview: "Preview",
    quality_work: "Work",
    quality_render: "Render",
    quality_preview_tip: "Alle Splines, grobe Interpolation – für schwache Hardware",
    quality_work_tip: "Alle Splines, mittlere Interpolation",
    quality_render_tip: "Alle Splines, feine Interpolation – identisch mit dem Bake",
    render_view_tip: "Renderansicht der Viewports",
    channel_shaded: "Shaded",
    channel_albedo: "Albedo (Color)",
    channel_alpha: "Alpha (Opacity)",
    channel_specular: "Specular",
    channel_depth: "Depth (Height)",
    channel_normal: "Normal",
    channel_direction: "Direction (Flow)",
    channel_root_tip: "Root-Tip",
    channel_id: "ID",
    channel_ao: "Ambient Occlusion",
    mesh_uvs: "Mesh-UVs",
    mesh_uvs_tip: "UVs der ausgewählten Meshes im UV-Space zeigen",
    help_tip: "Hotkeys (F10)",

    cards_heading: "CARDS",
    add_card: "+ Card",
    add_spline: "+ Spline",
    add_strand: "+ Strand",

    tab_doc: "Doc",
    tab_card: "Card",
    tab_spline: "Spline",
    tab_strand: "Strand",
    tab_mods: "Mods",
    tab_color: "Color",
    tab_bake: "Bake",
    doc_heading_uv: "UV-SPACE",
    doc_ratio: "Ratio",
    doc_ratio_tip: "Seitenverhältnis der Textur",
    doc_orientation: "Ausrichtung",
    doc_horizontal: "Horizontal",
    doc_vertical: "Vertikal",
    doc_document: "Dokument",
    doc_note: "UVs bleiben 0–1; die Ratio legt nur das Pixel-Seitenverhältnis der Textur fest.",
    doc_grid: "Raster",
    doc_grid_check: "1/8-Raster zeigen",
    doc_heading_interpolation: "INTERPOLATION (HAAR-SPLINES)",
    doc_adaptive: "Adaptiv",
    doc_adaptive_check: "Punkte dort, wo das Haar dreht",
    doc_adaptive_tip: "An: Jedes Haar bekommt seine Punkte dort, wo es dreht – viele in einer Locke, zwei auf einem geraden Haar. Aus: Jedes Haar bekommt gleich viele, gleichmäßig verteilte Segmente (Steps).",
    doc_steps: "Steps",
    doc_steps_tip: "Segmente je Haar in Render und im Bake, solange Adaptiv aus ist (Work: die Hälfte, Preview: ein Viertel). Wenige Steps machen Locken kantig, viele kosten überall Zeit.",
    doc_interpolation_note: "Teil des Projekts: Die Einstellung ändert die gebackenen Texturen. \
                             Adaptiv hält Locken rund, ohne auf geraden Haaren Segmente zu \
                             verschwenden.",
    doc_heading_detail: "DARSTELLUNGSQUALITÄT (KOPFLEISTE)",
    doc_detail_preview: "Alle Splines, wie in jeder Stufe; für schwache Hardware. Adaptiv: Knicke bis 24°, vierfache Toleranz von Render. Steps: ein Viertel.",
    doc_detail_work: "Alle Splines. Adaptiv: Knicke bis 16°, doppelte Toleranz von Render. Steps: die Hälfte.",
    doc_detail_render: "Alle Splines. Adaptiv: kein Knick über 12° und kein Segment weiter als 1/20000 der kurzen Seite von der Kurve entfernt (0,1 px bei 4096 × 2048). Identisch mit dem Bake: Ein Bake rechnet immer in dieser Stufe, egal welche hier gewählt ist.",
    doc_detail_note: "Farbverläufe werden pro Pixel entlang der UV-Länge jeder Spline \
                      ausgewertet und sehen deshalb in allen drei Stufen gleich aus.",
    doc_heading_scene: "SZENE",
    doc_mesh_file: "Mesh-Datei",
    doc_no_mesh: "keine",
    doc_scene_note: "Eine FBX- oder glTF-Datei ins Fenster ziehen, um sie zu laden. Ein Mesh, \
                     das schon in der Szene ist, wird ersetzt.",
    doc_heading_environment: "UMGEBUNG (3D-VIEWPORT)",
    environment_builtin_hint: "Eingebettetes Studio-HDRI, braucht keinen Ordner",
    environment_scanning: "Ordner wird gelesen…",
    environment_no_dir: "Kein Ordner „hdri\" gefunden. HDR- und EXR-Dateien gehören nach:",
    environment_empty_dir: "Keine HDR- oder EXR-Dateien in:",
    environment_computing: "Beleuchtung wird berechnet…",

    meshes_heading: "MESHES",
    meshes_collapse_tip: "Mesh-Outliner ein-/ausklappen",
    meshes_empty: "Kein Mesh geladen",
    group_empty: "Meshes hierher ziehen",
    group_default_tip: "Standard-PBR-Shading. Meshes hierher ziehen, um es zuzuweisen.",
    group_hair_tip: "Haar-Shader mit der Textur des Projekts, live. Die Haar-Meshes hierher ziehen; das Projekt merkt sie sich.",
    eye_tip: "Ein-/ausblenden (H)",

    viewport_empty_hint: "FBX-, glTF- oder GLB-Datei hier ablegen",
    drop_overlay: "FBX / glTF ablegen – ersetzt das Mesh in der Szene · .json ablegen – öffnet ein Projekt",
    uv_label_name: "UV-Space",
    label_3d_controls: "Alt+Ziehen: drehen · Mitteltaste: schieben · Rad: Zoom",
    splitter_tip: "Ziehen ändert die Aufteilung · Doppelklick: 50 / 50",

    status_mcp_off: "MCP aus",

    help_title: "Hotkeys",

    file_save_as: "Projekt speichern unter…",
    file_filter_projects: "FastHairStrand-Projekt (*.json)",
    key_delete: "Entf",
    unsaved_title: "Ungespeicherte Änderungen",
    button_save: "Speichern",
    button_dont_save: "Nicht speichern",
    doc_background: "Hintergrund",
    doc_background_tip: "Grund unter dem Haar in den Ansichten Shaded und Albedo, um dunkles Haar gegen einen helleren Grund zu beurteilen. Nur die Anzeige: Bake und Export bleiben unberührt.",
    doc_mesh_uv_opacity: "UV-Deckkraft",
    doc_mesh_uv_opacity_tip: "Deckkraft der Mesh-UVs im UV-Space in Prozent (Standard 30; Doppelklick auf die Beschriftung setzt zurück). Nur die Linien: Das Einrasten an den Mesh-UVs bleibt auch bei 0 %. Mit dem Programm gespeichert, nicht mit dem Projekt.",
    background_dark: "Dunkel",
    background_mid: "Mittel",
    background_light: "Hell",
    add_mod: "+ Mod",
    add_material: "+ ID",
    add_material_tip: "Neue Material-ID: ein Textursatz mit eigenem UV-Space, eigenen Cards und eigenen Dateien",
    material_gear_tip: "Layout dieser Material-ID (Ratio, Ausrichtung) · umbenennen, duplizieren, verschieben, löschen",
    material_rename: "Umbenennen",
    material_duplicate: "Duplizieren",
    material_move_up: "Nach oben",
    material_move_down: "Nach unten",
    material_delete_last_tip: "Ein Projekt braucht mindestens eine Material-ID.",
    material_paste_settings_tip: "Erst die Einstellungen einer Material-ID kopieren („Einstellungen kopieren“ in ihrem Zahnrad-Menü).",
    slot_drop_hint: "Material-ID auf einen Slot ziehen",
    slot_card_tip: "Material-Slot eines Meshes unter PBR-Hair. Klick: seine Material-ID im UV-Space zeigen. Den Balken einer Material-ID aus dem Outliner auf die Karte ziehen weist sie zu.",
    slot_chip_tip: "Zugewiesene Material-ID – Klick wählt eine andere",
    slot_automatic_tip: "Nichts zugewiesen: Automatische Slots zeigen die Material-IDs der Reihe nach (das erste Material die erste ID, das zweite die zweite, …; dasselbe Material zeigt auf jedem Mesh dieselbe ID). Klick wählt eine aus.",
    slot_release_tip: "Zuweisung lösen: Der Slot ist wieder automatisch",
    slot_menu_automatic: "Automatisch (der Reihe nach)",
    doc_material: "Material-ID",
    doc_layout_note: "Ratio und Ausrichtung gehören zu jeder Material-ID: Das Zahnrad an ihrem Balken im Outliner stellt sie ein.",
    bake_scope: "Material-IDs",
    bake_scope_all: "Alle",
    bake_none_ticked: "Mindestens eine Material-ID anhaken, um zu backen.",
    bake_scope_tip: "Gebacken werden die angehakten Material-IDs, jede als eigener Textursatz. „Alle“ hakt alle an oder ab. Die Haken werden mit dem Projekt gespeichert; die übrigen Bake-Einstellungen gelten für alle Material-IDs.",
    add_card_tip: "Neue Card im UV-Space",
    add_spline_tip: "Neue CustomSpline (Bezier-Kurve) in der ausgewählten Card",
    add_strand_tip: "Neue Strand in der ausgewählten Card oder auf der ausgewählten CustomSpline",
    add_mod_tip: "Modifier zu den ausgewählten Strands hinzufügen",
    cards_empty: "Noch keine Cards.\n„+ Card“ legt eine in der aktiven Material-ID an.",
    lock_on_tip: "Gesperrt: behält Größe und Form, wenn die Card verändert wird",
    lock_off_tip: "Nicht gesperrt: skaliert mit der Card",
    snap_border_tip: "Border: Cards rasten am Rand des UV-Space ein, Strands bleiben in ihrer Card",
    snap_rot_tip: "Rotation in 5°-Schritten (Ctrl kehrt es um)",
    snap_uv_tip: "Cards rasten an den UV-Kanten der ausgewählten Meshes ein",
    card_mirrored: "gespiegelt",
    stats_segments: "Segmente",
    card_empty: "Keine Card ausgewählt.\n1 drücken und eine Card im UV-Space oder im Outliner anklicken, oder mit „+ Card“ eine anlegen.",
    heading_card: "CARD",
    heading_transform: "TRANSFORM",
    heading_strands: "STRANDS",
    field_name: "Name",
    what_cards: "Cards",
    what_strands: "Strands",
    what_splines: "Splines",
    card_size_at_bake: "Größe bei Bake-Auflösung",
    card_length_to_width: "Länge : Breite",
    card_root_side: "Root-Seite",
    button_mirror: "Spiegeln",
    button_fit_island: "Auf Mesh-UV-Insel legen",
    fit_island_tip: "Legt die Card genau auf die nächste UV-Insel der ausgewählten Meshes",
    locked_short: "gesperrt",
    no_strand_yet: "Noch keine Strand.",
    card_lock_note: "Strands skalieren mit der Card. Eine gesperrte Strand (Schloss im Outliner) behält Größe, Position und Form, wenn die Card verändert wird.",
    add_custom_spline: "+ CustomSpline",
    strand_empty: "Keine Strand ausgewählt.\n2 drücken und eine Strand im UV-Space anklicken oder im Outliner auswählen.",
    heading_strand: "STRAND",
    field_seed: "Seed",
    button_random: "Zufall",
    heading_placement_in_card: "PLATZIERUNG IN DER CARD",
    button_center: "Zentrieren",
    button_fit_spline: "Ganze Spline",
    button_fit_u: "Fit U",
    button_fit_v: "Fit V",
    center_on_spline_tip: "Strand auf der Spline zentrieren",
    fit_spline_tip: "Die ganze Spline nutzen",
    center_in_card_tip: "Strand in ihrer Card zentrieren",
    fit_u_tip: "Card-Breite ausfüllen",
    fit_v_tip: "Card-Länge ausfüllen",
    field_lock: "Sperre",
    lock_check: "Bei Card-Änderung behalten",
    border_note: "Mit Border-Snapping lässt sich eine Strand nicht aus ihrer Card schieben.",
    heading_root_tip: "ROOT / TIP RANDOM (LANGES HAAR)",
    zone_curve_tip: "Die zwei Griffe ziehen: wo die zufällige Root-Zone endet und wo die zufällige Tip-Zone beginnt · Shift für feine Schritte",
    zones_at_bake: "Zonen @ Bake",
    zone_note: "Die Kurve zeigt, wie viele Splines es entlang der Strand gibt. Beide Zonen lassen sich auf einen kleinen Bereich begrenzen oder abschalten (0 % / 100 %) – nichts wird erzwungen, lange Strands behalten ihre volle Texturlänge.",
    heading_thickness: "DICKE",
    thickness_curve_tip: "Dicke entlang der Strand (Root links, Tip rechts) · Punkt ziehen (Shift: fein) · Doppelklick: Punkt hinzufügen · Doppelklick oder Rechtsklick auf einen Punkt: entfernen",
    goto_color: "Color »",
    heading_strand_presets: "STRAND-PRESETS",
    heading_color_presets: "FARB-PRESETS",
    strand_preset_tip: "Klick: auf die Auswahl anwenden · auf eine Strand ziehen (ersetzen) oder auf eine Card (als neue Strand)",
    color_preset_tip: "Klick: auf die Auswahl anwenden · auf eine Strand oder Card ziehen",
    no_presets: "Noch keine Presets.",
    preset_delete_tip: "Preset löschen",
    preset_name_hint: "Preset-Name",
    save_strand_preset: "+ Strand als Preset",
    save_color_preset: "+ Farbe als Preset",
    strand_presets_note: "Ein Strand-Preset speichert Form und Modifier (Splines, Tip spread, Root/Tip-Random, Dicke, Modifier-Stack) – nicht Platzierung und nicht Farbe.",
    color_presets_note: "Ein Preset auf eine Strand oder Card ziehen (UV-Space oder Outliner). Auf ein ausgewähltes Element gezogen gilt es für die ganze Auswahl.",
    spline_empty: "Keine CustomSpline ausgewählt.\n3 drücken und eine Spline im UV-Space anklicken, oder in der ausgewählten Card eine anlegen.",
    spline_help: "CustomSpline – eine Bezier-Kurve in einer Card. Strands darauf folgen der Kurve statt einer Geraden.\n3: Spline-Modus · Punkt anklicken: auswählen · ziehen: verschieben\nGriff ziehen: Tangente drehen und skalieren (Shift: nur drehen · Alt: brechen)\nE / R mit ausgewählten Punkten: ihre Tangenten drehen / skalieren\nDoppelklick auf die Kurve: Punkt einfügen · Ctrl+Klick: Punkt an der Spitze anhängen\nEntf: ausgewählte Punkte löschen",
    heading_spline: "CUSTOMSPLINE",
    spline_points: "Punkte",
    spline_length_at_bake: "Länge beim Bake",
    add_strand_on_spline: "+ Strand auf Spline",
    button_auto_tangents: "Auto-Tangenten",
    auto_tangents_tip: "Glatte Tangenten für alle Punkte",
    button_straighten: "Begradigen",
    straighten_tip: "Gerade Linie vom ersten zum letzten Punkt",
    button_reverse: "Umkehren",
    reverse_tip: "Root und Tip tauschen",
    heading_point: "PUNKT",
    field_corner: "Ecke",
    corner_check: "Tangente brechen",
    button_auto_tangent: "Auto-Tangente",
    button_delete_point: "Punkt löschen",
    point_hint: "Einen Punkt der Spline im UV-Space anklicken, um ihn zu bearbeiten.",
    heading_strands_on_spline: "STRANDS AUF DIESER SPLINE",
    no_strand_on_spline: "Noch keine Strand – „+ Strand auf Spline“ nutzen, eine Strand im Outliner auf die Spline ziehen oder mit Ctrl+V einfügen.",
    button_delete_spline: "Spline löschen",
    mods_empty: "Eine Strand auswählen, um ihren Modifier-Stack zu bearbeiten.",
    mods_note: "Angewendet von oben nach unten. Ein ausgeblendeter Modifier wird nicht angewendet (Auge oder H). Mit Ctrl+C kopieren, mit Ctrl+V in andere Strands einfügen; Ctrl+Shift+C / Ctrl+Shift+V übertragen nur die Werte auf einen Modifier derselben Art.",
    move_up: "Nach oben",
    move_down: "Nach unten",
    modifier_unknown: "Dieser Modifier-Typ ist dieser Version unbekannt. Er bleibt erhalten und wird nicht angewendet.",
    modifier_bend_note: "Biegt die Strand zu einem Bogen. Er wirkt an seiner Stelle im Stack; Modifier darunter wirken entlang der ursprünglichen Querachse der Strand.",
    modifier_clump_note: "Translate X verschiebt die Clumps quer zur Strand: -1 = linker Rand, 0 = Mitte, 1 = rechter Rand. Die Stärke-Kurve bestimmt, wie weit die Haare entlang der Strand zusammengelaufen sind, von Root bis Tip; Root-Tip bias potenziert sie (1 = wie gezeichnet).",
    mask_curve_tip: "Wie stark der Modifier auf die Haare wirkt, vom linken Ende der Maske zum rechten (oben = ganz, unten = gar nicht) · Punkt ziehen (Shift: fein) · Doppelklick: Punkt hinzufügen · Doppelklick oder Rechtsklick auf einen Punkt: entfernen",
    strength_curve_tip: "Wie weit die Haare zusammengelaufen sind, von Root (links) bis Tip (rechts): unten = offen, oben = im Zentrum des Clumps · Punkt ziehen (Shift: fein) · Doppelklick: Punkt hinzufügen · Doppelklick oder Rechtsklick auf einen Punkt: entfernen",
    modifier_slant_note: "Jedes Haar läuft gerade zu einer Stelle neben seiner eigenen, nach links oder rechts, und unterwegs in einem langen Bogen. Für die Haare einer Strähne, die zu keinem Clump gehören und die anderen kreuzen: eine eigene Strand mit wenigen Haaren. Unter die Clumps des Stacks setzen, sonst ziehen sie die Haare zurück.",
    modifier_contain_note: "Hält die Haare im Rahmen der Strand (ihre Breite und Länge). Kürzen beendet ein Haar dort, wo es den Rahmen verlässt, und um einen zufälligen Anteil früher. Biegen lenkt es vor dem Rand ein, sodass es drin bleibt; „Biegen Tiefe“ ist, wie weit es vom Rand wegbleibt. Abstand hält an beiden Rändern einen Streifen frei, ab dem Ansatz oder, ohne den Haken, ab dort, wo die Haare eingelaufen sind. Er sieht die Haare so, wie die Modifier über ihm sie hinterlassen: ans Ende des Stacks setzen.",
    mask_heading: "Maske",
    mask_active: "aktiv",
    mask_off: "alle Haare",
    mask_tip: "Auf welche Haare dieser Modifier wirkt, über die Breite der Strand",
    mask_note: "Nur Haare, deren Wurzel zwischen Mask left und Mask right liegt (0 = linker Rand der Strand, 1 = rechter Rand), und so stark, wie die Kurve vom linken zum rechten Ende dieses Fensters angibt.",
    mask_curve_linear: "Linear",
    mask_curve_linear_tip: "Entfernt die Punkte dazwischen: eine gerade Linie von links nach rechts",
    mask_curve_reset: "Zurücksetzen",
    mask_curve_reset_tip: "Zurück zur Kurve eines neuen Modifiers, ohne Punkte",
    no_modifiers: "Noch keine Modifier.",
    add_modifier: "Neuer Modifier",
    choose: "Auswählen…",
    color_empty: "Eine Card (alle ihre Strands) oder eine oder mehrere Strands auswählen, um die Farbe zu bearbeiten.",
    heading_color: "COLOR",
    field_color_mode: "Farbe über",
    color_mode_colors: "Farben",
    color_mode_melanin: "Melanin",
    color_mode_colors_tip: "Eine Root-Farbe und eine Tip-Farbe, direkt gewählt",
    color_mode_melanin_tip: "Die Farbe ergibt sich aus dem Pigment des Haars: Melanin, Rotanteil und eine Färbung",
    field_dye: "Färbung",
    field_root_tint: "Root-Tönung",
    field_tip_tint: "Tip-Tönung",
    dye_tip: "Färbung über das ganze Haar, mit der Pigmentfarbe multipliziert · Weiß = keine",
    root_tint_tip: "Tönung über der Pigmentfarbe am Root · Weiß = keine",
    tip_tint_tip: "Tönung über der Pigmentfarbe am Tip · Weiß = keine",
    field_root_color: "Root-Farbe",
    field_tip_color: "Tip-Farbe",
    gradient_root: "Root · UV-Länge 0",
    gradient_tip: "Tip · 1",
    heading_variation: "VARIATION PRO SPLINE",
    heading_specular: "SPECULAR",
    color_note: "Jede Spline hat ihre eigene UV-Länge (0 am Root, 1 am Tip). Der Verlauf wird pro Pixel auf dieser UV ausgewertet – nicht pro Segment – und hat deshalb keine Stufen, egal wie viele Segmente es sind.",
    button_update_preset: "Preset aktualisieren",
    update_preset_none_tip: "Erst ein Farb-Preset anklicken: Es wird das aktuelle Preset dieser Strand, und dieser Knopf schreibt dann die hier gezeigten Farben in das Preset zurück.",
    note_no_current_preset: "Kein aktuelles Farb-Preset – erst eines anklicken.",
    update_strand_preset_none_tip: "Erst ein Strand-Preset anklicken: Es wird das aktuelle Preset dieser Strand, und dieser Knopf schreibt dann Form und Modifier der Strand in das Preset zurück.",
    note_no_current_strand_preset: "Kein aktuelles Strand-Preset – erst eines anklicken.",
    color_old: "Alt",
    color_current: "Aktuell",
    color_hex: "Hex",
    color_hex_tip: "Farbe als #rrggbb: mit Ctrl+C kopieren oder einen Wert tippen oder einfügen (#rrggbb, rrggbb oder die Kurzform #rgb) und Enter drücken",
    color_button_tip: "Klicken, um eine Farbe zu wählen",
    heading_bake: "BAKE",
    field_resolution: "Auflösung",
    resolution_tip: "Lange Seite der Textur",
    field_supersampling: "Supersampling",
    heading_channels: "KANÄLE",
    heading_export: "EXPORT",
    field_packing: "Packing",
    packing_separate: "Einzelne Dateien",
    packing_unreal: "Gepackt: Depth / ID / Root-Tip / AO in RGBA",
    field_format: "Format",
    field_folder: "Ordner",
    field_file_name: "Dateiname",
    bake_example: "Beispiel",
    button_export: "Dateien exportieren",
    doc_texture_at_bake: "Textur bei Bake-Auflösung",
    note_new_project: "Neues leeres Projekt.",
    note_nothing_to_undo: "Nichts rückgängig zu machen",
    note_nothing_to_redo: "Nichts zu wiederholen",
    note_card_added: "Neue Card in der Mitte des UV-Space – ziehen oder „Auf Mesh-UV-Insel legen“ nutzen.",
    note_select_card_first: "Erst eine Card auswählen.",
    note_spline_added: "CustomSpline angelegt – Punkte und Griffe ziehen, Doppelklick auf die Kurve fügt Punkte ein, dann mit „+ Strand“ Strands hinzufügen.",
    note_nothing_selected: "Nichts ausgewählt.",
    note_clipboard_empty: "Zwischenablage ist leer – erst Card, Spline, Strand oder Modifier kopieren (Ctrl+C).",
    note_settings_none: "Noch keine Einstellungen kopiert – erst einen Eintrag auswählen und Ctrl+Shift+C drücken.",
    note_settings_unknown_modifier: "Dieser Modifier-Typ ist dieser Version unbekannt; er hat keine Einstellungen zum Kopieren.",
    note_settings_material_hint: "Die kopierten Einstellungen stammen von einer Material-ID – eingefügt werden sie am Zahnrad einer Material-ID („Einstellungen einfügen“).",
    note_no_islands: "Erst ein Mesh auswählen und „Mesh-UVs“ einschalten.",
    note_fitted: "Card auf die nächste UV-Insel gelegt.",
    note_preset_needs_selection: "Erst Strands oder eine Card auswählen – oder das Preset darauf ziehen.",
    note_drop_preset_on_card: "Das Preset auf eine Card oder Strand ziehen.",
    note_nothing_hidden: "Nichts ist ausgeblendet.",
    hint_common: "1 / 2 / 3: Cards / Strands / Splines · Mitteltaste: verschieben · Mausrad: zoomen · F: einpassen · H / Alt+H: aus-/alles einblenden",
    hint_spline_mode: "CustomSplines · Punkt anklicken: auswählen · ziehen: verschieben · Griff ziehen: Tangente (Shift: nur drehen · Alt: brechen) · E / R: Tangenten der ausgewählten Punkte drehen / skalieren · Doppelklick auf die Kurve: Punkt einfügen · Ctrl+Klick: anhängen · Entf: löschen",
    tool_select: "Select",
    tool_move: "Location",
    tool_rotate: "Rotation",
    tool_scale: "Scale",
    tool_edit: "Edit",
    mode_cards: "Cards",
    mode_strands: "Strands",
    mode_splines: "Splines",
    mode_cards_tip: "Cards auswählen und bearbeiten (1)",
    mode_strands_tip: "Strands auswählen und bearbeiten (2)",
    mode_splines_tip: "CustomSplines auswählen und bearbeiten (3)",
    selecting: "Auswahl:",

    bake_preparing: "Vorbereiten …",
    bake_finishing: "Abschließen …",
    bake_no_channel: "Kein Kanal ist eingeschaltet.",
    bake_no_folder: "Erst einen Ausgabeordner eintragen.",
    bake_relative_folder: "Der Ordner ist relativ: erst das Projekt speichern oder einen vollständigen Pfad eintragen.",
    bake_cancelled: "Der Bake wurde abgebrochen.",
    bake_cancelling: "Wird abgebrochen …",
    button_cancel: "Abbrechen",
    export_running: "Exportiert …",
    bake_tip: "Rendert jeden eingeschalteten Kanal in der Bake-Auflösung und behält die Maps im Speicher",
    export_tip: "Schreibt die gebackenen Maps mit Format, Packing, Namen und Ordner von oben",
    bake_export_hint: "Ctrl+Shift+E: backen und exportieren in einem Schritt.",
    bake_export_busy: "Es läuft schon ein Bake oder Export.",
    heading_result: "ERGEBNIS",
    bake_outdated: "Das Projekt hat sich seit diesem Bake geändert. Export schreibt die Maps, wie sie gebacken wurden.",
    bake_thumb_tip: "Eine Map anklicken zeigt sie in den Viewports.",
    heading_written: "GESCHRIEBENE DATEIEN",
    button_copy: "Kopieren",
    status_mcp_tip: "MCP-Server neben diesem Fenster (Start mit --mcp-port <n>). Näheres im Menü Werkzeuge.",
    mcp_title: "MCP-Server und Headless",
    mcp_intro: "Das Fenster ist nur eine Oberfläche. Derselbe Kern läuft ohne Fenster und lässt sich von einem Agenten oder Skript steuern.",
    mcp_window_heading: "Neben diesem Fenster (live)",
    mcp_not_running: "Läuft nicht. Das Programm mit einem Port starten; Änderungen eines Agenten erscheinen dann sofort hier:",
    mcp_stdio_heading: "Ohne Fenster (stdio)",
    mcp_stdio_note: "Der Client startet das Programm selbst und spricht über dessen Standard-Datenströme.",
    mcp_headless_heading: "Kommandozeile",
    mcp_console_note: "Der Release-Build hat keine Konsole: seine Ausgabe kommt an, wenn sie umgeleitet wird (wie es ein MCP-Client oder Skript tut), nicht in einem einfachen Konsolenfenster.",

    hair_bar_title: "Haar",
    hair_bar_tip: "Haar-Shader aller Meshes in PBR-Hair. Klick klappt die Regler weg oder holt sie zurück",
    hair_unlit: "Unlit",
    hair_unlit_tip: "Haare schwarz und ohne Licht: zeigt die Silhouette, die das Alpha der Textur ergibt",
    hair_reset: "Zurücksetzen",
    hair_reset_tip: "Alle fünf Regler auf die Vorgabe. Doppelklick auf eine Beschriftung: nur dieser Regler",
    hair_no_mesh: "Kein Mesh in PBR-Hair",
    hair_scatter: "Scatter",
    hair_scatter_tip: "Zwischen den Haaren gestreutes Licht: der weiche, diffus wirkende Anteil. 0 lässt nur Glanzlichter und Gegenlicht",
    hair_specular: "Specular",
    hair_specular_tip: "Stärke des weißen Glanzlichts. Die Specular-Map der Textur skaliert es je Haar",
    hair_roughness: "Roughness",
    hair_roughness_tip: "Breite der Glanzlichter entlang des Haars: klein = schmal und glänzend",
    hair_tangent: "Tangent",
    hair_tangent_tip: "Verschiebt die Glanzlichter entlang des Haars: negativ zur Wurzel, positiv zur Spitze",
    hair_backlit: "Backlit",
    hair_backlit_tip: "Licht, das durch das Haar geht: das Leuchten von Haar im Gegenlicht",
    hair_aa: "Anti-Aliasing",
    hair_aa_tip: "Verfeinert das Bild des 3D-Viewports, sobald sich nichts mehr bewegt: Weitere Bilder mit um Bruchteile eines Pixels versetzter Kamera werden gemittelt. Dünnes Haar wird eine saubere Linie statt einzelner Punkte. Solange sich etwas bewegt, zeigt der Viewport das einfache Bild",
    hair_aa_off: "Aus",
    hair_aa_off_tip: "Das einfache Bild: Dünnes und halb durchsichtiges Haar bleibt körnig",
    hair_aa_standard: "Standard",
    hair_aa_standard_tip: "16 Bilder (64 Abtastungen je Pixel): glatt eine Drittelsekunde nach der letzten Änderung",
    hair_aa_high: "Hoch",
    hair_aa_high_tip: "64 Bilder (256 Abtastungen je Pixel): Auch das letzte Rauschen in weichen Übergängen verschwindet, nach gut einer halben Sekunde",
    file_select_sample: "Beispiel wählen…",
    samples_title: "Beispiel wählen",
    samples_loading: "Beispiele werden gelesen …",
    samples_missing: "Der Ordner „samples“ wurde nicht gefunden. Er gehört neben das Programm (fasthairstrand.exe) und enthält die Beispielprojekte (*.fhs.json) mit ihren Bildern.",
    samples_hint: "Ein Klick auf ein Beispiel öffnet es.",
    button_close: "Schließen",
    file_open_recent: "Zuletzt geöffnet",
    file_recent_empty: "Noch keine Projekte",
    file_recent_clear: "Liste leeren",
    delete_id_title: "Material-ID löschen",
    button_delete: "Löschen",
    slots_fold_tip: "Material-Fenster ein- oder ausklappen",
};

impl Texts {
    /// The folder of the samples is there but holds no sample project (`FILE-5`).
    pub fn samples_empty(&self, folder: &str) -> String {
        match self.lang {
            Language::En => format!("No sample projects (*.fhs.json) in {folder}."),
            Language::De => format!("Keine Beispielprojekte (*.fhs.json) in {folder}."),
        }
    }

    /// The question before a material ID is deleted together with its cards.
    pub fn delete_id_text(&self, name: &str, cards: usize) -> String {
        match (self.lang, cards) {
            (Language::En, 1) => format!(
                "Material ID “{name}” contains 1 card. Delete it together with its card? Ctrl+Z brings both back."
            ),
            (Language::En, _) => format!(
                "Material ID “{name}” contains {cards} cards. Delete it together with its cards? Ctrl+Z brings them back."
            ),
            (Language::De, 1) => format!(
                "Die Material-ID „{name}“ enthält 1 Card. Mit ihrer Card löschen? Ctrl+Z holt beide zurück."
            ),
            (Language::De, _) => format!(
                "Die Material-ID „{name}“ enthält {cards} Cards. Mit ihren Cards löschen? Ctrl+Z holt sie zurück."
            ),
        }
    }

    /// A project of File → Open Recent that could not be opened and left the list for it
    /// (`FILE-4`); the reason was reported before.
    pub fn recent_removed(&self, name: &str) -> String {
        match self.lang {
            Language::En => format!("{name} was removed from the recent projects."),
            Language::De => format!("{name} wurde aus „Zuletzt geöffnet“ entfernt."),
        }
    }

    /// A project of File → Open Recent whose file is gone (`FILE-4`).
    pub fn recent_missing(&self, path: &str) -> String {
        match self.lang {
            Language::En => {
                format!("{path} no longer exists. It was removed from the recent projects.")
            }
            Language::De => {
                format!(
                    "{path} gibt es nicht mehr. Der Eintrag wurde aus „Zuletzt geöffnet“ entfernt."
                )
            }
        }
    }

    pub fn loading_file(&self, name: &str) -> String {
        match self.lang {
            Language::En => format!("Loading {name}…"),
            Language::De => format!("{name} wird geladen…"),
        }
    }

    pub fn unsupported_drop(&self, name: &str) -> String {
        match self.lang {
            Language::En => {
                format!("{name}: file type not supported (FBX, glTF, GLB or a project .json)")
            }
            Language::De => {
                format!(
                    "{name}: Dateityp nicht unterstützt (FBX, glTF, GLB oder ein Projekt .json)"
                )
            }
        }
    }

    /// The import failed; the scene that was loaded before stays.
    pub fn import_failed(&self, name: &str, error: &str) -> String {
        match self.lang {
            Language::En => format!("{name} could not be loaded: {error}"),
            Language::De => format!("{name} konnte nicht geladen werden: {error}"),
        }
    }

    pub fn scene_loaded(&self, name: &str, meshes: usize, tris: &str) -> String {
        match self.lang {
            Language::En => format!("{name}: {meshes} meshes, {tris} triangles"),
            Language::De => format!("{name}: {meshes} Meshes, {tris} Dreiecke"),
        }
    }

    /// Label in the lower left corner of the UV work area: `material` is the name of the
    /// material ID it shows.
    pub fn uv_label(
        &self,
        material: &str,
        ratio: f64,
        orientation: &str,
        channel: &str,
        mode: Mode,
    ) -> String {
        let (name, key) = match mode {
            Mode::Card => (self.mode_cards, 1),
            Mode::Strand => (self.mode_strands, 2),
            Mode::Spline => (self.mode_splines, 3),
        };
        format!(
            "{} · {material} · {ratio}:1 {orientation} · {channel} · {} {name} ({key})",
            self.uv_label_name, self.selecting
        )
    }

    // ------------------------------------------------------------------ material IDs

    /// Right side of the bar of a material ID: its layout and how many cards it has.
    pub fn material_layout_short(
        &self,
        ratio: f64,
        orient: fhs_core::Orient,
        cards: usize,
    ) -> String {
        let letter = match orient {
            fhs_core::Orient::Horizontal => "H",
            fhs_core::Orient::Vertical => "V",
        };
        format!("{ratio}:1 {letter} · {cards}")
    }

    pub fn material_layout_heading(&self, name: &str) -> String {
        match self.lang {
            Language::En => format!("LAYOUT OF {name}"),
            Language::De => format!("LAYOUT VON {name}"),
        }
    }

    /// Entry of the gear menu; says what goes along.
    pub fn material_delete(&self, cards: usize) -> String {
        match (self.lang, cards) {
            (Language::En, 0) => "Delete".to_owned(),
            (Language::En, 1) => "Delete (with its card)".to_owned(),
            (Language::En, _) => format!("Delete (with its {cards} cards)"),
            (Language::De, 0) => "Löschen".to_owned(),
            (Language::De, 1) => "Löschen (mit ihrer Card)".to_owned(),
            (Language::De, _) => format!("Löschen (mit ihren {cards} Cards)"),
        }
    }

    pub fn note_material_added(&self, name: &str) -> String {
        match self.lang {
            Language::En => format!(
                "Material ID “{name}” added. “+ Card” fills it; drag its bar onto a slot in the 3D viewport."
            ),
            Language::De => format!(
                "Material-ID „{name}“ angelegt. „+ Card“ füllt sie; ihr Balken lässt sich im 3D-Viewport auf einen Slot ziehen."
            ),
        }
    }

    pub fn note_material_deleted(&self, name: &str, cards: usize) -> String {
        match (self.lang, cards) {
            (Language::En, 0) => format!("Material ID “{name}” deleted (Ctrl+Z brings it back)."),
            (Language::En, _) => format!(
                "Material ID “{name}” deleted with {cards} card(s) (Ctrl+Z brings them back)."
            ),
            (Language::De, 0) => format!("Material-ID „{name}“ gelöscht (Ctrl+Z holt sie zurück)."),
            (Language::De, _) => format!(
                "Material-ID „{name}“ mit {cards} Card(s) gelöscht (Ctrl+Z holt sie zurück)."
            ),
        }
    }

    pub fn note_slot_assigned(&self, slot: &str, material: &str) -> String {
        match self.lang {
            Language::En => format!("Slot “{slot}” shows the material ID “{material}”."),
            Language::De => format!("Slot „{slot}“ zeigt die Material-ID „{material}“."),
        }
    }

    pub fn note_slot_released(&self, slot: &str) -> String {
        match self.lang {
            Language::En => {
                format!("Slot “{slot}” is automatic again: the material IDs go round in turn.")
            }
            Language::De => {
                format!(
                    "Slot „{slot}“ ist wieder automatisch: Die Material-IDs gehen der Reihe nach."
                )
            }
        }
    }

    /// Chip of a slot nothing is assigned to: the material ID the automatic rule gives it,
    /// marked as automatic.
    pub fn slot_automatic(&self, material: &str) -> String {
        format!("{material} · auto")
    }

    /// Last card of the material window when there are more slots than it shows.
    pub fn slots_more(&self, count: usize) -> String {
        match self.lang {
            Language::En => format!("+{count} more slots"),
            Language::De => format!("+{count} weitere Slots"),
        }
    }

    /// Bake button of a project with several material IDs.
    pub fn bake_maps_of(&self, maps: usize, materials: usize) -> String {
        match self.lang {
            Language::En => format!("Bake {maps} maps × {materials} IDs"),
            Language::De => format!("{maps} Maps × {materials} IDs backen"),
        }
    }

    /// Heading of the result pictures of one material ID.
    pub fn bake_set_result(&self, material: &str, maps: usize, width: u32, height: u32) -> String {
        match self.lang {
            Language::En => format!("{material} · {maps} maps · {width} × {height} px"),
            Language::De => format!("{material} · {maps} Maps · {width} × {height} px"),
        }
    }

    pub fn bake_finished_sets(&self, sets: usize, maps: usize, seconds: f64) -> String {
        match self.lang {
            Language::En => {
                format!("Bake finished: {maps} maps for {sets} material IDs in {seconds:.1} s")
            }
            Language::De => {
                format!("Bake fertig: {maps} Maps für {sets} Material-IDs in {seconds:.1} s")
            }
        }
    }

    /// Label in the lower left corner of the 3D viewport.
    pub fn label_3d(&self, channel: &str) -> String {
        format!("3D · {channel} · {}", self.label_3d_controls)
    }

    // ------------------------------------------------------------------ UV editor

    /// German for a label of the core's parameter tables (`fhs_core::ranges`,
    /// `ModifierType`). The core carries the English labels of the mockup; terms that the
    /// German UI keeps in English (Seed, Splines, Clump …) simply fall through.
    pub fn label(&self, english: &'static str) -> &'static str {
        // The arrow in this label of the core is not in egui's fonts.
        if english == "Root→Tip bias" {
            return "Root-Tip bias";
        }
        if self.lang == Language::En {
            return english;
        }
        match english {
            "Location U" => "Position U",
            "Location V" => "Position V",
            "Rotation °" => "Rotation °",
            "Width" => "Breite",
            "Length" => "Länge",
            "Tip spread" => "Tip spread",
            "Root zone ends %" => "Root-Zone bis %",
            "Tip zone starts %" => "Tip-Zone ab %",
            "Root curve" => "Root-Kurve",
            "Tip curve" => "Tip-Kurve",
            "Random" => "Zufall",
            "Offset" => "Versatz",
            "Start on spline" => "Start auf Spline",
            "Length on spline" => "Länge auf Spline",
            "Gradient position" => "Verlauf Position",
            "Gradient length" => "Verlauf Länge",
            "Brightness" => "Helligkeit",
            "Hue shift" => "Farbton",
            "Redness" => "Rotanteil",
            "Melanin variation" => "Melanin Streuung",
            "Saturation" => "Sättigung",
            "Length random" => "Länge Zufall",
            "Curve random" => "Kurve Zufall",
            "Clump sway" => "Clump Schwung",
            "Sway frequency" => "Schwung Frequenz",
            "Clump color" => "Clump Farbe",
            "Periods per" => "Perioden je",
            "Max length" => "Länge höchstens",
            "Tighten" => "Einrollen",
            "Frame" => "Rahmen",
            "Bow" => "Bogen",
            "Tangent angle °" => "Tangente Winkel °",
            "Tangent in" => "Tangente ein",
            "Tangent out" => "Tangente aus",
            "Strength" => "Stärke",
            "Randomness" => "Zufall",
            "Frequency" => "Frequenz",
            "Phase random" => "Phase Zufall",
            "Center random" => "Zentren Zufall",
            "Curve left" => "Kurve links",
            "Curve right" => "Kurve rechts",
            "Mask curve" => "Mask-Kurve",
            "Curve root" => "Kurve Root",
            "Curve tip" => "Kurve Tip",
            "Strength curve" => "Stärke-Kurve",
            "Left" => "Links",
            "Right" => "Rechts",
            "Shared noise" => "Gemeinsam",
            "Freq random" => "Frequenz Zufall",
            "Mode" => "Modus",
            "Cut random" => "Kürzen Zufall",
            "Bend softness" => "Biegen weich",
            "Margin" => "Abstand",
            "Bend depth" => "Biegen Tiefe",
            "Margin at root" => "Abstand am Ansatz",
            "Amp random" => "Amplitude Zufall",
            "Range" => "Bereich",
            "Amount" => "Menge",
            "Angle °" => "Winkel °",
            other => other,
        }
    }

    /// Tooltip for a parameter, by its English label. Only labels that mean the same
    /// wherever they appear have one.
    pub fn hint(&self, english: &str) -> Option<&'static str> {
        let (en, de) = match english {
            "Tip spread" => (
                "1 = parallel, below 1 converging, above 1 fanning out",
                "1 = parallel, unter 1 zusammenlaufend, über 1 auffächernd",
            ),
            "Root zone ends %" => (
                "Roots start randomly between 0 % and this position of the strand length",
                "Roots beginnen zufällig zwischen 0 % und dieser Stelle der Strand-Länge",
            ),
            "Tip zone starts %" => (
                "Tips end randomly between this position and 100 % of the strand length",
                "Tips enden zufällig zwischen dieser Stelle und 100 % der Strand-Länge",
            ),
            "Root curve" => (
                "1 = linear · above 1 most roots start early · below 1 most roots start late",
                "1 = linear · über 1 beginnen die meisten Roots früh · unter 1 spät",
            ),
            "Tip curve" => (
                "1 = linear · above 1 most splines reach the full length · below 1 most end early",
                "1 = linear · über 1 erreichen die meisten Splines die volle Länge · unter 1 enden die meisten früh",
            ),
            "Offset" => (
                "0.5 = centred on the spline (in card widths)",
                "0.5 = mittig auf der Spline (in Card-Breiten)",
            ),
            "Start on spline" => (
                "Where the strand starts along the spline (0 = first point)",
                "Wo die Strand auf der Spline beginnt (0 = erster Punkt)",
            ),
            "Length on spline" => ("1 = the whole spline", "1 = die ganze Spline"),
            "Gradient position" => (
                "Where along the spline the blend is centred",
                "Wo entlang der Spline der Verlauf seine Mitte hat",
            ),
            "Melanin" => (
                "Amount of pigment in the hair: 0 = white, 0.25 = blonde, 0.5 = brown, 1 = black",
                "Menge des Pigments im Haar: 0 = weiß, 0,25 = blond, 0,5 = braun, 1 = schwarz",
            ),
            "Redness" => (
                "Share of the red pigment: 0 = brown tones, 1 = copper and red · turns the hue, the brightness stays with Melanin",
                "Anteil des roten Pigments: 0 = Brauntöne, 1 = Kupfer und Rot · dreht den Farbton, die Helligkeit bleibt bei Melanin",
            ),
            "Melanin variation" => (
                "Spreads the melanin from hair to hair: a hair with less pigment is lighter and its hue shifts with it",
                "Streut das Melanin von Haar zu Haar: Ein Haar mit weniger Pigment ist heller, und sein Farbton verschiebt sich mit",
            ),
            "Saturation" => (
                "How much of the color of the pigment is left: 1 = as the pigment gives it (warm) · around 0.5 = a neutral brown · 0 = grey of the same brightness",
                "Wie viel von der Farbe des Pigments bleibt: 1 = wie das Pigment sie ergibt (warm) · um 0,5 = neutrales Braun · 0 = Grau gleicher Helligkeit",
            ),
            "Length random" => (
                "The hairs of a clump end earlier together, by a random share per clump: the clumps of a strand get different lengths",
                "Die Haare eines Clumps enden gemeinsam früher, um einen zufälligen Anteil je Clump: Die Clumps einer Strand werden verschieden lang",
            ),
            "Curve random" => (
                "Moves the strength curve along the length, by a random amount per clump: each clump gathers at its own height",
                "Verschiebt die Stärke-Kurve entlang der Länge, je Clump um einen zufälligen Betrag: Jeder Clump bündelt auf eigener Höhe",
            ),
            "Clump sway" => (
                "The centre of each clump sways on its own way, more towards the tip (in card widths): with a strength curve that rises to 1 the clumps become tails that swing apart",
                "Das Zentrum jedes Clumps schwingt auf eigenem Weg, zur Spitze hin mehr (in Card-Breiten): Mit einer Stärke-Kurve, die bis 1 steigt, werden die Clumps zu Strähnen, die auseinanderschwingen",
            ),
            "Sway frequency" => (
                "How often a clump changes its direction along the hair",
                "Wie oft ein Clump entlang des Haars die Richtung wechselt",
            ),
            "Clump color" => (
                "The hairs of a clump share their brightness and hue random: whole clumps are lighter or darker (streaks) · how far apart is set by Brightness and Melanin variation in the Color tab",
                "Die Haare eines Clumps teilen ihren Zufall für Helligkeit und Farbton: Ganze Clumps sind heller oder dunkler (Strähnchen) · wie weit auseinander, bestimmen Helligkeit und Melanin Streuung im Reiter Color",
            ),
            "Periods per" => (
                "What Frequency counts its periods along · Hair: each hair from its own root to its own tip · Strand: the length of the strand · Card: the length of the card · with Strand or Card, hairs that start and end at different heights stay in step",
                "Worüber die Frequenz ihre Perioden zählt · Haar: jedes Haar von seiner eigenen Wurzel bis zu seiner Spitze · Strand: die Länge der Strand · Card: die Länge der Card · mit Strand oder Card bleiben Haare im Takt, die verschieden hoch beginnen und enden",
            ),
            "Max length" => (
                "No hair is longer than this share of the strand length, most are shorter (Randomness) · 1 = no limit · with a Root zone up to 100 % that gives short hairs scattered over the strand",
                "Kein Haar ist länger als dieser Anteil der Strand-Länge, die meisten sind kürzer (Zufall) · 1 = keine Grenze · mit einer Root-Zone bis 100 % ergibt das kurze Haare, über die Strand verstreut",
            ),
            "Tighten" => (
                "Turns the arc into a spiral: above 0 it turns more and more towards End, the lock rolls in · below 0 it is tightest at Start · 0 = a circular arc",
                "Macht aus dem Bogen eine Spirale: über 0 dreht er zum Ende hin immer enger, die Strähne rollt sich ein · unter 0 ist er am Start am engsten · 0 = Kreisbogen",
            ),
            "Frame" => (
                "The box the hairs are kept in · Strand: the width and length of the strand · Card: the card, also for a strand on a custom spline (Margin is then a share of half the card width)",
                "Der Rahmen, in dem die Haare gehalten werden · Strand: Breite und Länge der Strand · Card: die Card, auch für eine Strand auf einer CustomSpline (Abstand ist dann ein Anteil der halben Card-Breite)",
            ),
            "Bow" => (
                "A long arc of its own for every hair, as a share of Amount",
                "Ein eigener langer Bogen je Haar, als Anteil der Menge",
            ),
            "Tangent angle °" => (
                "90° points along the card towards the tip",
                "90° zeigt entlang der Card zur Spitze",
            ),
            "Tangent in" => (
                "Handle length towards the root, in card lengths",
                "Grifflänge Richtung Root, in Card-Längen",
            ),
            "Tangent out" => (
                "Handle length towards the tip, in card lengths",
                "Grifflänge Richtung Tip, in Card-Längen",
            ),
            "Padding px" => (
                "Dilation around the strands for mip-mapping",
                "Ausdehnung um die Strands für Mip-Mapping",
            ),
            "Phase" => (
                "Moves the wave crests along the strand (1 = one whole wave)",
                "Verschiebt die Wellenberge entlang der Strand (1 = eine ganze Welle)",
            ),
            "Position" => (
                "Where along the strand the modifier acts: 0 = root, 1 = tip",
                "Wo entlang der Strand der Modifier wirkt: 0 = Root, 1 = Tip",
            ),
            "Range" => (
                "How far the effect reaches around Position. Position 0.5 with Range 2 = the whole strand",
                "Wie weit die Wirkung um Position reicht. Position 0.5 mit Range 2 = die ganze Strand",
            ),
            "Tip bias" => (
                "0 = everywhere · higher = only towards the tip",
                "0 = überall · höher = nur zur Spitze hin",
            ),
            "Angle °" => (
                "Total bend between Start and the tip · negative = other side",
                "Gesamte Biegung zwischen Start und Spitze · negativ = andere Seite",
            ),
            "Clumps" => (
                "Number of clumps. They lie evenly across the strand; one clump lies in the middle",
                "Anzahl der Clumps. Sie liegen gleichmäßig über die Breite der Strand; ein einzelner liegt in der Mitte",
            ),
            "Center random" => (
                "0 = clumps evenly spaced · 1 = at random places (as in projects saved before Translate X existed) · below 0 = the random places mirrored, to the other side",
                "0 = Clumps in gleichen Abständen · 1 = an gewürfelten Stellen (wie in Projekten, die vor Translate X gespeichert wurden) · unter 0 = die gewürfelten Stellen gespiegelt, zur anderen Seite",
            ),
            "Translate X" => (
                "Moves all clumps across the strand: -1 = left edge, 0 = middle, 1 = right edge",
                "Verschiebt alle Clumps quer zur Strand: -1 = linker Rand, 0 = Mitte, 1 = rechter Rand",
            ),
            "Mask left" => (
                "The modifier leaves hairs left of this place alone (0 = left edge of the strand, 1 = right edge)",
                "Haare links von dieser Stelle lässt der Modifier in Ruhe (0 = linker Rand der Strand, 1 = rechter Rand)",
            ),
            "Mask right" => (
                "The modifier leaves hairs right of this place alone (0 = left edge of the strand, 1 = right edge)",
                "Haare rechts von dieser Stelle lässt der Modifier in Ruhe (0 = linker Rand der Strand, 1 = rechter Rand)",
            ),
            "Curve left" => (
                "Mask curve at the left end of the mask: 1 = the modifier in full, 0 = not at all",
                "Mask-Kurve am linken Ende der Maske: 1 = der Modifier ganz, 0 = gar nicht",
            ),
            "Curve right" => (
                "Mask curve at the right end of the mask: 1 = the modifier in full, 0 = not at all",
                "Mask-Kurve am rechten Ende der Maske: 1 = der Modifier ganz, 0 = gar nicht",
            ),
            "Curve root" => (
                "Strength curve at the root: 0 = the hairs are where they start, 1 = at the centre of the clump",
                "Stärke-Kurve an der Wurzel: 0 = die Haare sind, wo sie beginnen, 1 = im Zentrum des Clumps",
            ),
            "Curve tip" => (
                "Strength curve at the tip: 1 = the hairs meet at the centre of the clump",
                "Stärke-Kurve an der Spitze: 1 = die Haare treffen sich im Zentrum des Clumps",
            ),
            "Root→Tip bias" => (
                "A power on the strength curve: 1 = as drawn · higher = the clump stays open for longer · a new clump starts with 2: even below the root, gathered further down",
                "Potenz auf der Stärke-Kurve: 1 = wie gezeichnet · höher = der Clump bleibt länger offen · ein neuer Clump beginnt mit 2: gleichmäßig unter dem Ansatz, weiter unten gebündelt",
            ),
            "Shared noise" => (
                "0 = every hair has its own noise · 1 = all hairs follow the same noise, the strand kinks as a whole",
                "0 = jedes Haar hat sein eigenes Rauschen · 1 = alle Haare folgen demselben Rauschen, die Strand knittert als Ganzes",
            ),
            "Amp random" => (
                "How much the amplitude differs from hair to hair",
                "Wie stark sich die Amplitude von Haar zu Haar unterscheidet",
            ),
            "Freq random" => (
                "How much the wave length differs from hair to hair",
                "Wie stark sich die Wellenlänge von Haar zu Haar unterscheidet",
            ),
            "End" => (
                "Where the bend ends; beyond it the hair runs on straight (1 = at the tip)",
                "Wo die Biegung endet; danach läuft das Haar gerade weiter (1 = an der Spitze)",
            ),
            "Mode" => (
                "Cut: a hair ends where it leaves the box of the strand · Bend: it turns so that it stays inside",
                "Kürzen: ein Haar endet, wo es den Rahmen der Strand verlässt · Biegen: es lenkt ein und bleibt drin",
            ),
            "Cut random" => (
                "Mode Cut: cut hairs end earlier by a random share, so that the ends do not line up on the border",
                "Modus Kürzen: gekürzte Haare enden um einen zufälligen Anteil früher, damit die Enden keine Linie am Rand bilden",
            ),
            "Bend softness" => (
                "Mode Bend: how far along the strand a hair gives way before and after the place where it would leave · 0 = a tight turn close to the border · 1 = a wide turn over a quarter of the strand length",
                "Modus Biegen: über welche Strecke ein Haar vor und nach der Stelle nachgibt, an der es hinausliefe · 0 = enger Bogen dicht am Rand · 1 = weiter Bogen über ein Viertel der Strand-Länge",
            ),
            "Bend depth" => (
                "Mode Bend: how far a hair stays off the border where it comes closest, as a share of how far it would have left · 0 = it touches the border · 1 = as far inside as it wanted out",
                "Modus Biegen: wie weit ein Haar an seiner nächsten Stelle vom Rand wegbleibt, als Anteil dessen, wie weit es hinausliefe · 0 = es berührt den Rand · 1 = so weit innen, wie es hinauswollte",
            ),
            "Margin" => (
                "A strip along both edges of the strand that no hair reaches, as a share of half its width; the strand is squeezed into what is left · 0 = up to the edge · both modes",
                "Ein Streifen an beiden Rändern der Strand, in den kein Haar reicht, als Anteil ihrer halben Breite; die Strand wird quer in den Rest gestaucht · 0 = bis an den Rand · gilt in beiden Modi",
            ),
            "Margin at root" => (
                "On: the margin holds from the root on, the strand is narrower along its whole length · Off: the roots stay where they are and the hairs run into the margin from there, over the stretch Bend softness sets (both modes)",
                "An: Der Abstand gilt ab dem Ansatz, die Strand ist auf ganzer Länge schmaler · Aus: Die Wurzeln bleiben, wo sie sind, und die Haare laufen von dort in den Abstand, über die Strecke, die „Biegen weich“ vorgibt (beide Modi)",
            ),
            _ => return None,
        };
        Some(match self.lang {
            Language::En => en,
            Language::De => de,
        })
    }

    /// German for a value of a parameter that is a choice (the mode of Contain). Apart from
    /// [`Texts::label`], because "Bend" is also the name of a modifier, which stays English.
    pub fn choice(&self, english: &'static str) -> &'static str {
        match (self.lang, english) {
            (Language::De, "Cut") => "Kürzen",
            (Language::De, "Bend") => "Biegen",
            (Language::De, "Hair") => "Haar",
            (_, other) => other,
        }
    }

    /// Tooltip of the editor of a modifier's curve, by the English label of the curve.
    pub fn curve_tip(&self, curve: &str) -> &'static str {
        match curve {
            "Strength curve" => self.strength_curve_tip,
            _ => self.mask_curve_tip,
        }
    }

    /// Note under the sliders of a modifier, if its type has one.
    pub fn modifier_note(&self, ty: ModifierType) -> Option<&'static str> {
        match ty {
            ModifierType::Bend => Some(self.modifier_bend_note),
            ModifierType::Clump => Some(self.modifier_clump_note),
            ModifierType::Contain => Some(self.modifier_contain_note),
            ModifierType::Slant => Some(self.modifier_slant_note),
            _ => None,
        }
    }

    /// Label and tooltip of a tool button.
    pub fn tool_name(&self, tool: Tool) -> (&'static str, String) {
        let label = match tool {
            Tool::Select => self.tool_select,
            Tool::Move => self.tool_move,
            Tool::Rotate => self.tool_rotate,
            Tool::Scale => self.tool_scale,
            Tool::Edit => self.tool_edit,
        };
        (label, format!("{label} ({})", tool.key()))
    }

    /// Label and tooltip of a mode button.
    pub fn mode_name(&self, mode: Mode) -> (&'static str, &'static str) {
        match mode {
            Mode::Card => (self.mode_cards, self.mode_cards_tip),
            Mode::Strand => (self.mode_strands, self.mode_strands_tip),
            Mode::Spline => (self.mode_splines, self.mode_splines_tip),
        }
    }

    /// Hint of the status bar: what the active tool does in the active mode.
    pub fn status_hint(&self, mode: Mode, tool: Tool) -> String {
        if mode == Mode::Spline {
            return self.hint_spline_mode.to_owned();
        }
        let what = match mode {
            Mode::Card => self.mode_cards,
            _ => self.mode_strands,
        };
        let cards = mode == Mode::Card;
        match (self.lang, tool) {
            (Language::En, Tool::Select) => format!(
                "Select {what} · click: select · Ctrl / Shift+click: add · drag on empty space: box select · drag: move · {}",
                self.hint_common
            ),
            (Language::De, Tool::Select) => format!(
                "{what} auswählen · Klick: auswählen · Ctrl / Shift+Klick: hinzufügen · auf leerer Fläche ziehen: Rahmen · ziehen: verschieben · {}",
                self.hint_common
            ),
            (Language::En, Tool::Move) => format!(
                "Location · drag the selected {what}{}",
                if cards {
                    " (snaps to UV border and mesh UVs)"
                } else {
                    " inside their card (Border: stay inside the card)"
                }
            ),
            (Language::De, Tool::Move) => format!(
                "Location · die ausgewählten {what} ziehen{}",
                if cards {
                    " (rastet am UV-Rand und an Mesh-UVs ein)"
                } else {
                    " (Border: bleiben in ihrer Card)"
                }
            ),
            (Language::En, Tool::Rotate) => format!(
                "Rotation · drag to rotate the selected {what} · 5° snapping (hold Ctrl to invert)"
            ),
            (Language::De, Tool::Rotate) => format!(
                "Rotation · ziehen dreht die ausgewählten {what} · 5°-Raster (Ctrl kehrt es um)"
            ),
            (Language::En, Tool::Scale) => format!(
                "Scale · drag away from / towards the centre of the selected {what}{}",
                if cards {
                    " · several cards scale together as a group around the centre of their bounding box"
                } else {
                    ""
                }
            ),
            (Language::De, Tool::Scale) => format!(
                "Scale · von der Mitte der ausgewählten {what} weg / zu ihr hin ziehen{}",
                if cards {
                    " · mehrere Cards skalieren als Gruppe um die Mitte ihres gemeinsamen Rahmens"
                } else {
                    ""
                }
            ),
            (Language::En, Tool::Edit) => if cards {
                "Edit · drag a card edge · several cards selected: drag an edge of their bounding box, the cards resize together as a group · Shift: both sides from the centre"
            } else {
                "Edit · drag an edge of a selected strand – every selected strand follows on its own · Shift: both sides from the centre"
            }
            .to_owned(),
            (Language::De, Tool::Edit) => if cards {
                "Edit · eine Card-Kante ziehen · mehrere Cards: eine Kante ihres gemeinsamen Rahmens ziehen, die Cards ändern sich als Gruppe · Shift: beide Seiten von der Mitte"
            } else {
                "Edit · eine Kante einer ausgewählten Strand ziehen – jede ausgewählte Strand folgt für sich · Shift: beide Seiten von der Mitte"
            }
            .to_owned(),
        }
    }

    fn kind_name(&self, kind: NodeKind, count: usize) -> &'static str {
        match (self.lang, kind, count == 1) {
            (Language::En, NodeKind::Card, true) => "card",
            (Language::En, NodeKind::Card, false) => "cards",
            (Language::En, NodeKind::Strand, true) => "strand",
            (Language::En, NodeKind::Strand, false) => "strands",
            (Language::En, NodeKind::Spline, true) => "custom spline",
            (Language::En, NodeKind::Spline, false) => "custom splines",
            (Language::En, NodeKind::Modifier, true) => "modifier",
            (Language::En, NodeKind::Modifier, false) => "modifiers",
            (Language::De, NodeKind::Card, true) => "Card",
            (Language::De, NodeKind::Card, false) => "Cards",
            (Language::De, NodeKind::Strand, true) => "Strand",
            (Language::De, NodeKind::Strand, false) => "Strands",
            (Language::De, NodeKind::Spline, true) => "CustomSpline",
            (Language::De, NodeKind::Spline, false) => "CustomSplines",
            (Language::De, NodeKind::Modifier, _) => "Modifier",
        }
    }

    pub fn note_copied(&self, count: usize, kind: NodeKind) -> String {
        let what = self.kind_name(kind, count);
        match self.lang {
            Language::En => format!("Copied {count} {what}."),
            Language::De => format!("{count} {what} kopiert."),
        }
    }

    pub fn note_cut(&self, count: usize, kind: NodeKind) -> String {
        let what = self.kind_name(kind, count);
        match self.lang {
            Language::En => format!("Cut {count} {what}."),
            Language::De => format!("{count} {what} ausgeschnitten."),
        }
    }

    pub fn note_pasted(&self, count: usize, kind: NodeKind) -> String {
        let what = self.kind_name(kind, count);
        match self.lang {
            Language::En => format!("Pasted {count} {what}."),
            Language::De => format!("{count} {what} eingefügt."),
        }
    }

    // ------------------------------------------------------------------ settings (OBJ-12)

    /// "material ID" in the running text of the language.
    fn material_word(&self) -> &'static str {
        match self.lang {
            Language::En => "material ID",
            Language::De => "Material-ID",
        }
    }

    /// The kind settings come from, one or several of it: "strand", "modifiers Wave / Curl".
    fn settings_kind_name(&self, kind: SettingsKind, count: usize) -> String {
        match kind {
            SettingsKind::Material => self.material_word().to_owned(),
            SettingsKind::Card => self.kind_name(NodeKind::Card, count).to_owned(),
            SettingsKind::Strand => self.kind_name(NodeKind::Strand, count).to_owned(),
            SettingsKind::Spline => self.kind_name(NodeKind::Spline, count).to_owned(),
            SettingsKind::Modifier(ty) => format!(
                "{} {}",
                self.kind_name(NodeKind::Modifier, count),
                self.label(ty.label())
            ),
        }
    }

    /// The same with an article, as it stands after "come from" / "stammen von": "a
    /// strand", "einem Modifier Wave / Curl".
    fn settings_source(&self, kind: SettingsKind) -> String {
        let name = self.settings_kind_name(kind, 1);
        match (self.lang, kind) {
            (Language::En, _) => format!("a {name}"),
            (Language::De, SettingsKind::Modifier(_)) => format!("einem {name}"),
            (Language::De, _) => format!("einer {name}"),
        }
    }

    /// Ctrl+Shift+C: whose settings were copied, what they cover and how they are pasted.
    pub fn note_settings_copied(&self, kind: SettingsKind, name: Option<&str>) -> String {
        let what = self.settings_kind_name(kind, 1);
        let entry = match (self.lang, name) {
            (Language::En, Some(name)) => format!("{what} “{name}”"),
            (Language::De, Some(name)) => format!("{what} „{name}“"),
            (_, None) => what,
        };
        let targets = self.settings_kind_name(kind, 2);
        match self.lang {
            Language::En => {
                let scope = match kind {
                    SettingsKind::Strand => " (shape and colour, not the placement)",
                    SettingsKind::Card => " (size, rotation, mirror; not the position)",
                    SettingsKind::Spline => " (its curve)",
                    SettingsKind::Material => " (ratio, orientation)",
                    SettingsKind::Modifier(_) => "",
                };
                let how = match kind {
                    SettingsKind::Material => {
                        "Paste them with the gear of another material ID.".to_owned()
                    }
                    _ => format!("Ctrl+Shift+V pastes them to the selected {targets}."),
                };
                format!("Settings of {entry} copied{scope}. {how}")
            }
            Language::De => {
                let scope = match kind {
                    SettingsKind::Strand => " (Form und Farbe, nicht die Platzierung)",
                    SettingsKind::Card => " (Größe, Rotation, Spiegelung; nicht die Position)",
                    SettingsKind::Spline => " (Kurvenverlauf)",
                    SettingsKind::Material => " (Ratio, Ausrichtung)",
                    SettingsKind::Modifier(_) => "",
                };
                let how = match kind {
                    SettingsKind::Material => {
                        "Einfügen am Zahnrad einer anderen Material-ID.".to_owned()
                    }
                    _ => format!("Ctrl+Shift+V überträgt sie auf die ausgewählten {targets}."),
                };
                format!("Einstellungen von {entry} kopiert{scope}. {how}")
            }
        }
    }

    /// Ctrl+Shift+V without a selection.
    pub fn note_settings_no_target(&self, source: SettingsKind) -> String {
        let from = self.settings_source(source);
        match self.lang {
            Language::En => {
                format!("The copied settings come from {from}; nothing is selected.")
            }
            Language::De => {
                format!("Die kopierten Einstellungen stammen von {from}; es ist nichts ausgewählt.")
            }
        }
    }

    /// Ctrl+Shift+V onto a selection without an entry of the right type: says what the
    /// settings come from and what is selected. `shared` is the type all selected modifiers
    /// have in common.
    pub fn note_settings_mismatch(
        &self,
        source: SettingsKind,
        kind: NodeKind,
        count: usize,
        shared: Option<ModifierType>,
    ) -> String {
        let from = self.settings_source(source);
        let mut what = self.kind_name(kind, count).to_owned();
        if let Some(ty) = shared {
            what = format!("{what} {}", self.label(ty.label()));
        }
        match (self.lang, count == 1) {
            (Language::En, true) => format!(
                "The copied settings come from {from}; selected is a {what}. Nothing was changed."
            ),
            (Language::En, false) => format!(
                "The copied settings come from {from}; selected are {count} {what}. Nothing was changed."
            ),
            (Language::De, true) => {
                let article = if kind == NodeKind::Modifier { "ein" } else { "eine" };
                format!(
                    "Die kopierten Einstellungen stammen von {from}; ausgewählt ist {article} {what}. Nichts geändert."
                )
            }
            (Language::De, false) => format!(
                "Die kopierten Einstellungen stammen von {from}; ausgewählt sind {count} {what}. Nichts geändert."
            ),
        }
    }

    /// Ctrl+Shift+V: every selected entry took the settings.
    pub fn note_settings_pasted(&self, source: SettingsKind, count: usize) -> String {
        let what = self.settings_kind_name(source, count);
        match self.lang {
            Language::En => format!("Settings pasted to {count} {what}."),
            Language::De => format!("Einstellungen auf {count} {what} übertragen."),
        }
    }

    /// Ctrl+Shift+V onto a mixed selection: how many entries took the settings and how many
    /// did not.
    pub fn note_settings_partial(
        &self,
        source: SettingsKind,
        applied: usize,
        skipped: usize,
    ) -> String {
        let what = self.settings_kind_name(source, applied);
        match (self.lang, skipped == 1) {
            (Language::En, true) => format!(
                "Settings pasted to {applied} {what}; 1 other selected entry is of another type and stayed unchanged."
            ),
            (Language::En, false) => format!(
                "Settings pasted to {applied} {what}; {skipped} other selected entries are of another type and stayed unchanged."
            ),
            (Language::De, true) => format!(
                "Einstellungen auf {applied} {what} übertragen; 1 weiterer ausgewählter Eintrag hat einen anderen Typ und bleibt unverändert."
            ),
            (Language::De, false) => format!(
                "Einstellungen auf {applied} {what} übertragen; {skipped} weitere ausgewählte Einträge haben einen anderen Typ und bleiben unverändert."
            ),
        }
    }

    /// "Paste Settings" of the gear menu.
    pub fn note_settings_pasted_material(&self, name: &str) -> String {
        match self.lang {
            Language::En => format!("Settings pasted to material ID “{name}”."),
            Language::De => format!("Einstellungen auf Material-ID „{name}“ übertragen."),
        }
    }

    /// A sample was opened as an untitled project (`FILE-5`).
    pub fn note_sample_loaded(&self, name: &str) -> String {
        match self.lang {
            Language::En => {
                format!("Sample “{name}” opened as an untitled project: Ctrl+S asks for a name.")
            }
            Language::De => format!(
                "Beispiel „{name}“ als unbenanntes Projekt geöffnet: Ctrl+S fragt nach einem Namen."
            ),
        }
    }

    pub fn note_loaded(&self, name: &str) -> String {
        match self.lang {
            Language::En => format!("Loaded {name}"),
            Language::De => format!("{name} geladen"),
        }
    }

    /// Question of the popup before unsaved changes would be lost (`FILE-3`).
    pub fn unsaved_text(&self, name: &str) -> String {
        match self.lang {
            Language::En => format!("“{name}” has unsaved changes. Save them first?"),
            Language::De => format!("„{name}“ hat ungespeicherte Änderungen. Vorher speichern?"),
        }
    }

    /// The environment a project names is not in the hdri folder.
    pub fn hdri_missing(&self, name: &str) -> String {
        match self.lang {
            Language::En => format!(
                "Environment “{name}” of the project was not found in the hdri folder; the built-in studio is used."
            ),
            Language::De => format!(
                "Umgebung „{name}“ des Projekts liegt nicht im Ordner hdri; es gilt das eingebaute Studio."
            ),
        }
    }

    /// The file was written by an older version and was brought up to date while loading.
    pub fn note_loaded_migrated(&self, name: &str) -> String {
        match self.lang {
            Language::En => format!("Loaded {name} (older format, updated)"),
            Language::De => format!("{name} geladen (älteres Format, aktualisiert)"),
        }
    }

    pub fn note_load_failed(&self, name: &str, error: &str) -> String {
        match self.lang {
            Language::En => format!("{name} could not be opened: {error}"),
            Language::De => format!("{name} konnte nicht geöffnet werden: {error}"),
        }
    }

    pub fn note_saved(&self, name: &str) -> String {
        match self.lang {
            Language::En => format!("Saved {name}"),
            Language::De => format!("{name} gespeichert"),
        }
    }

    pub fn note_save_failed(&self, error: &str) -> String {
        match self.lang {
            Language::En => format!("The project could not be saved: {error}"),
            Language::De => format!("Das Projekt konnte nicht gespeichert werden: {error}"),
        }
    }

    pub fn presets_load_failed(&self, error: &str) -> String {
        match self.lang {
            Language::En => {
                format!("The presets could not be read, using the built-in ones: {error}")
            }
            Language::De => {
                format!(
                    "Die Presets konnten nicht gelesen werden, es gelten die eingebauten: {error}"
                )
            }
        }
    }

    pub fn note_strands_moved(&self, count: usize, onto_spline: bool) -> String {
        let what = self.kind_name(NodeKind::Strand, count);
        match (self.lang, onto_spline) {
            (Language::En, true) => {
                format!("{count} {what} moved onto the spline and following it now.")
            }
            (Language::En, false) => format!("{count} {what} moved."),
            (Language::De, true) => {
                format!("{count} {what} auf die Spline verschoben, folgt ihr jetzt.")
            }
            (Language::De, false) => format!("{count} {what} verschoben."),
        }
    }

    pub fn note_color_preset(&self, name: &str) -> String {
        match self.lang {
            Language::En => format!("Colour “{name}” applied."),
            Language::De => format!("Farbe „{name}“ angewendet."),
        }
    }

    pub fn note_strand_preset(&self, name: &str, count: usize, new_strand: bool) -> String {
        match (self.lang, new_strand) {
            (Language::En, true) => format!("Strand preset “{name}” added as a new strand ({count}×)."),
            (Language::En, false) => format!(
                "Strand preset “{name}” applied to {count} strand(s) (placement and colour kept)."
            ),
            (Language::De, true) => format!("Strand-Preset „{name}“ als neue Strand angelegt ({count}×)."),
            (Language::De, false) => format!(
                "Strand-Preset „{name}“ auf {count} Strand(s) angewendet (Platzierung und Farbe bleiben)."
            ),
        }
    }

    pub fn note_preset_saved(&self, name: &str) -> String {
        match self.lang {
            Language::En => format!("Preset “{name}” saved."),
            Language::De => format!("Preset „{name}“ gespeichert."),
        }
    }

    /// `COL-4`: "Update Preset" wrote the colours into the current preset.
    pub fn note_preset_updated(&self, name: &str) -> String {
        match self.lang {
            Language::En => format!("Preset “{name}” updated."),
            Language::De => format!("Preset „{name}“ aktualisiert."),
        }
    }

    /// Hover text of "Update Preset" while there is a current preset; `differs` says
    /// whether the colours of the tab are other ones than the preset holds.
    pub fn update_preset_tip(&self, name: &str, differs: bool) -> String {
        match (self.lang, differs) {
            (Language::En, true) => format!(
                "Writes the colours shown here into the preset “{name}” and replaces its old values."
            ),
            (Language::En, false) => format!(
                "Current preset: “{name}”. The colours shown here are the ones it holds."
            ),
            (Language::De, true) => format!(
                "Schreibt die hier gezeigten Farben in das Preset „{name}“ und ersetzt dessen alte Werte."
            ),
            (Language::De, false) => format!(
                "Aktuelles Preset: „{name}“. Die hier gezeigten Farben sind die des Presets."
            ),
        }
    }

    /// Hover text of the chip of the current colour preset.
    pub fn current_preset_tip(&self) -> &'static str {
        match self.lang {
            Language::En => "Current preset of this strand · click: apply again · “Update Preset” writes the colours back into it",
            Language::De => "Aktuelles Preset dieser Strand · Klick: erneut anwenden · „Preset aktualisieren“ schreibt die Farben hinein",
        }
    }

    /// `OBJ-14`: hover text of "Update Preset" in the Strand tab while there is a current
    /// strand preset; `differs` says whether the strand has another shape or other
    /// modifiers than the preset holds.
    pub fn update_strand_preset_tip(&self, name: &str, differs: bool) -> String {
        match (self.lang, differs) {
            (Language::En, true) => format!(
                "Writes shape and modifiers of this strand into the preset “{name}” and replaces its old values."
            ),
            (Language::En, false) => format!(
                "Current preset: “{name}”. Shape and modifiers of this strand are the ones it holds."
            ),
            (Language::De, true) => format!(
                "Schreibt Form und Modifier dieser Strand in das Preset „{name}“ und ersetzt dessen alte Werte."
            ),
            (Language::De, false) => format!(
                "Aktuelles Preset: „{name}“. Form und Modifier dieser Strand sind die des Presets."
            ),
        }
    }

    /// Hover text of the chip of the current strand preset.
    pub fn current_strand_preset_tip(&self) -> &'static str {
        match self.lang {
            Language::En => "Current preset of this strand · click: apply again · “Update Preset” writes shape and modifiers back into it",
            Language::De => "Aktuelles Preset dieser Strand · Klick: erneut anwenden · „Preset aktualisieren“ schreibt Form und Modifier hinein",
        }
    }

    /// `COL-6`: hover text of "Old" in the colour popup.
    pub fn color_old_tip(&self, hex: &str) -> String {
        match self.lang {
            Language::En => {
                format!("{hex} – the colour when this popup was opened. Click: back to it")
            }
            Language::De => {
                format!("{hex} – die Farbe beim Öffnen dieses Popups. Klick: zurück zu ihr")
            }
        }
    }

    /// `COL-6`: hover text of a colour used lately.
    pub fn color_recent_tip(&self, hex: &str) -> String {
        match self.lang {
            Language::En => format!("{hex} – used lately. Click: use it"),
            Language::De => format!("{hex} – zuletzt verwendet. Klick: übernehmen"),
        }
    }

    /// `IN-4`: the note above the fields when several elements are selected.
    pub fn multi_selection(&self, count: usize, what: &str) -> String {
        match self.lang {
            Language::En => format!(
                "{count} {what} selected – every change is applied to all of them. Values show the last selected one."
            ),
            Language::De => format!(
                "{count} {what} ausgewählt – jede Änderung gilt für alle. Angezeigt werden die Werte des zuletzt gewählten."
            ),
        }
    }

    pub fn outliner_points(&self, count: usize) -> String {
        match self.lang {
            Language::En => format!("{count} pts"),
            Language::De => format!("{count} Pkt."),
        }
    }

    pub fn splines_and_mods(&self, splines: usize, mods: usize) -> String {
        format!("{splines} Splines · {mods} Mods")
    }

    pub fn points_and_strands(&self, points: usize, strands: usize) -> String {
        match self.lang {
            Language::En => format!("{points} points · {strands} strands"),
            Language::De => format!("{points} Punkte · {strands} Strands"),
        }
    }

    pub fn stats_thinned(&self, step: usize) -> String {
        match self.lang {
            Language::En => format!("preview shows every {step}. spline"),
            Language::De => format!("Vorschau zeigt jede {step}. Spline"),
        }
    }

    pub fn heading_placement_on(&self, spline: &str) -> String {
        match self.lang {
            Language::En => format!("PLACEMENT ON {}", spline.to_uppercase()),
            Language::De => format!("PLATZIERUNG AUF {}", spline.to_uppercase()),
        }
    }

    pub fn strand_follows_spline(&self, spline: &str) -> String {
        match self.lang {
            Language::En => format!(
                "This strand follows the custom spline {spline}. Edit the curve in spline mode (3) at any time – the strand follows."
            ),
            Language::De => format!(
                "Diese Strand folgt der CustomSpline {spline}. Die Kurve lässt sich jederzeit im Spline-Modus (3) ändern – die Strand folgt."
            ),
        }
    }

    pub fn zone_root_label(&self, percent: &str) -> String {
        format!("Root random 0 – {percent} %")
    }

    pub fn zone_tip_label(&self, percent: &str) -> String {
        format!("Tip random {percent} – 100 %")
    }

    pub fn zones_pixels(&self, root: f64, tip: f64, total: f64) -> String {
        match self.lang {
            Language::En => format!("root {root:.0} px · tip {tip:.0} px · of {total:.0} px"),
            Language::De => format!("Root {root:.0} px · Tip {tip:.0} px · von {total:.0} px"),
        }
    }

    pub fn thickness_note(&self, points: usize) -> String {
        match (self.lang, points) {
            (Language::En, 0) => "Thickness curve: root to tip, no points in between. Double-click the curve to add a point.".to_owned(),
            (Language::En, n) => format!(
                "Thickness curve: {n} point(s) between root and tip. Double-click the curve to add a point, double-click or right-click a point to remove it."
            ),
            (Language::De, 0) => "Dickenkurve: Root bis Tip, keine Punkte dazwischen. Doppelklick auf die Kurve fügt einen Punkt hinzu.".to_owned(),
            (Language::De, n) => format!(
                "Dickenkurve: {n} Punkt(e) zwischen Root und Tip. Doppelklick auf die Kurve fügt einen Punkt hinzu, Doppelklick oder Rechtsklick auf einen Punkt entfernt ihn."
            ),
        }
    }

    pub fn goto_modifiers(&self, count: usize) -> String {
        format!("Modifier ({count}) »")
    }

    pub fn add_spline_in(&self, card: &str) -> String {
        match self.lang {
            Language::En => format!("+ Custom spline in {card}"),
            Language::De => format!("+ CustomSpline in {card}"),
        }
    }

    pub fn heading_points_selected(&self, count: usize) -> String {
        match self.lang {
            Language::En => format!("POINTS · {count} SELECTED"),
            Language::De => format!("PUNKTE · {count} AUSGEWÄHLT"),
        }
    }

    pub fn heading_point_of(&self, index: usize, count: usize) -> String {
        match self.lang {
            Language::En => format!("POINT {index} OF {count}"),
            Language::De => format!("PUNKT {index} VON {count}"),
        }
    }

    pub fn heading_mod_stack(&self, strand: &str) -> String {
        match self.lang {
            Language::En => format!("MODIFIER STACK · {}", strand.to_uppercase()),
            Language::De => format!("MODIFIER-STACK · {}", strand.to_uppercase()),
        }
    }

    pub fn mods_multi_note(&self, count: usize) -> String {
        match self.lang {
            Language::En => format!(
                "{count} strands selected – the stack of the last selected one is shown. “Add modifier” and paste (Ctrl+V) go to all of them."
            ),
            Language::De => format!(
                "{count} Strands ausgewählt – gezeigt wird der Stack der zuletzt gewählten. „Neuer Modifier“ und Einfügen (Ctrl+V) gehen an alle."
            ),
        }
    }

    pub fn count_cards(&self, count: usize) -> String {
        format!("{count} Cards")
    }

    pub fn count_splines(&self, count: usize) -> String {
        format!("{count} Splines")
    }

    pub fn count_strands(&self, count: usize) -> String {
        format!("{count} Strands")
    }

    /// Whose colour the Color tab edits when a card or spline is selected (`COL-3`).
    pub fn color_all_strands(&self, name: &str, count: usize) -> String {
        match self.lang {
            Language::En => format!("{name} · all {count} strand(s)"),
            Language::De => format!("{name} · alle {count} Strand(s)"),
        }
    }

    pub fn color_multi_note(&self, count: usize, shown: &str) -> String {
        match self.lang {
            Language::En => format!("Changes are applied to all {count} strands. Values show “{shown}”."),
            Language::De => format!("Änderungen gelten für alle {count} Strands. Angezeigt werden die Werte von „{shown}“."),
        }
    }

    pub fn bake_maps(&self, count: usize) -> String {
        match self.lang {
            Language::En => format!("Bake {count} maps"),
            Language::De => format!("{count} Maps backen"),
        }
    }

    /// `BAKE-5`: Ctrl+Shift+E started the bake that the export follows.
    pub fn bake_export_started(&self, maps: usize, materials: usize) -> String {
        match (self.lang, materials) {
            (Language::En, 1) => format!("Baking {maps} maps, then exporting …"),
            (Language::En, _) => {
                format!("Baking {maps} maps × {materials} IDs, then exporting …")
            }
            (Language::De, 1) => format!("{maps} Maps werden gebacken und dann exportiert …"),
            (Language::De, _) => {
                format!("{maps} Maps × {materials} IDs werden gebacken und dann exportiert …")
            }
        }
    }

    // ------------------------------------------------------------------ hair controls

    /// Label and tooltip of a slider of the hair bar.
    pub fn hair_control(
        &self,
        control: crate::viewport::hair_bar::HairControl,
    ) -> (&'static str, &'static str) {
        use crate::viewport::hair_bar::HairControl as C;
        match control {
            C::Scatter => (self.hair_scatter, self.hair_scatter_tip),
            C::Specular => (self.hair_specular, self.hair_specular_tip),
            C::Roughness => (self.hair_roughness, self.hair_roughness_tip),
            C::Tangent => (self.hair_tangent, self.hair_tangent_tip),
            C::Backlit => (self.hair_backlit, self.hair_backlit_tip),
        }
    }

    /// Label and tooltip of a level of the anti-aliasing of the 3D viewport (`3D-9`).
    pub fn anti_aliasing(
        &self,
        level: fhs_render::render::refine::AntiAliasing,
    ) -> (&'static str, &'static str) {
        use fhs_render::render::refine::AntiAliasing as A;
        match level {
            A::Off => (self.hair_aa_off, self.hair_aa_off_tip),
            A::Standard => (self.hair_aa_standard, self.hair_aa_standard_tip),
            A::High => (self.hair_aa_high, self.hair_aa_high_tip),
        }
    }

    /// Label of the 3D viewport when the hair cannot show the chosen render view: the live
    /// maps hold no such channel, the hair stays shaded.
    pub fn label_3d_shaded_instead(&self, channel: &str, shaded: &str) -> String {
        match self.lang {
            Language::En => format!(
                "3D · {shaded} ({channel} is not available for hair in 3D) · {}",
                self.label_3d_controls
            ),
            Language::De => format!(
                "3D · {shaded} ({channel} gibt es für Haar in 3D nicht) · {}",
                self.label_3d_controls
            ),
        }
    }

    // ------------------------------------------------------------------ bake, export, MCP

    pub fn bake_rendering(&self, channel: &str) -> String {
        match self.lang {
            Language::En => format!("Rendering {channel} …"),
            Language::De => format!("{channel} wird gerendert …"),
        }
    }

    pub fn bake_processing(&self, channel: &str) -> String {
        match self.lang {
            Language::En => format!("Padding {channel} …"),
            Language::De => format!("Padding für {channel} …"),
        }
    }

    pub fn bake_writing(&self, channel: &str) -> String {
        match self.lang {
            Language::En => format!("Writing {channel} …"),
            Language::De => format!("{channel} wird geschrieben …"),
        }
    }

    pub fn bake_finished(&self, maps: usize, width: u32, height: u32, seconds: f64) -> String {
        match self.lang {
            Language::En => {
                format!("Bake finished: {maps} maps at {width} × {height} px in {seconds:.1} s")
            }
            Language::De => {
                format!("Bake fertig: {maps} Maps in {width} × {height} px in {seconds:.1} s")
            }
        }
    }

    /// The line above the result pictures.
    pub fn bake_result(&self, maps: usize, width: u32, height: u32, seconds: f64) -> String {
        match self.lang {
            Language::En => format!("{maps} maps · {width} × {height} px · {seconds:.1} s"),
            Language::De => format!("{maps} Maps · {width} × {height} px · {seconds:.1} s"),
        }
    }

    pub fn bake_failed(&self, error: &str) -> String {
        match self.lang {
            Language::En => format!("The bake failed: {error}"),
            Language::De => format!("Der Bake ist gescheitert: {error}"),
        }
    }

    pub fn export_finished(&self, files: usize, folder: &str) -> String {
        match self.lang {
            Language::En => format!("Exported {files} files to {folder}"),
            Language::De => format!("{files} Dateien nach {folder} exportiert"),
        }
    }

    pub fn export_failed(&self, error: &str) -> String {
        match self.lang {
            Language::En => format!("The export failed: {error}"),
            Language::De => format!("Der Export ist gescheitert: {error}"),
        }
    }

    pub fn mcp_bind_failed(&self, port: u16, error: &str) -> String {
        match self.lang {
            Language::En => {
                format!("The MCP server could not listen on 127.0.0.1:{port}: {error}")
            }
            Language::De => {
                format!("Der MCP-Server konnte nicht auf 127.0.0.1:{port} lauschen: {error}")
            }
        }
    }

    pub fn mcp_running(&self, url: &str) -> String {
        match self.lang {
            Language::En => format!("Running at {url}. Connect a client with:"),
            Language::De => format!("Läuft unter {url}. Einen Client verbinden mit:"),
        }
    }

    pub fn status_uv(&self, u: f32, v: f32) -> String {
        format!("U {u:.3}  V {v:.3}")
    }

    pub fn status_zoom(&self, percent: u32) -> String {
        format!("Zoom {percent}%")
    }

    pub fn status_undo(&self, undo: usize, redo: usize) -> String {
        match self.lang {
            Language::En => format!("Undo {undo} · Redo {redo}"),
            Language::De => format!("Rückgängig {undo} · Wiederholen {redo}"),
        }
    }
}

/// Thousands separator of the active language: `12.480` in German, `12,480` in English.
pub fn format_count(n: u64) -> String {
    format_count_with(n, tr().thousands_separator)
}

pub fn format_count_with(n: u64, separator: &str) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3 * separator.len());
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push_str(separator);
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_text_is_empty() {
        for texts in [&EN, &DE] {
            for (name, text) in texts.fields() {
                assert!(!text.trim().is_empty(), "{:?}: {name} is empty", texts.lang);
            }
            for (key, action) in texts.controls {
                assert!(!key.trim().is_empty() && !action.trim().is_empty());
                assert!(!action.contains('→'), "{action}");
            }
            // egui's default fonts have no arrows: a text with one shows an empty box.
            for (name, text) in texts.fields() {
                assert!(!text.contains('→'), "{:?}: {name}", texts.lang);
            }
        }
    }

    #[test]
    fn languages_have_their_own_texts() {
        assert_eq!(EN.lang, Language::En);
        assert_eq!(DE.lang, Language::De);
        assert_eq!(texts(Language::De).lang, Language::De);
        assert_eq!(
            EN.controls.len(),
            DE.controls.len(),
            "help list same length"
        );
        // Samples: one language does not carry the texts of the other by accident.
        assert_eq!(DE.meshes_empty, "Kein Mesh geladen");
        assert_eq!(EN.meshes_empty, "No mesh loaded");
        assert_ne!(EN.fields(), DE.fields());
    }

    /// `OBJ-12`: the messages of Ctrl+Shift+C / Ctrl+Shift+V name what was copied, what is
    /// selected and how many entries took the settings, in both languages.
    #[test]
    fn the_settings_messages_say_what_fits_and_what_does_not() {
        let wave = SettingsKind::Modifier(ModifierType::Wave);
        assert_eq!(
            EN.note_settings_mismatch(SettingsKind::Strand, NodeKind::Modifier, 1, Some(ModifierType::Wave)),
            "The copied settings come from a strand; selected is a modifier Wave / Curl. Nothing was changed."
        );
        assert_eq!(
            DE.note_settings_mismatch(SettingsKind::Strand, NodeKind::Modifier, 1, Some(ModifierType::Wave)),
            "Die kopierten Einstellungen stammen von einer Strand; ausgewählt ist ein Modifier Wave / Curl. Nichts geändert."
        );
        assert_eq!(
            DE.note_settings_mismatch(wave, NodeKind::Strand, 2, None),
            "Die kopierten Einstellungen stammen von einem Modifier Wave / Curl; ausgewählt sind 2 Strands. Nichts geändert."
        );
        assert_eq!(
            EN.note_settings_mismatch(wave, NodeKind::Card, 1, None),
            "The copied settings come from a modifier Wave / Curl; selected is a card. Nothing was changed."
        );
        assert_eq!(
            DE.note_settings_mismatch(SettingsKind::Card, NodeKind::Spline, 1, None),
            "Die kopierten Einstellungen stammen von einer Card; ausgewählt ist eine CustomSpline. Nichts geändert."
        );
        assert_eq!(
            EN.note_settings_pasted(SettingsKind::Strand, 3),
            "Settings pasted to 3 strands."
        );
        assert_eq!(
            DE.note_settings_pasted(wave, 1),
            "Einstellungen auf 1 Modifier Wave / Curl übertragen."
        );
        // A mixed selection: both numbers.
        assert_eq!(
            EN.note_settings_partial(wave, 2, 1),
            "Settings pasted to 2 modifiers Wave / Curl; 1 other selected entry is of another type and stayed unchanged."
        );
        assert_eq!(
            DE.note_settings_partial(wave, 1, 2),
            "Einstellungen auf 1 Modifier Wave / Curl übertragen; 2 weitere ausgewählte Einträge haben einen anderen Typ und bleiben unverändert."
        );
        assert_eq!(
            DE.note_settings_copied(SettingsKind::Strand, Some("Highlights")),
            "Einstellungen von Strand „Highlights“ kopiert (Form und Farbe, nicht die Platzierung). Ctrl+Shift+V überträgt sie auf die ausgewählten Strands."
        );
        assert_eq!(
            EN.note_settings_copied(wave, None),
            "Settings of modifier Wave / Curl copied. Ctrl+Shift+V pastes them to the selected modifiers Wave / Curl."
        );
        assert_eq!(
            EN.note_settings_copied(SettingsKind::Material, Some("ID_01")),
            "Settings of material ID “ID_01” copied (ratio, orientation). Paste them with the gear of another material ID."
        );
        assert_eq!(
            DE.note_settings_no_target(SettingsKind::Spline),
            "Die kopierten Einstellungen stammen von einer CustomSpline; es ist nichts ausgewählt."
        );
        // The help names both keys.
        for texts in [&EN, &DE] {
            assert!(texts
                .controls
                .iter()
                .any(|(key, _)| *key == "Ctrl+Shift+C / Ctrl+Shift+V"));
        }
    }

    #[test]
    fn formatted_texts_exist_in_both_languages() {
        let formatters: [fn(&Texts) -> String; 4] = [
            |t| t.loading_file("ARG"),
            |t| t.unsupported_drop("ARG"),
            |t| t.import_failed("ARG", "x"),
            |t| t.scene_loaded("ARG", 1, "2"),
        ];
        for format in formatters {
            let (en, de) = (format(&EN), format(&DE));
            assert!(en.contains("ARG") && de.contains("ARG"), "{en} / {de}");
            assert_ne!(en, de);
        }
        assert_eq!(EN.status_zoom(66), "Zoom 66%");
        assert!(DE.status_undo(1, 2).contains('1') && DE.status_undo(1, 2).contains('2'));
        assert_eq!(
            EN.uv_label("ID_01", 2.0, "Horizontal", "Shaded", Mode::Strand),
            "UV-Space · ID_01 · 2:1 Horizontal · Shaded · selecting Strands (2)"
        );
        // Material IDs.
        assert_eq!(
            EN.material_layout_short(4.0, fhs_core::Orient::Vertical, 3),
            "4:1 V · 3"
        );
        assert_eq!(EN.material_delete(0), "Delete");
        assert!(DE.material_delete(2).contains('2'));
        assert_ne!(EN.note_material_added("X"), DE.note_material_added("X"));
        assert_ne!(
            EN.note_material_deleted("X", 2),
            DE.note_material_deleted("X", 2)
        );
        assert_ne!(
            EN.note_slot_assigned("S", "X"),
            DE.note_slot_assigned("S", "X")
        );
        assert_ne!(EN.note_slot_released("S"), DE.note_slot_released("S"));
        assert_eq!(DE.slot_automatic("ID_01"), "ID_01 · auto");
        assert_ne!(EN.slots_more(3), DE.slots_more(3));
        assert_ne!(EN.bake_maps_of(9, 2), DE.bake_maps_of(9, 2));
        assert_ne!(
            EN.bake_finished_sets(2, 18, 1.0),
            DE.bake_finished_sets(2, 18, 1.0)
        );
        assert!(EN
            .bake_set_result("Fringe", 9, 64, 32)
            .starts_with("Fringe"));
        assert_ne!(
            EN.material_layout_heading("X"),
            DE.material_layout_heading("X")
        );
    }

    #[test]
    fn groups_thousands() {
        let format_count = |n| format_count_with(n, ".");
        assert_eq!(format_count(0), "0");
        assert_eq!(format_count(999), "999");
        assert_eq!(format_count(1000), "1.000");
        assert_eq!(format_count(1_234_567), "1.234.567");
        assert_eq!(format_count_with(1_234_567, ","), "1,234,567");
    }
}
