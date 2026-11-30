import 'remote.dart';

String msgKey(ChatMsg m) => '${m.time.millisecondsSinceEpoch}|${m.body}';

/// One conversation of a messaging app, put together from its notifications. A notification carries only the last
/// few messages (often just the unread ones) and goes away when it is read or answered; the conversation stays for
/// as long as Alero is open. Never written to disk.
class Chat {
  Chat(this.notif);

  /// The last notification seen; [live] tells whether it is still on the phone.
  PhoneNotif notif;
  bool live = true;

  /// Oldest first, as the phone's clock orders them.
  final _items = <_Item>[];

  /// The user looked at everything up to here (here, or on the phone).
  bool _seen = false;

  ChatMsg? get last => _items.lastOrNull?.m;

  List<ChatMsg> get messages => [for (final i in _items) i.m];

  DateTime get time => _items.isEmpty ? notif.time : _items.last.at;

  /// Something the user has not seen nor answered.
  bool get unread => live && !_seen && _items.isNotEmpty && !_items.last.m.out;

  /// The last thing in it is the user's own answer: no longer news, although Android may keep the notification.
  bool get answered => _items.isNotEmpty && _items.last.m.out;

  /// Returns true when it brought something new from the other side.
  bool post(PhoneNotif n) {
    final again = !live;
    notif = n;
    live = true;
    final lines = n.messages.isNotEmpty
        ? n.messages
        : [
            if (n.text.isNotEmpty)
              ChatMsg(body: n.text, time: n.time, out: false, sender: n.title),
          ];
    // Android's contract is oldest first, but some apps list the newest first. Dart's sort is not stable.
    final sorted = [for (final (i, m) in lines.indexed) (i, _at(m, n), m)]
      ..sort((a, b) {
        final c = a.$2.compareTo(b.$2);
        return c != 0 ? c : a.$1.compareTo(b.$1);
      });
    var fresh = false;
    // A notification that does not list its messages repeats its text on every update.
    final plain = n.messages.isEmpty;
    for (final (_, at, m) in sorted) {
      final key = '${at.millisecondsSinceEpoch}|${m.body}';
      var known = _items.where((i) => i.keys.contains(key)).firstOrNull;
      // The echo of an answer sent from here, with whatever time and name the app gives it.
      known ??= _items
          .where(
            (i) =>
                i.local &&
                !i.echoed &&
                i.m.body == m.body &&
                // Under the contact's name only right after it: later, the contact wrote the same.
                (m.out || DateTime.now().difference(i.m.time).inSeconds < 30),
          )
          .firstOrNull;
      if (known == null && plain && !again && _items.isNotEmpty && _items.last.m.body == m.body) {
        known = _items.last;
      }
      if (known != null) {
        known.keys.add(key);
        if (known.local) known.echoed = true;
        if (m.out && !known.m.out) {
          known.m = ChatMsg(body: m.body, time: known.m.time, out: true);
        }
        continue;
      }
      final item = _Item(
        m.time.millisecondsSinceEpoch > 0
            ? m
            : ChatMsg(body: m.body, time: at, out: m.out, sender: m.sender),
        at,
        {key},
      );
      var i = _items.length;
      while (i > 0 && _items[i - 1].at.isAfter(at)) {
        i--;
      }
      _items.insert(i, item);
      if (!m.out) fresh = true;
    }
    if (_items.length > 300) _items.removeRange(0, _items.length - 300);
    if (fresh) _seen = false;
    return fresh;
  }

  static DateTime _at(ChatMsg m, PhoneNotif n) =>
      m.time.millisecondsSinceEpoch > 0 ? m.time : n.time;

  /// An answer Android accepted. It goes after everything there was: ordered by the phone's clock, not this one's.
  void reply(String text) {
    final last = _items.isEmpty ? notif.time : _items.last.at;
    _items.add(
      _Item(
        ChatMsg(body: text, time: DateTime.now(), out: true),
        last.add(const Duration(milliseconds: 1)),
        {},
        local: true,
      ),
    );
    _seen = true;
  }

  void seen() => _seen = true;
}

class _Item {
  _Item(this.m, this.at, this.keys, {this.local = false});
  ChatMsg m;
  final DateTime at;

  /// The time and text the app has given this message (an answer's echo may come with several).
  final Set<String> keys;
  final bool local;
  bool echoed = false;
}

/// The conversations of one phone's messaging apps.
class Chats {
  final _all = <String, Chat>{};
  Iterable<Chat> get all => _all.values;
  Chat? operator [](String key) => _all[key];

  void post(PhoneNotif n) {
    if (!n.chat) return;
    final c = _all[n.key];
    if (c == null) {
      _all[n.key] = Chat(n)..post(n);
      while (_all.length > 60) {
        final old = _all.entries.where((e) => !e.value.live).firstOrNull ?? _all.entries.first;
        _all.remove(old.key);
      }
    } else {
      c.post(n);
    }
  }

  /// Read, answered or dismissed on the phone.
  void gone(String key) => _all[key]?.live = false;

  /// What the phone has now, after a (re)connection.
  void snapshot(List<PhoneNotif> list) {
    final keys = {for (final n in list) n.key};
    for (final c in _all.entries) {
      if (!keys.contains(c.key)) c.value.live = false;
    }
    list.forEach(post);
  }
}

/// Answers sent from here until the phone lists them, each after the messages there were when it was sent and
/// before whatever came later. Each reply keeps those messages: its echo is a new one with the same text.
List<ChatMsg> mergeReplies(
  List<ChatMsg> msgs,
  List<(ChatMsg, Set<String>)> replies,
) {
  final out = [...msgs];
  final echoed = <int>{};
  final pending = <(ChatMsg, Set<String>)>[];
  for (final r in replies) {
    final (reply, before) = r;
    var i = -1;
    for (var j = 0; j < out.length && i < 0; j++) {
      final m = out[j];
      if (m.body == reply.body &&
          !before.contains(msgKey(m)) &&
          !echoed.contains(j)) {
        i = j;
      }
    }
    if (i < 0) {
      pending.add(r);
      continue;
    }
    echoed.add(i);
    final m = out[i];
    if (!m.out) out[i] = ChatMsg(body: m.body, time: m.time, out: true);
  }
  for (final (reply, before) in pending) {
    var at = out.length;
    final last = out.lastIndexWhere((m) => before.contains(msgKey(m)));
    if (last >= 0) {
      at = last + 1;
      // After the answers placed there before this one.
      while (at < out.length && pending.any((p) => identical(p.$1, out[at]))) {
        at++;
      }
    }
    out.insert(at, reply);
  }
  return out;
}
