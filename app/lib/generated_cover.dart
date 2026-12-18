import 'dart:io';
import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart' show visibleForTesting;

/// A back cover drawn here, for the phones that have no verified photo (any iPhone, most budget models): the sidebar
/// and the island show a back cover for every device, and both read it as a PNG file, like the downloaded ones.
/// No maker artwork or logo: a plate with the camera lenses on a body in the maker's usual tone.
/// shortcut: one body shape and two layouts (Apple square plate, the rest a vertical pill); a model table can come later.

/// iPhone machine identifier (`uname -m`) to its marketing name; empty for models this list does not know.
String iphoneName(String machine) =>
    _iphones[machine] ?? '';

const _iphones = {
  'iPhone11,2': 'iPhone XS',
  'iPhone11,4': 'iPhone XS Max',
  'iPhone11,6': 'iPhone XS Max',
  'iPhone11,8': 'iPhone XR',
  'iPhone12,1': 'iPhone 11',
  'iPhone12,3': 'iPhone 11 Pro',
  'iPhone12,5': 'iPhone 11 Pro Max',
  'iPhone12,8': 'iPhone SE (2nd generation)',
  'iPhone13,1': 'iPhone 12 mini',
  'iPhone13,2': 'iPhone 12',
  'iPhone13,3': 'iPhone 12 Pro',
  'iPhone13,4': 'iPhone 12 Pro Max',
  'iPhone14,2': 'iPhone 13 Pro',
  'iPhone14,3': 'iPhone 13 Pro Max',
  'iPhone14,4': 'iPhone 13 mini',
  'iPhone14,5': 'iPhone 13',
  'iPhone14,6': 'iPhone SE (3rd generation)',
  'iPhone14,7': 'iPhone 14',
  'iPhone14,8': 'iPhone 14 Plus',
  'iPhone15,2': 'iPhone 14 Pro',
  'iPhone15,3': 'iPhone 14 Pro Max',
  'iPhone15,4': 'iPhone 15',
  'iPhone15,5': 'iPhone 15 Plus',
  'iPhone16,1': 'iPhone 15 Pro',
  'iPhone16,2': 'iPhone 15 Pro Max',
  'iPhone17,1': 'iPhone 16 Pro',
  'iPhone17,2': 'iPhone 16 Pro Max',
  'iPhone17,3': 'iPhone 16',
  'iPhone17,4': 'iPhone 16 Plus',
  'iPhone17,5': 'iPhone 16e',
};

/// The PNG for [key] inside [dir]/generated, drawn once and kept. null if it cannot be drawn (tests, no GPU).
Future<File?> generatedCover(
  Directory dir,
  String key, {
  required bool apple,
  required int lenses,
  bool vertical = false,
}) async {
  try {
    final file = File('${dir.path}/generated/$key-$lenses${vertical ? 'v' : ''}.png');
    if (file.existsSync()) return file;
    final bytes = await renderCover(apple: apple, lenses: lenses, vertical: vertical);
    await file.parent.create(recursive: true);
    await file.writeAsBytes(bytes, flush: true);
    return file;
  } catch (_) {
    return null;
  }
}

@visibleForTesting
Future<List<int>> renderCover({required bool apple, required int lenses, bool vertical = false}) async {
  const w = 320.0, h = 680.0;
  final rec = ui.PictureRecorder();
  final c = ui.Canvas(rec);
  final body = ui.RRect.fromLTRBR(0, 0, w, h, const ui.Radius.circular(58));
  c.clipRRect(body, doAntiAlias: true);
  c.drawRRect(
    body,
    ui.Paint()
      ..shader = ui.Gradient.linear(
        const ui.Offset(0, 0),
        const ui.Offset(w, h),
        apple
            ? const [ui.Color(0xFF4A4D52), ui.Color(0xFF1E2023)]
            : const [ui.Color(0xFF59606A), ui.Color(0xFF2A2E34)],
      ),
  );
  c.drawRRect(
    body.deflate(2),
    ui.Paint()
      ..style = ui.PaintingStyle.stroke
      ..strokeWidth = 4
      ..color = const ui.Color(0x26FFFFFF),
  );
  // Camera plate and lenses.
  final plate = apple
      ? ui.RRect.fromLTRBR(26, 26, 180, 180, const ui.Radius.circular(42))
      : ui.RRect.fromLTRBR(26, 26, 130, 214, const ui.Radius.circular(52));
  c.drawRRect(plate, ui.Paint()..color = const ui.Color(0x1FFFFFFF));
  c.drawRRect(
    plate,
    ui.Paint()
      ..style = ui.PaintingStyle.stroke
      ..strokeWidth = 3
      ..color = const ui.Color(0x33FFFFFF),
  );
  final centres = apple
      ? (lenses >= 3
            ? const [ui.Offset(75, 76), ui.Offset(75, 132), ui.Offset(131, 104)]
            : vertical
            ? const [ui.Offset(75, 76), ui.Offset(75, 132)] // iPhone 11 / XR: two lenses one above the other
            : const [ui.Offset(75, 76), ui.Offset(131, 132)])
      : const [ui.Offset(78, 80), ui.Offset(78, 160)];
  for (final o in centres) {
    c.drawCircle(o, 25, ui.Paint()..color = const ui.Color(0xFF0B0C0D));
    c.drawCircle(
      o,
      25,
      ui.Paint()
        ..style = ui.PaintingStyle.stroke
        ..strokeWidth = 5
        ..color = const ui.Color(0xFF6A6E75),
    );
    c.drawCircle(o.translate(-7, -7), 5, ui.Paint()..color = const ui.Color(0x55FFFFFF));
  }
  c.drawCircle(
    apple ? const ui.Offset(150, 52) : const ui.Offset(160, 44),
    9,
    ui.Paint()..color = const ui.Color(0xFFE9E4D3),
  );
  // A soft highlight so the body does not look flat.
  c.drawCircle(
    const ui.Offset(w * 0.95, h * 0.05),
    math.min(w, h) * 0.55,
    ui.Paint()
      ..shader = ui.Gradient.radial(
        const ui.Offset(w * 0.95, h * 0.05),
        math.min(w, h) * 0.55,
        const [ui.Color(0x22FFFFFF), ui.Color(0x00FFFFFF)],
      ),
  );
  final image = await rec.endRecording().toImage(w.toInt(), h.toInt());
  final data = await image.toByteData(format: ui.ImageByteFormat.png);
  image.dispose();
  return data!.buffer.asUint8List();
}
