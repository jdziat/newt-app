# Build and package Windows portable .zip (and optional NSIS installer if makensis is installed).
$ErrorActionPreference = "Stop"

$Root = (Resolve-Path "$PSScriptRoot\..\..").Path
Set-Location $Root

$Version = (Select-String -Path "$Root\Cargo.toml" -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
$Backend = if ($env:NEWT_BACKEND) { $env:NEWT_BACKEND } else { "vulkan" }
$Features = "$Backend,dynamic-backends"
$StageName = "newt-app-$Version-windows-x64-$Backend"
$StageDir = "$Root\dist\$StageName"

Write-Host "==> Building release newt-app ($Features)..."
$env:NEWT_PORTABLE = "1"
cargo build --release -p newt-app --features $Features

Remove-Item -Recurse -Force $StageDir -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force -Path $StageDir | Out-Null

Copy-Item "$Root\target\release\newt-app.exe" "$StageDir\newt-app.exe"

$LibDirs = Get-ChildItem -Path "$Root\target\release\build" -Recurse -Directory -Filter "lib" | Where-Object { $_.FullName -like "*newt-sys*" }
foreach ($d in $LibDirs) {
  Get-ChildItem -Path $d.FullName -Filter "*.dll" | ForEach-Object {
    Copy-Item $_.FullName -Destination $StageDir -Force
  }
}
Get-ChildItem -Path "$Root\target\release" -Filter "*.dll" -ErrorAction SilentlyContinue | ForEach-Object {
  Copy-Item $_.FullName -Destination $StageDir -Force
}

Write-Host "==> Smoke checking packaged newt-app.exe --version..."
& "$StageDir\newt-app.exe" --version

$ZipPath = "$Root\dist\$StageName.zip"
Remove-Item -Force $ZipPath -ErrorAction SilentlyContinue
Compress-Archive -Path "$StageDir\*" -DestinationPath $ZipPath
Write-Host "ok    portable zip: $ZipPath"

if (Get-Command makensis -ErrorAction SilentlyContinue) {
  $Installer = "$Root\dist\newt-app-$Version-windows-x64-$Backend-setup.exe"
  makensis /DVERSION="$Version" /DSRC_DIR="$StageDir" /DOUT_FILE="$Installer" "$Root\packaging\windows\newt-app.nsi"
  Write-Host "ok    NSIS installer: $Installer"
}
