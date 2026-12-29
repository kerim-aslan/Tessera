# Builds `tessera-lsp` (release), packages a standard `.vsix` (zero npm/vsce needed),
# and installs the Tessera UI (.tess) extension into VS Code and Antigravity.
$ErrorActionPreference = "Stop"

$repoRoot = Resolve-Path (Join-Path $PSScriptRoot "..\..")
$extSrc = $PSScriptRoot
$version = "0.2.0"
$extId = "tessera.tessera-lang"
$extFolderName = "$extId-$version"

Push-Location $repoRoot
try {
    cargo build --release -p tessera-lsp
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
} finally {
    Pop-Location
}

$targetDir = $env:CARGO_TARGET_DIR
if (-not $targetDir) {
    Push-Location $repoRoot
    try {
        $meta = cargo metadata --no-deps --format-version 1 | ConvertFrom-Json
        if ($meta.target_directory) { $targetDir = $meta.target_directory }
    } catch { } finally {
        Pop-Location
    }
}
if (-not $targetDir) { $targetDir = Join-Path $repoRoot "target" }
$lspExe = Join-Path $targetDir "release\tessera-lsp.exe"
if (-not (Test-Path $lspExe)) {
    $lspExe = Join-Path $repoRoot "target\release\tessera-lsp.exe"
}
if (-not (Test-Path $lspExe)) {
    throw "Could not find built tessera-lsp.exe at $lspExe"
}

# 1. Stage a clean VSIX package in temp dir
$stage = Join-Path ([System.IO.Path]::GetTempPath()) "tessera-vsix-stage"
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
$extDir = Join-Path $stage "extension"
New-Item -ItemType Directory -Force -Path (Join-Path $extDir "bin") | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $extDir "syntaxes") | Out-Null

Copy-Item (Join-Path $extSrc "package.json") $extDir
Copy-Item (Join-Path $extSrc "language-configuration.json") $extDir
Copy-Item (Join-Path $extSrc "extension.js") $extDir
Copy-Item (Join-Path $extSrc "README.md") $extDir
Copy-Item (Join-Path $extSrc "syntaxes\tess.tmLanguage.json") (Join-Path $extDir "syntaxes")
Copy-Item $lspExe (Join-Path $extDir "bin\tessera-lsp.exe")

$contentTypes = @'
<?xml version="1.0" encoding="utf-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension=".json" ContentType="application/json"/>
  <Default Extension=".js" ContentType="application/javascript"/>
  <Default Extension=".md" ContentType="text/markdown"/>
  <Default Extension=".exe" ContentType="application/octet-stream"/>
  <Default Extension=".vsixmanifest" ContentType="text/xml"/>
</Types>
'@
[System.IO.File]::WriteAllText((Join-Path $stage "[Content_Types].xml"), $contentTypes, (New-Object System.Text.UTF8Encoding($false)))

$manifest = @"
<?xml version="1.0" encoding="utf-8"?>
<PackageManifest Version="2.0.0" xmlns="http://schemas.microsoft.com/developer/vsx-schema/2011">
  <Metadata>
    <Identity Language="en-US" Id="tessera-lang" Version="$version" Publisher="tessera" />
    <DisplayName>Tessera UI (.tess)</DisplayName>
    <Description xml:space="preserve">Syntax highlighting and Rust LSP server for Tessera UI (.tess) files.</Description>
    <Tags>tessera,tess,ui,rust,lsp</Tags>
    <Categories>Programming Languages,Linters</Categories>
  </Metadata>
  <Installation>
    <InstallationTarget Id="Microsoft.VisualStudio.Code" />
  </Installation>
  <Dependencies />
  <Assets>
    <Asset Type="Microsoft.VisualStudio.Code.Manifest" Path="extension/package.json" Addressable="true" />
    <Asset Type="Microsoft.VisualStudio.Services.Content.Details" Path="extension/README.md" Addressable="true" />
  </Assets>
</PackageManifest>
"@
[System.IO.File]::WriteAllText((Join-Path $stage "extension.vsixmanifest"), $manifest, (New-Object System.Text.UTF8Encoding($false)))

$vsixPath = Join-Path ([System.IO.Path]::GetTempPath()) "$extFolderName.vsix"
if (Test-Path $vsixPath) { Remove-Item -Force $vsixPath }
Add-Type -AssemblyName System.IO.Compression.FileSystem
[System.IO.Compression.ZipFile]::CreateFromDirectory($stage, $vsixPath)
Write-Host "Built VSIX -> $vsixPath"

# 2. Install via official CLI when available (updates extensions.json automatically!)
$cliInstalled = @()
foreach ($cli in @("code", "antigravity", "antigravity-ide")) {
    $cmd = Get-Command $cli -ErrorAction SilentlyContinue
    if ($cmd) {
        Write-Host "Installing via $cli ..."
        & $cmd.Source --install-extension $vsixPath --force
        $cliInstalled += $cli
    }
}

# 3. Ensure Antigravity / VS Code extension directories & extensions.json have up-to-date entries
$roots = @(
    (Join-Path $env:USERPROFILE ".vscode\extensions"),
    (Join-Path $env:USERPROFILE ".antigravity\extensions"),
    (Join-Path $env:USERPROFILE ".antigravity-ide\extensions")
)
foreach ($r in $roots) {
    if (-not (Test-Path $r)) { continue }
    $dest = Join-Path $r $extFolderName
    if (Test-Path $dest) { Remove-Item -Recurse -Force $dest }
    Copy-Item -Recurse -Force $extDir $dest

    $extJson = Join-Path $r "extensions.json"
    if (Test-Path $extJson) {
        $normPath = "/" + ($dest -replace '\\', '/')
        $normPath = $normPath -replace '^/([A-Z]):', { "/" + $_.Groups[1].Value.ToLower() + ":" }
        $nodeScript = @"
const fs = require('fs');
const p = process.argv[1];
const id = process.argv[2];
const ver = process.argv[3];
const rel = process.argv[4];
const locPath = process.argv[5];
let list = [];
try { list = JSON.parse(fs.readFileSync(p, 'utf8')); } catch {}
list = list.filter((e) => !(e && e.identifier && e.identifier.id === id));
list.push({
  identifier: { id },
  version: ver,
  location: { '`$mid': 1, path: locPath, scheme: 'file' },
  relativeLocation: rel,
  metadata: {
    isApplicationScoped: false,
    isMachineScoped: false,
    isBuiltin: false,
    installedTimestamp: Date.now(),
    pinned: true,
    source: 'vsix'
  }
});
fs.writeFileSync(p, JSON.stringify(list), 'utf8');
"@
        if (Get-Command node -ErrorAction SilentlyContinue) {
            $nodeScript | node - $extJson $extId $version $extFolderName $normPath
        }
    }
    Write-Host "Registered Tessera extension -> $dest"
}

Remove-Item -Recurse -Force $stage -ErrorAction SilentlyContinue
