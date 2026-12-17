<#
  Builds the Microsoft Store package, dist\MuteSense.msix, from the release exe.

    .\msix\pack.ps1              build target\release\mutesense.exe first, then run this
    .\msix\pack.ps1 -Register    install it on this PC for testing instead of packing
                                 (needs Developer Mode: Settings > System > For developers)

  The Store signs the package itself, so nothing here needs a certificate.
#>
param(
    [string]$Exe = "target\release\mutesense.exe",
    [string]$Out = "dist",
    [switch]$Register
)
$ErrorActionPreference = "Stop"
Set-Location (Split-Path $PSScriptRoot -Parent)

# Store versions have four parts and the last one must be 0: 1.1.0 -> 1.1.0.0
$m = (Select-String -Path Cargo.toml -Pattern '^version = "(\d+)\.(\d+)\.(\d+)' | Select-Object -First 1).Matches[0]
$version = "{0}.{1}.{2}.0" -f $m.Groups[1].Value, $m.Groups[2].Value, $m.Groups[3].Value

$layout = Join-Path $Out "msix-layout"
Remove-Item -Recurse -Force $layout -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force (Join-Path $layout "Assets") | Out-Null
Copy-Item $Exe (Join-Path $layout "MuteSense.exe")
Copy-Item "msix\Assets\*.png" (Join-Path $layout "Assets")
(Get-Content "msix\AppxManifest.xml" -Raw).Replace("@VERSION@", $version) |
    Set-Content (Join-Path $layout "AppxManifest.xml") -Encoding utf8

# The Windows SDK tools (makepri, makeappx)
$sdk = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\makeappx.exe" -ErrorAction SilentlyContinue |
    Sort-Object FullName -Descending | Select-Object -First 1
if (-not $sdk) { throw "makeappx.exe not found: install the Windows SDK." }
$makepri = Join-Path $sdk.DirectoryName "makepri.exe"

# resources.pri lets Windows pick the icon size it needs (targetsize-16 ... 256). The
# "unplated" icons are drawn as they are on the taskbar, without an accent-colour square behind.
$priconfig = Join-Path $Out "priconfig.xml"
& $makepri createconfig /cf $priconfig /dq en-US /pv 10.0.0 /o | Out-Null
if ($LASTEXITCODE -ne 0) { throw "makepri createconfig failed" }
& $makepri new /pr $layout /cf $priconfig /mn (Join-Path $layout "AppxManifest.xml") /of (Join-Path $layout "resources.pri") /o | Out-Null
if ($LASTEXITCODE -ne 0) { throw "makepri new failed" }
Remove-Item $priconfig

if ($Register) {
    Add-AppxPackage -Register (Resolve-Path (Join-Path $layout "AppxManifest.xml"))
    Write-Host "Installed MuteSense $version for testing. Find it in the Start menu."
    Write-Host "Remove it later in Settings > Apps, or: Get-AppxPackage MohammedIB.MuteSense | Remove-AppxPackage"
    return
}

& $sdk.FullName pack /d $layout /p (Join-Path $Out "MuteSense.msix") /o
if ($LASTEXITCODE -ne 0) { throw "makeappx failed" }
Write-Host "Made $Out\MuteSense.msix (version $version)"
