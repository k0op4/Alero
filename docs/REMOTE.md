# Using Alero away from home, without a cloud

Alero talks directly between your devices. It has no server of its own, so outside your home network it needs a
private network between them. [Tailscale](https://tailscale.com) (free for personal use) or your own
[WireGuard](https://www.wireguard.com) VPN gives each device a fixed address that works from anywhere; Alero's
traffic stays end-to-end encrypted with its own TLS on top of the VPN's encryption.

Pair the devices at home first, as usual. Then:

## Tailscale

1. Install Tailscale on the computer and on the phone and sign in to the same account on both.
2. On the computer, find its Tailscale address: the Tailscale tray icon, or `tailscale ip -4`. It starts with `100.`.
3. On the phone, open Alero → **Dispositivos**, type that address in **Dirección IP del otro dispositivo** and tap
   **Emparejar**. The devices already trust each other, so this only adds a new route; nothing asks to pair again.
4. Alero reconnects by itself to that address while you are away.

Alero keeps one address per device, the last one that worked. Back home it switches to the Wi-Fi address on its
own; when you leave again, type the `100.` address once more.

Connecting the other way round (from the computer to the phone) also works: type the phone's `100.` address
followed by `:41421`, the port the phone listens on (the computer listens on `41420`, the default).

## WireGuard

Same steps with the addresses of your WireGuard network (for example `10.0.0.2`). The VPN must let the devices
reach each other on TCP ports `41420` (computer) and `41421` (phone).

## What to expect

- Automatic discovery uses local broadcasts, which do not cross a VPN: the connection over it starts from the
  address typed by hand.
- Everything works as at home, but large files and the screen go as fast as the slowest link (mobile data upload).
- **Windows Firewall:** the installer's "Permitir Alero en el Firewall de Windows" option allows every network
  type, the VPN included. Without it, allow `alero_daemon.exe` for private networks.
- **Phone battery:** Alero keeps one connection open, as at home. Tailscale itself adds a little; see
  [BATTERY.md](BATTERY.md) to measure your own phone.
