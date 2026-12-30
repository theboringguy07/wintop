param(
    [Parameter(Mandatory)][string]$Version,
    [Parameter(Mandatory)][string]$Tag,
    [Parameter(Mandatory)][string]$Repository,
    [Parameter(Mandatory)][string]$Executable,
    [Parameter(Mandatory)][string]$OutputDirectory
)

$ErrorActionPreference = 'Stop'
$id = 'theboringguy07.wintop'
$url = "https://github.com/$Repository"
$hash = (Get-FileHash -LiteralPath $Executable -Algorithm SHA256).Hash
$asset = [Uri]::EscapeDataString($Tag)
New-Item -ItemType Directory -Path $OutputDirectory -Force | Out-Null
$manifest = Join-Path $OutputDirectory "$id.yaml"
@"
# yaml-language-server: `$schema=https://aka.ms/winget-manifest.singleton.1.10.0.schema.json
PackageIdentifier: $id
PackageVersion: '$Version'
PackageLocale: en-US
Publisher: theboringguy07
PublisherUrl: https://github.com/theboringguy07
PackageName: wintop
PackageUrl: $url
License: MIT
LicenseUrl: $url/blob/$asset/LICENSE
ShortDescription: An interactive Windows process monitor for the terminal.
Moniker: wintop
Installers:
  - Architecture: x64
    InstallerType: portable
    Commands:
      - wintop
    InstallerUrl: $url/releases/download/$asset/wintop.exe
    InstallerSha256: $hash
ManifestType: singleton
ManifestVersion: 1.10.0
"@ | Set-Content -LiteralPath $manifest -Encoding utf8NoBOM
