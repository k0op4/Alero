import 'dart:convert';
import 'dart:io';

import 'package:flutter/gestures.dart' show PointerDeviceKind;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:pb_app/hub.dart';
import 'package:pb_app/remote.dart';
import 'package:pb_app/src/rust/api/engine.dart' as pb;
import 'package:pb_app/ui/explorer.dart';
import 'package:pb_app/ui/notifications.dart';

import 'v013_test.dart' show TestHub, connected, peer, screen;
import 'package:pb_app/native.dart';

// A 1x1 PNG.
const _png =
    'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  testWidgets('«Marcar como leído» never strays from the left as it fades', (
    t,
  ) async {
    t.view.physicalSize = const Size(1200, 800);
    t.view.devicePixelRatio = 1;
    addTearDown(t.view.reset);
    final hub = connected()
      ..notifs[peer.id] = [
        PhoneNotif({'key': 'a', 'title': 'Ana', 'text': 'Hola', 'markable': true}),
      ];
    await t.pumpWidget(screen(NotificationsScreen(hub)));
    await t.pump(const Duration(seconds: 1));
    final mouse = await t.createGesture(kind: PointerDeviceKind.mouse);
    await mouse.addPointer(location: Offset.zero);
    addTearDown(mouse.removePointer);
    final label = find.text('Marcar como leído');
    final xs = <double>{};
    // In, out, and back in before the way out has ended: every frame.
    for (final (inside, frames) in [(true, 40), (false, 6), (true, 40), (false, 40)]) {
      await mouse.moveTo(
        inside ? t.getCenter(find.text('Hola')) : const Offset(1190, 790),
      );
      for (var i = 0; i < frames; i++) {
        await t.pump(const Duration(milliseconds: 16));
        for (final e in label.evaluate()) {
          final box = e.renderObject! as RenderBox;
          if (box.hasSize) xs.add(box.localToGlobal(Offset.zero).dx.roundToDouble());
        }
      }
    }
    expect(xs, hasLength(1));
    expect(xs.single, lessThan(120));
  });

  testWidgets('the photo preview goes to the next and previous photo', (
    t,
  ) async {
    t.view.physicalSize = const Size(1400, 900);
    t.view.devicePixelRatio = 1;
    addTearDown(t.view.reset);
    final hub = TestHub()
      ..peers = [peer]
      ..info[peer.id] = PeerInfo({'kind': 'phone'});
    void say(String kind, Map<String, Object?> b) => hub.onEvent(
      pb.Event.message(peerId: peer.id, kind: kind, body: jsonEncode(b)),
    );
    await t.pumpWidget(screen(ExplorerScreen(hub)));
    say('pb.x.fs.roots', {
      'roots': [
        {'id': 'storage', 'name': 'Todo', 'kind': 'storage'},
      ],
    });
    say('pb.x.fs.entries', {
      'root': 'storage',
      'path': '',
      'total': 5,
      'entries': [
        {'id': 'd', 'name': 'carpeta', 'dir': true, 'path': 'carpeta'},
        {'id': '1', 'name': 'a.jpg', 'size': 10},
        {'id': 't', 'name': 'b.txt', 'size': 10},
        {'id': '2', 'name': 'c.jpg', 'size': 10},
        {'id': '3', 'name': 'd.png', 'size': 10},
      ],
    });
    Future<void> settle() async {
      for (var i = 0; i < 8; i++) {
        await t.pump(const Duration(milliseconds: 200));
      }
    }

    Set<String> asked() => {
      for (final s in hub.sent)
        if (s.$2 == 'pb.x.fs.thumb' && s.$3['size'] != null) '${s.$3['id']}',
    };
    Finder title(String s) =>
        find.descendant(of: find.byType(AlertDialog), matching: find.text(s));

    await settle();
    await t.tap(find.text('a.jpg'));
    await t.pump(const Duration(milliseconds: 60));
    await t.tap(find.text('a.jpg'));
    await settle();
    expect(title('a.jpg'), findsOneWidget);
    expect(find.textContaining('1 de 3'), findsOneWidget);
    expect(asked(), {'1', '2'}, reason: 'this one and the next');
    IconButton arrow(String tip) => t.widget(
      find.ancestor(of: find.byTooltip(tip), matching: find.byType(IconButton)).first,
    );
    await t.tap(find.byTooltip('Anterior'));
    await settle();
    expect(title('a.jpg'), findsOneWidget, reason: 'there is none before');
    expect(arrow('Anterior').onPressed, isNull);
    await t.tap(find.byTooltip('Siguiente'));
    await settle();
    expect(title('c.jpg'), findsOneWidget, reason: 'the document is skipped');
    say('pb.x.fs.thumb.data', {
      'root': 'storage',
      'id': '2',
      'size': 1080,
      'jpeg': _png,
    });
    await settle();
    expect(find.bySemanticsLabel('Vista previa de c.jpg'), findsOneWidget);
    await t.sendKeyEvent(LogicalKeyboardKey.arrowRight);
    await settle();
    expect(title('d.png'), findsOneWidget);
    expect(find.textContaining('3 de 3'), findsOneWidget);
    await t.sendKeyEvent(LogicalKeyboardKey.arrowRight);
    await settle();
    expect(title('d.png'), findsOneWidget);
    await t.sendKeyEvent(LogicalKeyboardKey.arrowLeft);
    await settle();
    expect(title('c.jpg'), findsOneWidget);
    await t.sendKeyEvent(LogicalKeyboardKey.escape);
    await settle();
    expect(find.byType(AlertDialog), findsNothing, reason: 'Escape closes it');
    await t.tap(find.text('c.jpg'));
    await t.pump(const Duration(milliseconds: 60));
    await t.tap(find.text('c.jpg'));
    await settle();
    // The buttons act on the photo being looked at.
    hub.sent.clear();
    await t.tap(find.text('Descargar'));
    await settle();
    expect(
      hub.sent.where((s) => s.$2 == 'pb.x.fs.get').single.$3['id'],
      '2',
    );
    await t.pumpWidget(const SizedBox());
    await t.pump(const Duration(seconds: 10));
  });

  test('the clipboard history survives a disconnection and a restart', () async {
    final dir = Directory.systemTemp.createTempSync('alero-clips');
    // The hub's last save can still be writing when the test ends (and Windows AV may hold the file):
    // a leftover temp folder is harmless, a failed cleanup must not fail the test.
    addTearDown(() {
      try {
        dir.deleteSync(recursive: true);
      } on FileSystemException catch (_) {}
    });
    final hub = connected();
    hub.clips.addAll(await hub.loadClips(dir.path));
    void clip(String text) => hub.onEvent(
      pb.Event.message(
        peerId: peer.id,
        kind: 'pb.x.clip',
        body: jsonEncode({'text': text}),
      ),
    );
    clip('uno');
    clip('dos');
    hub.onEvent(
      pb.Event.peerChanged(
        peer: pb.Peer(
          id: peer.id,
          name: peer.name,
          addr: peer.addr,
          state: pb.PeerState.disconnected,
          trusted: true,
          detail: '',
        ),
      ),
    );
    hub.onEvent(pb.Event.peerGone(id: peer.id));
    expect(hub.clips.map((c) => c.text), ['dos', 'uno']);

    // Closed: meanwhile the service noted one more copy.
    File('${dir.path}/clips-missed.json').writeAsStringSync(
      jsonEncode([
        {
          'text': 'tres',
          'peer': 'Pixel',
          'time': DateTime.now().millisecondsSinceEpoch + 1000,
        },
        // Already in the history: written by both.
        {
          'text': 'dos',
          'peer': 'Pixel',
          'time': DateTime.now().millisecondsSinceEpoch,
        },
      ]),
    );
    final again = Hub();
    again.clips.addAll(await again.loadClips(dir.path));
    expect(again.clips.map((c) => c.text), ['tres', 'dos', 'uno']);
    expect(again.clips.first.peerName, 'Pixel');
    expect(File('${dir.path}/clips-missed.json').existsSync(), isFalse);
    expect((await Hub().loadClips(dir.path)), hasLength(3));
    again.clearClips();
    expect(await Hub().loadClips(dir.path), isEmpty);
    File('${dir.path}/clips.json').writeAsStringSync('roto');
    expect(await Hub().loadClips(dir.path), isEmpty);
  });

  test('more types the desktop would run are only shown in their folder', () {
    for (final e in ['pyz', 'pyzw', 'msu', 'appcontent-ms', 'accde', 'ade', 'flatpak']) {
      expect(Native.runsCode('x.${e.toUpperCase()}'), isTrue, reason: e);
    }
    expect(Native.runsCode('x.pdf'), isFalse);
  });
}
