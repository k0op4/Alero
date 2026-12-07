import 'dart:async';
import 'dart:math';

import 'package:flutter/material.dart' hide Icon, Text;
import 'package:fluentui_system_icons/fluentui_system_icons.dart';

import '../hub.dart';
import '../phone_adb.dart';
import '../phone_control.dart';
import '../scrcpy.dart';
import '../src/rust/api/engine.dart' as pb;
import 'qr.dart';
import 'theme.dart';
import 'widgets.dart';
import 'icon.dart';
import '../l10n.dart';
import 'expressive.dart';
import 'qollqe_motion.dart';
import 'settings.dart' show AleroSegments;

/// The ADB controls of Dispositivos.
/// This does not pair/unpair Alero's TLS engine; it only selects an authorised
/// Android Debug Bridge transport for features implemented through scrcpy.
class AdbConnectionPanel extends StatefulWidget {
  const AdbConnectionPanel({super.key, required this.hub, this.phone});

  final Hub hub;
  final pb.Peer? phone;

  @override
  State<AdbConnectionPanel> createState() => _AdbConnectionPanelState();
}

class _AdbConnectionPanelState extends State<AdbConnectionPanel> {
  bool _busy = false;
  String? _message;

  Future<void> _usb() async {
    if (!Scrcpy.hasAdb) {
      setState(
        () => _message = 'adb no está instalado en este ordenador (en Debian: sudo apt install adb).',
      );
      return;
    }
    setState(() => _busy = true);
    try {
      final all = (await Scrcpy.list()).where((d) => !d.wifi).toList();
      final ready = all.where((d) => d.ready).toList();
      if (ready.isEmpty) {
        throw StateError(
          all.any((d) => d.unauthorized)
              ? 'Autoriza la depuración USB desde la pantalla del teléfono.'
              : 'No se detecta ningún teléfono USB autorizado. Revisa el cable y la depuración USB.',
        );
      }
      final model = widget.phone == null
          ? ''
          : widget.hub.info[widget.phone!.id]?.model.toLowerCase().replaceAll(
                  ' ',
                  '_',
                ) ??
                '';
      final match = ready
          .where(
            (d) =>
                model.isNotEmpty &&
                d.model.toLowerCase().replaceAll(' ', '_') == model,
          )
          .toList();
      final choices = match.isNotEmpty ? match : ready;
      AdbDevice? selected;
      if (choices.length == 1) {
        selected = choices.first;
      } else if (mounted) {
        selected = await showAleroDialog<AdbDevice>(
          context: context,
          builder: (ctx) => AlertDialog(
            title: const Text('Selecciona el teléfono USB'),
            content: Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                for (final device in choices)
                  ListTile(
                    title: Text(device.name),
                    subtitle: Text(device.serial),
                    onTap: () => Navigator.of(ctx).pop(device),
                  ),
              ],
            ),
            actions: [
              TextButton(
                onPressed: () => Navigator.of(ctx).pop(),
                child: const Text('Cancelar'),
              ),
            ],
          ),
        );
      }
      if (selected == null) return;
      if (widget.phone != null) {
        PhoneAdb.choose(widget.phone!.id, selected.serial);
      }
      if (mounted) {
        setState(
          () =>
              _message = tr('Depuración USB autorizada: {}.', [selected!.name]),
        );
      }
    } catch (e) {
      if (mounted) {
        setState(
          () => _message = e is StateError
              ? e.message
              : 'No se pudo consultar adb por USB.',
        );
      }
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _wireless() async {
    if (!Scrcpy.hasAdb) {
      setState(
        () => _message = 'adb no está instalado en este ordenador (en Debian: sudo apt install adb).',
      );
      return;
    }
    final serial = await showAleroDialog<String>(
      context: context,
      builder: (_) => const _WirelessDialog(),
    );
    if (!mounted || serial == null) return;
    if (widget.phone != null) PhoneAdb.choose(widget.phone!.id, serial);
    setState(
      () =>
          _message = tr('ADB inalámbrico conectado y autorizado: {}', [serial]),
    );
  }

  Future<void> _disconnectWireless() async {
    final peer = widget.phone;
    if (peer == null) return;
    final serial = PhoneAdb.selectedSerial(peer.id);
    if (serial == null || !AdbDevice(serial, 'device', '').wifi) return;
    setState(() => _busy = true);
    try {
      await Scrcpy.disconnectWireless(serial);
      PhoneAdb.forgetChoice(peer.id);
      if (mounted) {
        setState(
          () => _message = 'ADB inalámbrico desconectado. El emparejamiento Alero se conserva.',
        );
      }
    } catch (_) {
      if (mounted) {
        setState(() => _message = 'No se pudo desconectar el transporte ADB.');
      }
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    if (isPhone) return const SizedBox.shrink();
    final s = Theme.of(context).colorScheme;
    final serial = widget.phone == null
        ? null
        : PhoneAdb.selectedSerial(widget.phone!.id);
    return Panel(
      title: 'Depuración del teléfono',
      icon: FluentIcons.developer_board_24_regular,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Wrap(
            spacing: Gap.s,
            runSpacing: Gap.s,
            children: [
              FilledButton.tonalIcon(
                onPressed: _busy ? null : _usb,
                icon: const Icon(FluentIcons.usb_plug_24_regular, size: 18),
                label: const Text('Depuración USB'),
              ),
              FilledButton.tonalIcon(
                onPressed: _busy ? null : _wireless,
                icon: const Icon(FluentIcons.wifi_1_24_regular, size: 18),
                label: const Text('Depuración inalámbrica'),
              ),
              if (serial != null && AdbDevice(serial, 'device', '').wifi)
                OutlinedButton.icon(
                  onPressed: _busy ? null : _disconnectWireless,
                  icon: const Icon(FluentIcons.link_dismiss_24_regular, size: 18),
                  label: const Text('Desconectar ADB Wi-Fi'),
                ),
            ],
          ),
          const SizedBox(height: Gap.s),
          Builder(
            builder: (context) {
              final text =
                  _message ??
                  (serial == null
                      ? 'USB requiere autorización del teléfono. Para Wi-Fi, activa Depuración inalámbrica en Android y utiliza su IP, puerto y código de vinculación. Marca «Permitir siempre en esta red» en el teléfono: así Alero se reconecta solo cuando vuelve el Wi-Fi.'
                      : tr('Transporte ADB elegido: {}', [serial]));
              return MotionFade(
                child: Align(
                  key: ValueKey(text),
                  alignment: Alignment.centerLeft,
                  child: Text(
                    text,
                    style: Theme.of(context).textTheme.bodySmall
                        ?.copyWith(color: s.onSurfaceVariant),
                  ),
                ),
              );
            },
          ),
        ],
      ),
    );
  }
}

/// Android displays a *pairing port* and a potentially different *connect
/// port*. Both are collected independently. Never persist the one-time code.
class _WirelessDialog extends StatefulWidget {
  const _WirelessDialog();

  @override
  State<_WirelessDialog> createState() => _WirelessDialogState();
}

class _WirelessDialogState extends State<_WirelessDialog> {
  final _ip = TextEditingController();
  final _pairPort = TextEditingController();
  final _code = TextEditingController();
  final _connectPort = TextEditingController();
  bool _pair = true, _busy = false, _useQr = true;
  String? _error;
  // Kept so the message stays readable while its panel collapses.
  String? _lastError;
  // One-time QR pairing credentials; never persisted or logged.
  late final String _qrName = 'alero-${_random(6)}', _qrPass = _random(10);
  Timer? _qrPoll;
  bool _looking = false;

  static String _random(int n) {
    const chars = 'abcdefghijkmnpqrstuvwxyz23456789';
    final r = Random.secure();
    return List.generate(n, (_) => chars[r.nextInt(chars.length)]).join();
  }

  @override
  void initState() {
    super.initState();
    _qrPoll = Timer.periodic(const Duration(seconds: 2), (_) => _checkQr());
  }

  /// Once the phone scanned the QR it announces itself by mDNS: pair, find its connect port, connect.
  Future<void> _checkQr() async {
    if (!_useQr || _busy || _looking) return;
    _looking = true;
    final at = await Scrcpy.findPairing(_qrName)
        .catchError((_) => null)
        .whenComplete(() => _looking = false);
    if (at == null || !mounted || _busy) return;
    _qrPoll?.cancel();
    final ip = at.split(':').first;
    setState(() {
      _busy = true;
      _error = null;
    });
    var paired = false;
    try {
      await Scrcpy.pair(ip, at.split(':').last, _qrPass);
      paired = true;
      String? address;
      // The connect service can take a few seconds to show up after pairing.
      for (var i = 0; i < 8 && address == null; i++) {
        address = await Scrcpy.find(ip);
        if (address == null) await Future.delayed(const Duration(seconds: 1));
      }
      if (address == null || !await Scrcpy.connect(address)) {
        throw StateError(
          'Vinculado, pero no se pudo conectar. Pulsa «Conectar» en la pestaña Código con el puerto de Depuración inalámbrica.',
        );
      }
      if (mounted) Navigator.of(context).pop(address);
    } on StateError catch (e) {
      if (mounted) {
        setState(() {
          _error = e.message;
          _useQr = false;
          // Until pairing succeeds that address is only what someone on the network announced.
          if (paired) {
            _pair = false;
            _ip.text = ip;
          }
        });
      }
    } catch (_) {
      if (mounted) {
        setState(
          () => _error = 'No fue posible vincular por QR. Prueba con el código de vinculación.',
        );
      }
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  void dispose() {
    _qrPoll?.cancel();
    _ip.dispose();
    _pairPort.dispose();
    _code.dispose();
    _connectPort.dispose();
    super.dispose();
  }

  bool _validIp(String ip) {
    final parts = ip.split('.');
    return parts.length == 4 &&
        parts.every((part) {
          final n = int.tryParse(part);
          return n != null && n >= 0 && n <= 255 && part.isNotEmpty;
        });
  }

  bool _validPort(String port) {
    final n = int.tryParse(port);
    return n != null && n >= 1 && n <= 65535;
  }

  Future<void> _submit() async {
    final ip = _ip.text.trim();
    if (!_validIp(ip)) {
      setState(
        () => _error = 'Introduce una dirección IPv4 válida del teléfono.',
      );
      return;
    }
    if (_pair &&
        (!_validPort(_pairPort.text.trim()) ||
            !RegExp(r'^\d{6}$').hasMatch(_code.text.trim()))) {
      setState(
        () => _error = 'Introduce el puerto de vinculación y el código temporal de seis dígitos de Android.',
      );
      return;
    }
    final port = _connectPort.text.trim();
    if (port.isNotEmpty && !_validPort(port)) {
      setState(
        () => _error = 'El puerto de conexión ADB debe estar entre 1 y 65535.',
      );
      return;
    }
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      if (_pair) {
        await Scrcpy.pair(ip, _pairPort.text.trim(), _code.text.trim());
      }
      // Pairing and connecting are separate operations on Android 11+.
      final address = port.isNotEmpty ? '$ip:$port' : await Scrcpy.find(ip);
      if (address == null) {
        throw StateError(
          'No se encontró el puerto ADB por mDNS. Introduce el puerto de conexión que aparece en Depuración inalámbrica (distinto del de vinculación).',
        );
      }
      if (!await Scrcpy.connect(address)) {
        throw StateError(
          'Android no autorizó la conexión ADB. Revisa la IP, el puerto y el emparejamiento.',
        );
      }
      if (mounted) Navigator.of(context).pop(address);
    } on StateError catch (e) {
      if (mounted) setState(() => _error = e.message);
    } catch (_) {
      if (mounted) {
        setState(
          () => _error = 'No fue posible establecer ADB por Wi-Fi. Comprueba que los dispositivos estén en la misma red y el teléfono autorice la depuración inalámbrica.',
        );
      }
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    _lastError = _error ?? _lastError;
    return AlertDialog(
      title: const Text('Depuración inalámbrica'),
      content: SizedBox(
        width: 430,
        child: SingleChildScrollView(
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              AleroSegments<bool>(
                segments: const [
                  ButtonSegment(
                    value: true,
                    icon: Icon(FluentIcons.qr_code_24_regular),
                    label: FitLabel('Código QR'),
                  ),
                  ButtonSegment(
                    value: false,
                    icon: Icon(FluentIcons.password_24_regular),
                    label: FitLabel('Código'),
                  ),
                ],
                selected: _useQr,
                onChanged: _busy
                    ? null
                    : (v) => setState(() {
                        _useQr = v;
                        _error = null;
                      }),
              ),
              const SizedBox(height: Gap.m),
              MotionSwitch(
                forward: !_useQr,
                child: Column(
                  key: ValueKey(_useQr),
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    if (_useQr) ...[
                      const Text(
                        'En el teléfono abre Ajustes › Opciones de desarrollador › Depuración inalámbrica y toca «Vincular dispositivo con código QR». Escanea este código: el resto se completa solo.',
                      ),
                      const SizedBox(height: Gap.m),
                      Center(
                        child: QrView(
                          'WIFI:T:ADB;S:$_qrName;P:$_qrPass;;',
                          label: tx('Código QR de vinculación ADB'),
                        ),
                      ),
                      const SizedBox(height: Gap.s),
                      MotionFade(
                        child: Text(
                          _busy ? 'Vinculando y conectando…' : 'Esperando al teléfono… Ambos deben estar en la misma red Wi-Fi.',
                          key: ValueKey(_busy),
                          textAlign: TextAlign.center,
                        ),
                      ),
                    ] else ...[
                      const Text(
                        'En el teléfono abre Ajustes › Opciones de desarrollador › Depuración inalámbrica. Actívala y, si es la primera vez, selecciona «Vincular dispositivo con código de vinculación».',
                      ),
                      const SizedBox(height: Gap.m),
                      TextField(
                        controller: _ip,
                        decoration: InputDecoration(
                          labelText: tx(
                            'Dirección IP del teléfono (p. ej., 192.168.1.10)',
                          ),
                        ),
                        keyboardType: TextInputType.url,
                      ),
                      SwitchListTile(
                        title: const Text('Vincular por primera vez'),
                        subtitle: const Text(
                          'Desactívalo si este ordenador ya está autorizado.',
                        ),
                        value: _pair,
                        onChanged: _busy
                            ? null
                            : (value) => setState(() => _pair = value),
                      ),
                      ArcExpand(
                        expanded: _pair,
                        child: Column(
                          children: [
                            TextField(
                              controller: _pairPort,
                              keyboardType: TextInputType.number,
                              decoration: InputDecoration(
                                labelText: tx('Puerto de vinculación'),
                              ),
                            ),
                            TextField(
                              controller: _code,
                              keyboardType: TextInputType.number,
                              obscureText: true,
                              decoration: InputDecoration(
                                labelText: tx('Código temporal de 6 dígitos'),
                              ),
                            ),
                          ],
                        ),
                      ),
                      TextField(
                        controller: _connectPort,
                        keyboardType: TextInputType.number,
                        decoration: InputDecoration(
                          labelText: tx(
                            'Puerto de conexión ADB (opcional con mDNS)',
                          ),
                          helperText: tx(
                            'No reutilices el puerto de vinculación salvo que Android muestre el mismo.',
                          ),
                        ),
                      ),
                    ],
                  ],
                ),
              ),
              ArcExpand(
                expanded: _error != null,
                child: Padding(
                  padding: const EdgeInsets.only(top: Gap.s),
                  child: Text(
                    _lastError ?? '',
                    style: TextStyle(
                      color: Theme.of(context).colorScheme.error,
                    ),
                  ),
                ),
              ),
            ],
          ),
        ),
      ),
      actions: [
        TextButton(
          onPressed: _busy ? null : () => Navigator.of(context).pop(),
          child: const Text('Cancelar'),
        ),
        if (!_useQr)
          FilledButton(
            onPressed: _busy ? null : _submit,
            child: Text(_busy ? 'Conectando…' : 'Conectar'),
          ),
      ],
    );
  }
}
