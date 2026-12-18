import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:pb_app/batch.dart';
import 'package:pb_app/hub.dart';
import 'package:pb_app/src/rust/api/engine.dart' as pb;
import 'package:pb_app/ui/send_preview.dart';
import 'package:pb_app/ui/theme.dart';

/// A hub whose engine takes every file but the ones named «malo».
class SendHub extends Hub {
  final toasts = <String>[];
  final cancelled = <String>[];
  int _n = 0;
  SendHub() {
    messages.stream.listen(toasts.add);
  }

  @override
  Future<String> engineSend(String peerId, String path, String? name) async {
    if (path.contains('malo')) throw 'cannot read file: x';
    return 'f${_n++}';
  }

  @override
  Future<void> cancel(String id) async => cancelled.add(id);

  void started(
    String id, {
    int size = 100,
    bool incoming = false,
    String peer = 'p',
  }) => onEvent(
    pb.Event.transferStarted(
      id: id,
      peerId: peer,
      peerName: 'Pixel',
      name: '$id.bin',
      size: BigInt.from(size),
      incoming: incoming,
    ),
  );
  void moved(String id, int done, [int total = 100]) => onEvent(
    pb.Event.transferProgress(
      id: id,
      done: BigInt.from(done),
      total: BigInt.from(total),
      bytesPerSec: BigInt.from(10),
    ),
  );
  void over(String id, {bool ok = true, String code = ''}) => onEvent(
    pb.Event.transferFinished(
      id: id,
      ok: ok,
      code: ok ? '' : (code.isEmpty ? 'NETWORK' : code),
      message: '',
      path: '',
    ),
  );
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  testWidgets('one of three files ending is not the end of the send', (
    t,
  ) async {
    final hub = SendHub();
    Batch? shown;
    hub.onBatch = (b) => shown = b;
    await hub.sendPaths('p', ['a', 'b', 'c']);
    final b = shown!;
    expect(b.total, 3);
    expect(b.progress, 0);
    for (final id in ['f0', 'f1', 'f2']) {
      hub.started(id);
    }
    hub.over('f0');
    await t.pump(const Duration(seconds: 10));
    expect(b.closed, isFalse);
    expect(hub.toasts, isEmpty);
    expect(b.progress, closeTo(1 / 3, 1e-9));
    hub.moved('f1', 50);
    expect(b.progress, closeTo(.5, 1e-9));
    hub.over('f1');
    hub.over('f2');
    await t.pump();
    expect(b.closed, isTrue);
    expect(b.progress, 1);
    expect(hub.toasts, ['3 archivos enviados']);
  });

  testWidgets('a first file that ends before the second one even starts', (
    t,
  ) async {
    final hub = SendHub();
    Batch? b;
    hub.onBatch = (x) => b = x;
    await hub.sendPaths('p', ['a', 'b']);
    hub.started('f0');
    hub.over('f0');
    await t.pump(const Duration(seconds: 5));
    expect(b!.closed, isFalse);
    expect(b!.progress, .5);
    hub.started('f1');
    hub.over('f1');
    await t.pump();
    expect(b!.closed, isTrue);
  });

  testWidgets('a file the engine refuses does not hold the rest', (t) async {
    final hub = SendHub();
    Batch? b;
    hub.onBatch = (x) => b = x;
    await hub.sendPaths('p', ['a', 'malo', 'c']);
    expect(b!.total, 2);
    hub.started('f0');
    hub.started('f1');
    hub.over('f0');
    hub.over('f1', ok: false);
    await t.pump();
    expect(b!.closed, isTrue);
    expect(hub.toasts.last, '1 de 2 archivos completados');
    await hub.sendPaths('p', ['malo']);
    await t.pump(const Duration(seconds: 1));
    expect(hub.batches.last.closed, isTrue);
    expect(hub.batches.last.ended, isEmpty);
  });

  testWidgets('received files: one notice, once no more come', (t) async {
    final hub = SendHub();
    final opened = <Batch>[];
    hub.onBatch = opened.add;
    hub.started('r0', incoming: true);
    hub.over('r0');
    await t.pump(const Duration(milliseconds: 800));
    expect(opened.single.closed, isFalse, reason: 'another may be coming');
    hub.started('r1', incoming: true);
    hub.over('r1');
    await t.pump(const Duration(seconds: 2));
    expect(opened, hasLength(1));
    expect(opened.single.closed, isTrue);
    expect(hub.toasts.single, startsWith('2 archivos recibidos'));
    // Later, another one is another batch.
    hub.started('r2', incoming: true);
    expect(opened, hasLength(2));
    hub.over('r2');
    await t.pump(const Duration(seconds: 2));
    expect(hub.toasts.last, startsWith('Recibido: r2.bin'));
  });

  testWidgets('two ways and two devices do not mix', (t) async {
    final hub = SendHub();
    hub.started('o');
    hub.started('i', incoming: true);
    hub.started('q', incoming: true, peer: 'other');
    expect(hub.batches, hasLength(3));
    for (final id in ['o', 'i', 'q']) {
      hub.over(id);
    }
    await t.pump(const Duration(seconds: 2));
    expect(hub.batches.every((b) => b.closed), isTrue);
    expect(hub.toasts, hasLength(3));
  });

  testWidgets('100 files, empty ones, and cancelling them all', (t) async {
    final hub = SendHub();
    Batch? b;
    hub.onBatch = (x) => b = x;
    await hub.sendPaths('p', [for (var i = 0; i < 100; i++) '$i']);
    for (var i = 0; i < 100; i++) {
      hub.started('f$i', size: 0);
    }
    for (var i = 0; i < 50; i++) {
      hub.over('f$i');
    }
    expect(b!.progress, .5);
    expect(b!.ended, hasLength(50));
    await hub.cancelBatch(b!);
    expect(hub.cancelled, hasLength(50));
    for (final id in hub.cancelled) {
      hub.over(id, ok: false, code: 'CANCELLED');
    }
    await t.pump();
    expect(b!.closed, isTrue);
    expect(hub.toasts, ['50 de 100 archivos completados']);
  });

  testWidgets('a second send while the first goes joins it', (t) async {
    final hub = SendHub();
    final opened = <Batch>[];
    hub.onBatch = opened.add;
    await hub.sendPaths('p', ['a']);
    hub.started('f0');
    await hub.sendPaths('p', ['b', 'c']);
    hub.started('f1');
    hub.started('f2');
    expect(opened.toSet(), hasLength(1));
    expect(opened.first.total, 3);
    for (final id in ['f0', 'f1', 'f2']) {
      hub.over(id);
    }
    await t.pump();
    expect(hub.toasts, ['3 archivos enviados']);
  });

  testWidgets('explorer downloads are told once, as downloads', (t) async {
    final hub = SendHub();
    final opened = <Batch>[];
    hub.onBatch = opened.add;
    hub.expectFromPhone('p', 'd0.bin');
    hub.started('d0', incoming: true);
    hub.over('d0');
    await t.pump(const Duration(seconds: 2));
    expect(opened, isEmpty);
    expect(hub.toasts, ['Descargado: d0.bin']);
  });

  testWidgets('several files waiting for consent are one question', (t) async {
    final hub = SendHub();
    pb.Event offer(String id, String peer) => pb.Event.transferOffer(
      id: id,
      peerId: peer,
      peerName: peer,
      name: id,
      size: BigInt.one,
    );
    hub
      ..onEvent(offer('a', 'p'))
      ..onEvent(offer('b', 'p'))
      ..onEvent(offer('x', 'q'));
    expect(hub.offerGroup.map((o) => o.id), ['a', 'b']);
    // Answered from the notification: it leaves the question.
    hub.started('a', incoming: true);
    expect(hub.offerGroup.map((o) => o.id), ['b']);
    hub.over('b', ok: false, code: 'CANCELLED');
    expect(hub.offerGroup.map((o) => o.id), ['x']);
    hub.over('a');
    await t.pump(const Duration(seconds: 2));
  });

  testWidgets('the dialog shows the whole and only then «finalizados»', (
    t,
  ) async {
    final hub = SendHub();
    late BuildContext ctx;
    await t.pumpWidget(
      MaterialApp(
        theme: buildTheme(
          Colors.blue,
          DynamicSchemeVariant.tonalSpot,
          Brightness.light,
        ),
        home: Builder(
          builder: (c) {
            ctx = c;
            return const SizedBox();
          },
        ),
      ),
    );
    hub.onBatch = (b) => unawaited(showTransfer(ctx, hub, ValueNotifier([b])));
    await hub.sendPaths('p', ['a', 'b', 'c']);
    await t.pump();
    await t.pump(const Duration(milliseconds: 600));
    expect(find.text('Preparando…'), findsOneWidget);
    expect(find.text('Enviando 3 archivos'), findsOneWidget);
    for (final id in ['f0', 'f1', 'f2']) {
      hub.started(id);
    }
    hub.over('f0');
    for (var i = 0; i < 6; i++) {
      await t.pump(const Duration(milliseconds: 400));
    }
    expect(find.textContaining('1 de 3 listos'), findsOneWidget);
    expect(find.textContaining('inalizado'), findsNothing);
    hub.over('f1');
    hub.over('f2');
    for (var i = 0; i < 6; i++) {
      await t.pump(const Duration(milliseconds: 400));
    }
    expect(find.text('3 archivos finalizados'), findsOneWidget);
    expect(find.text('Enviado a Pixel'), findsOneWidget);
    // A send that went well closes by itself too.
    for (var i = 0; i < 20; i++) {
      await t.pump(const Duration(milliseconds: 400));
    }
    expect(find.byType(AlertDialog), findsNothing);
  });

  testWidgets('one mosaic for everything: later files join it, one button closes it', (
    t,
  ) async {
    t.view.physicalSize = const Size(1200, 900);
    t.view.devicePixelRatio = 1;
    addTearDown(t.view.reset);
    final hub = SendHub();
    late BuildContext ctx;
    await t.pumpWidget(
      MaterialApp(
        theme: buildTheme(
          Colors.blue,
          DynamicSchemeVariant.tonalSpot,
          Brightness.dark,
        ),
        home: Builder(
          builder: (c) {
            ctx = c;
            return const SizedBox();
          },
        ),
      ),
    );
    Future<void> settle([int n = 8]) async {
      for (var i = 0; i < n; i++) {
        await t.pump(const Duration(milliseconds: 250));
      }
    }

    // As the shell does it.
    ValueNotifier<List<Batch>>? shown;
    hub.onBatch = (b) {
      if (shown != null) {
        shown!.value = [...shown!.value, b];
      } else {
        shown = ValueNotifier([b]);
        showTransfer(ctx, hub, shown!).whenComplete(() => shown = null);
      }
    };
    for (var i = 0; i < 5; i++) {
      hub.started('r$i', incoming: true);
    }
    await settle();
    expect(find.byType(TransferMosaic), findsOneWidget);
    for (var i = 0; i < 5; i++) {
      expect(find.text('r$i.bin'), findsOneWidget);
    }
    hub.moved('r1', 40);
    await settle();
    expect(find.text('40 %'), findsOneWidget);
    hub.over('r0');
    hub.over('r1', ok: false);
    await settle();
    expect(find.text('Cerrar'), findsNothing);
    for (final id in ['r2', 'r3', 'r4']) {
      hub.over(id);
    }
    await settle(10);
    expect(find.text('4 de 5 finalizados'), findsOneWidget);
    // Two more, sent apart, while the window is still there.
    hub.started('s0', incoming: true);
    hub.started('s1', incoming: true);
    await settle();
    expect(find.byType(AlertDialog), findsOneWidget);
    expect(find.text('s1.bin'), findsOneWidget);
    expect(find.text('r0.bin'), findsOneWidget);
    expect(find.textContaining('5 de 7 listos'), findsOneWidget);
    hub.over('s0');
    hub.over('s1');
    await settle(10);
    expect(find.text('6 de 7 finalizados'), findsOneWidget);
    await t.tap(find.text('Cerrar'));
    await settle();
    expect(find.byType(AlertDialog), findsNothing);
    expect(shown, isNull);
  });

  testWidgets('a hundred files fit in the mosaic, on a phone too', (t) async {
    t.view.physicalSize = const Size(412, 900);
    t.view.devicePixelRatio = 1;
    addTearDown(t.view.reset);
    final hub = SendHub();
    late BuildContext ctx;
    await t.pumpWidget(
      MaterialApp(
        theme: buildTheme(
          Colors.blue,
          DynamicSchemeVariant.tonalSpot,
          Brightness.dark,
        ),
        home: Builder(
          builder: (c) {
            ctx = c;
            return const SizedBox();
          },
        ),
      ),
    );
    hub.onBatch = (b) => unawaited(showTransfer(ctx, hub, ValueNotifier([b])));
    for (var i = 0; i < 100; i++) {
      hub.started('r$i', incoming: true);
    }
    for (var i = 0; i < 12; i++) {
      await t.pump(const Duration(milliseconds: 200));
    }
    expect(find.text('r0.bin'), findsOneWidget);
    expect(find.text('r99.bin'), findsNothing, reason: 'built as it scrolls');
    await t.drag(find.byType(GridView), const Offset(0, -20000));
    for (var i = 0; i < 6; i++) {
      await t.pump(const Duration(milliseconds: 200));
    }
    expect(find.text('r99.bin'), findsOneWidget);
    for (var i = 0; i < 100; i++) {
      hub.over('r$i');
    }
    for (var i = 0; i < 15; i++) {
      await t.pump(const Duration(milliseconds: 200));
    }
    expect(find.text('100 archivos finalizados'), findsOneWidget);
    await t.pumpWidget(const SizedBox());
    await t.pump(const Duration(seconds: 10));
  });

  testWidgets('a send nobody could start closes its dialog', (t) async {
    final hub = SendHub();
    late BuildContext ctx;
    await t.pumpWidget(
      MaterialApp(
        home: Builder(
          builder: (c) {
            ctx = c;
            return const SizedBox();
          },
        ),
      ),
    );
    hub.onBatch = (b) => unawaited(showTransfer(ctx, hub, ValueNotifier([b])));
    await hub.sendPaths('p', ['malo']);
    for (var i = 0; i < 6; i++) {
      await t.pump(const Duration(milliseconds: 400));
    }
    expect(find.byType(AlertDialog), findsNothing);
  });

  testWidgets('one file: percentage, then «Finalizado»', (t) async {
    final hub = SendHub();
    late BuildContext ctx;
    await t.pumpWidget(
      MaterialApp(
        theme: buildTheme(
          Colors.blue,
          DynamicSchemeVariant.tonalSpot,
          Brightness.light,
        ),
        home: Builder(
          builder: (c) {
            ctx = c;
            return const SizedBox();
          },
        ),
      ),
    );
    hub.onBatch = (b) => unawaited(showTransfer(ctx, hub, ValueNotifier([b])));
    await hub.sendPaths('p', ['a']);
    hub.started('f0', size: 1000);
    hub.moved('f0', 500, 1000);
    for (var i = 0; i < 5; i++) {
      await t.pump(const Duration(milliseconds: 400));
    }
    expect(find.text('50 %'), findsOneWidget);
    hub.over('f0');
    for (var i = 0; i < 5; i++) {
      await t.pump(const Duration(milliseconds: 400));
    }
    expect(find.text('Finalizado'), findsOneWidget);
    expect(find.text('f0.bin'), findsOneWidget);
  });

  for (final ok in [true, false]) {
    testWidgets(ok ? 'a file received closes by itself after 5 s' : 'a failed receipt stays open', (t) async {
      final hub = SendHub();
      late BuildContext ctx;
      await t.pumpWidget(
        MaterialApp(
          theme: buildTheme(
            Colors.blue,
            DynamicSchemeVariant.tonalSpot,
            Brightness.light,
          ),
          home: Builder(
            builder: (c) {
              ctx = c;
              return const SizedBox();
            },
          ),
        ),
      );
      hub.onBatch = (b) => unawaited(showTransfer(ctx, hub, ValueNotifier([b])));
      hub.started('r0', incoming: true);
      await t.pump(const Duration(milliseconds: 400));
      hub.over('r0', ok: ok);
      for (var i = 0; i < 5; i++) {
        await t.pump(const Duration(milliseconds: 400));
      }
      expect(find.byType(AlertDialog), findsOneWidget, reason: 'still readable right after the end');
      await t.pump(const Duration(seconds: 4));
      for (var i = 0; i < 6; i++) {
        await t.pump(const Duration(milliseconds: 250)); // the closing animation
      }
      expect(find.byType(AlertDialog), ok ? findsNothing : findsOneWidget);
    });
  }

  testWidgets('a request for a file is good for ten minutes', (t) async {
    final hub = SendHub();
    final opened = <Batch>[];
    hub.onBatch = opened.add;
    hub.clock = () => DateTime.now().subtract(const Duration(minutes: 11));
    hub.expectFromPhone('p', 'd0.bin');
    hub.clock = DateTime.now;
    hub.started('d0', incoming: true);
    expect(opened.single.quiet, isFalse); // like a file nobody asked for
    hub.over('d0');
    await t.pump(const Duration(seconds: 2));
  });

  testWidgets('only the computer asked answers for a screenshot', (t) async {
    final hub = SendHub()..shotWanted = 'p';
    void shot(String id, String peer) => hub.onEvent(
      pb.Event.transferStarted(
        id: id,
        peerId: peer,
        peerName: peer,
        name: 'Captura-PC-1.jpg',
        size: BigInt.one,
        incoming: true,
      ),
    );
    shot('x', 'q');
    shot('y', 'p');
    expect(hub.active.map((x) => x.quiet), [false, true]);
    hub.over('x');
    hub.over('y');
    await t.pump(const Duration(seconds: 2));
  });
}
