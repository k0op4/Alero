# Battery use on the phone

Alero keeps a connection to the computer open in the background (a foreground service with a notification). What
that costs is measured with Android's own accounting (`batterystats`), which attributes energy to each app, and
the figures are published here so anyone can check them.

## Measured

| Date | Phone | Android | Time on battery | Alero | Per day | Battery per day |
| --- | --- | --- | --- | --- | --- | --- |
| 2026-12-02 | Pixel 9a (5005 mAh) | 17 | 10 h 47 min | 15.1 mAh | 33.6 mAh | 0.67 % |

The first row is a development day (connected to a Windows PC over Wi-Fi, notifications, music, several
reinstalls) rather than a clean idle day; it will be replaced by a full 24 h measurement.

## Measure your own phone

Requires `adb` (Alero's Windows and Linux packages include it) and USB or wireless debugging on the phone.
Wireless debugging is better: Android does not count anything while the phone charges from the cable.

```powershell
pwsh tools/battery.ps1 start      # clears Android's counters; then unplug the phone and use it normally
pwsh tools/battery.ps1            # hours later (ideally 24): Alero's mAh, per day and as % of the battery
```

With more than one device connected, add `-Device <serial or ip:port>` (see `adb devices`). Please open an issue
with your result and phone model to add it to the table.
