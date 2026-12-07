import 'dart:io' show Platform;
import 'dart:math' as math;
import 'dart:ui';

import 'package:flutter/services.dart' show HardwareKeyboard;
import 'package:flutter/scheduler.dart';

/// Mouse-wheel scrolling that glides. A wheel notch reaches Flutter as one jump of the whole distance; here each
/// notch is spread over the next frames, easing out, and fed back as ordinary scroll events. Every list and grid of
/// the app (nested ones, horizontal ones, ones with their own controller) gets it with no change of its own.
/// Touchpads (they send their own continuous gestures), Ctrl + wheel and the phone are left alone.
class SmoothWheel {
  SmoothWheel._();

  /// Time constant of the glide: about 95 % of a notch is done after three times this.
  static const _tau = 0.075;

  static PointerDataPacketCallback? _next;
  static PointerData? _at;
  static double _dx = 0, _dy = 0;
  static Duration? _prev;
  static bool _queued = false;

  static void install() {
    if (!(Platform.isWindows || Platform.isLinux || Platform.isMacOS)) return;
    final d = PlatformDispatcher.instance;
    _next = d.onPointerDataPacket;
    if (_next == null) return;
    d.onPointerDataPacket = (packet) {
      List<PointerData>? rest;
      for (final p in packet.data) {
        if (_wheel(p)) {
          _take(p);
          rest ??= [for (final q in packet.data) if (!_wheel(q)) q];
        }
      }
      if (rest == null) return _next!(packet);
      if (rest.isNotEmpty) _next!(PointerDataPacket(data: rest));
    };
  }

  static bool _wheel(PointerData p) =>
      p.signalKind == PointerSignalKind.scroll &&
      p.kind == PointerDeviceKind.mouse &&
      !HardwareKeyboard.instance.isControlPressed;

  static void _take(PointerData p) {
    _at = p;
    // A notch the other way stops what is still gliding at once.
    if (p.scrollDeltaX * _dx < 0) _dx = 0;
    if (p.scrollDeltaY * _dy < 0) _dy = 0;
    // A spun wheel never queues more than a few screens.
    _dx = (_dx + p.scrollDeltaX).clamp(-12000.0, 12000.0);
    _dy = (_dy + p.scrollDeltaY).clamp(-12000.0, 12000.0);
    if (_queued) return;
    _queued = true;
    _prev = null;
    SchedulerBinding.instance.scheduleFrameCallback(_tick);
  }

  static void _tick(Duration now) {
    final p = _at;
    if (p == null) {
      _queued = false;
      return;
    }
    final dt = _prev == null ? 1 / 60 : ((now - _prev!).inMicroseconds / 1e6).clamp(0.004, 0.05);
    _prev = now;
    final k = 1 - math.exp(-dt / _tau);
    double part(double rest) => rest.abs() < 1.5 ? rest : rest * k;
    final sx = part(_dx), sy = part(_dy);
    _dx -= sx;
    _dy -= sy;
    _next!(
      PointerDataPacket(
        data: [
          PointerData(
            viewId: p.viewId,
            timeStamp: now,
            change: PointerChange.hover,
            kind: PointerDeviceKind.mouse,
            signalKind: PointerSignalKind.scroll,
            device: p.device,
            physicalX: p.physicalX,
            physicalY: p.physicalY,
            scrollDeltaX: sx,
            scrollDeltaY: sy,
          ),
        ],
      ),
    );
    if (_dx != 0 || _dy != 0) {
      SchedulerBinding.instance.scheduleFrameCallback(_tick);
    } else {
      _queued = false;
    }
  }
}
