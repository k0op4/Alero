import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/gestures.dart' show PointerDeviceKind;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:pb_app/fs_client.dart';
import 'package:pb_app/hub.dart';
import 'package:pb_app/remote.dart';
import 'package:pb_app/src/rust/api/engine.dart' as pb;
import 'package:fluentui_system_icons/fluentui_system_icons.dart';
import 'package:pb_app/ui/icon.dart' as ui;
import 'package:pb_app/ui/home.dart';
import 'package:pb_app/ui/media.dart';
import 'package:pb_app/ui/notifications.dart';
import 'package:pb_app/ui/setup.dart';
import 'package:pb_app/ui/shell.dart';
import 'package:pb_app/ui/theme.dart';

class TestHub extends Hub {
  final sent = <(String, String, Map<String, Object?>)>[];
  @override
  Future<void> sendMessage(
    String peer,
    String kind,
    Map<String, Object?> body,
  ) async {
    sent.add((peer, kind, body));
  }

  @override
  Future<void> setName(String value) async {
    name = value;
  }
}

const peer = pb.Peer(
  id: 'peer',
  name: 'Laptop',
  addr: '127.0.0.1',
  state: pb.PeerState.connected,
  trusted: true,
  detail: '',
);
TestHub connected() => TestHub()
  ..peers = [peer]
  ..info[peer.id] = PeerInfo({
    'kind': 'computer',
    'remote': {'allowed': true, 'media': true, 'input': true},
  })
  ..notifs[peer.id] = [
    PhoneNotif({'key': 'n', 'replyable': true}),
  ];

final testTheme = buildTheme(
  Colors.blue,
  DynamicSchemeVariant.tonalSpot,
  Brightness.light,
);

Widget screen(Widget child) => MaterialApp(
  theme: testTheme,
  home: Scaffold(body: child),
);

/// The reply field appears with «Responder» (or by itself when a draft waits).
Future<void> openReply(WidgetTester t) async {
  if (find.byType(TextField).evaluate().isNotEmpty) return;
  // The actions show while the pointer is on the notification, as in Phone Link.
  final mouse = await t.createGesture(kind: PointerDeviceKind.mouse);
  await mouse.addPointer(
    location: t.getCenter(find.byTooltip('Más opciones').first),
  );
  for (var i = 0; i < 4; i++) {
    await t.pump(const Duration(milliseconds: 400));
  }
  await t.tap(find.widgetWithText(FilledButton, 'Responder'));
  await mouse
      .removePointer(); // replying keeps the actions open without the pointer
  // The panel grows with a spring; wait for the field to settle where it can be tapped.
  for (var i = 0; i < 4; i++) {
    await t.pump(const Duration(milliseconds: 400));
  }
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  setUp(() {
    clearReplyDrafts();
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(
          const MethodChannel('pb/windows'),
          (call) async => false,
        );
  });
  test('old notifications have no reply field and remain non-replyable', () {
    expect(PhoneNotif({'key': 'old'}).replyable, isFalse);
    expect(PhoneNotif({'replyable': true}).replyable, isTrue);
    expect(PhoneNotif({'replyable': false}).replyable, isFalse);
  });

  test('folder counts distinguish unknown, empty, real and capped', () {
    expect(FsEntry({'dir': true, 'size': -1}).itemCount, '—');
    expect(FsEntry({'dir': true, 'size': 0}).itemCount, '0 elementos');
    expect(FsEntry({'dir': true, 'size': 3}).itemCount, '3 elementos');
    expect(FsEntry({'dir': true, 'size': 1000}).itemCount, '999+ elementos');
  });

  test('selectAll picks files only and clearSelection empties it', () {
    final fs = FsClient(Hub())
      ..entries = [
        FsEntry({'id': 'a', 'name': 'a'}),
        FsEntry({'id': 'd', 'name': 'd', 'dir': true}),
        FsEntry({'id': 'b', 'name': 'b'}),
      ];
    fs.selectAll();
    expect(fs.selected, {'a', 'b'});
    fs.clearSelection();
    expect(fs.selected, isEmpty);
  });

  test(
    'reply waits for a result from the matching peer, key and request',
    () async {
      final hub = connected();
      var complete = false;
      final reply = hub
          .replyNotif(peer.id, 'n', 'Hola')
          .then((_) => complete = true);
      final body = hub.sent.single.$3;
      hub.onNotifReplyResult('other', {...body, 'ok': true});
      hub.onNotifReplyResult(peer.id, {...body, 'key': 'wrong', 'ok': true});
      await Future<void>.delayed(Duration.zero);
      expect(complete, isFalse);
      hub.onNotifReplyResult(peer.id, {...body, 'ok': true});
      await reply;
      expect(complete, isTrue);
      // Duplicate/late results are harmless.
      hub.onNotifReplyResult(peer.id, {...body, 'ok': true});
    },
  );

  test('reply reports expired targets, offline peers and invalid input', () async {
    final hub = connected();
    await expectLater(hub.replyNotif(peer.id, 'n', ' '), throwsStateError);
    // Past the protocol's one-message limit: refused with a reason, never cut.
    await expectLater(
      hub.replyNotif(peer.id, 'n', 'x' * (Hub.maxReplyBytes + 1)),
      throwsA(
        isA<StateError>().having(
          (e) => e.message,
          'message',
          contains('ni recortado'),
        ),
      ),
    );
    expect(hub.sent, isEmpty);
    await expectLater(
      hub.replyNotif(peer.id, 'missing', 'Hola'),
      throwsStateError,
    );
    final reply = hub.replyNotif(peer.id, 'n', 'Hola');
    final checked = expectLater(
      reply,
      throwsA(
        isA<StateError>().having(
          (e) => e.message,
          'message',
          contains('caducó'),
        ),
      ),
    );
    hub.onNotifReplyResult(peer.id, {
      ...hub.sent.last.$3,
      'ok': false,
      'error': 'expired',
    });
    await checked;
    hub.peers = [];
    await expectLater(hub.replyNotif(peer.id, 'n', 'Hola'), throwsStateError);
  });

  testWidgets('a missing reply acknowledgement times out', (tester) async {
    final hub = connected();
    final checked = expectLater(
      hub.replyNotif(peer.id, 'n', 'Hola'),
      throwsA(isA<TimeoutException>()),
    );
    await tester.pump(const Duration(seconds: 12));
    await checked;
  });

  testWidgets(
    'PC playback shares controls, capabilities and releases its watch',
    (tester) async {
      final hub = connected()
        ..media[peer.id] = MediaState({
          'active': true,
          'title': 'Canción',
          'artist': 'Artista',
          'app': 'Player',
          'duration': 100000,
          'position': 20000,
          'actions': 4,
        });
      await tester.pumpWidget(screen(MediaPanel(hub, peer.id, computer: true)));
      expect(hub.sent.single.$2, 'pb.x.pcmedia.watch');
      expect(find.text('Canción'), findsOneWidget);
      expect(find.text('Artista · Player'), findsOneWidget);
      expect(
        tester
            .widget<IconButton>(
              find.byWidgetPredicate(
                (w) => w is IconButton && w.tooltip == 'Siguiente',
              ),
            )
            .onPressed,
        isNull,
      );
      await tester.tap(find.byTooltip('Reproducir'));
      expect(hub.sent.last.$2, 'pb.x.remote.media');
      expect(hub.sent.last.$3['action'], 'toggle');
      await tester.pumpWidget(const SizedBox());
      expect(hub.sent.last.$2, 'pb.x.pcmedia.unwatch');
      final count = hub.sent.length;
      await tester.pump(const Duration(seconds: 11));
      expect(hub.sent.length, count);
    },
  );

  testWidgets('PC details keep volume controls with no active session', (
    tester,
  ) async {
    final hub = connected()..media[peer.id] = MediaState({'active': false});
    await tester.pumpWidget(
      screen(MediaPanel(hub, peer.id, computer: true, hideInactive: false)),
    );
    expect(find.text('No suena nada'), findsOneWidget);
    await tester.tap(find.byTooltip('Bajar volumen'));
    expect(hub.sent.last.$2, 'pb.x.remote.media');
    expect(hub.sent.last.$3['action'], 'volume_down');
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets(
    'inactive and offline PC playback stay hidden without polling offline',
    (tester) async {
      final hub = connected()..media[peer.id] = MediaState({'active': false});
      await tester.pumpWidget(screen(MediaPanel(hub, peer.id, computer: true)));
      expect(find.text('Reproduciendo'), findsNothing);
      await tester.pumpWidget(const SizedBox());
      hub.peers = [];
      hub.sent.clear();
      hub.media[peer.id] = MediaState({'active': true, 'title': 'Stale'});
      await tester.pumpWidget(screen(MediaPanel(hub, peer.id, computer: true)));
      expect(find.text('Stale'), findsNothing);
      await tester.pump(const Duration(seconds: 11));
      expect(hub.sent, isEmpty);
      await tester.pumpWidget(const SizedBox());
    },
  );

  testWidgets('media keepalives pause in background and resume once', (
    tester,
  ) async {
    final hub = connected();
    hub.remote.watchMedia(peer.id);
    hub.remote.mediaForeground(false);
    final count = hub.sent.length;
    await tester.pump(const Duration(seconds: 31));
    expect(hub.sent.length, count);
    hub.remote.mediaForeground(true);
    expect(hub.sent.last.$2, 'pb.x.pcmedia.watch');
    hub.remote.unwatchMedia(peer.id);
  });

  testWidgets(
    'leaving a 3000-entry explorer releases rows, thumbnails and pending timers',
    (tester) async {
      final hub = TestHub();
      final fs = hub.fs;
      fs.open(peer.id);
      fs.selectRoot('storage');
      fs.onMessage(peer.id, 'pb.x.fs.entries', {
        'root': 'storage',
        'path': '',
        'offset': 0,
        'total': 3000,
        'entries': List.generate(
          3000,
          (i) => {'id': '$i', 'name': 'Archivo $i.jpg'},
        ),
      });
      expect(fs.entries.length, 3000);
      fs.wantThumb(fs.entries.first);
      fs.onMessage(peer.id, 'pb.x.fs.thumb.data', {
        'root': 'storage',
        'id': '0',
        'jpeg': 'YWJj',
      });
      expect(fs.thumb('storage|0'), hasLength(3));
      fs.wantThumb(fs.entries[1]);
      fs.close();
      expect(fs.thumb('storage|0'), isNull);
      expect(fs.entries, isEmpty);
      expect(fs.peerId, isNull);
      fs.onMessage(peer.id, 'pb.x.fs.entries', {
        'root': 'storage',
        'path': '',
        'entries': [
          {'id': 'late'},
        ],
      });
      expect(fs.entries, isEmpty);
      final count = hub.sent.length;
      await tester.pump(const Duration(seconds: 10));
      expect(hub.sent.length, count);
    },
  );

  testWidgets('device mockup navigates to Devices', (tester) async {
    final hub = connected();
    Section? selected;
    await tester.pumpWidget(screen(HomeScreen(hub, go: (s) => selected = s)));
    await tester.tap(
      find.byWidgetPredicate(
        (w) =>
            w is Semantics &&
            w.properties.label == 'Ver Laptop en Dispositivos',
      ),
    );
    expect(selected, Section.devices);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets(
    'setup is skippable at phone width with large text and reduced motion',
    (tester) async {
      tester.view.physicalSize = const Size(320, 720);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      final hub = TestHub()..name = 'Equipo';
      bool? pair;
      await tester.pumpWidget(
        MaterialApp(
          theme: testTheme,
          builder: (_, child) => MediaQuery(
            data: const MediaQueryData(
              size: Size(320, 720),
              textScaler: TextScaler.linear(1.5),
              disableAnimations: true,
            ),
            child: child!,
          ),
          home: SetupScreen(hub, onDone: (value) => pair = value),
        ),
      );
      expect(find.text('Bienvenido a Alero'), findsOneWidget);
      await tester.pumpAndSettle();
      await tester.tap(find.text('Omitir'));
      expect(pair, isFalse);
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox());
    },
  );

  testWidgets('a new phone is told to install Alero on the computer', (
    tester,
  ) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(320, 720);
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    final was = isPhone;
    isPhone = true;
    addTearDown(() => isPhone = was);
    final hub = TestHub()..name = 'Equipo';
    await tester.pumpWidget(
      MaterialApp(theme: testTheme, home: SetupScreen(hub, onDone: (_) {})),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Continuar'));
    await tester.pumpAndSettle();
    expect(find.text('Instala Alero en tu PC'), findsOneWidget);
    expect(find.byType(PcDownload), findsOneWidget);
    expect(find.text('Paso 2 de 4'), findsOneWidget);
    // The long list of permissions never pushes the next step out of sight.
    await tester.tap(find.text('Ya lo instalé').hitTestable());
    await tester.pumpAndSettle();
    expect(find.text('Paso 3 de 4'), findsOneWidget);
    expect(find.text('Continuar').hitTestable(), findsOneWidget);
    expect(tester.takeException(), isNull);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('the computer volume icon says what is heard', (tester) async {
    final hub = connected();
    Future<void> show(int volume, bool muted) async {
      hub.media[peer.id] = MediaState({
        'active': false,
        'volume': volume,
        'volumeMax': 100,
        'muted': muted,
      });
      await tester.pumpWidget(
        screen(
          MediaPanel(
            hub,
            peer.id,
            key: ValueKey('$volume $muted'),
            computer: true,
            hideInactive: false,
          ),
        ),
      );
      await tester.pump(const Duration(seconds: 1));
    }

    for (final (volume, muted, icon) in [
      (60, false, FluentIcons.speaker_2_24_regular),
      (20, false, FluentIcons.speaker_1_24_regular),
      (60, true, FluentIcons.speaker_mute_24_regular),
      (0, false, FluentIcons.speaker_mute_24_regular),
    ]) {
      await show(volume, muted);
      expect(
        find.byWidgetPredicate((w) => w is ui.Icon && w.icon == icon),
        findsOneWidget,
        reason: '$volume muted=$muted',
      );
    }
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('device name stays aligned at phone and desktop widths', (
    tester,
  ) async {
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    for (final width in [320.0, 960.0]) {
      tester.view.physicalSize = Size(width, 720);
      final hub = TestHub()..name = 'Mi equipo';
      await tester.pumpWidget(
        MaterialApp(
          theme: testTheme,
          home: SetupScreen(hub, onDone: (_) {}),
        ),
      );
      await tester.pump();
      final label = find.text('Nombre del dispositivo');
      final field = find.byType(TextField);
      expect(label, findsOneWidget);
      expect(field, findsOneWidget);
      expect(tester.widget<TextField>(field).decoration?.labelText, isNull);
      expect(
        tester.getBottomLeft(label).dy,
        lessThan(tester.getTopLeft(field).dy),
      );
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox.shrink());
    }
  });

  if (Platform.isWindows) {
    testWidgets(
      'reply drafts belong to one phone even when notification keys match',
      (tester) async {
        final hub = connected();
        hub.info[peer.id] = PeerInfo({'kind': 'phone', 'notifAccess': true});
        hub.info['other'] = hub.info[peer.id]!;
        hub.notifs['other'] = [
          PhoneNotif({'key': 'n', 'replyable': true}),
        ];
        await tester.pumpWidget(screen(NotificationsPanel(hub, peer.id)));
        await openReply(tester);
        await tester.enterText(
          find.byType(TextField),
          'Solo para este teléfono',
        );
        await tester.pumpWidget(screen(NotificationsPanel(hub, 'other')));
        // The first phone's row leaves with an exit animation.
        await tester.pump(const Duration(seconds: 1));
        await openReply(tester);
        expect(
          tester.widget<TextField>(find.byType(TextField)).controller!.text,
          isEmpty,
        );
        await tester.pumpWidget(const SizedBox());
      },
    );
    testWidgets(
      'notification reply is disabled when blank, shows sending, then dismisses the answered notification',
      (tester) async {
        final hub = connected();
        hub.info[peer.id] = PeerInfo({'kind': 'phone', 'notifAccess': true});
        // Rebuilt from the hub, as the shell does in the app.
        await tester.pumpWidget(
          screen(
            ListenableBuilder(
              listenable: hub,
              builder: (_, _) => NotificationsPanel(hub, peer.id),
            ),
          ),
        );
        await openReply(tester);
        expect(
          tester
              .widget<IconButton>(
                find.byWidgetPredicate(
                  (w) => w is IconButton && w.tooltip == 'Enviar respuesta',
                ),
              )
              .onPressed,
          isNull,
        );
        await tester.enterText(find.byType(TextField), 'Hola');
        await tester.pump();
        await tester.tap(find.byTooltip('Enviar respuesta'));
        await tester.pump();
        expect(find.text('Enviando…'), findsOneWidget);
        hub.onNotifReplyResult(peer.id, {...hub.sent.last.$3, 'ok': true});
        await tester.pump();
        // The answered row shrinks out instead of vanishing.
        await tester.pump(const Duration(seconds: 1));
        expect(hub.notifs[peer.id], isEmpty);
        expect(find.byType(TextField), findsNothing);
        expect(find.textContaining('Respuesta enviada'), findsOneWidget);
        await tester.pumpWidget(const SizedBox());
      },
    );
  }

  group('long notification replies (no limit of Alero\'s own)', () {
    String sized(int n) {
      const p = 'Lorem ipsum dolor sit amet, ñandú y acción. ';
      return (p * (n ~/ p.length + 1)).substring(0, n);
    }

    final cases = <String, String>{
      '100 caracteres': sized(100),
      '500 caracteres': sized(500),
      '1 000 caracteres': sized(1000),
      '5 000 caracteres': sized(5000),
      '10 000 caracteres': sized(10000),
      'varios párrafos': 'Primer párrafo.\n\nSegundo párrafo,\ncon salto.\n\n\tTercero con tabulador.\r\nFin.',
      'emojis y símbolos':
          '👋🏽 Hola 👨‍👩‍👧‍👦 €£¥ «comillas» — “tipográficas” 中文 العربية 𝔘𝔫𝔦𝔠𝔬𝔡𝔢 ' *
          120,
      'texto pegado del portapapeles': sized(9000).replaceAll('. ', '.\r\n'),
    };
    for (final c in cases.entries) {
      test('${c.key} llega completo al teléfono', () async {
        final hub = connected();
        final reply = hub.replyNotif(peer.id, 'n', c.value);
        final body = hub.sent.single.$3;
        // Exactly what was typed: same code units, same grapheme clusters, through a JSON round trip.
        expect(body['text'], c.value);
        final wire = jsonDecode(
          jsonEncode({'type': 'pb.x.notif.reply', 'body': body}),
        ) as Map;
        expect((wire['body'] as Map)['text'], c.value);
        expect(utf8.encode(jsonEncode(body)).length, lessThan(256 * 1024));
        hub.onNotifReplyResult(peer.id, {...body, 'ok': true});
        await reply;
      });
    }

    testWidgets(
      'the field takes 10 000 characters, grows, and Enter sends while Shift+Enter breaks the line',
      (tester) async {
        final hub = connected();
        hub.info[peer.id] = PeerInfo({'kind': 'phone', 'notifAccess': true});
        await tester.pumpWidget(screen(NotificationsPanel(hub, peer.id)));
        await openReply(tester);
        final field = find.byType(TextField);
        expect(tester.widget<TextField>(field).maxLength, isNull);
        expect(tester.widget<TextField>(field).maxLines, greaterThan(1));
        final long = sized(10000);
        await tester.enterText(field, long);
        await tester.pump();
        expect(tester.widget<TextField>(field).controller!.text, long);
        // Shift+Enter: no send.
        await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
        await tester.sendKeyEvent(LogicalKeyboardKey.enter);
        await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
        await tester.pump();
        expect(hub.sent, isEmpty);
        // Enter: sends the whole text once, however many times it is pressed while sending.
        await tester.sendKeyEvent(LogicalKeyboardKey.enter);
        await tester.sendKeyEvent(LogicalKeyboardKey.enter);
        await tester.pump();
        expect(hub.sent, hasLength(1));
        expect(hub.sent.single.$3['text'], startsWith(long));
        hub.onNotifReplyResult(peer.id, {
          ...hub.sent.single.$3,
          'ok': false,
          'error': 'send_failed',
        });
        await tester.pump();
        // A failed send keeps the text for a retry.
        expect(
          tester.widget<TextField>(field).controller!.text,
          startsWith(long),
        );
        await tester.pumpWidget(const SizedBox());
      },
    );

    testWidgets(
      'an unsent draft survives the row being rebuilt (layout change)',
      (tester) async {
        final hub = connected();
        hub.info[peer.id] = PeerInfo({'kind': 'phone', 'notifAccess': true});
        await tester.pumpWidget(screen(NotificationsPanel(hub, peer.id)));
        await openReply(tester);
        await tester.enterText(find.byType(TextField), 'Borrador\nlargo');
        await tester.pumpWidget(const SizedBox());
        await tester.pumpWidget(screen(NotificationsPanel(hub, peer.id)));
        await openReply(tester);
        expect(
          tester.widget<TextField>(find.byType(TextField)).controller!.text,
          'Borrador\nlargo',
        );
        await tester.pumpWidget(const SizedBox());
      },
    );
  });
}
