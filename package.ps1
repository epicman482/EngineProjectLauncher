$ErrorActionPreference = 'Stop'
Push-Location -LiteralPath $PSScriptRoot
try {
    cargo build --locked --release
    if ($LASTEXITCODE -ne 0) { throw 'Cargo build failed.' }
    $name = 'EngineProjectLauncher.exe'
    $source = Get-Item -LiteralPath (Join-Path 'target\release' $name)
    $version = $source.VersionInfo.ProductVersion
    if (!$version) { throw 'Missing Windows product version.' }
    $null = New-Item -ItemType Directory -Path 'dist' -Force
    $destination = Join-Path 'dist' $name
    Copy-Item -LiteralPath $source.FullName -Destination $destination -Force
    $hash = (Get-FileHash -LiteralPath $destination -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($hash -ne (Get-FileHash -LiteralPath $source.FullName -Algorithm SHA256).Hash.ToLowerInvariant()) {
        throw 'Package verification failed.'
    }
    Set-Content -LiteralPath 'dist\SHA256SUMS.txt' -Encoding Ascii -Value "$hash  $name"
    Write-Output "Engine Project Launcher v$version"
    Write-Output (Resolve-Path -LiteralPath $destination).Path
    Write-Output "$hash  $name"
}
finally {
    Pop-Location
}
