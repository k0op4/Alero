import 'chats.dart';
import 'hub.dart';
import 'remote.dart';
import 'sms_client.dart';

/// One row of the unified inbox: an SMS/MMS conversation from the phone's store, or a messaging app's conversation.
class Convo {
  Convo.sms(SmsThread t, {required this.unread})
    : key = 'sms:${t.id}',
      title = t.name.isNotEmpty ? t.name : t.addresses.join(', '),
      snippet = t.snippet,
      time = t.date,
      source = 'SMS',
      thread = t,
      chat = null;
  Convo.app(Chat c)
    : key = 'app:${c.notif.key}',
      title = c.notif.conversation.isNotEmpty
          ? c.notif.conversation
          : c.notif.title,
      snippet = c.last?.body ?? c.notif.text,
      time = c.time,
      unread = c.unread,
      source = c.notif.app,
      thread = null,
      chat = c;
  final String key, title, snippet, source;
  final DateTime time;
  final bool unread;
  final SmsThread? thread;
  final Chat? chat;
  PhoneNotif? get notif => chat?.notif;

  /// SMS threads and app chats of a phone together, newest first; [query] filters by name or text. The Mensajes
  /// badge counts this same list, so the two cannot disagree.
  static List<Convo> inbox(Hub hub, String peerId, [String query = '']) {
    final threads = hub.sms.peerId == peerId && hub.info[peerId]?.sms == true
        ? hub.sms.threads
        : const <SmsThread>[];
    final q = query.trim().toLowerCase();
    return [
          for (final t in threads)
            Convo.sms(t, unread: !t.read && !hub.smsSeen(peerId, t)),
          for (final c in hub.chats(peerId).all)
            if (!_sameAsSms(c, threads)) Convo.app(c),
        ]
        .where(
          (c) =>
              q.isEmpty ||
              c.title.toLowerCase().contains(q) ||
              c.snippet.toLowerCase().contains(q),
        )
        .toList()
      ..sort((a, b) => b.time.compareTo(a.time));
  }

  static final _notDigit = RegExp(r'\D');

  /// The SMS app's notification of a chat the SMS store already lists. An RCS chat is not in the store, so it
  /// stays: by name, and only if the store's copy is at least as recent.
  static bool _sameAsSms(Chat c, List<SmsThread> threads) {
    if (!c.notif.sms) return false;
    final name = c.notif.conversation.isNotEmpty
        ? c.notif.conversation
        : c.notif.title;
    String digits(String s) => s.replaceAll(_notDigit, '');
    final number = digits(name);
    return threads.any((t) {
      final same =
          t.name == name ||
          t.addresses.contains(name) ||
          (number.length >= 6 &&
              t.addresses.any((a) => digits(a).endsWith(number)));
      // The store stamps a message seconds away from when its notification was posted.
      return same &&
          !t.date.isBefore(c.time.subtract(const Duration(minutes: 2)));
    });
  }
}
