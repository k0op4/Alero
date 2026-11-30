import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:pb_app/l10n.dart';
import 'package:pb_app/sim/demo.dart';
import 'package:pb_app/ui/expressive.dart';
import 'package:pb_app/ui/shell.dart';
import 'package:pb_app/ui/theme.dart';

/// Where each text of the page (right of the menu) is, relative to the page's title.
Map<String, Offset> page(WidgetTester t, String title) {
  final at = t.getTopLeft(find.text(title).last);
  final out = <String, Offset>{};
  final n = <String, int>{};
  void visit(RenderObject o) {
    if (o is RenderParagraph && o.attached && o.hasSize) {
      final p = o.localToGlobal(Offset.zero);
      final s = o.text.toPlainText();
      // The files of the grid: the menu's own texts move with it.
      if (s.startsWith('IMG_') || s.endsWith('MB')) {
        n[s] = (n[s] ?? 0) + 1;
        out['$s#${n[s]}'] = p - at;
      }
    }
    o.visitChildren(visit);
  }

  visit(t.binding.renderViews.first);
  return out;
}

void main() {
  setUpAll(() async {
    for (var i = 0; i < 18; i++) {
      pics.add(await landscape(i));
    }
  });

  for (final size in const [Size(1920, 1040), Size(1536, 824)]) {
    testWidgets('folding the menu lays the page out once, never mid-way ($size)', (
      t,
    ) async {
      t.view.physicalSize = size;
      t.view.devicePixelRatio = 1;
      addTearDown(t.view.reset);
      isPhone = false;
      L10n.instance.set('es');
      final hub = demo();
      await t.pumpWidget(
        MaterialApp(
          theme: buildTheme(
            Colors.blue,
            DynamicSchemeVariant.tonalSpot,
            Brightness.dark,
          ),
          home: Shell(hub, initialSection: Section.explorer),
        ),
      );
      for (var i = 0; i < 40; i++) {
        await t.pump(const Duration(milliseconds: 100));
      }
      const title = 'Archivos de Pixel 9a';
      for (final label in ['Contraer menú', 'Expandir menú']) {
        final before = page(t, title);
        await t.tap(find.text(label));
        await t.pump();
        final first = page(t, title);
        expect(first, isNot(before), reason: 'already laid out for the end');
        for (var f = 0; f < 60; f++) {
          await t.pump(const Duration(milliseconds: 13));
          final now = page(t, title);
          for (final k in first.keys) {
            expect(
              (now[k]! - first[k]!).distance,
              lessThan(.01),
              reason: '$label frame $f: «$k» moved by itself',
            );
          }
        }
      }
      await t.pumpWidget(const SizedBox());
      await t.pump(const Duration(seconds: 30));
    });
  }

  // Widths either side of the card's breakpoints, menu folded and not.
  for (final width in const [820.0, 900.0, 1000.0, 1100.0, 1280.0, 1920.0]) {
    testWidgets('the phone keeps its size and shape with the menu ($width)', (
      t,
    ) async {
      t.view.physicalSize = Size(width, 900);
      t.view.devicePixelRatio = 1;
      addTearDown(t.view.reset);
      isPhone = false;
      L10n.instance.set('es');
      // Not what is tested: the test font, far wider than the real one, overflows; and Flutter's AnimatedSize
      // asserts (debug only) when its duration is zero.
      final report = FlutterError.onError;
      FlutterError.onError = (e) {
        final s = '${e.exception}';
        if (!s.contains('overflowed') && !s.contains('RenderAnimatedSize')) {
          report?.call(e);
        }
      };
      addTearDown(() => FlutterError.onError = report);
      await t.pumpWidget(
        MaterialApp(
          theme: buildTheme(
            Colors.blue,
            DynamicSchemeVariant.tonalSpot,
            Brightness.dark,
          ),
          home: Shell(demo(), initialSection: Section.home),
        ),
      );
      Future<Size> settled() async {
        for (var i = 0; i < 40; i++) {
          await t.pump(const Duration(milliseconds: 100));
        }
        final paint = find.descendant(
          of: find.byType(PhoneMockup),
          matching: find.byType(CustomPaint),
        );
        return t.getSize(paint.first);
      }

      final size = await settled();
      expect(size.width, 84, reason: 'not squeezed by its slot');
      for (final label in ['Contraer menú', 'Expandir menú']) {
        final toggle = find.text(label);
        if (toggle.evaluate().isEmpty) continue; // narrow: already folded
        await t.tap(toggle);
        expect(await settled(), size, reason: label);
      }
      await t.pumpWidget(const SizedBox());
      await t.pump(const Duration(seconds: 30));
      FlutterError.onError = report;
    });
  }
}
