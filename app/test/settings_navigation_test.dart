import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:pb_app/hub.dart';
import 'package:pb_app/ui/settings.dart';
import 'package:pb_app/ui/theme.dart';

class _Hub extends Hub {
  _Hub(this.islandFile);
  @override
  final File islandFile;
}

void main() {
  for (final width in [390.0, 1200.0]) {
    testWidgets('settings categories at width $width', (tester) async {
      final dir = Directory.systemTemp.createTempSync('alero-settings-');
      addTearDown(() => dir.deleteSync(recursive: true));
      tester.view.physicalSize = Size(width, 960);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      showAppearance.value = true;
      final hub = _Hub(File('${dir.path}/island.json'));
      await tester.pumpWidget(MaterialApp(
        theme: buildTheme(Colors.blue, DynamicSchemeVariant.tonalSpot, Brightness.dark),
        home: Scaffold(body: SettingsScreen(hub)),
      ));
      await tester.pumpAndSettle();
      expect(find.text('Modo AMOLED'), findsOneWidget);
      expect(find.text('Configuración inicial'), findsNothing);

      Future<void> select(String label) async {
        // Phone: the chips slide sideways, so bring the one wanted into view first.
        if (width < 760) {
          await tester.ensureVisible(find.widgetWithText(ChoiceChip, label));
          await tester.pumpAndSettle();
        }
        await tester.tap(find.text(label).hitTestable().last);
        await tester.pumpAndSettle();
      }

      await select('General');
      expect(find.text('Configuración inicial'), findsOneWidget);
      if (Platform.isWindows || Platform.isLinux) {
        await select('Alero Island');
        expect(find.text('Forma'), findsOneWidget);
        await tester.tap(find.text('Aspecto'));
        await tester.pumpAndSettle();
        await tester.ensureVisible(find.text('Cuándo aparece'));
        await tester.tap(find.text('Cuándo aparece'));
        await tester.pumpAndSettle();
        expect(find.text('Pantalla'), findsOneWidget);
        expect(find.text('Forma'), findsNothing);
      }
      expect(tester.takeException(), isNull);
    });
  }
}
