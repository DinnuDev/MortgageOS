# Wraps the built Windows app in an MSIX package for the Microsoft Store, then installs and starts it once.
# Usage: pwsh src-tauri/msix/build.ps1 -Build <number that grows with every build> [-Test]
# The package is unsigned on purpose: Microsoft signs it after the Store review.
param([Parameter(Mandatory)][int]$Build, [switch]$Test)
$ErrorActionPreference = 'Stop'
$tauri = Split-Path $PSScriptRoot
$root = Split-Path $tauri
$conf = Get-Content "$tauri/tauri.conf.json" -Raw | ConvertFrom-Json
$store = Get-Content "$PSScriptRoot/store.json" -Raw | ConvertFrom-Json
function Xml($s) { [Security.SecurityElement]::Escape($s) }

# The Store refuses versions that start with 0, wants 0 last, and needs each upload to be higher than the one before.
$v = [version]$conf.version
$version = "$($v.Major + 1).$($v.Minor).$Build.0"

$out = "$root/target/release/bundle/msix"
$stage = "$out/stage"
if (Test-Path $out) { Remove-Item $out -Recurse -Force }
New-Item "$stage/Assets" -ItemType Directory -Force | Out-Null
Copy-Item "$root/target/release/mortgageos.exe" $stage
foreach ($i in 'StoreLogo', 'Square44x44Logo', 'Square150x150Logo') { Copy-Item "$tauri/icons/$i.png" "$stage/Assets" }

@"
<?xml version="1.0" encoding="utf-8"?>
<Package xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10"
         xmlns:uap="http://schemas.microsoft.com/appx/manifest/uap/windows10"
         xmlns:rescap="http://schemas.microsoft.com/appx/manifest/foundation/windows10/restrictedcapabilities"
         IgnorableNamespaces="uap rescap">
  <Identity Name="$(Xml $store.identityName)" Publisher="$(Xml $store.publisher)" Version="$version" ProcessorArchitecture="x64" />
  <Properties>
    <DisplayName>$(Xml $conf.productName)</DisplayName>
    <PublisherDisplayName>$(Xml $store.publisherDisplayName)</PublisherDisplayName>
    <Logo>Assets\StoreLogo.png</Logo>
  </Properties>
  <Dependencies>
    <TargetDeviceFamily Name="Windows.Desktop" MinVersion="10.0.19041.0" MaxVersionTested="10.0.26100.0" />
  </Dependencies>
  <Resources><Resource Language="en-us" /></Resources>
  <Applications>
    <Application Id="MortgageOS" Executable="mortgageos.exe" EntryPoint="Windows.FullTrustApplication">
      <uap:VisualElements DisplayName="$(Xml $conf.productName)" Description="$(Xml $conf.bundle.shortDescription)"
        BackgroundColor="transparent" Square150x150Logo="Assets\Square150x150Logo.png" Square44x44Logo="Assets\Square44x44Logo.png" />
    </Application>
  </Applications>
  <Capabilities><rescap:Capability Name="runFullTrust" /></Capabilities>
</Package>
"@ | Set-Content "$stage/AppxManifest.xml" -Encoding utf8

$makeappx = Get-ChildItem "${env:ProgramFiles(x86)}/Windows Kits/10/bin/*/x64/makeappx.exe" |
  Sort-Object { [version]$_.Directory.Parent.Name } | Select-Object -Last 1
if (-not $makeappx) { throw 'makeappx.exe is missing. Install the Windows SDK.' }
$msix = "$out/$($conf.productName)_${version}_x64.msix"
& $makeappx.FullName pack /o /d $stage /p $msix
if ($LASTEXITCODE) { throw "makeappx failed with code $LASTEXITCODE" }

if ($Test) {
  # Registering the unpacked folder needs developer mode instead of a signature.
  $key = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\AppModelUnlock'
  New-Item $key -Force | Out-Null
  Set-ItemProperty $key AllowDevelopmentWithoutDevLicense 1 -Type DWord
  Add-AppxPackage -Register "$stage/AppxManifest.xml"
  $pkg = Get-AppxPackage $store.identityName
  if (-not $pkg) { throw 'The package did not install.' }
  try {
    Start-Process explorer.exe "shell:AppsFolder\$($pkg.PackageFamilyName)!MortgageOS"
    $app = $null
    foreach ($n in 1..30) {
      Start-Sleep 2
      $app = Get-Process mortgageos -ErrorAction SilentlyContinue
      if ($app -and $app.MainWindowTitle) { break }
    }
    if (-not $app) { throw 'The installed app did not start.' }
    Start-Sleep 10
    $app.Refresh()
    if ($app.HasExited) { throw 'The installed app closed by itself.' }
    if (-not $app.MainWindowTitle) { throw 'The installed app opened no window.' }
    "Started from $($app.Path) with window '$($app.MainWindowTitle)' as version $($pkg.Version)"
  } finally {
    Get-Process mortgageos -ErrorAction SilentlyContinue | Stop-Process -Force
    Remove-AppxPackage $pkg.PackageFullName
  }
}
Remove-Item $stage -Recurse -Force
if ("$($store.identityName) $($store.publisherDisplayName)" -match 'PLACEHOLDER') {
  '::warning::src-tauri/msix/store.json still has placeholder IDs, so the Store will refuse this package.'
}
