# Builds the Microsoft Store package (.msix) around a built begone-app.exe.
#   .\build.ps1 -Exe ..\src-tauri\target\release\begone-app.exe -Version 0.4.5 -Out Begone.msix
# With -Layout <folder>, it only lays the files out (for Add-AppxPackage -Register
# when testing with Developer Mode) and doesn't pack them.
param(
  [Parameter(Mandatory)] [string] $Exe,
  [Parameter(Mandatory)] [string] $Version,
  [string] $Out,
  [string] $Layout
)
$ErrorActionPreference = 'Stop'
if ($Version -notmatch '^\d+\.\d+\.\d+$') { throw "Version must look like 0.4.5, not '$Version'." }
$here = $PSScriptRoot
$dir = if ($Layout) { $Layout } else { Join-Path ([IO.Path]::GetTempPath()) "begone-msix-$PID" }
if (Test-Path $dir) { Remove-Item $dir -Recurse -Force }
New-Item -ItemType Directory -Path (Join-Path $dir 'Assets') | Out-Null
Copy-Item $Exe (Join-Path $dir 'begone-app.exe')
Copy-Item (Join-Path $here 'Assets\*') (Join-Path $dir 'Assets')
$manifest = (Get-Content (Join-Path $here 'AppxManifest.xml') -Raw).Replace('{VERSION}', "$Version.0")
[IO.File]::WriteAllText((Join-Path $dir 'AppxManifest.xml'), $manifest)
if ($Layout) { Write-Host "Laid out in $dir"; return }

$kits = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits\10\bin'
$makeappx = Get-ChildItem $kits -Recurse -Filter makeappx.exe |
  Where-Object { $_.FullName -match '\\x64\\' } | Sort-Object FullName -Descending | Select-Object -First 1
if (-not $makeappx) { throw 'makeappx.exe not found: install the Windows SDK.' }
# The resource index, so Windows picks the right logo size for each place.
$makepri = Join-Path $makeappx.DirectoryName 'makepri.exe'
Push-Location $dir
try {
  & $makepri createconfig /cf priconfig.xml /dq en-US /o | Out-Null
  # One resource index for the one package (splitting by scale is for bundles).
  [xml] $cfg = Get-Content priconfig.xml
  $pack = $cfg.resources.SelectSingleNode('packaging')
  if ($pack) { [void] $cfg.resources.RemoveChild($pack) }
  $cfg.Save((Join-Path $dir 'priconfig.xml'))
  & $makepri new /pr . /cf priconfig.xml /mn AppxManifest.xml /of resources.pri /o | Out-Null
  if ($LASTEXITCODE) { throw 'makepri failed.' }
  Remove-Item priconfig.xml
} finally { Pop-Location }
& $makeappx.FullName pack /o /d $dir /p $Out
if ($LASTEXITCODE) { throw 'makeappx failed.' }
Remove-Item $dir -Recurse -Force
Write-Host "Built $Out"
