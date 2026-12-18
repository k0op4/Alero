import 'dart:math' as math;
import 'generated_cover.dart' show iphoneName;
import 'dart:convert';
import 'dart:typed_data';
import 'dart:ui' show Color;

import 'device_image.dart';
import 'l10n.dart' show L10n, tr, tx;

/// Plain views of the app messages a paired device sends (`pb.x.*`, Protocol.md §6). Parsing only: unknown or
/// missing fields fall back to empty values, because the other side may be an older or newer version.

class ScreenShape {
  ScreenShape(this.w, this.h, this.radius, this.cutout, [this.wmm, this.hmm]);
  final int w, h, radius;

  /// Physical size of the panel as the phone measures it; null on older versions of the app.
  final double? wmm, hmm;

  /// Diagonal in inches, e.g. "6.1″".
  String? get inches => wmm == null || hmm == null
      ? null
      : '${(math.sqrt(wmm! * wmm! + hmm! * hmm!) / 25.4).toStringAsFixed(1)}″';

  /// Front camera hole/notch in screen pixels: (x, y, w, h).
  final (int, int, int, int)? cutout;

  static ScreenShape? from(Object? j) {
    if (j is! Map) return null;
    final w = (j['w'] as num?)?.toInt() ?? 0,
        h = (j['h'] as num?)?.toInt() ?? 0;
    if (w <= 0 || h <= 0) return null;
    final c = j['cutout'];
    return ScreenShape(
      w,
      h,
      (j['radius'] as num?)?.toInt() ?? 0,
      c is Map
          ? (
              (c['x'] as num).toInt(),
              (c['y'] as num).toInt(),
              (c['w'] as num).toInt(),
              (c['h'] as num).toInt(),
            )
          : null,
      (j['wmm'] as num?)?.toDouble(),
      (j['hmm'] as num?)?.toDouble(),
    );
  }
}

class PeerInfo {
  PeerInfo(this.j);
  final Map<String, dynamic> j;

  bool get phone => j['kind'] == 'phone';
  String get manufacturer => j['manufacturer'] as String? ?? '';
  String get model => j['model'] as String? ?? '';

  /// What identifies the exact model (`ro.product.*`); absent from older phones, then only manufacturer and model.
  PhoneId get phoneId => PhoneId(
    manufacturer: manufacturer,
    brand: j['brand'] as String? ?? '',
    model: model,
    device: j['device'] as String? ?? '',
    product: j['product'] as String? ?? '',
    // An iPhone sends its machine id (iPhone12,1); the name comes from that, also from the builds before 3.1.4+.
    marketName: (j['marketName'] as String?)?.isNotEmpty == true
        ? j['marketName'] as String
        : iphoneName(j['device'] as String? ?? ''),
  );
  String get os => j['os'] as String? ?? '';
  String get osVersion => j['osVersion'] as String? ?? '';
  String get osLabel => [os, osVersion].where((s) => s.isNotEmpty).join(' ');
  int get battery => ((j['battery'] as Map?)?['level'] as num?)?.toInt() ?? -1;
  bool get charging => (j['battery'] as Map?)?['charging'] == true;

  /// Power going into the battery now, measured by the phone (voltage × current); null if unplugged or unknown.
  double? get chargeWatts {
    final mw = (j['battery'] as Map?)?['mw'];
    return charging && mw is num && mw > 0 ? mw / 1000 : null;
  }

  /// Battery voltage measured with it, in volts (the charger's own voltage is not visible to apps).
  double? get chargeVolts {
    final mv = (j['battery'] as Map?)?['mv'];
    return mv is num && mv > 0 ? mv / 1000 : null;
  }

  /// "Buena" from 10 W (a phone charger), "Mala" from 5 W, "Deficiente" below (a weak port or cable).
  String get chargeState => switch (chargeWatts) {
    null => tx('en pausa'),
    final w when w >= 10 => tx('Buena'),
    final w when w >= 5 => tx('Mala'),
    _ => tx('Deficiente'),
  };

  /// "9,0 W · 4,31 V" for the Home status; null when the phone is not charging or cannot measure it.
  String? get chargeLabel {
    final mw = (j['battery'] as Map?)?['mw'];
    if (!charging || mw is! num) return null;
    final w = chargeWatts;
    if (w == null) return tx('Batería mantenida');
    String n(double v, int d) {
      final s = v.toStringAsFixed(d);
      return L10n.instance.en ? s : s.replaceAll('.', ',');
    }
    return [
      '${n(w, 1)} W',
      if (chargeVolts != null) '${n(chargeVolts!, 2)} V',
    ].join(' · ');
  }

  /// Same info with a fresh power reading (`pb.x.power`, sent between battery-level changes).
  PeerInfo withPower(Map<String, dynamic> p) => PeerInfo({
    ...j,
    'battery': {...?(j['battery'] as Map?), 'mw': p['mw'], 'mv': p['mv']},
  });
  int get storageFree =>
      ((j['storage'] as Map?)?['free'] as num?)?.toInt() ?? 0;
  int get storageTotal =>
      ((j['storage'] as Map?)?['total'] as num?)?.toInt() ?? 0;
  bool get notifAccess => j['notifAccess'] == true;

  /// The phone's owner lets this computer read and send SMS.
  bool get sms => j['sms'] == true;

  /// The phone's owner lets this computer answer, end and place calls.
  bool get calls => j['calls'] == true;

  /// A computer's remote-control capabilities (the "remote" field of its pb.x.info). Absent on phones and old versions.
  Map? get _remote => j['remote'] as Map?;
  bool get remoteAllowed => _remote?['allowed'] == true;
  bool get canInput => _remote?['input'] == true;
  bool get canScreen => _remote?['screen'] == true;

  /// Why this computer cannot share its screen (for example, Wayland without spectacle); empty when it can.
  String get screenNote => _remote?['screenNote'] as String? ?? '';
  bool get canMedia => _remote?['media'] == true;
  bool get canPower => _remote?['power'] == true;

  /// Laptops report a battery; desktops report none (-1).
  bool get hasBattery => battery >= 0;

  /// Same info with the user's switch changed (the computer tells us when its owner flips it).
  PeerInfo withAllowed(bool on) => PeerInfo({
    ...j,
    'remote': {...?_remote, 'allowed': on},
  });
  ScreenShape? get screen => ScreenShape.from(j['screen']);

  /// Dominant colours of the phone's wallpaper (ARGB), which Android hands to any app without a permission.
  List<Color> get wallpaperColors => [
    for (final c in ((j['wallpaper'] as Map?)?['colors'] as List? ?? const []))
      if (c is num) Color(c.toInt()),
  ];

  /// The user picked an actual image for the computer to draw (it arrives as pb.x.wallpaper).
  bool get wallpaperCustom => (j['wallpaper'] as Map?)?['custom'] == true;

  String get network => switch (j['network']) {
    'wifi' => 'Wi-Fi',
    'ethernet' => 'Ethernet',
    'cellular' => tx('Datos móviles'),
    _ => '',
  };

  /// "Wi-Fi 6 · 5 GHz · 1201 Mbps · señal buena"; empty when the phone sent no Wi-Fi details (older versions, not on Wi-Fi).
  String get wifiLabel {
    final w = j['wifi'] as Map? ?? const {};
    final mhz = (w['mhz'] as num?)?.toInt();
    final mbps = (w['mbps'] as num?)?.toInt();
    final rssi = (w['rssi'] as num?)?.toInt();
    final band = mhz == null
        ? null
        : mhz < 3000
        ? tx('2,4 GHz')
        : mhz < 5925
        ? '5 GHz'
        : '6 GHz';
    final gen = switch ((w['standard'] as num?)?.toInt()) {
      4 => 'Wi-Fi 4',
      5 => 'Wi-Fi 5',
      6 => band == '6 GHz' ? 'Wi-Fi 6E' : 'Wi-Fi 6',
      8 => 'Wi-Fi 7',
      _ => null,
    };
    final signal = rssi == null
        ? null
        : rssi >= -60
        ? tx('señal buena')
        : rssi >= -72
        ? tx('señal media')
        : tx('señal débil');
    return [?gen, ?band, if (mbps != null) '$mbps Mbps', ?signal].join(' · ');
  }
}

class PhoneNotif {
  PhoneNotif(Map j)
    : key = j['key'] as String? ?? '',
      app = j['app'] as String? ?? '',
      pkg = j['pkg'] as String? ?? '',
      title = j['title'] as String? ?? '',
      text = j['text'] as String? ?? '',
      time = DateTime.fromMillisecondsSinceEpoch(
        (j['time'] as num?)?.toInt() ?? 0,
      ),
      clearable = j['clearable'] != false,
      replyable = j['replyable'] == true,
      files = [...?(j['files'] as List?)?.whereType<String>()],
      markable = j['markable'] == true,
      mutable = j['mutable'] == true,
      chat = j['chat'] == true,
      sms = j['sms'] == true,
      conversation = j['conversation'] as String? ?? '',
      avatar = _picture(j['avatar']),
      messages = [
        for (final m in (j['messages'] as List? ?? []))
          if (m is Map) ChatMsg.fromNotif(m),
      ];
  final String key, app, pkg, title, text;
  final DateTime time;
  final bool clearable, replyable;

  /// The kinds of file (MIME types, `image/*`) its answer takes. Most apps take none: Android then lets nobody but
  /// their owner put a file in the chat.
  final List<String> files;

  /// Whether the answer takes a file of this name.
  bool takes(String name) {
    final ext = name.split('.').last.toLowerCase();
    final type = _types[ext] ?? 'application/octet-stream';
    return files.any(
      (f) =>
          f == '*/*' ||
          f == type ||
          (f.endsWith('/*') && type.startsWith(f.substring(0, f.length - 1))),
    );
  }

  static const _types = {
    'jpg': 'image/jpeg',
    'jpeg': 'image/jpeg',
    'png': 'image/png',
    'gif': 'image/gif',
    'webp': 'image/webp',
    'heic': 'image/heic',
    'mp4': 'video/mp4',
    'mov': 'video/quicktime',
    'webm': 'video/webm',
    'mkv': 'video/x-matroska',
    'mp3': 'audio/mpeg',
    'm4a': 'audio/mp4',
    'ogg': 'audio/ogg',
    'wav': 'audio/x-wav',
    'pdf': 'application/pdf',
  };

  /// The app has its own "mark as read" / "mute conversation" buttons.
  final bool markable, mutable;

  /// A messaging app's conversation, with the last messages its notification carries.
  final bool chat;

  /// Posted by the phone's default SMS app (the same conversation also comes through the SMS store).
  final bool sms;
  final String conversation;
  final List<ChatMsg> messages;

  /// The picture the app shows beside it on the phone (a chat's contact photo); null if it has none.
  final Uint8List? avatar;

  static Uint8List? _picture(Object? v) {
    if (v is! String || v.isEmpty) return null;
    try {
      return base64Decode(v);
    } catch (_) {
      return null;
    }
  }
}

/// The phone's quick controls (`pb.x.phone.state`).
class PhoneState {
  PhoneState(Map j)
    : dnd = j['dnd'] == true,
      dndAccess = j['dndAccess'] == true,
      torch = j['torch'] == true,
      finding = j['finding'] == true,
      callLog = j['callLog'] == true,
      ringer = j['ringer'] as String? ?? 'normal',
      media = (j['media'] as num?)?.toInt() ?? 0,
      mediaMax = (j['mediaMax'] as num?)?.toInt() ?? 15,
      ring = (j['ring'] as num?)?.toInt() ?? 0,
      ringMax = (j['ringMax'] as num?)?.toInt() ?? 7;
  final bool dnd, dndAccess, torch, finding, callLog;
  final String ringer;
  final int media, mediaMax, ring, ringMax;
}

/// One line of the phone's call log, or one contact number.
class CallEntry {
  CallEntry(Map j)
    : number = j['number'] as String? ?? '',
      name = j['name'] as String? ?? '',
      type = j['type'] as String? ?? '',
      date = DateTime.fromMillisecondsSinceEpoch(
        (j['date'] as num?)?.toInt() ?? 0,
      ),
      duration = (j['duration'] as num?)?.toInt() ?? 0;
  final String number, name, type;
  final DateTime date;
  final int duration;
  String get who => name.isNotEmpty ? name : number;
}

/// The phone's call right now (`pb.x.call`): nothing, ringing, or in progress.
class CallState {
  CallState(Map j)
    : active = j['active'] == true,
      ringing = j['ringing'] == true,
      canAnswer = j['canAnswer'] == true,
      name = j['name'] as String? ?? '',
      text = j['text'] as String? ?? '';
  final bool active, ringing, canAnswer;
  final String name, text;
}

/// One message of a conversation: an SMS/MMS from the phone's store or a line of a chat notification.
class ChatMsg {
  ChatMsg({
    required this.body,
    required this.time,
    required this.out,
    this.sender = '',
    this.media = 0,
    this.failed = false,
    this.id = '',
  });
  ChatMsg.fromNotif(Map m)
    : this(
        body: m['text'] as String? ?? '',
        time: DateTime.fromMillisecondsSinceEpoch(
          (m['time'] as num?)?.toInt() ?? 0,
        ),
        out: m['out'] == true,
        sender: m['sender'] as String? ?? '',
      );
  ChatMsg.fromSms(Map m)
    : this(
        id: m['id'] as String? ?? '',
        body: m['body'] as String? ?? '',
        time: DateTime.fromMillisecondsSinceEpoch(
          (m['date'] as num?)?.toInt() ?? 0,
        ),
        out: m['out'] == true,
        sender: m['sender'] as String? ?? '',
        media: (m['media'] as num?)?.toInt() ?? 0,
        failed: m['failed'] == true,
      );
  final String id, body, sender;
  final DateTime time;
  final bool out, failed;

  /// Attachments (pictures, audio) of an MMS; they stay on the phone.
  final int media;
}

class MediaState {
  MediaState(Map j)
    : active = j['active'] == true,
      app = j['app'] as String? ?? '',
      pkg = j['pkg'] as String? ?? '',
      cast = j['cast'] == true,
      title = j['title'] as String? ?? '',
      artist = j['artist'] as String? ?? '',
      album = j['album'] as String? ?? '',
      duration = (j['duration'] as num?)?.toInt() ?? 0,
      playing = j['playing'] == true,
      position = (j['position'] as num?)?.toInt() ?? 0,
      at = (j['at'] as num?)?.toInt() ?? 0,
      volume = (j['volume'] as num?)?.toInt() ?? 0,
      volumeMax = (j['volumeMax'] as num?)?.toInt() ?? 0,
      muted = j['muted'] == true,
      speed = (j['speed'] as num?)?.toDouble() ?? 1,
      actions = (j['actions'] as num?)?.toInt(),
      receivedAt = DateTime.now().millisecondsSinceEpoch,
      art = _bytes(j['art']),
      icon = _bytes(j['icon']);
  final bool active, playing;

  /// Played on another device (Chromecast, a speaker), not on the phone itself.
  final bool cast;
  final String app, pkg, title, artist, album;
  final int duration, position, at, volume, volumeMax;

  /// A computer's output is silenced (its volume level stays what it was).
  final bool muted;
  final Uint8List? art;

  /// The player's logo, sent by a computer (a phone's apps come by package, see `Hub.appIcons`).
  final Uint8List? icon;
  final double speed;
  final int? actions;
  final int receivedAt;
  bool supports(int flag) => actions == null || (actions! & flag) != 0;

  /// Position now, extrapolated from the last report while playing (the phone does not stream it).
  int get positionNow {
    if (!playing) return position;
    final elapsed = (DateTime.now().millisecondsSinceEpoch - receivedAt).clamp(
      0,
      15000,
    );
    final p = position + (elapsed * speed).round();
    return duration > 0 ? p.clamp(0, duration) : p.clamp(0, 1 << 53);
  }

  // The same cover (and app logo) arrives with every update (each few seconds): decode each once and hand back the
  // same bytes, so the image cache keeps the decoded picture instead of decoding it again.
  static final _decoded = <String, Uint8List>{};

  static Uint8List? _bytes(Object? s) {
    if (s is! String || s.isEmpty) return null;
    final hit = _decoded[s];
    if (hit != null) return hit;
    try {
      final bytes = base64Decode(s);
      if (_decoded.length >= 4) _decoded.remove(_decoded.keys.first);
      return _decoded[s] = bytes;
    } catch (_) {
      return null;
    }
  }
}

class ClipItem {
  ClipItem(this.text, this.peerName, this.incoming, [DateTime? at])
    : time = at ?? DateTime.now();

  static ClipItem? from(Map j) => j['text'] is! String || j['text'] == ''
      ? null
      : ClipItem(
          j['text'] as String,
          j['peer'] as String? ?? '',
          j['in'] != false,
          DateTime.fromMillisecondsSinceEpoch(
            (j['time'] as num?)?.toInt() ?? 0,
          ),
        );
  Map<String, Object?> toJson() => {
    'text': text,
    'peer': peerName,
    'in': incoming,
    'time': time.millisecondsSinceEpoch,
  };
  final String text, peerName;
  final bool incoming;
  final DateTime time;
}

/// The engine speaks English in a few details; this gives them the app's Spanish wording (which `tx` turns into
/// English when the app is in English). Unknown texts pass through unchanged.
String es(String m) {
  if (m.isEmpty) return m;
  final retry = RegExp(r'^(.*); retrying in (\d+)s \((\d+)/(\d+)\)$')
      .firstMatch(m);
  if (retry != null) {
    return tr('Sin conexión; reintento en {} s ({} de {})', [retry[2], retry[3], retry[4]]);
  }
  if (m.startsWith('cannot reach ')) {
    return tx('No se puede conectar; comprueba que el otro dispositivo tenga la app abierta');
  }
  if (m.startsWith('cannot read file')) return tx('No se puede leer el archivo');
  if (m.startsWith('bad address')) return tx('Dirección no válida');
  return switch (m) {
    'connection lost' => tx('Se perdió la conexión'),
    'paused' => tx('Pulsa Conectar para volver a usarlo'),
    'paused_remote' => tx('Se volverá a conectar cuando lo conecten desde allí'),
    'that device is disconnected: connect it first' =>
      tx('Ese dispositivo está desconectado; conéctalo primero'),
    'the other device no longer trusts this one' ||
    'the other device does not trust this one' =>
      tx('El otro dispositivo ya no confía en este'),
    'that device is not paired' => tx('Ese dispositivo no está emparejado'),
    'that device has not been seen on the network' =>
      tx('Ese dispositivo no está en la red ahora'),
    'this transfer cannot be retried' =>
      tx('Esta transferencia no se puede reintentar'),
    'file name not allowed' => tx('Nombre de archivo no permitido'),
    'checksum mismatch' => tx('El archivo llegó dañado'),
    'message too large' => tx('El contenido es demasiado grande'),
    'peer address unknown' => tx('No se conoce la dirección del otro dispositivo'),
    _ => m,
  };
}
