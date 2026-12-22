// Source: MeshInspector, build.rs (MIT, same author).
// Adapted for FastHairStrand: only the Windows resources; the studio HDRI is always embedded
// by `fhs-render`, so there is no `cfg(has_hdri)`.

//! Exe icon and version info for the Explorer. Needs `rc.exe` from the Windows SDK; without
//! it the project still builds, just without an icon.

fn main() {
    embed_windows_resources();
}

#[cfg(windows)]
fn embed_windows_resources() {
    const ICON: &str = "../../assets/icon.ico";
    println!("cargo:rerun-if-changed={ICON}");
    if !std::path::Path::new(ICON).exists() {
        return;
    }
    let mut resource = winresource::WindowsResource::new();
    resource.set_icon(ICON);
    resource.set("ProductName", "FastHairStrand");
    resource.set(
        "FileDescription",
        "FastHairStrand — hair card texture generator",
    );
    if let Err(error) = resource.compile() {
        println!("cargo:warning=Windows resources not embedded: {error}");
    }
}

#[cfg(not(windows))]
fn embed_windows_resources() {}
