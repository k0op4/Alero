import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:pb_app/chats.dart';
import 'package:pb_app/convo.dart';
import 'package:pb_app/hub.dart';
import 'package:pb_app/remote.dart';
import 'package:pb_app/sms_client.dart';
import 'package:pb_app/src/rust/api/engine.dart' as pb;
import 'package:pb_app/ui/messages.dart';
import 'package:pb_app/ui/theme.dart';

class _QuietHub extends Hub {
  final sent = <(String, Map<String, Object?>)>[];
  @override
  Future<void> sendMessage(
    String peer,
    String kind,
    Map<String, Object?> body,
  ) async => sent.add((kind, body));

  void say(String kind, Map<String, Object?> body) => onEvent(
    pb.Event.message(peerId: 'phone', kind: kind, body: _json(body)),
  );
  int asked(String kind) => sent.where((s) => s.$1 == kind).length;
}

String _json(Object? v) => switch (v) {
  final Map m => '{${m.entries.map((e) => '"${e.key}":${_json(e.value)}').join(',')}}',
  final List l => '[${l.map(_json).join(',')}]',
  final String s => '"$s"',
  _ => '$v',
};

pb.Peer peer({bool up = true}) => pb.Peer(
  id: 'phone',
  name: 'Pixel',
  addr: '1.1.1.1:1',
  state: up ? pb.PeerState.connected : pb.PeerState.disconnected,
  trusted: true,
  detail: '',
);

// ignore: library_private_types_in_public_api
_QuietHub hubWith({bool sms = true}) => _SavedHub()
  ..peers = [peer()]
  ..info['phone'] = PeerInfo({'kind': 'phone', 'sms': sms});

Map<String, Object?> wa(
  List<(String, int, bool)> msgs, {
  String key = 'w',
  String title = 'Lucía',
  bool sms = false,
}) => {
  'key': key,
  'app': sms ? 'Mensajes' : 'WhatsApp',
  'pkg': 'com.whatsapp',
  'title': title,
  'text': msgs.last.$1,
  'time': msgs.last.$2,
  'chat': true,
  'sms': sms,
  'replyable': true,
  'messages': [
    for (final (text, time, out) in msgs)
      {'text': text, 'time': time, 'sender': out ? '' : title, 'out': out},
  ],
};

Map<String, Object?> thread(
  int id,
  String name,
  int date, {
  bool read = true,
  List<String>? to,
  String snippet = 's',
}) => {
  'thread': id,
  'name': name,
  'addresses': to ?? ['+3460000000$id'],
  'snippet': snippet,
  'date': date,
  'read': read,
};

List<String> bodies(Hub h, [String key = 'w']) => [
  for (final m in h.chats('phone')[key]!.messages) m.body,
];

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  group('conversations', () {
    test('a message that arrives after an answer goes below it', () async {
      final hub = hubWith();
      hub.say('pb.x.notif.posted', wa([('hola', 1000, false)]));
      hub.chats('phone')['w']!.reply('voy');
      // The phone's clock is far behind this computer's: order must not depend on it.
      hub.say(
        'pb.x.notif.posted',
        wa([('hola', 1000, false), ('¿cuándo?', 2000, false)]),
      );
      expect(bodies(hub), ['hola', 'voy', '¿cuándo?']);
    });

    test('the echo of an answer shows once, with any time or name', () {
      final hub = hubWith();
      hub.say(
        'pb.x.notif.posted',
        wa([('ok', 900, true), ('sticker', 1000, false)]),
      );
      hub.chats('phone')['w']!.reply('ok');
      expect(bodies(hub), ['ok', 'sticker', 'ok']);
      // WhatsApp stamps it with the last incoming message's time, sometimes under the contact's name.
      for (final out in [true, false]) {
        hub.say(
          'pb.x.notif.posted',
          wa([('ok', 900, true), ('sticker', 1000, false), ('ok', 1000, out)]),
        );
        expect(bodies(hub), ['ok', 'sticker', 'ok']);
        expect(hub.chats('phone')['w']!.messages.last.out, isTrue);
      }
    });

    test('a notification with only the unread messages keeps the earlier ones', () {
      final hub = hubWith();
      hub.say(
        'pb.x.notif.posted',
        wa([('uno', 1000, false), ('dos', 2000, false)]),
      );
      hub.say('pb.x.notif.removed', {'key': 'w'});
      hub.say('pb.x.notif.posted', wa([('tres', 3000, false)]));
      expect(bodies(hub), ['uno', 'dos', 'tres']);
    });

    test('an app that lists the newest first is put in order', () {
      final hub = hubWith();
      hub.say(
        'pb.x.notif.posted',
        wa([('b', 2000, false), ('a', 1000, false)]),
      );
      expect(bodies(hub), ['a', 'b']);
    });

    test('a chat without a message list does not repeat its text', () {
      final hub = hubWith();
      for (var i = 0; i < 3; i++) {
        hub.say('pb.x.notif.posted', {
          'key': 'p',
          'app': 'X',
          'title': 'Ana',
          'text': 'hola',
          'time': 1000 + i,
          'chat': true,
        });
      }
      expect(bodies(hub, 'p'), ['hola']);
    });

    test('SMS just sent shows at once, and only once when the phone lists it', () async {
      final hub = hubWith();
      hub.sms.start('phone');
      hub.sms.onMessage('phone', 'pb.x.sms.messages', {
        'thread': 1,
        'items': [
          {'id': 's1', 'body': 'hola', 'date': 1000, 'out': false},
        ],
      });
      final done = hub.sms.send(1, 'voy');
      hub.sms.onMessage('phone', 'pb.x.sms.sent', {
        'request': hub.sent.last.$2['request'],
        'ok': true,
      });
      await done;
      List<String> shown() => [
        for (final m in hub.sms.messagesOf(1)!) m.body,
      ];
      expect(shown(), ['hola', 'voy']);
      // Something arrives before the phone lists ours: ours stays above it.
      hub.sms.onMessage('phone', 'pb.x.sms.messages', {
        'thread': 1,
        'items': [
          {'id': 's1', 'body': 'hola', 'date': 1000, 'out': false},
          {'id': 's3', 'body': '¿ya?', 'date': 5000, 'out': false},
        ],
      });
      expect(shown(), ['hola', 'voy', '¿ya?']);
      hub.sms.onMessage('phone', 'pb.x.sms.messages', {
        'thread': 1,
        'items': [
          {'id': 's1', 'body': 'hola', 'date': 1000, 'out': false},
          {'id': 's2', 'body': 'voy', 'date': 4000, 'out': true},
          {'id': 's3', 'body': '¿ya?', 'date': 5000, 'out': false},
        ],
      });
      expect(shown(), ['hola', 'voy', '¿ya?']);
    });
  });

  group('the counter', () {
    void threads(Hub hub, List<Map<String, Object?>> items) {
      hub.smsListed('phone'); // these are not the first ones seen
      hub.sms.onMessage('phone', 'pb.x.sms.threads', {'items': items});
    }

    test('counts SMS without opening Mensajes, and each chat once', () {
      final hub = hubWith(sms: false);
      hub.say('pb.x.info', {'kind': 'phone', 'sms': true});
      expect(hub.asked('pb.x.sms.threads.request'), 1);
      threads(hub, [
        thread(1, 'Mamá', 3000000, read: false),
        thread(2, 'Banco', 1000),
      ]);
      hub.say('pb.x.notif.posted', wa([('hola', 2000, false)]));
      // The SMS app's notification of the same conversation.
      hub.say(
        'pb.x.notif.posted',
        wa([('x', 3000000, false)], key: 's', title: 'Mamá', sms: true),
      );
      expect(hub.unreadConvos, 2);
    });

    test('an RCS chat (not in the SMS store) is listed and counted', () {
      final hub = hubWith();
      hub.sms.start('phone');
      threads(hub, [thread(1, 'Mamá', 1000)]);
      hub.say(
        'pb.x.notif.posted',
        wa([('hola', 9000000, false)], key: 's', title: 'Mamá', sms: true),
      );
      hub.say(
        'pb.x.notif.posted',
        wa([('hola', 9000000, false)], key: 't', title: 'Papá', sms: true),
      );
      expect(Convo.inbox(hub, 'phone').map((c) => c.key), [
        'app:s',
        'app:t',
        'sms:1',
      ]);
      expect(hub.unreadConvos, 2);
    });

    test('drops when seen, answered, read or dismissed; rises with the next', () {
      final hub = hubWith();
      final chat = hub.chats('phone');
      hub.say('pb.x.notif.posted', wa([('a', 1000, false)]));
      expect(hub.unreadConvos, 1);
      hub.seenConvo('phone', chat: chat['w']);
      expect(hub.unreadConvos, 0);
      // The same content again is not news.
      hub.say('pb.x.notif.posted', wa([('a', 1000, false)]));
      expect(hub.unreadConvos, 0);
      hub.say(
        'pb.x.notif.posted',
        wa([('a', 1000, false), ('b', 2000, false)]),
      );
      expect(hub.unreadConvos, 1);
      chat['w']!.reply('ya');
      expect(hub.unreadConvos, 0);
      hub.say('pb.x.notif.posted', wa([('c', 3000, false)]));
      expect(hub.unreadConvos, 1);
      hub.say('pb.x.notif.removed', {'key': 'w'}); // read on the phone
      expect(hub.unreadConvos, 0);
      hub.say('pb.x.notif.posted', wa([('d', 4000, false)]));
      expect(hub.unreadConvos, 1);
      hub.say('pb.x.notif.snapshot', {'items': []}); // read while disconnected
      expect(hub.unreadConvos, 0);
      // Answered on the phone: the last message is the user's own.
      hub.say(
        'pb.x.notif.posted',
        wa([('e', 5000, false), ('mía', 6000, true)]),
      );
      expect(hub.unreadConvos, 0);
    });

    test('an SMS thread seen here stays seen until a newer message', () async {
      final hub = _SavedHub()
        ..peers = [peer()]
        ..info['phone'] = PeerInfo({'kind': 'phone', 'sms': true});
      hub.sms.start('phone');
      threads(hub, [thread(1, 'Mamá', 1000, read: false)]);
      expect(hub.unreadConvos, 1);
      hub.seenConvo('phone', thread: hub.sms.threads.single);
      expect(hub.unreadConvos, 0);
      threads(hub, [thread(1, 'Mamá', 1000, read: false)]);
      expect(hub.unreadConvos, 0);
      threads(hub, [thread(1, 'Mamá', 2000, read: false)]);
      expect(hub.unreadConvos, 1);
    });

    test('an answered chat leaves the notifications but not Mensajes', () {
      final hub = hubWith();
      hub.say('pb.x.notif.posted', wa([('a', 1000, false)]));
      hub.say('pb.x.notif.posted', {
        'key': 'g',
        'app': 'Gmail',
        'title': 'Factura',
        'time': 1,
      });
      expect(hub.freshNotifs('phone').map((n) => n.key), ['g', 'w']);
      // Answered from Alero Island.
      hub.say('pb.x.notif.reply.result', {
        'key': 'w',
        'ok': true,
        'request': 'island-1',
        'text': 'ya',
      });
      expect(hub.freshNotifs('phone').map((n) => n.key), ['g']);
      expect(bodies(hub), ['a', 'ya']);
      expect(Convo.inbox(hub, 'phone').single.chat!.live, isTrue);
      hub.say(
        'pb.x.notif.posted',
        wa([('a', 1000, false), ('b', 2000, false)]),
      );
      expect(hub.freshNotifs('phone').first.key, 'w');
    });
  });

  test('what was unread before Alero saw the phone is not news; «todo leído» clears the rest', () {
    final hub = hubWith();
    hub.sms.start('phone');
    final now = DateTime.now().millisecondsSinceEpoch;
    final items = [
      thread(1, 'Banco', now - 40 * 86400000, read: false),
      thread(2, 'Mamá', now - 60000, read: false),
    ];
    void list() =>
        hub.sms.onMessage('phone', 'pb.x.sms.threads', {'items': items});
    list();
    expect(hub.unreadConvos, 1);
    items[0] = thread(1, 'Banco', now, read: false);
    list();
    expect(hub.unreadConvos, 2, reason: 'a new one in an old conversation');
    hub.say('pb.x.notif.posted', wa([('hola', 2000, false)]));
    expect(hub.unreadConvos, 3);
    hub.seenAllConvos('phone');
    expect(hub.unreadConvos, 0);
    list();
    expect(hub.unreadConvos, 0);
  });

  test('a message to a device that is gone raises no error of its own', () async {
    final hub = _FailingHub()..peers = [peer(up: false)];
    final toasts = <String>[];
    hub.messages.stream.listen(toasts.add);
    await hub.sendMessage('phone', 'pb.x.media.request', {});
    await hub.sendText('phone', 'copia');
    await Future<void>.delayed(Duration.zero);
    expect(toasts, ['Ese dispositivo está desconectado; conéctalo primero']);
    expect(hub.clips, isEmpty);
    hub.peers = [peer()];
    await hub.sendMessage('phone', 'pb.x.media.request', {});
    await Future<void>.delayed(Duration.zero);
    expect(toasts, hasLength(2));
  });

  group('sync', () {
    test('a reconnection asks for the SMS again', () {
      final hub = hubWith();
      hub.sms.start('phone');
      hub.sms.onMessage('phone', 'pb.x.sms.threads', {
        'items': [thread(1, 'Mamá', 1000)],
      });
      final before = hub.asked('pb.x.sms.threads.request');
      hub.onEvent(pb.Event.peerChanged(peer: peer(up: false)));
      hub.onEvent(pb.Event.peerChanged(peer: peer()));
      expect(hub.asked('pb.x.sms.threads.request'), before + 1);
      expect(hub.sms.threads, hasLength(1), reason: 'nothing is wiped');
    });

    test('hub changes never wipe the open chat (bug: chat vanished while typing)', () {
      final hub = hubWith();
      final sms = hub.sms..start('phone');
      sms.onMessage('phone', 'pb.x.sms.threads', {
        'items': [thread(1, 'Mamá', 1)],
      });
      sms.select(1);
      sms.onMessage('phone', 'pb.x.sms.messages', {
        'thread': 1,
        'items': [
          {'id': 'm1', 'body': 'Hola', 'date': 1},
        ],
      });
      // The phone was slow once, then the hub changes many times (notifications, battery, media).
      sms.error = 'offline';
      for (var i = 0; i < 5; i++) {
        sms.start('phone');
      }
      expect(sms.threads.map((t) => t.id), [1]);
      expect(sms.messages[1], hasLength(1));
      expect(sms.open, 1);
    });
  });

  test('search matches names and text', () {
    final hub = hubWith();
    hub.sms.start('phone');
    hub.sms.onMessage('phone', 'pb.x.sms.threads', {
      'items': [
        thread(1, 'Mamá', 3000, snippet: 'Llego a las 8'),
        thread(2, '', 1000, to: ['+34600000002', '+34600000003']),
      ],
    });
    hub.say('pb.x.notif.posted', wa([('¿Vienes?', 2000, false)]));
    hub.say('pb.x.notif.posted', {
      'key': 'g',
      'app': 'Gmail',
      'title': 'Factura',
      'time': 9000,
    });
    List<String> keys([String q = '']) => [
      for (final c in Convo.inbox(hub, 'phone', q)) c.key,
    ];
    expect(keys(), ['sms:1', 'app:w', 'sms:2']);
    expect(keys('llego'), ['sms:1']);
    expect(keys('LUC'), ['app:w']);
    expect(keys('nada'), isEmpty);
    expect(Convo.inbox(hub, 'phone').last.title, '+34600000002, +34600000003');
    expect(Convo.inbox(hub, 'phone').last.thread!.group, isTrue);
  });

  test('an SMS message keeps direction, attachments and failure', () {
    final m = ChatMsg.fromSms({
      'id': 'm1',
      'body': '',
      'date': 5,
      'out': true,
      'media': 2,
      'failed': true,
    });
    expect((m.out, m.media, m.failed), (true, 2, true));
    expect(SmsThread(thread(1, 'a', 1, read: false)).read, isFalse);
  });

  test('a pending reply keeps its place among known messages', () {
    ChatMsg m(String b, int t, {bool out = false}) => ChatMsg(
      body: b,
      time: DateTime.fromMillisecondsSinceEpoch(t),
      out: out,
    );
    final a = m('a', 1), c = m('c', 3);
    final r1 = m('r1', 99, out: true), r2 = m('r2', 99, out: true);
    final before = {msgKey(a)};
    expect(
      mergeReplies([a, c], [(r1, before), (r2, before)]).map((m) => m.body),
      ['a', 'r1', 'r2', 'c'],
    );
  });

  test('a chat takes only the kinds of file its answer accepts', () {
    final n = PhoneNotif({
      'files': ['image/*', 'application/pdf'],
    });
    expect(n.takes('a.JPG') && n.takes('b.pdf'), isTrue);
    expect(n.takes('c.mp4') || n.takes('d.zip') || n.takes('sin'), isFalse);
    expect(PhoneNotif({}).takes('a.jpg'), isFalse);
    expect(PhoneNotif({'files': ['*/*']}).takes('d.zip'), isTrue);
  });

  testWidgets('the attach button is only in the chats that take files', (
    t,
  ) async {
    t.view.physicalSize = const Size(1400, 900);
    t.view.devicePixelRatio = 1;
    addTearDown(t.view.reset);
    final hub = hubWith();
    hub.say('pb.x.notif.posted', wa([('hola', 1000, false)]));
    await t.pumpWidget(
      MaterialApp(
        theme: buildTheme(
          Colors.blue,
          DynamicSchemeVariant.tonalSpot,
          Brightness.light,
        ),
        home: Scaffold(body: MessagesScreen(hub)),
      ),
    );
    Future<void> settle() async {
      for (var i = 0; i < 6; i++) {
        await t.pump(const Duration(milliseconds: 300));
      }
    }

    await settle();
    await t.tap(find.text('Lucía'));
    await settle();
    expect(find.byType(TextField), findsWidgets);
    expect(find.byTooltip('Adjuntar archivo'), findsNothing);
    hub.say('pb.x.notif.posted', {
      ...wa([('hola', 1000, false), ('foto', 2000, false)]),
      'files': ['image/*'],
    });
    await settle();
    expect(find.byTooltip('Adjuntar archivo'), findsOneWidget);
    await t.pumpWidget(const SizedBox());
    await t.pump(const Duration(seconds: 10));
  });

  testWidgets('new messages appear at the bottom of the conversation', (
    t,
  ) async {
    t.view.physicalSize = const Size(1400, 900);
    t.view.devicePixelRatio = 1;
    addTearDown(t.view.reset);
    final hub = hubWith();
    hub.say('pb.x.notif.posted', wa([('primero', 1000, false)]));
    await t.pumpWidget(
      MaterialApp(
        theme: buildTheme(
          Colors.blue,
          DynamicSchemeVariant.tonalSpot,
          Brightness.light,
        ),
        home: Scaffold(body: MessagesScreen(hub)),
      ),
    );
    Future<void> settle() async {
      for (var i = 0; i < 6; i++) {
        await t.pump(const Duration(milliseconds: 300));
      }
    }

    await settle();
    expect(hub.unreadConvos, 1);
    await t.tap(find.text('Lucía'));
    await settle();
    expect(hub.unreadConvos, 0, reason: 'opened: seen');
    double y(String s) => t.getCenter(find.byWidgetPredicate((w) => w is SelectableText && w.data == s)).dy;
    hub.chats('phone')['w']!.reply('segundo');
    hub.say(
      'pb.x.notif.posted',
      wa([('primero', 1000, false), ('tercero', 2000, false)]),
    );
    await settle();
    expect(hub.unreadConvos, 0, reason: 'arrived in the open conversation');
    expect(y('primero'), lessThan(y('segundo')));
    expect(y('segundo'), lessThan(y('tercero')));
    // Enough to scroll: the list stays on the newest one.
    hub.say(
      'pb.x.notif.posted',
      wa([for (var i = 0; i < 40; i++) ('m$i', 3000 + i, false)]),
    );
    await settle();
    expect(y('m39'), greaterThan(y('m38')));
    expect(y('m39'), lessThan(900));
    await t.pumpWidget(const SizedBox());
    await t.pump(const Duration(seconds: 10));
  });
}

class _FailingHub extends Hub {
  @override
  Future<void> engineMessage(String p, String k, String b) async =>
      throw 'that device is disconnected: connect it first';
}

class _SavedHub extends _QuietHub {
  @override
  void saveSettings() {}
}
