import 'package:flutter_test/flutter_test.dart';
import 'package:pb_app/net_check.dart';

void main() {
  test('wantCable waits for the grace, skips when the cable is already in use', () {
    final t = DateTime(2026, 1, 1, 12);
    bool f(DateTime? since, int s, {bool cable = false}) => wantCable(
      offlineSince: since,
      now: t.add(Duration(seconds: s)),
      cableActive: cable,
    );
    expect(f(null, 60), isFalse);
    expect(f(t, 5), isFalse);
    expect(f(t, 10), isTrue);
    expect(f(t, 60, cable: true), isFalse);
  });

  test('netChecks marks failures with a hint and leaves out USB without adb', () {
    final c = netChecks(const NetFacts(
      localIp: null,
      port: '47000',
      listening: true,
      discoveryOn: true,
      seen: 0,
      reach: {'Pixel': false, 'Tablet': null},
      usb: null,
    ));
    expect(c.map((x) => x.ok), [false, true, true, false, false, false]);
    expect(c.any((x) => x.hint.isEmpty), isFalse);
    expect(c.last.hint, contains('Aún no se conoce'));
    expect(c[4].title, 'Pixel no responde');
  });
}
