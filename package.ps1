# Baut FastHairStrand im Release-Modus und füllt den Ordner dist\FastHairStrand\ im Projekt:
#   fasthairstrand.exe, hdri\ (Umgebungen, CC0), samples\ (alle Beispielprojekte mit Bildern und Meshes),
#   README.txt und LIESMICH.txt (Kurzanleitung), LICENSE (MIT), THIRD-PARTY-LICENSES.txt
#   (Lizenzhinweise der Abhängigkeiten, von tools\third_party_licenses.py). Kein Quellcode.
# Das Zip (-Zip) ist die Datei für ein GitHub-Release.
#
#   powershell -NoProfile -ExecutionPolicy Bypass -File package.ps1
#   powershell -NoProfile -ExecutionPolicy Bypass -File package.ps1 -Zip      zusätzlich ein Zip
#   powershell -NoProfile -ExecutionPolicy Bypass -File package.ps1 -NoBuild  nur neu füllen
#
# Der Ordner wird bei jedem Lauf neu gefüllt. Was das Programm dort selbst angelegt hat
# (settings.ini, presets.json), bleibt erhalten. Die Version steht in Cargo.toml.
param(
    [switch]$Zip,
    [switch]$NoBuild
)
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot

$cargo = Get-Content 'Cargo.toml' -Raw
if ($cargo -notmatch '(?m)^\[workspace\.package\][^\[]*?^version\s*=\s*"([^"]+)"') {
    throw 'Version in Cargo.toml nicht gefunden'
}
$version = $Matches[1]
$exe = Join-Path $PSScriptRoot 'target\release\fasthairstrand.exe'

if (-not $NoBuild) {
    # Eine laufende Release-Exe lässt sich nicht überschreiben; cargo meldet das nicht
    # immer als Fehler. Deshalb vorher prüfen, ob die Datei beschreibbar ist.
    if (Test-Path $exe) {
        try { $stream = [IO.File]::Open($exe, 'Open', 'ReadWrite', 'None'); $stream.Close() }
        catch { throw "target\release\fasthairstrand.exe ist in Benutzung. Bitte das Programm schließen." }
    }
    # cargo schreibt seinen Fortschritt auf stderr; das ist kein Fehler.
    $ErrorActionPreference = 'Continue'
    cargo build -p fasthairstrand --release
    $built = $LASTEXITCODE
    $ErrorActionPreference = 'Stop'
    if ($built -ne 0) { throw 'cargo build --release fehlgeschlagen' }
}
if (-not (Test-Path $exe)) { throw "$exe fehlt" }

$dist = Join-Path $PSScriptRoot 'dist'
$pkg = Join-Path $dist 'FastHairStrand'

# Was das Programm im Paketordner selbst geschrieben hat, über das Neufüllen retten.
$keep = @{}
foreach ($name in 'settings.ini', 'presets.json') {
    $file = Join-Path $pkg $name
    if (Test-Path $file) { $keep[$name] = [IO.File]::ReadAllBytes($file) }
}
if (Test-Path $pkg) { Remove-Item $pkg -Recurse -Force }
New-Item -ItemType Directory -Force $pkg | Out-Null

Copy-Item $exe $pkg
# Die Lizenzhinweise müssen zu den Abhängigkeiten dieses Builds passen: Eine veraltete Datei
# bricht ab, statt ein Paket mit falschen Hinweisen zu liefern.
python tools\third_party_licenses.py --check
if ($LASTEXITCODE -ne 0) { throw 'THIRD-PARTY-LICENSES.txt ist veraltet: python tools\third_party_licenses.py' }
Copy-Item 'LICENSE', 'THIRD-PARTY-LICENSES.txt', 'packaging\README.txt', 'packaging\LIESMICH.txt' $pkg

$hdri = Join-Path $pkg 'hdri'
New-Item -ItemType Directory -Force $hdri | Out-Null
Get-ChildItem 'hdri' -File | Where-Object { $_.Extension -in '.hdr', '.exr', '.md', '.txt' } |
    Copy-Item -Destination $hdri

# Alle Beispiele (File > Select Sample): jede Projektdatei *.fhs.json im Ordner samples und in
# seinen Unterordnern, dazu ihre Vorschaubilder (*.thumb.png) und Meshes. Ein Beispiel nennt
# sein Mesh und seinen Ausgabeordner relativ zur Projektdatei, deshalb bleibt die Ordnerstruktur
# erhalten. Nicht ins Paket kommen Ausgabeordner (export), README und Übersichtsbilder.
$samples = Join-Path $pkg 'samples'
New-Item -ItemType Directory -Force $samples | Out-Null
$sampleRoot = (Resolve-Path 'samples').Path
$meshTypes = '.glb', '.gltf', '.bin', '.fbx'
$sampleFiles = Get-ChildItem $sampleRoot -Recurse -File | Where-Object {
    $relative = $_.FullName.Substring($sampleRoot.Length).TrimStart('\')
    ($relative -split '\\') -notcontains 'export' -and (
        $_.Name -like '*.fhs.json' -or $_.Name -like '*.thumb.png' -or $_.Extension -in $meshTypes)
}
foreach ($file in $sampleFiles) {
    $relative = $file.FullName.Substring($sampleRoot.Length).TrimStart('\')
    $target = Join-Path $samples $relative
    New-Item -ItemType Directory -Force (Split-Path $target -Parent) | Out-Null
    Copy-Item -LiteralPath $file.FullName -Destination $target
}
if (-not ($sampleFiles | Where-Object { $_.Name -like '*.fhs.json' })) { throw 'samples enthält kein Beispielprojekt' }

foreach ($name in $keep.Keys) { [IO.File]::WriteAllBytes((Join-Path $pkg $name), $keep[$name]) }

$size = (Get-ChildItem $pkg -Recurse -File | Measure-Object Length -Sum).Sum
'dist\FastHairStrand  Version {0}  {1} Dateien  {2:N1} MB' -f $version, (Get-ChildItem $pkg -Recurse -File).Count, ($size / 1MB)
'Exe vom {0:yyyy-MM-dd HH:mm}' -f (Get-Item $exe).LastWriteTime

if ($Zip) {
    $zipFile = Join-Path $dist "FastHairStrand-$version-win-x64.zip"
    if (Test-Path $zipFile) { Remove-Item $zipFile -Force }
    # Einträge von Hand statt Compress-Archive: Windows PowerShell 5.1 schreibt sonst
    # Backslashes in die Eintragsnamen, die andere Entpacker als Teil des Dateinamens lesen.
    Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
    $archive = [IO.Compression.ZipFile]::Open($zipFile, [IO.Compression.ZipArchiveMode]::Create)
    try {
        foreach ($file in Get-ChildItem $pkg -Recurse -File) {
            # Einstellungen und Presets des eigenen Rechners gehören nicht ins Paket.
            if ($file.DirectoryName -eq $pkg -and $file.Name -in 'settings.ini', 'presets.json') { continue }
            $entry = 'FastHairStrand/' + $file.FullName.Substring($pkg.Length + 1).Replace('\', '/')
            [IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
                $archive, $file.FullName, $entry, [IO.Compression.CompressionLevel]::Optimal) | Out-Null
        }
    } finally {
        $archive.Dispose()
    }
    $file = Get-Item $zipFile
    '{0}  {1:N1} MB' -f $file.Name, ($file.Length / 1MB)
    'SHA256  {0}' -f (Get-FileHash $zipFile -Algorithm SHA256).Hash.ToLower()
}
