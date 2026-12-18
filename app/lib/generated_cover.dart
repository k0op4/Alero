import 'dart:io';
import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart' show visibleForTesting;

/// A back cover drawn here, for the phones that have no verified photo (most budget models): the sidebar
/// and the island show a back cover for every device, and both read it as a PNG file, like the downloaded ones.
/// No maker artwork or logo: a plate with the camera lenses on a body in the maker's usual tone.
/// shortcut: one body shape and one layout (a vertical pill); a model table can come later.

/// The PNG for [key] inside [dir]/generated, drawn once and kept. null if it cannot be drawn (tests, no GPU).
Future<File?> generatedCover(
  Directory dir,
  String key, {
  required int lenses,
}) async {
  try {
    final file = File('${dir.path}/generated/$key-$lenses.png');
    if (file.existsSync()) return file;
    final bytes = await renderCover(lenses: lenses);
    await file.parent.create(recursive: true);
    await file.writeAsBytes(bytes, flush: true);
    return file;
  } catch (_) {
    return null;
  }
}

@visibleForTesting
Future<List<int>> renderCover({required int lenses}) async {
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
        const [ui.Color(0xFF59606A), ui.Color(0xFF2A2E34)],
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
  final plate = ui.RRect.fromLTRBR(26, 26, 130, 214, const ui.Radius.circular(52));
  c.drawRRect(plate, ui.Paint()..color = const ui.Color(0x1FFFFFFF));
  c.drawRRect(
    plate,
    ui.Paint()
      ..style = ui.PaintingStyle.stroke
      ..strokeWidth = 3
      ..color = const ui.Color(0x33FFFFFF),
  );
  const centres = [ui.Offset(78, 80), ui.Offset(78, 160)];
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
    const ui.Offset(160, 44),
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
