# Isoliner for RustGIS - plugin packaging.
# Copyright (C) 2026 Inform++ LLC. License Apache 2.0.
# SPDX-License-Identifier: Apache-2.0

param(
    [string]$OutDir = "$env:USERPROFILE\Dropbox\ИИ\Isoliner"
)

[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$env:PATH += ";$env:USERPROFILE\.cargo\bin"
$repo = $PSScriptRoot
$target = "$repo\target\release\isoliner-rustgis.exe"

Write-Host "Building release..."
cargo build --release
if ($LASTEXITCODE -ne 0) { throw "cargo build --release failed" }

$version = (Get-Content "$repo\Cargo.toml" | Select-String '^version\s*=\s*"(.+)"').Matches.Groups[1].Value
# Generate the manifest as UTF-8 without BOM.
$output = & $target manifest
if ($LASTEXITCODE -ne 0) { throw "manifest generation failed" }
$utf8NoBom = New-Object System.Text.UTF8Encoding $false

$zipPath = Join-Path $OutDir "isoliner-${version}.rgplugin"
$zipTemp = Join-Path $OutDir "isoliner-${version}-$([guid]::NewGuid()).tmp"
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null

# Explicit ZIP entry names keep forward slashes on Windows PowerShell too.
Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem
try {
    $archive = [System.IO.Compression.ZipFile]::Open($zipTemp, [System.IO.Compression.ZipArchiveMode]::Create)
    try {
        $null = [System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
            $archive, $target, 'bin/isoliner-rustgis.exe',
            [System.IO.Compression.CompressionLevel]::Optimal
        )
        $entry = $archive.CreateEntry('plugin.json')
        $writer = [System.IO.StreamWriter]::new($entry.Open(), $utf8NoBom)
        try {
            $writer.Write(($output -join [Environment]::NewLine))
        } finally {
            $writer.Dispose()
        }
    } finally {
        $archive.Dispose()
    }
    Move-Item -LiteralPath $zipTemp -Destination $zipPath -Force -ErrorAction Stop
} finally {
    if (Test-Path -LiteralPath $zipTemp) {
        Remove-Item -LiteralPath $zipTemp -Force
    }
}

Write-Host "Done: $zipPath"
