import 'dart:io';

import 'l10n.dart';
import 'scrcpy.dart';
import 'src/rust/api/engine.dart' as pb;

/// One line of the network diagnosis: what was checked, whether it passed, and what to try if it did not.
class NetCheck {
  const NetCheck(this.title, this.ok, this.hint);
  final String title;
  final bool ok;
  final String hint;
}

/// Desktop: should Alero try the USB cable on its own? Only when some paired phone has been offline for [grace]
/// and the cable is not already in use. (The caller polls adb at most every ~10 s, so this is also the rate limit.)
bool wantCable({
  required DateTime? offlineSince,
  required DateTime now,
  required bool cableActive,
  Duration grace = const Duration(seconds: 10),
}) =>
    offlineSince != null &&
    !cableActive &&
    now.difference(offlineSince) >= grace;

/// What the checks found; [reach] is null when the device could not even be tried (no known address).
class NetFacts {
  const NetFacts({
    required this.localIp,
    required this.port,
    required this.listening,
    required this.discoveryOn,
    required this.seen,
    required this.reach,
    required this.usb,
  });
  final String? localIp;
  final String port;
  final bool listening;
  final bool discoveryOn;
  final int seen;
  final Map<String, bool?> reach;

  /// Null when this build has no adb (phone, or no bundle): the line is left out.
  final bool? usb;
}

/// Pure: turns facts into the list shown to the user, each failure with one plain-language fix.
List<NetCheck> netChecks(NetFacts f) => [
  NetCheck(
    f.localIp == null ? tx('Sin red local') : tr('Red local: {}', [f.localIp]),
    f.localIp != null,
    tx('Conecta este dispositivo a una red Wi-Fi o Ethernet. Si usas VPN, prueba sin ella.'),
  ),
  NetCheck(
    tx('Alero escucha en su puerto'),
    f.listening,
    tr('Reinicia Alero. Si sigue igual, otro programa puede estar usando el puerto {}.', [f.port]),
  ),
  NetCheck(
    tx('Descubrimiento en la red'),
    f.discoveryOn,
    tx('El puerto UDP de descubrimiento está ocupado o bloqueado. Reinicia Alero y permítelo en el firewall.'),
  ),
  NetCheck(
    f.seen > 0 ? tr('Dispositivos a la vista: {}', [f.seen]) : tx('No se ve ningún dispositivo'),
    f.seen > 0,
    tx('Abre Alero en el otro dispositivo y comprueba que ambos están en la misma red. Algunos routers aíslan a los clientes (aislamiento AP o red de invitados) y hay VPN o subredes distintas que lo impiden.'),
  ),
  for (final e in f.reach.entries)
    NetCheck(
      e.value == true
          ? tr('{} responde', [e.key])
          : tr('{} no responde', [e.key]),
      e.value == true,
      e.value == null
          ? tx('Aún no se conoce su dirección. Abre Alero en ese dispositivo.')
          : tx('Si el router aísla a los clientes o es una red de invitados, no podrán verse. En Windows, permite Alero en el Firewall de Windows Defender para redes privadas. Comprueba que no hay VPN ni subredes distintas.'),
    ),
  if (f.usb != null)
    NetCheck(
      f.usb! ? tx('Teléfono disponible por cable USB') : tx('Sin teléfono por cable USB'),
      f.usb!,
      tx('Conecta el teléfono con el cable y activa «Depuración USB»: Alero conectará solo por el cable.'),
    ),
];

Future<bool> _tcp(String host, int port) async {
  try {
    (await Socket.connect(host, port, timeout: const Duration(seconds: 2))).destroy();
    return true;
  } catch (_) {
    return false;
  }
}

/// Runs the quick checks with what the Hub already knows (`diagnostics`, `peers`).
Future<List<NetCheck>> runNetChecks(List<String> diagnostics, List<pb.Peer> peers) async {
  String d(String p) => diagnostics.where((l) => l.startsWith(p)).firstOrNull?.substring(p.length).trim() ?? '';
  final ip = d('local address:');
  final port = d('listening on TCP');
  final paired = peers.where((p) => p.trusted).toList();
  final reach = <String, bool?>{};
  await Future.wait([
    for (final p in paired)
      () async {
        final i = p.addr.lastIndexOf(':');
        final n = i < 0 ? null : int.tryParse(p.addr.substring(i + 1));
        reach[p.name] = n == null ? null : await _tcp(p.addr.substring(0, i), n);
      }(),
  ]);
  bool? usb;
  if (Scrcpy.hasAdb) {
    try {
      usb = (await Scrcpy.devices()).any((s) => !s.contains(':'));
    } catch (_) {
      usb = false;
    }
  }
  return netChecks(NetFacts(
    localIp: ip.isEmpty || ip.startsWith('none') ? null : ip,
    port: port,
    listening: int.tryParse(port) != null && await _tcp('127.0.0.1', int.parse(port)),
    discoveryOn: diagnostics.any((l) => l.startsWith('discovery on')),
    seen: peers.length,
    reach: reach,
    usb: usb,
  ));
}
