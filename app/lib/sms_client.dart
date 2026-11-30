import 'dart:async';

import 'package:flutter/foundation.dart';

import 'chats.dart';
import 'hub.dart';
import 'remote.dart';
import 'l10n.dart' show tx;

class SmsThread {
  SmsThread(Map j)
    : id = (j['thread'] as num?)?.toInt() ?? -1,
      name = j['name'] as String? ?? '',
      addresses = [for (final a in (j['addresses'] as List? ?? [])) '$a'],
      snippet = j['snippet'] as String? ?? '',
      date = DateTime.fromMillisecondsSinceEpoch(
        (j['date'] as num?)?.toInt() ?? 0,
      ),
      read = j['read'] != false;
  final int id;
  final String name, snippet;
  final List<String> addresses;
  final DateTime date;
  final bool read;
  bool get group => addresses.length > 1;
}

/// The computer's side of the phone's SMS and MMS (`pb.x.sms.*`). It only asks; the phone decides and sends.
class SmsClient extends ChangeNotifier {
  SmsClient(this.hub);
  final Hub hub;

  String? peerId;
  List<SmsThread> threads = [];
  final messages = <int, List<ChatMsg>>{};
  bool loading = false;

  /// null, or why the phone does not answer: not_allowed, no_permission, offline.
  String? error;
  int? open;
  Timer? _timeout, _debounce;
  final _sends = <String, Completer<void>>{};
  int _next = 0;

  /// Called on every hub change: for the same phone it must never wipe what is on screen (an open chat vanished
  /// mid-typing), only retry once the phone stopped answering.
  void start(String peer) {
    if (peerId == peer) {
      if ((error == 'offline' || _stale) && !loading) refresh();
      return;
    }
    peerId = peer;
    open = null;
    threads = [];
    messages.clear();
    _pending.clear();
    error = null;
    refresh();
  }

  /// The phone (re)connected: changes made meanwhile were not announced, so what is here may be old.
  void stale(String peer) {
    if (peer != peerId) return;
    _stale = true;
    _timeout?.cancel();
    loading = false; // an answer from before the drop will not come
  }

  bool _stale = false;

  void refresh() {
    if (peerId == null) return;
    loading = true;
    _stale = false;
    hub.sendMessage(peerId!, 'pb.x.sms.threads.request', {});
    if (open != null) {
      hub.sendMessage(peerId!, 'pb.x.sms.thread', {'thread': open});
    }
    _timeout?.cancel();
    _timeout = Timer(const Duration(seconds: 8), () {
      if (!loading) return;
      loading = false;
      error ??= 'offline';
      notifyListeners();
    });
    notifyListeners();
  }

  final _pending = <int, List<(ChatMsg, Set<String>)>>{};

  /// The messages of a thread with the ones just sent from here, which the phone lists a moment later.
  List<ChatMsg>? messagesOf(int thread) {
    final known = messages[thread];
    if (known == null) return null;
    final waiting = _pending[thread] ?? const <(ChatMsg, Set<String>)>[];
    return waiting.isEmpty ? known : mergeReplies(known, waiting);
  }

  void select(int thread) {
    open = thread;
    hub.sendMessage(peerId!, 'pb.x.sms.thread', {'thread': thread});
    notifyListeners();
  }

  /// Completes when the phone handed the text to Android; throws a StateError with the reason otherwise.
  Future<void> send(int thread, String text) {
    final request = '${_next++}';
    final done = _sends[request] = Completer<void>();
    hub.sendMessage(peerId!, 'pb.x.sms.send', {
      'thread': thread,
      'text': text,
      'request': request,
    });
    return done.future
        .timeout(
          const Duration(seconds: 15),
          onTimeout: () => throw TimeoutException(tx('sin respuesta')),
        )
        .then((_) {
          (_pending[thread] ??= []).add((
            ChatMsg(body: text, time: DateTime.now(), out: true),
            {for (final m in messages[thread] ?? const <ChatMsg>[]) msgKey(m)},
          ));
          notifyListeners();
        })
        .whenComplete(() => _sends.remove(request));
  }

  static String sendError(String? e) => switch (e) {
    'group' => tx('Los grupos necesitan MMS: solo la app de mensajes del teléfono puede enviarlos.'),
    'no_permission' => tx('Falta el permiso para enviar SMS en el teléfono.'),
    'no_thread' => tx('La conversación ya no existe en el teléfono.'),
    'empty' => tx('El mensaje está vacío.'),
    _ => tx('El teléfono no pudo enviar el SMS.'),
  };

  void onMessage(String peer, String kind, Map<String, dynamic> b) {
    if (peer != peerId) return;
    switch (kind) {
      case 'pb.x.sms.threads':
        _timeout?.cancel();
        loading = false;
        error = null;
        threads = [
          for (final t in (b['items'] as List? ?? []))
            if (t is Map) SmsThread(t),
        ];
        hub.smsListed(peer);
      case 'pb.x.sms.messages':
        final id = (b['thread'] as num?)?.toInt();
        if (id == null) return;
        messages[id] = [
          for (final m in (b['items'] as List? ?? []))
            if (m is Map) ChatMsg.fromSms(m),
        ];
        // Listed by the phone now (or old enough that it never will be): the phone's copy is the one to show.
        _pending[id]?.removeWhere(
          (p) =>
              messages[id]!.any(
                (m) => m.out && m.body == p.$1.body && !p.$2.contains(msgKey(m)),
              ) ||
              DateTime.now().difference(p.$1.time).inMinutes >= 2,
        );
      case 'pb.x.sms.sent':
        final done = _sends[b['request'] as String? ?? ''];
        if (done == null || done.isCompleted) return;
        b['ok'] == true
            ? done.complete()
            : done.completeError(StateError(sendError(b['error'] as String?)));
        return;
      case 'pb.x.sms.denied':
        _timeout?.cancel();
        loading = false;
        error = b['reason'] as String? ?? 'not_allowed';
      case 'pb.x.sms.changed':
        _debounce?.cancel();
        _debounce = Timer(const Duration(milliseconds: 500), refresh);
        return;
    }
    notifyListeners();
  }

  @override
  void dispose() {
    _timeout?.cancel();
    _debounce?.cancel();
    super.dispose();
  }
}
