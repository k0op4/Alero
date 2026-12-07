<#
Gives the installed alero_daemon.exe a package identity, which Windows requires to read its notifications.

  -Build    makes and signs Alero-identity.msix (and Alero-identity.cer) in -OutputDirectory. Needs the Windows SDK.
            -Thumbprint picks a certificate of Cert:\CurrentUser\My; -NewCertificate makes a self-signed one, for
            this computer only: every other one would have to trust it too.
  -Trust    trusts Alero-identity.cer for app packages on this computer. Needs administrator; undo with -Untrust.
  -Install  registers the package for the current user, pointing at -AleroDirectory.
  -Remove   takes it away. Alero keeps working without it.
#>
[CmdletBinding()]
param(
    [switch]$Build, [switch]$NewCertificate, [switch]$Trust, [switch]$Untrust, [switch]$Install, [switch]$Remove,
    [string]$Thumbprint = '',
    [string]$OutputDirectory = (Join-Path $PSScriptRoot '..\dist\identity'),
    [string]$AleroDirectory = (Join-Path $env:LOCALAPPDATA 'Programs\Alero')
)
$ErrorActionPreference = 'Stop'
$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$OutputDirectory = [IO.Path]::GetFullPath($OutputDirectory)
$msix = Join-Path $OutputDirectory 'Alero-identity.msix'
$cer = Join-Path $OutputDirectory 'Alero-identity.cer'

function Find-Sdk([string]$Name) {
    $f = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\$Name" -ErrorAction SilentlyContinue | Sort-Object FullName | Select-Object -Last 1
    if (!$f) { throw "$Name not found: install the Windows SDK." }
    $f.FullName
}

if ($Build) {
    if ($NewCertificate) {
        $cert = New-SelfSignedCertificate -Type Custom -Subject 'CN=Alero' -FriendlyName 'Alero identity (this computer)' -KeyUsage DigitalSignature `
            -KeyExportPolicy NonExportable -CertStoreLocation Cert:\CurrentUser\My -NotAfter (Get-Date).AddYears(3) `
            -TextExtension @('2.5.29.37={text}1.3.6.1.5.5.7.3.3', '2.5.29.19={text}')
    } elseif ($Thumbprint) {
        $cert = Get-Item "Cert:\CurrentUser\My\$Thumbprint"
    } else { throw 'Pass -Thumbprint or -NewCertificate.' }
    # The exe names its publisher (daemon/build.rs): another one would never match.
    if ($cert.Subject -ne 'CN=Alero') { throw "The certificate's subject must be CN=Alero (see daemon/build.rs)." }
    $version = ((Get-Content (Join-Path $root 'app\pubspec.yaml') | Where-Object { $_ -match '^version:' } | Select-Object -First 1) -replace '^version:\s*', '').Split('+')[0].Trim()
    $work = Join-Path ([IO.Path]::GetTempPath()) ('alero-identity-' + [guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Force -Path (Join-Path $work 'icons'), $OutputDirectory | Out-Null
    try {
        foreach ($size in 48, 144) { Copy-Item (Join-Path $root "packaging\linux\icons\$size.png") (Join-Path $work 'icons') }
        $xml = [IO.File]::ReadAllText((Join-Path $root 'packaging\windows-identity\AppxManifest.xml')).Replace('@VERSION@', $version)
        [IO.File]::WriteAllText((Join-Path $work 'AppxManifest.xml'), $xml, [Text.UTF8Encoding]::new($false))
        # /nv: the exe is outside the package, on purpose.
        $log = & (Find-Sdk 'makeappx.exe') pack /o /nv /d $work /p $msix
        if ($LASTEXITCODE -ne 0) { throw "makeappx failed ($LASTEXITCODE): $log" }
        & (Find-Sdk 'signtool.exe') sign /q /fd SHA256 /sha1 $cert.Thumbprint $msix
        if ($LASTEXITCODE -ne 0) { throw "signtool failed ($LASTEXITCODE)" }
        Export-Certificate -Cert $cert -FilePath $cer | Out-Null
    } finally { Remove-Item -LiteralPath $work -Recurse -Force }
    Write-Output "PACKAGE=$msix"
    Write-Output "THUMBPRINT=$($cert.Thumbprint)"
}
if ($Trust) {
    $trusting = [Security.Cryptography.X509Certificates.X509Certificate2]::new($cer)
    Write-Output "Trusting $($trusting.Subject), thumbprint $($trusting.Thumbprint) (compare with the THUMBPRINT of -Build)"
    Import-Certificate -FilePath $cer -CertStoreLocation Cert:\LocalMachine\TrustedPeople | Out-Null
}
if ($Untrust) {
    $mine = [Security.Cryptography.X509Certificates.X509Certificate2]::new($cer).Thumbprint
    Remove-Item "Cert:\LocalMachine\TrustedPeople\$mine"
}
if ($Install) {
    if (!(Test-Path (Join-Path $AleroDirectory 'alero_daemon.exe'))) { throw "alero_daemon.exe is not in $AleroDirectory" }
    Add-AppxPackage -Path $msix -ExternalLocation $AleroDirectory -ForceUpdateFromAnyVersion
    Get-AppxPackage Alero.Desktop | Select-Object Name, Version, Status, PackageFamilyName
}
if ($Remove) { Get-AppxPackage Alero.Desktop | Remove-AppxPackage }
