import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:pb_app/generated_cover.dart';
import 'package:pb_app/remote.dart' show PeerInfo;

void main() {
  test('iPhone identifiers get their marketing name; unknown ones none', () {
    expect(iphoneName('iPhone14,5'), 'iPhone 13');
    expect(iphoneName('iPhone16,1'), 'iPhone 15 Pro');
    expect(iphoneName('iPhone99,9'), '');
  });

  test('an iPhone that only sends its machine id is still named', () {
    final i = PeerInfo({'kind': 'phone', 'manufacturer': 'Apple', 'model': 'iPhone', 'device': 'iPhone12,1'});
    expect(i.phoneId.localName, 'Apple iPhone 11');
  });

  testWidgets('a drawn back cover is a PNG on disk and is reused', (tester) async {
    await tester.runAsync(() async {
      final dir = await Directory.systemTemp.createTemp('cover');
      addTearDown(() => dir.delete(recursive: true));
      final a = await generatedCover(dir, 'apple-iphone', apple: true, lenses: 3);
      expect(a, isNotNull);
      expect((await a!.readAsBytes()).sublist(1, 4), 'PNG'.codeUnits);
      final stamp = a.statSync().modified;
      final b = await generatedCover(dir, 'apple-iphone', apple: true, lenses: 3);
      expect(b!.statSync().modified, stamp);
    });
  });
}
