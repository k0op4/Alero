import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:pb_app/ui/shell.dart';
import 'package:pb_app/ui/theme.dart';

/// A page that counts its own builds and keeps a value in its state.
class _Page extends StatefulWidget {
  const _Page(this.name, this.builds);
  final String name;
  final Map<String, int> builds;

  @override
  State<_Page> createState() => _PageState();
}

class _PageState extends State<_Page> {
  int taps = 0;

  @override
  Widget build(BuildContext context) {
    widget.builds.update(widget.name, (n) => n + 1, ifAbsent: () => 1);
    return GestureDetector(
      onTap: () => setState(() => taps++),
      child: ColoredBox(
        color: Colors.white,
        child: Center(child: Text('${widget.name} $taps')),
      ),
    );
  }
}

void main() {
  test('2 GB phones are low-end, 8 GB phones and unknown ones are not', () {
    expect(lowMemory('MemTotal:        1863068 kB\nMemFree: 1 kB'), isTrue);
    expect(lowMemory('MemTotal:        7740000 kB'), isFalse);
    expect(lowMemory(''), isFalse);
  });

  testWidgets('a phone tab keeps its state and is not built while hidden', (
    t,
  ) async {
    final builds = <String, int>{};
    Widget at(Section s) => MaterialApp(
      home: PhoneTabs(
        section: s,
        page: _Page(s == Section.home ? 'home' : 'devices', builds),
      ),
    );
    await t.pumpWidget(at(Section.home));
    await t.tap(find.text('home 0'));
    await t.pump();
    expect(find.text('home 1'), findsOneWidget);

    await t.pumpWidget(at(Section.devices));
    await t.pumpAndSettle();
    expect(find.text('devices 0'), findsOneWidget);
    expect(find.text('home 1'), findsNothing, reason: 'hidden once the change ends');

    final homeBuilds = builds['home'];
    await t.pumpWidget(at(Section.devices)); // the shell rebuilding for something else
    await t.pump();
    expect(builds['home'], homeBuilds, reason: 'a hidden page is not built again');

    await t.pumpWidget(at(Section.home));
    await t.pumpAndSettle();
    expect(find.text('home 1'), findsOneWidget, reason: 'its state survived');
    // Taps reach the page shown, not the one under it.
    await t.tap(find.text('home 1'));
    await t.pump();
    expect(find.text('home 2'), findsOneWidget);
  });

  testWidgets('two tabs are never seen at once, however fast the taps', (
    t,
  ) async {
    Widget at(Section s) => MaterialApp(
      home: PhoneTabs(section: s, page: _Page(s.name, <String, int>{})),
    );
    double seen(String name) => t
        .widgetList<FadeTransition>(
          find.ancestor(
            of: find.textContaining(name),
            matching: find.byType(FadeTransition),
          ),
        )
        .fold(1.0, (o, f) => o * f.opacity.value);
    await t.pumpWidget(at(Section.home));
    await t.pumpWidget(at(Section.devices));
    for (var i = 0; i < 40; i++) {
      await t.pump(const Duration(milliseconds: 20));
      final both =
          find.textContaining('home').evaluate().isNotEmpty &&
          find.textContaining('devices').evaluate().isNotEmpty;
      if (both) {
        expect(seen('home') == 0 || seen('devices') == 0, isTrue);
      }
    }
    await t.pumpAndSettle();
  });
}
