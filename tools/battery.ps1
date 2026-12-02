# Measures Alero's battery use on an Android phone with Android's own accounting (batterystats).
#   pwsh tools/battery.ps1 start    # clears the counters; unplug the phone and use it normally
#   pwsh tools/battery.ps1          # later: Alero's mAh since then, per day and as % of the battery
# Over wireless debugging the phone stays unplugged; on a USB cable, Android counts nothing while it charges.
[CmdletBinding()]
param(
    [ValidateSet('report', 'start')][string]$Action = 'report',
    [string]$Device = '',
    [string]$Package = 'dev.alero.app',
    [string]$Adb = ''
)
$ErrorActionPreference = 'Stop'
if (!$Adb) {
    $Adb = @("$env:LOCALAPPDATA\Programs\Alero\scrcpy\adb.exe", '/opt/alero/scrcpy/adb', 'adb') |
        Where-Object { Get-Command $_ -ErrorAction SilentlyContinue } | Select-Object -First 1
}
if (!$Adb) { throw 'adb not found: pass -Adb <path>.' }
$target = if ($Device) { @('-s', $Device) } else { @() }
function Invoke-Adb([string[]]$Arguments) {
    $out = & $Adb @target @Arguments
    if ($LASTEXITCODE -ne 0) { throw "adb $($Arguments -join ' ') failed ($LASTEXITCODE)" }
    $out
}

if ($Action -eq 'start') {
    Invoke-Adb @('shell', 'dumpsys', 'batterystats', '--reset') | Out-Null
    "Counters cleared at $(Get-Date -Format 'yyyy-MM-dd HH:mm'). Use the phone normally (unplugged) and run this again in a few hours, ideally 24."
    return
}

$uid = [regex]::Match((Invoke-Adb @('shell', 'cmd', 'package', 'list', 'packages', '-U', $Package)) -join "`n", 'uid:(\d+)').Groups[1].Value
if (!$uid) { throw "$Package is not installed." }
# Android names app uid 10494 as u0a494 in its report.
$name = 'u0a' + ([int]$uid - 10000)
$stats = (Invoke-Adb @('shell', 'dumpsys', 'batterystats', '--charged', $Package)) -join "`n"

$mah = [regex]::Match($stats, "(?m)^\s*UID $name`:\s*([\d.]+)").Groups[1].Value
$capacity = [regex]::Match($stats, 'Capacity:\s*(\d+)').Groups[1].Value
$time = [regex]::Match($stats, 'Time on battery:\s*([^(]+)\(').Groups[1].Value.Trim()
if (!$time) { throw 'Android has not counted any time on battery yet: unplug the phone.' }
$hours = 0.0
foreach ($m in [regex]::Matches($time, '(\d+)(d|h|m|s)\b')) {
    $hours += [double]$m.Groups[1].Value * @{ d = 24; h = 1; m = 1 / 60; s = 1 / 3600 }[$m.Groups[2].Value]
}
$used = if ($mah) { [double]::Parse($mah, [Globalization.CultureInfo]::InvariantCulture) } else { 0.0 }
$perDay = if ($hours -gt 0) { $used * 24 / $hours } else { 0 }
$share = if ($capacity) { 100 * $perDay / [double]$capacity } else { $null }

[pscustomobject]@{
    Phone        = (Invoke-Adb @('shell', 'getprop', 'ro.product.model')) -join ''
    Android      = (Invoke-Adb @('shell', 'getprop', 'ro.build.version.release')) -join ''
    OnBattery    = $time
    AleroMah     = [math]::Round($used, 1)
    MahPerDay    = [math]::Round($perDay, 1)
    BatteryMah   = $capacity
    PercentPerDay = if ($null -ne $share) { [math]::Round($share, 2) } else { 'unknown' }
} | Format-List
if ($hours -lt 6) { 'Less than 6 h on battery: the per-day figure is a rough extrapolation.' }
