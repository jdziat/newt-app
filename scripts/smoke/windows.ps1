# Windows GUI smoke test (run on GitHub Actions windows-latest).
$ErrorActionPreference = "Stop"

$Root = (Resolve-Path "$PSScriptRoot\..\..").Path
$Bin = if ($env:NEWT_APP_BIN) { $env:NEWT_APP_BIN } `
  elseif (Test-Path "$Root\target\release\newt-app.exe") { "$Root\target\release\newt-app.exe" } `
  else { "$Root\target\debug\newt-app.exe" }

$Out = if ($env:SMOKE_OUT) { $env:SMOKE_OUT } else { "$env:TEMP\newt-app-smoke" }
Remove-Item -Recurse -Force $Out -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force -Path "$Out\cfg" | Out-Null

$ver = & $Bin --version
Write-Host "ok    --version: $ver"
if ($ver -notmatch "^newt-app ") {
  throw "Unexpected --version output: $ver"
}

$env:BEVY_UI_CONFIG_DIR = "$Out\cfg"
$proc = Start-Process -FilePath $Bin -PassThru -RedirectStandardOutput "$Out\stdout.log" -RedirectStandardError "$Out\stderr.log"
Start-Sleep -Seconds 8

if ($proc.HasExited) {
  Get-Content "$Out\stderr.log" -ErrorAction SilentlyContinue
  throw "newt-app.exe exited prematurely with code $($proc.ExitCode)"
}
Write-Host "ok    newt-app.exe stayed alive for 8s"

Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue
Start-Sleep -Seconds 1

$stderr = Get-Content "$Out\stderr.log" -Raw -ErrorAction SilentlyContinue
if ($stderr -match "panicked at") {
  throw "Rust panic detected in stderr.log: $stderr"
}
Write-Host "ok    no Rust panic"

foreach ($theme in @("newt-emerald.json", "newt-midnight.json", "newt-amber.json", "newt-mono.json")) {
  $p = Join-Path "$Out\cfg\newt\themes" $theme
  if (-not (Test-Path $p)) {
    throw "Missing seeded bundled theme: $p"
  }
  Write-Host "ok    bundled theme seeded: $theme"
}
