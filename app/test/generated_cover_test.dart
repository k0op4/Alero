import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:pb_app/generated_cover.dart';

void main() {
  testWidgets('a drawn back cover is a PNG on disk and is reused', (tester) async {
    await tester.runAsync(() async {
      final dir = await Directory.systemTemp.createTemp('cover');
      addTearDown(() => dir.delete(recursive: true));
      final a = await generatedCover(dir, 'phone', lenses: 3);
      expect(a, isNotNull);
      expect((await a!.readAsBytes()).sublist(1, 4), 'PNG'.codeUnits);
      final stamp = a.statSync().modified;
      final b = await generatedCover(dir, 'phone', lenses: 3);
      expect(b!.statSync().modified, stamp);
    });
  });
}
