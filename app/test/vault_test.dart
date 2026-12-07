import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:pb_app/vault.dart';
import 'dart:io';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:pb_app/ui/vault.dart';

void main() {
  test('encrypted vault record model preserves a note without exposing metadata', () {
    final entry = VaultEntry(
      id: '0123456789abcdefghijklmN',
      name: 'Una nota privada',
      kind: 'note',
      data: 'Texto de prueba',
      created: DateTime.utc(2026, 11, 5),
    );
    final restored = VaultEntry.fromMap(entry.id, entry.toMap());
    expect(restored.name, entry.name);
    expect(restored.data, entry.data);
    expect(restored.isNote, isTrue);
    expect(restored.created, entry.created);
    expect(jsonEncode(entry.toMap()), contains('Una nota privada'));
    // The model is plaintext only in memory: the store must seal it before disk writes.
  });

  test('binary vault entry uses base64 only internally', () {
    final entry = VaultEntry(
      id: '0123456789abcdefghijklmN',
      name: 'imagen.png',
      kind: 'file',
      data: base64Encode([0, 1, 2, 253, 254, 255]),
      created: DateTime.utc(2026, 11, 5),
    );
    expect(entry.fileBytes, [0, 1, 2, 253, 254, 255]);
    expect(entry.isNote, isFalse);
  });

  test('unknown vault record types are rejected', () {
    expect(
      () => VaultEntry.fromMap('x', {
        'kind': 'untrusted',
        'name': 'secret',
        'data': 'foo',
        'created': '2026-11-05T00:00:00Z',
      }),
      throwsFormatException,
    );
  });

  testWidgets('leaving the app closes what the vault had open', (t) async {
    final dir = Directory.systemTemp.createTempSync('alero-vault');
    VaultStore.fakeCrypt = (data, _) async => data;
    t.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      const MethodChannel('plugins.flutter.io/path_provider'),
      (_) async => dir.path,
    );
    addTearDown(() {
      VaultStore.fakeCrypt = null;
      dir.deleteSync(recursive: true);
    });
    // The vault reads real files.
    Future<void> until(Finder f) async {
      for (var i = 0; i < 100 && f.evaluate().isEmpty; i++) {
        await t.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 20)));
        await t.pump(const Duration(milliseconds: 100));
      }
      expect(f, findsWidgets);
    }

    await t.pumpWidget(const MaterialApp(home: VaultScreen()));
    await until(find.byType(TextField));
    await t.enterText(find.byType(TextField).first, 'clave');
    await t.enterText(find.byType(TextField).last, 'clave');
    await t.tap(find.byType(FilledButton));
    await until(find.text('Tu bóveda está vacía.')); // the list has been read
    await t.pump(const Duration(seconds: 1));
    await t.tap(find.text('Nueva nota'));
    await t.pumpAndSettle();
    expect(find.byType(AlertDialog), findsOneWidget);
    t.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
    t.binding.handleAppLifecycleStateChanged(AppLifecycleState.hidden);
    t.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
    t.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await t.pump();
    expect(find.byType(AlertDialog), findsNothing);
    await t.pumpAndSettle();
    expect(find.text('Nueva nota'), findsNothing); // locked again
    expect(t.takeException(), isNull);
  });
}
