<div align="center">

<img src="branding/alero_icon.svg" width="96" alt="Alero">

# Alero

### Your phone and PC, connected.

Your Android phone and your Windows or Linux PC, connected over your local network or a USB cable.<br>
No account, no cloud, no servers.

<a href="https://github.com/k0op4/Alero/releases/latest"><img src="https://img.shields.io/badge/Download%20Alero-8B5CF6?style=for-the-badge&logo=github&logoColor=white" alt="Download Alero"></a>
<a href="CHANGELOG.md"><img src="https://img.shields.io/badge/Changelog-4B5563?style=for-the-badge" alt="Changelog"></a>

<img src="https://img.shields.io/badge/Android-8.0%2B-3DDC84?logo=android&logoColor=black" alt="Android 8.0+">
<img src="https://img.shields.io/badge/Windows-x64-0078D4?logo=windows&logoColor=white" alt="Windows x64">
<img src="https://img.shields.io/badge/Linux-x64-FCC624?logo=linux&logoColor=black" alt="Linux x64">
<img src="https://img.shields.io/badge/license-GPL--3.0--or--later-blue" alt="GPL-3.0-or-later">

<p align="center">
<img src="fastlane/metadata/android/en-US/images/phoneScreenshots/1.png" width="18%" alt="Home">
<img src="fastlane/metadata/android/en-US/images/phoneScreenshots/2.png" width="18%" alt="Computer files">
<img src="fastlane/metadata/android/en-US/images/phoneScreenshots/3.png" width="18%" alt="Alero Vault">
<img src="fastlane/metadata/android/en-US/images/phoneScreenshots/4.png" width="18%" alt="Light theme">
<img src="fastlane/metadata/android/en-US/images/phoneScreenshots/5.png" width="18%" alt="Devices">
</p>

[Features](#features) · [Island](#alero-island) · [Download](https://github.com/k0op4/Alero/releases/latest)

</div>

[![Checks](https://github.com/k0op4/Alero/actions/workflows/ci.yml/badge.svg)](https://github.com/k0op4/Alero/actions/workflows/ci.yml)
[![Packages](https://github.com/k0op4/Alero/actions/workflows/packages.yml/badge.svg)](https://github.com/k0op4/Alero/actions/workflows/packages.yml)

## Features

| From the computer | From the phone |
| --- | --- |
| Send files and folders, with resumable transfers | Send files and share from any app |
| Browse, rename and delete the phone's files | Browse the folders the computer shares |
| Notifications with replies, SMS and calls | Touchpad, keyboard and media keys for the computer |
| Phone screen, camera, webcam and screen recording (scrcpy) | The computer's screen, live, with its pointer |
| Quick controls: Do Not Disturb, torch, volume, find my phone | |
| Shared clipboard | Shared clipboard |

Devices pair once with a code or a QR and then talk over mutually authenticated TLS. Nothing passes through a server.

## Material 3 Expressive

On Android you can use Alero’s own identity or the Material 3 Expressive tonal palette, taken from the wallpaper or from a color you pick.

## Alero Island

An island at the top of the computer’s screen: music with lyrics, notifications, calls, transfers, controls and system status.

## Use

1. Install the Android ARM64 APK and the Windows x64 installer from the same release. The installer program itself is 32-bit (Inno Setup); it installs the 64-bit app. Windows 11 on ARM runs it through x64 emulation; native ARM64 and 32-bit x86 builds are not available.
2. Open Alero on both devices, use the same Wi-Fi network and pair them in **Dispositivos**. Alternatively, scan the computer's QR code.
3. Allow remote control on Windows and grant only the phone permissions needed for the features you use.

The interface is in Spanish and English (Settings → Appearance → Language; "System" follows the device).

### Linux

Each release has four Linux x86_64 packages (glibc 2.35 or later: Debian 12, Ubuntu 22.04, Fedora and newer), for KDE Plasma and other desktops, on X11 or Wayland. All of them include `scrcpy` and `adb` (pinned version, checked by hash), so nothing else has to be installed to mirror and use the phone.

| Package | For | Install |
| --- | --- | --- |
| `Alero-<version>-linux-amd64.deb` | Debian, Ubuntu, Mint | `sudo apt install ./Alero-<version>-linux-amd64.deb` |
| `Alero-<version>-linux-x86_64.rpm` | Fedora, openSUSE | `sudo dnf install ./Alero-<version>-linux-x86_64.rpm` (openSUSE: `sudo zypper install ./...rpm`) |
| `Alero-<version>-linux-x86_64.AppImage` | any distribution | `chmod +x` the file and run it |
| `Alero-<version>-linux-x86_64.tar.gz` | portable, no root | unpack and run `./alero`; `INSTALL.txt` explains the udev rule and the menu entry |

The `.deb` and `.rpm` pull GTK 3, the appindicator library for the tray icon, D-Bus, `libxdo` and `wl-clipboard` or `xclip`, and install the udev rule below. The AppImage and the tarball need those libraries from the system and cannot install the udev rule (an AppImage cannot touch `/etc` or `/usr`): see the next paragraph. The AppImage needs FUSE 2 (`libfuse2`) or runs with `--appimage-extract-and-run`, and runs from a copy in `~/.local/share/alero`. GNOME needs the *AppIndicator* extension to show the tray icon; on Linux the tray menu opens on any click. There is no Flatpak or Snap: their sandbox blocks `/dev/uinput` (remote control) and `adb`.

What the phone can do to the computer depends on the session, and Alero shows only what works:

| | X11 | Wayland |
| --- | --- | --- |
| Mouse and keyboard | `/dev/uinput`, or XTest without it | `/dev/uinput` |
| Typing text | `xdotool` | pasted with Ctrl+V through `wl-copy` (replaces the clipboard; not in terminals) |
| Screen | Xlib, with the pointer drawn by the phone | `spectacle` (KDE), `grim` (wlroots) or `gnome-screenshot`: a frame or two per second, no pointer |
| Media, volume, notifications, battery, lock and sleep | MPRIS, `pactl`, D-Bus, `/sys`, `loginctl`, `systemctl` | same |

The mouse and keyboard need write access to `/dev/uinput`. The `.deb` and `.rpm` install a udev rule that gives it to the user at the console and loads the `uinput` module, so one login after installing is enough. With the AppImage, the tarball, or over SSH, copy `packaging/linux/70-alero-uinput.rules` to `/etc/udev/rules.d/` and `packaging/linux/alero-uinput.conf` to `/etc/modules-load.d/`, then add yourself to the `input` group (`sudo usermod -aG input "$USER"`) and log in again. Optional helpers: `xdotool`, `pulseaudio-utils` (volume), `curl` (album covers).

Not available on Linux yet: Alero Vault and the OBS webcam. Build it yourself with `tools/build-linux.sh` (needs the packages listed at the top of that script).

### Controlling the computer from the phone

The touchpad moves with one finger and scrolls with two. Tap twice and keep the second touch down to drag or select. The left and right buttons stay selected until tapped again. The keyboard button opens text input and shortcuts.

### Using the phone from the computer

**Acceso remoto** opens the phone's screen in a window with [scrcpy](https://github.com/Genymobile/scrcpy) over USB debugging or wireless debugging, which the phone's owner authorises on the phone. The same page opens the phone's camera in a window, turns it into a webcam through OBS Studio, and records the screen to a video file.

### Away from home, and when Wi-Fi fails

Alero has no server. Outside your network, put both devices on a private VPN such as Tailscale or WireGuard and connect once by address: see [docs/REMOTE.md](docs/REMOTE.md). On the computer, when a paired phone stays offline and is plugged in with USB debugging allowed, Alero switches to the cable by itself. **Dispositivos → Diagnóstico de red** checks the usual causes (firewall, a router that isolates its clients, a different network) and says what to change.

### Battery

Alero's background connection costs about 0.7 % of a Pixel 9a's battery a day, measured with Android's own accounting. Figures and how to measure your phone: [docs/BATTERY.md](docs/BATTERY.md).

### Files and privacy

The file browser's Music section excludes audio lasting 5 seconds or less, ringtones, notification sounds and alarms. **All folders** requires Android's special shared-storage permission. Private app data remains inaccessible. Click a completed transfer to open it with the system's associated application.

Android's optional **Security** setting unlocks the app with the system fingerprint or device PIN. Alero never stores the PIN or biometric data.

### Command line and automation

`alero-cli` drives the running Alero (the tray icon must be there). On Windows it is next to `alero.exe` (`%LOCALAPPDATA%\Programs\Alero\alero-cli.exe` by default; the installer does not touch `PATH`); the Linux packages install `/usr/bin/alero-cli`.

```powershell
$cli = "$env:LOCALAPPDATA\Programs\Alero\alero-cli.exe"
& $cli devices                                    # id, name, state of paired devices
& $cli send .\report.pdf .\a.png --to Pixel
```

```bash
alero-cli devices
alero-cli send report.pdf photo.jpg --to Pixel   # without --to: the only connected device
alero-cli watch | jq -c 'select(.event.type == "TransferFinished")'   # events as JSON lines
```

`send` prints progress, waits for each file and exits with 1 if any fails. `ALERO_DATA` overrides the data folder (Windows `%APPDATA%\Alero\Alero\pb`, Linux `~/.local/share/dev.alero.app/pb`).

**Hooks.** If the folder `hooks/` inside that data folder has a file called `on-file-received` (Windows: `.ps1`, `.cmd`, `.bat` or `.exe`; Linux: `.sh` or an executable with no extension), Alero runs it when a file from another device has been saved, with two arguments: the saved path and the sender's name. It runs in the background without a window, is stopped after 60 seconds, and failures are written to `hooks.log` in the data folder. Nothing runs unless you create the file. The arguments come from another device: use them as data (quote `"$1"` in shell, use `param($Path, $From)` in PowerShell), never paste them into a command line. Phone SMS are not offered as hooks: the computer only sees them while the window asks the phone for them.

## Build

See the [build guide](docs/BUILD.md) for prerequisites, commands and the source layout.

Development and tests take place in a private repository. Packages are built and signed by this repository's release workflow when a version tag is pushed, and are published as a draft release that is tested before it is made public.

## Signing and limitations

The Android builds keep one signing identity so each release updates the previous one. It is not a production certificate. Google Play Protect may block APKs downloaded from GitHub because the app declares sensitive capabilities (notification access, SMS), even when the APK is signed correctly; see [Play Protect's developer guidance](https://developers.google.com/android/play-protect/warning-dev-guidance). The Windows installer has no commercial Authenticode signature.

The Linux packages are not signed. All supported packages must be built and verified before a public release.

## Security

Please report vulnerabilities privately: see [SECURITY.md](SECURITY.md).

## License

GNU GPL-3.0-or-later. See [LICENSE](LICENSE). Third-party components retain their own licenses.
