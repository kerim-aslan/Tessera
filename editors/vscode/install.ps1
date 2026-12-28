# Builds `tessera-lsp` (release) and installs the Tessera UI (.tess) extension
# into VS Code and Antigravity local extension directories.
$ErrorActionPreference = "Stop"

$repoRoot = Resolve-Path (Join-Path $PSScriptRoot "..\..")
$extSrc = $PSScriptRoot
$extFolderName = "tessera.tessera-lang-0.2.0"

Push-Location $repoRoot
try {
    cargo build --release -p tessera-lsp
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
} finally {
    Pop-Location
}

$targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $repoRoot "target" }
$lspExe = Join-Path $targetDir "release\tessera-lsp.exe"
if (-not (Test-Path $lspExe)) {
    $lspExe = Join-Path $repoRoot "target\release\tessera-lsp.exe"
}
if (-not (Test-Path $lspExe)) {
    throw "Could not find built tessera-lsp.exe at $lspExe"
}

$roots = @(
    (Join-Path $env:USERPROFILE ".vscode\extensions"),
    (Join-Path $env:USERPROFILE ".antigravity\extensions"),
    (Join-Path $env:USERPROFILE ".antigravity-ide\extensions")
)

foreach ($r in $roots) {
    if (Test-Path $r) {
        $dest = Join-Path $r $extFolderName
        if (Test-Path $dest) { Remove-Item -Recurse -Force $dest }
        New-Item -ItemType Directory -Force -Path (Join-Path $dest "bin") | Out-Null
        New-Item -ItemType Directory -Force -Path (Join-Path $dest "syntaxes") | Out-Null
        Copy-Item (Join-Path $extSrc "package.json") $dest
        Copy-Item (Join-Path $extSrc "language-configuration.json") $dest
        Copy-Item (Join-Path $extSrc "extension.js") $dest
        Copy-Item (Join-Path $extSrc "README.md") $dest
        Copy-Item (Join-Path $extSrc "syntaxes\tess.tmLanguage.json") (Join-Path $dest "syntaxes")
        Copy-Item $lspExe (Join-Path $dest "bin\tessera-lsp.exe")
        Write-Host "Installed Tessera extension -> $dest"
    }
}
