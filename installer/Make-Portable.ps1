# Builds dist\Hearth-Portable-<version>.zip: the home screen on its own,
# with no installer and no session manager. The version comes from
# hearth.iss. Run after `cargo build --release --workspace`.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$iss = [IO.File]::ReadAllText((Join-Path $PSScriptRoot 'hearth.iss'), [Text.Encoding]::UTF8)
if ($iss -notmatch '#define AppVersion "([^"]+)"') { throw 'AppVersion not found in hearth.iss' }
$version = $Matches[1]

$stage = Join-Path $env:TEMP "Hearth-Portable-$version"
if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
New-Item -ItemType Directory $stage | Out-Null
# Not "Hearth.exe": that name is the session manager's (Windows ignores case).
Copy-Item (Join-Path $root 'target\release\hearth-home.exe') (Join-Path $stage 'Hearth Portable.exe')
$readme = @"
Hearth Portable $version

The Hearth home screen on its own: run "Hearth Portable.exe".
Nothing is installed and nothing in Windows is changed to run it.

Compared with the installed version:
- It does not start at sign-in, cover the desktop or hide the taskbar.
- Menu > "Minimize to desktop" minimises it; the Xbox button brings it back.
- Menu > "Quit Hearth" closes it.
- Desktop switching (Slide) is not available.
- HDR calibration appears only if the installed version has set it up.

Settings, art and logs are kept in %LOCALAPPDATA%\Hearth (shared with an
installed copy). Delete that folder to remove every trace.
"@
[IO.File]::WriteAllText((Join-Path $stage 'README.txt'), $readme.Replace("`n", "`r`n"), (New-Object Text.UTF8Encoding $false))

$zip = Join-Path $root "dist\Hearth-Portable-$version.zip"
if (Test-Path $zip) { Remove-Item $zip -Force }
Compress-Archive -Path (Join-Path $stage '*') -DestinationPath $zip
Remove-Item $stage -Recurse -Force
Get-Item $zip
