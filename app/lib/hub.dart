import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:ui' as ui
    show Image, ImmutableBuffer, ImageDescriptor, PlatformDispatcher;
import 'dart:ui' show AppExitResponse, AppLifecycleState;

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart' show AppLifecycleListener;
import 'package:path_provider/path_provider.dart';

import 'batch.dart';
import 'chats.dart';
import 'convo.dart';
import 'device_image.dart';
import 'generated_cover.dart';
import 'fs_client.dart';
import 'haptic.dart';
import 'island_prefs.dart' show normalizeHex;
import 'l10n.dart' show L10n, tr, tx;
import 'native.dart';
import 'ui/theme.dart' show isMobileOs;
import 'net_check.dart';
import 'pc_remote.dart';
import 'pc_files.dart';
import 'phone_control.dart';
import 'remote.dart';
import 'sms_client.dart';
import 'scrcpy.dart';
import 'src/rust/api/engine.dart' as pb;

class Xfer {
  Xfer(this.id, this.peerName, this.name, this.size, this.incoming);
  final String id, peerName, name;
  final int size;
  final bool incoming;
  int done = 0, rate = 0;
  String note = '';

  /// Who sends or receives it (set when the engine reports the transfer).
  String peerId = '';

  /// A file the app asked for itself (explorer download, screenshot): no transfer dialog for it.
  bool quiet = false;
}

/// A transfer that ended in this run: what the transfer dialog shows when it is over.
class Ended {
  Ended(this.x, this.ok, this.error, {this.cancelled = false});
  final Xfer x;
  final bool ok, cancelled;
  final String error;

  /// Where Android left a received file, once moved to Descargas.
  String where = '';

}

/// Single owner of what the UI shows. Mirrors engine events into plain state; no protocol or trust logic here.
/// Height of a lone received picture in the transfer dialog, in logical pixels.
const arrivedHeight = 200.0;

double get _dpr =>
    ui.PlatformDispatcher.instance.views.firstOrNull?.devicePixelRatio ?? 2;

class Hub extends ChangeNotifier {
  List<pb.Peer> peers = [];
  List<Xfer> active = [];

  /// Transfers by group, newest last: the open ones and a few that ended.
  final batches = <Batch>[];

  /// Small pictures of the photos being sent or received, by transfer id, for the window that shows them.
  final thumbs = <String, ui.Image>{};

  /// [height]: decoded to that many pixels high (a lone picture's preview), else its short side fills a tile.
  Future<void> _thumb(String id, String name, String path, {int? height}) async {
    if (path.isEmpty ||
        !RegExp(
          r'\.(jpe?g|png|gif|webp|bmp)$',
          caseSensitive: false,
        ).hasMatch(name)) {
      return;
    }
    try {
      final buffer = await ui.ImmutableBuffer.fromFilePath(path);
      final d = await ui.ImageDescriptor.encoded(buffer);
      // The short side fills a tile.
      final tall = d.height > d.width;
      final codec = await d.instantiateCodec(
        targetWidth: height == null && tall ? 240 : null,
        targetHeight: height ?? (tall ? null : 240),
      );
      thumbs[id] = (await codec.getNextFrame()).image;
      codec.dispose();
      d.dispose();
      buffer.dispose();
      while (thumbs.length > 120) {
        thumbs.remove(thumbs.keys.first);
      }
      notifyListeners();
    } catch (_) {
      // not a picture this device can read: its type's tile shows
    }
  }
  final _batchTimers = <Batch, Timer>{};
  List<pb.HistoryItem> history = [];
  List<String> diagnostics = [];
  pb.Event_PairRequest? pairPrompt;

  /// Files waiting for the user's yes, oldest first. Several files sent at once ask once.
  final offers = <pb.Event_TransferOffer>[];
  pb.Event_TransferOffer? get offer => offers.firstOrNull;

  /// The ones the question on screen is about: every file waiting from the same device.
  List<pb.Event_TransferOffer> get offerGroup => [
    for (final o in offers)
      if (o.peerId == offer?.peerId) o,
  ];
  String myId = '', name = '', downloads = '', startError = '';
  bool autoAccept = true;
  bool checkUpdates = true;

  /// Sounds when a transfer ends (the daemon and the Android service play them).
  bool sounds = true;
  final messages = StreamController<String>.broadcast();
  // Network diagnostics are needed by the QR screen, not by Android's
  // background transfer/notification service.
  bool _uiVisible = true;

  /// The window (or the app) can be seen: what it shows counts as looked at.
  bool get uiVisible => _uiVisible;
  AppLifecycleListener? _uiLifecycle;

  /// What paired devices report about themselves (`pb.x.*`), by peer id.
  final info = <String, PeerInfo>{};
  final notifs = <String, List<PhoneNotif>>{};

  /// Messaging apps' conversations by phone, kept while Alero is open (see [Chats]).
  final _chats = <String, Chats>{};
  Chats chats(String peerId) => _chats[peerId] ??= Chats();

  /// Notifications worth listing on the computer: a chat whose last message is the user's own answer is done,
  /// though it stays on the phone so it can still be answered from Mensajes. So is the SMS app's notice of a
  /// thread answered elsewhere (here, or another computer): the phone keeps it, the store says it is read.
  List<PhoneNotif> freshNotifs(String peerId) {
    final read = sms.peerId == peerId ? sms.threads.where((t) => t.read).toList() : const <SmsThread>[];
    bool done(PhoneNotif n) {
      final c = _chats[peerId]?[n.key];
      return n.chat && c != null && (c.answered || n.sms && Convo.sameAsSms(c, read));
    }
    return [
      for (final n in notifs[peerId] ?? const <PhoneNotif>[])
        if (!done(n)) n,
    ];
  }

  /// Conversations in Mensajes with something unseen, on the connected phone.
  int get unreadConvos {
    final id = activePhone?.id;
    if (id == null) return 0;
    return Convo.inbox(this, id).where((c) => c.unread).length;
  }

  /// SMS threads looked at here: thread id -> date of its last message then. Alero cannot mark them read on the
  /// phone (only its SMS app can), so it remembers.
  final _smsSeen = <String, Map<String, int>>{};
  bool smsSeen(String peerId, SmsThread t) =>
      (_smsSeen[peerId]?['${t.id}'] ?? 0) >= t.date.millisecondsSinceEpoch;

  /// The first time a phone's SMS are seen here, what was already there is not news: some phones keep years of unread
  /// messages (banks, operators), and a counter that starts at 19 says nothing.
  void smsListed(String peerId) {
    if (_smsSeen.containsKey(peerId)) return;
    _smsSeen[peerId] = {};
    final day = DateTime.now().subtract(const Duration(days: 1));
    _seenSms(peerId, sms.threads.where((t) => t.date.isBefore(day)));
  }

  void _seenSms(String peerId, Iterable<SmsThread> threads) {
    final m = _smsSeen[peerId] ??= {};
    for (final t in threads) {
      m['${t.id}'] = t.date.millisecondsSinceEpoch;
    }
    while (m.length > 300) {
      m.remove(m.keys.first);
    }
    saveSettings();
  }

  /// «Marcar todo como leído», here only: Alero cannot change the phone's own messages.
  void seenAllConvos(String peerId) {
    for (final c in chats(peerId).all) {
      c.seen();
    }
    if (sms.peerId == peerId) {
      _seenSms(peerId, sms.threads.where((t) => !t.read));
    }
    notifyListeners();
  }

  void seenConvo(String peerId, {Chat? chat, SmsThread? thread}) {
    chat?.seen();
    // Not now: this is called from listeners of this very hub.
    scheduleMicrotask(notifyListeners);
    if (thread != null && !thread.read && !smsSeen(peerId, thread)) {
      _seenSms(peerId, [thread]);
    }
  }
  final _replies = <String, (String, String, Completer<void>)>{};
  int _replyId = 0;
  bool setupDone = false;

  void finishSetup() {
    setupDone = true;
    saveSettings();
    notifyListeners();
  }

  void reopenSetup() {
    setupDone = false;
    saveSettings();
    notifyListeners();
  }

  /// App icon (PNG) by package: the phone sends it once per app, so later rows reuse it.
  final appIcons = <String, Uint8List>{};
  final _iconAsked = <String>{};

  PhoneNotif _notif(Map j) {
    final n = PhoneNotif(j);
    final icon = j['icon'] as String? ?? '';
    if (n.pkg.isNotEmpty && icon.isNotEmpty) {
      appIcons[n.pkg] = base64Decode(icon);
    }
    return n;
  }

  final media = <String, MediaState>{};

  /// The call on each phone, while there is one.
  final calls = <String, CallState>{};

  /// Quick controls, call log and the last contact search, by phone.
  final phoneState = <String, PhoneState>{};
  final callLog = <String, List<CallEntry>>{};
  final contacts = <String, List<CallEntry>>{};

  /// The paired device picked in Home's chips, or null when none is picked (or it is no longer paired).
  pb.Peer? get pickedPeer =>
      peers.where((p) => p.trusted && p.id == activePeerId).firstOrNull;

  /// The connected phone the computer's phone pages (Mensajes, Llamadas, Notificaciones, Fotos, Explorador) show:
  /// the picked device when it is a phone, null when the picked one is a computer or is offline; with nothing
  /// picked, the first connected phone. Each device shows its own data, never another phone's.
  pb.Peer? get activePhone {
    final picked = pickedPeer;
    if (picked == null) return connectedPhone;
    final live =
        picked.state == pb.PeerState.connected &&
        info[picked.id]?.phone == true;
    return live ? picked : null;
  }

  /// The paired phone connected now, or null (the first one: use [activePhone] for what a page shows).
  pb.Peer? get connectedPhone => peers
      .where(
        (p) =>
            p.trusted &&
            p.state == pb.PeerState.connected &&
            info[p.id]?.phone == true,
      )
      .firstOrNull;

  /// `what` is dnd, torch, ringer, volume, find, state.request, calllog.request or contacts.
  Future<void> phoneCmd(
    String peerId,
    String what, [
    Map<String, Object?> body = const {},
  ]) => _send(peerId, 'pb.x.phone.$what', body);
  final wallpaper = <String, Uint8List>{};

  /// Commercial name and back cover of each connected phone (computer side), by peer id.
  final look = <String, DeviceLook>{};
  final _lookKey = <String, String>{};
  DeviceImages images = DeviceImages(() async {
    final d = Directory(
      '${(await getApplicationSupportDirectory()).path}/device-covers',
    );
    return d.create(recursive: true);
  });

  /// Cache answers at once and the network fills in later; the connection never waits for it.
  void _resolveLook(String peerId, PeerInfo i) {
    if (isMobileOs || !i.phone) return;
    final id = i.phoneId;
    if (_lookKey[peerId] == id.key) return;
    _lookKey[peerId] = id.key;
    look[peerId] = DeviceLook(
      id.localName,
    ); // stale picture of a previous phone must not linger
    images.look(id).then((l) {
      if (_lookKey[peerId] != id.key) {
        return; // another phone connected meanwhile
      }
      look[peerId] = l;
      _writeIslandDevices();
      notifyListeners();
      if (l.file == null) _drawCover(peerId, i, l);
    });
  }

  /// No verified photo for this model: the sidebar and the island still show a back cover, drawn here.
  Future<void> _drawCover(String peerId, PeerInfo i, DeviceLook l) async {
    if (Platform.environment.containsKey('FLUTTER_TEST')) return;
    final id = i.phoneId;
    final dir = await images.dir();
    final file = await generatedCover(
      dir,
      id.key,
      apple: i.manufacturer.toLowerCase() == 'apple',
      lenses: RegExp('pro', caseSensitive: false).hasMatch(l.name) ? 3 : 2,
      vertical: RegExp(r'iPhone (11|XR)$').hasMatch(l.name),
    );
    if (file == null || _lookKey[peerId] != id.key || look[peerId]?.file != null) return;
    look[peerId] = DeviceLook(l.name, file: file, body: l.body);
    _writeIslandDevices();
    notifyListeners();
  }

  /// Alero Island (drawn by the daemon) shows each phone's picture: it reads this list of paths.
  void _writeIslandDevices() {
    try {
      final f = File('${_settings.parent.path}/island-devices.json');
      final tmp = File('${f.path}.tmp');
      tmp.writeAsStringSync(jsonEncode({
        for (final e in look.entries)
          if (e.value.file != null) e.key: e.value.file!.path,
      }));
      tmp.renameSync(f.path);
    } catch (_) {
      // Only decoration: the island draws its generic phone.
    }
  }

  /// Phone side: drives a paired computer (mouse, keys, volume, media, screenshots, its screen).
  late final remote = PcRemote(this);

  /// Computer side: browsing a phone's files. Files it asks for are accepted without a prompt (we asked).
  late final fs = FsClient(this);
  late final pcFs = PcFilesClient(this);
  late final sms = SmsClient(this);

  /// Files the user asked a device for, by (device, name): only that device's offer skips the question.
  final _expected = <(String, String), (bool, DateTime)>{};

  @visibleForTesting
  DateTime Function() clock = DateTime.now;

  bool _stale(DateTime asked) =>
      clock().difference(asked) > const Duration(minutes: 10);

  void expectFromPhone(String peerId, String name, {bool open = false}) {
    _expected.removeWhere((_, v) => _stale(v.$2));
    _expected[(peerId, name)] = (open, clock());
  }

  /// Asked for, and not too long ago. Looked at when a file is offered or starts, never while it downloads.
  bool _isExpected(String peerId, String name) {
    final v = _expected[(peerId, name)];
    if (v != null && _stale(v.$2)) _expected.remove((peerId, name));
    return _expected.containsKey((peerId, name));
  }

  ScreenFeed? screen;

  /// The computer we asked for a screenshot, and the one that arrived (the UI shows it, then clears it).
  String? shotWanted;
  Shot? shot;

  /// Computer side: the owner's switch for remote control. The daemon reads the same file (remote.json).
  bool remoteAllow = false;
  List<String> pcFolders = const [];
  bool pcFilesWrite = false;
  final clips = <ClipItem>[];

  /// Android: special access for notifications/media, and the normal notification permission.
  bool notifAccess = false, notifPermission = true;

  /// Android: keep the connection waiting in the background (a silent notification), and whether the user
  /// chose a wallpaper image to show on the computer.
  bool background = false, customWallpaper = false;

  /// Android: may a paired computer browse this phone's files (photos, videos, music, chosen folders)?
  bool filesAllowed = false, filesPermission = false;
  List<String> filesFolders = const [];

  /// Android: apps muted from a computer, as (package, name).
  List<(String, String)> mutedApps = const [];

  /// Android: SMS on the computer is switched on / Android granted reading SMS.
  bool smsAllowed = false, smsPermission = false;

  /// Android: received APKs may open the system installer.
  bool installAllowed = false;

  /// Libraries Android lets this app read in full ('images', 'video', 'audio'), and whether only some photos are shared.
  Set<String> filesMedia = const {};
  bool filesLimited = false, allFiles = false;

  /// Files/text another Android app shared with us, waiting for the user to pick a device.
  Shared? share;

  /// 'system' | 'light' | 'dark'. A notifier of its own so only the theme (not the whole app) rebuilds.
  final themeMode = ValueNotifier('dark');

  /// Pure-black variant of the dark theme; independent of the mode above (it only shows while dark is in use).
  final amoled = ValueNotifier(true);

  /// Color style, apart from light/dark: 'alero' (monochrome identity) or 'expressive' (Material 3 Expressive
  /// tonal palette). Shapes, icons and motion are the same in both; only colors change.
  final colorStyle = ValueNotifier('alero');

  /// Where the Expressive palette comes from: 'wallpaper' (the system color) or a fixed seed as hex 'ff2f6b5e'.
  final colorSeed = ValueNotifier('wallpaper');

  /// Computer, Alero style: tint of the background and surfaces, and the accent on buttons and selections.
  /// '#RRGGBB', or '' for Alero's neutral, monochrome identity.
  final bgColor = ValueNotifier('');
  final accentColor = ValueNotifier('');

  /// Size of Home's tiles (padding and spacing): compact, normal or large.
  final tileSize = ValueNotifier('normal');

  /// Home's tiles in the order the user chose, and the ones switched off (see `homeTiles`).
  List<String> homeOrder = [];
  Set<String> homeHidden = {};

  /// The paired device Home and its shortcuts act on when several are paired (empty: the first online).
  String activePeerId = '';

  /// Width of each "Controles del teléfono" tile, in grid columns, by label (long press to change).
  final controlSpans = <String, int>{};

  /// The phone controls in the order the user chose, and the ones switched off.
  /// Set by the shell: runs a phone control the island asked for (peer id, control key of `controlNames`).
  /// Asked before the shell is up (the island started the app for it): it waits in [islandQueue].
  void Function(String peerId, String what)? onIslandControl;
  final islandQueue = <(String, String)>[];
  List<String> controlOrder = [];
  Set<String> controlHidden = {};
  String get theme => themeMode.value;

  late File _settings;
  final _fds =
      <
        String,
        int
      >{}; // transfer id -> Android descriptor to close when it ends

  Future<void> start() async {
    final data = Directory(
      '${(await getApplicationSupportDirectory()).path}/pb',
    );
    final dl = Platform.isAndroid
        ? '${(await getApplicationSupportDirectory()).path}/incoming' // moved to Downloads by Native.publish
        : Platform.isIOS
        ? '${(await getApplicationDocumentsDirectory()).path}/Alero' // shown in the Files app
        : '${(await getDownloadsDirectory())?.path ?? '${Platform.environment['HOME']}/Downloads'}${Platform.pathSeparator}Alero';
    downloads = Platform.isAndroid ? 'Descargas/Alero' : dl;
    _settings = File('${data.path}/settings.json');
    _paperPath = '${data.path}/ios-wallpaper.jpg';
    final s = _readSettings();
    name = s['name'] as String? ?? await Native.deviceName();
    autoAccept = s['autoAccept'] as bool? ?? true;
    checkUpdates = s['checkUpdates'] as bool? ?? !Platform.isIOS;
    sounds = s['sounds'] as bool? ?? true;
    Haptic.on = s['haptics'] as bool? ?? true;
    setupDone = s['setupDone'] == true;
    themeMode.value = s['theme'] as String? ?? 'dark';
    L10n.instance.set(s['language'] as String? ?? 'system');
    _languageChanged();
    amoled.value = s['amoled'] as bool? ?? true;
    colorStyle.value = s['colorStyle'] == 'expressive' ? 'expressive' : 'alero';
    colorSeed.value = s['colorSeed'] as String? ?? 'wallpaper';
    bgColor.value = normalizeHex(s['bgColor'] as String? ?? '') ?? '';
    accentColor.value = normalizeHex(s['accentColor'] as String? ?? '') ?? '';
    tileSize.value = s['tileSize'] as String? ?? 'normal';
    homeOrder = (s['homeOrder'] as List? ?? []).whereType<String>().toList();
    homeHidden = (s['homeHidden'] as List? ?? []).whereType<String>().toSet();
    activePeerId = s['activePeer'] as String? ?? '';
    (s['smsSeen'] as Map?)?.forEach((peer, seen) {
      if (seen is! Map) return;
      _smsSeen['$peer'] = {
        for (final e in seen.entries)
          if (e.value is int) '${e.key}': e.value as int,
      };
    });
    clips.addAll(await loadClips(data.path));
    controlOrder = (s['controlOrder'] as List? ?? [])
        .whereType<String>()
        .toList();
    controlHidden = (s['controlHidden'] as List? ?? [])
        .whereType<String>()
        .toSet();
    (s['controlSpans'] as Map?)?.forEach((k, v) {
      if (k is String && v is num) controlSpans[k] = v.toInt();
    });
    remoteAllow = _readRemote();
    pcFolders = _readPcFolders();
    pcFilesWrite = _readRemoteConfig()['allowPcFileEdits'] == true;
    pb.events().listen(_on);
    Native.onShared(takeShare);
    try {
      myId = await pb.start(
        config: pb.Config(
          dataDir: data.path,
          downloadDir: dl,
          name: name,
          // The phone listens one port above the computer, so a USB cable can map both ports on one machine.
          port: isMobileOs ? pb.defaultPort() + 1 : pb.defaultPort(),
          discoveryPort: pb.defaultPort(),
          autoAccept: autoAccept,
        ),
      );
    } catch (e) {
      startError = tr('No se pudo iniciar: {}', [e]);
    }
    await refresh();
    if (isMobileOs) {
      _uiLifecycle = AppLifecycleListener(
        onStateChange: (state) {
          final visible = state == AppLifecycleState.resumed;
          if (visible && !_uiVisible) refresh();
          _uiVisible = visible;
        },
      );
    } else {
      // The computer: a window minimised or hidden in the tray shows nothing, so it asks for nothing.
      _uiLifecycle = AppLifecycleListener(
        onStateChange: (state) {
          final visible =
              state == AppLifecycleState.resumed ||
              state == AppLifecycleState.inactive;
          if (visible == _uiVisible) return;
          _uiVisible = visible;
          if (visible) notifyListeners();
        },
      );
    }
    // Only the visible QR/diagnostics UI needs address polling. The native
    // background service keeps connections and transfers working as before.
    Timer.periodic(const Duration(seconds: 5), (_) async {
      if (myId.isEmpty || !_uiVisible) return;
      final d = await pb.diagnostics();
      if (!listEquals(d, diagnostics)) {
        diagnostics = d;
        notifyListeners();
      }
    });
    if (!isMobileOs) {
      if (Scrcpy.hasAdb) {
        Timer.periodic(const Duration(seconds: 10), (_) => _autoCable());
      }
      PhoneSessions.instance.addListener(_sessionsChanged);
      // Closing Alero ends every phone session: no scrcpy window is left driving a phone on its own.
      AppLifecycleListener(
        onExitRequested: () async {
          PhoneSessions.instance.stopAll();
          return AppExitResponse.exit;
        },
      );
    }
    await takeShare();
    await checkPermissions();
    // A window opened later missed what phones sent on connect: ask again.
    for (final p in peers.where(_online)) {
      _hello(p.id);
    }
  }

  /// Alero Island's settings file (the daemon reads it).
  File get islandFile => File('${_settings.parent.path}/island.json');

  File get _remoteFile => File('${_settings.parent.path}/remote.json');

  Map<String, dynamic> _readRemoteConfig() {
    try {
      return jsonDecode(_remoteFile.readAsStringSync()) as Map<String, dynamic>;
    } catch (_) {
      return {};
    }
  }

  void _writeRemoteConfig(Map<String, dynamic> data) {
    _remoteFile.parent.createSync(recursive: true);
    _remoteFile.writeAsStringSync(jsonEncode(data), flush: true);
  }

  bool _readRemote() => _readRemoteConfig()['allow'] == true;

  List<String> _readPcFolders() => [
    for (final path in (_readRemoteConfig()['folders'] as List? ?? []))
      if (path is String && path.isNotEmpty) path,
  ];

  /// Windows folders stay private unless the owner chooses them explicitly.
  Future<void> addPcFolder() async {
    if (!Native.pc) return;
    final selected = await Native.pickSharedPcFolder();
    if (selected == null) return;
    final folder = Directory(selected);
    if (!folder.existsSync()) return;
    final canonical = folder.resolveSymbolicLinksSync();
    final folders = {...pcFolders, canonical}.toList();
    _writeRemoteConfig({..._readRemoteConfig(), 'folders': folders});
    pcFolders = folders;
    notifyListeners();
  }

  void removePcFolder(String folder) {
    final folders = pcFolders.where((f) => f != folder).toList();
    _writeRemoteConfig({..._readRemoteConfig(), 'folders': folders});
    pcFolders = folders;
    notifyListeners();
  }

  /// Separate explicit consent for renaming/deleting shared files.
  void setPcFileEdits(bool value) {
    _writeRemoteConfig({..._readRemoteConfig(), 'allowPcFileEdits': value});
    pcFilesWrite = value;
    notifyListeners();
  }

  /// Computer: let paired phones control this computer (the daemon enforces it).
  void setRemoteAllow(bool on) {
    _writeRemoteConfig({..._readRemoteConfig(), 'allow': on});
    remoteAllow = on;
    for (final p in peers.where(_online)) {
      sendMessage(p.id, 'pb.x.remote.state', {'allowed': on});
    }
    notifyListeners();
  }

  Map<String, dynamic> _readSettings() {
    try {
      return jsonDecode(_settings.readAsStringSync()) as Map<String, dynamic>;
    } catch (_) {
      return {};
    }
  }

  @protected
  void saveSettings() {
    _settings.parent.createSync(recursive: true);
    _settings.writeAsStringSync(
      jsonEncode({
        ..._readSettings(),
        'setupDone': setupDone,
        'name': name,
        'autoAccept': autoAccept,
        'checkUpdates': checkUpdates,
        'sounds': sounds,
        'haptics': Haptic.on,
        'theme': theme,
        'language': L10n.instance.pref,
        'amoled': amoled.value,
        'colorStyle': colorStyle.value,
        'colorSeed': colorSeed.value,
        'bgColor': bgColor.value,
        'accentColor': accentColor.value,
        'tileSize': tileSize.value,
        'homeOrder': homeOrder,
        'homeHidden': homeHidden.toList(),
        'activePeer': activePeerId,
        'smsSeen': _smsSeen,
        'controlOrder': controlOrder,
        'controlHidden': controlHidden.toList(),
        'controlSpans': controlSpans,
      }),
    );
  }

  Future<void> refresh() async {
    if (myId.isEmpty) return notifyListeners();
    peers = _sorted(await pb.peers());
    history = (await pb.history())
      ..sort((a, b) => b.time.compareTo(a.time)); // newest first
    diagnostics = await pb.diagnostics();
    notifyListeners();
  }

  static bool _online(pb.Peer p) =>
      p.trusted && p.state == pb.PeerState.connected;

  String _peerName(String id) =>
      peers.where((p) => p.id == id).firstOrNull?.name ?? tx('otro dispositivo');

  List<pb.Peer> _sorted(List<pb.Peer> l) => l
    ..sort(
      (a, b) => a.trusted != b.trusted
          ? (a.trusted ? -1 : 1)
          : a.name.compareTo(b.name),
    );

  @visibleForTesting
  void onEvent(pb.Event e) => _on(e);

  Timer? _progressNotice;

  @override
  void notifyListeners() {
    // Any notice carries the latest progress too.
    _progressNotice?.cancel();
    _progressNotice = null;
    super.notifyListeners();
  }

  @visibleForTesting
  set expectedQr(String? id) => _qrId = id;

  void _on(pb.Event e) {
    switch (e) {
      case pb.Event_PeerChanged(:final peer):
        final was = peers.where((p) => p.id == peer.id).firstOrNull;
        peers = _sorted([...peers.where((p) => p.id != peer.id), peer]);
        if (_online(peer) && (was == null || !_online(was))) {
          _hello(peer.id);
          // Whatever changed while it was away was not announced.
          sms.stale(peer.id);
          _syncSms();
        }
        if (!_online(peer)) {
          offers.removeWhere((o) => o.peerId == peer.id);
          media.remove(peer.id);
          calls.remove(peer.id);
          phoneState.remove(peer.id);
          _failReplies(peer.id, tx('El teléfono está sin conexión.'));
        }
      case pb.Event_PeerGone(:final id):
        offers.removeWhere((o) => o.peerId == id);
        media.remove(id);
        calls.remove(id);
        _failReplies(id, tx('El teléfono está sin conexión.'));
        peers = peers.where((p) => p.id != id).toList();
      case pb.Event_PairRequest() when _qrId != null && e.peerId == _qrId:
        // Scanned QR: the TLS identity matches the one on the other screen. The code is still shown here, so it can
        // be compared with the one the computer asks to confirm instead of guessing.
        _qrId = null;
        pairPrompt = e;
        Native.alert(
          tx('Solicitud de emparejamiento'),
          tr('Comprueba que {} muestra el código {}', [e.name, e.code]),
        );
      case pb.Event_PairRequest() when _qrId != null && !e.incoming:
        _qrId = null;
        pb.respondPair(peerId: e.peerId, accept: false);
        messages.add(tx('El equipo no coincide con el QR. Vuelve a escanearlo.'));
      case pb.Event_PairRequest():
        pairPrompt = e;
        Native.alert(
          tx('Solicitud de emparejamiento'),
          tr('{} quiere emparejarse. Código {}', [e.name, e.code]),
        );
      case pb.Event_PairFinished():
        pairPrompt = null;
        messages.add(
          e.ok
              ? tr('Emparejado con {}', [e.name])
              : switch (e.code) {
                  'DECLINED' => tx('Emparejamiento cancelado'),
                  _ when e.message == 'BUSY' => tx('Demasiados intentos de emparejar en poco tiempo. Espera un minuto e inténtalo de nuevo.'),
                  _ when e.message == 'OUTDATED' => tx('El otro dispositivo no completó la comprobación del código. Actualiza Alero en los dos e inténtalo de nuevo.'),
                  'DECLINED_BY_PEER' =>
                    tx('El otro dispositivo no aceptó el emparejamiento'),
                  _ =>
                    tr('No se pudo emparejar: {}. Comprueba que ambos estén en la misma red.', [e.message]),
                },
        );
        refresh();
      case pb.Event_TransferOffer()
          when _isExpected(e.peerId, e.name) &&
              peers.any((p) => p.id == e.peerId && p.trusted):
        // A file we asked a phone for (explorer): no question.
        pb.respondTransfer(id: e.id, accept: true);
        return;
      case pb.Event_TransferOffer():
        offers
          ..removeWhere((o) => o.id == e.id)
          ..add(e);
        // Android: the service already posted its notification, with the answer buttons (TransferNotices).
        if (!Platform.isAndroid && offers.length == 1) {
          Native.alert(
            tx('Archivo entrante'),
            tr('{} quiere enviarte {}', [e.peerName, e.name]),
          );
        }
      case pb.Event_TransferStarted():
        offers.removeWhere((o) => o.id == e.id);
        final x = Xfer(e.id, e.peerName, e.name, e.size.toInt(), e.incoming)
          ..peerId = e.peerId
          ..quiet = e.incoming
              ? _isExpected(e.peerId, e.name) ||
                    (shotWanted == e.peerId && e.name.startsWith('Captura-PC-'))
              : _attaching == e.peerId || _attached.contains(e.id);
        active = [...active, x];
        _join(x);
      case pb.Event_TransferProgress():
        for (final x in active.where((x) => x.id == e.id)) {
          x.done = e.done.toInt();
          x.rate = e.bytesPerSec.toInt();
          x.note = '';
        }
        // Progress comes many times a second and each notice rebuilds the whole page: ten a second are enough
        // for the bars, and a 2 GB phone kept its frames for the animations.
        _progressNotice ??= Timer(const Duration(milliseconds: 100), () {
          _progressNotice = null;
          notifyListeners();
        });
        return;
      case pb.Event_TransferNote():
        for (final x in active.where((x) => x.id == e.id)) {
          x.note = es(e.message);
        }
      case pb.Event_TransferFinished():
        _finished(e);
      case pb.Event_Log(:final message):
        // The bridge started the background service again after it died: read everything again.
        if (message == 'service-restarted') refresh();
        return;
      case pb.Event_Message():
        _message(e.peerId, e.kind, e.body);
      case pb.Event_Show():
        Native.showWindow();
        return;
      case pb.Event_Quit():
        PhoneSessions.instance.stopAll();
        exit(0);
    }
    notifyListeners();
  }

  // --- batches -----------------------------------------------------------------------------------------

  /// Shows a batch's dialog (set by the shell): called once, when a batch that deserves one opens.
  void Function(Batch b)? onBatch;

  /// How long an idle batch waits for another file before it is over. A sender starts all of its files at once;
  /// a receiver learns of them one by one.
  static Duration batchGap(Batch b) =>
      Duration(milliseconds: b.incoming ? 1500 : 400);

  Batch _openBatch(
    String peerId,
    String peerName, {
    required bool incoming,
    bool quiet = false,
    int expected = 0,
  }) {
    final open = batches
        .where(
          (b) =>
              !b.closed &&
              b.peerId == peerId &&
              b.incoming == incoming &&
              b.quiet == quiet,
        )
        .firstOrNull;
    if (open != null) {
      _batchTimers.remove(open)?.cancel();
      // What is already there plus what is coming now.
      if (expected > 0) open.expected = open.total + expected;
      return open;
    }
    final b = Batch(
      peerId,
      peerName,
      incoming: incoming,
      quiet: quiet,
      expected: expected,
    );
    while (batches.length > 8 && batches.any((o) => o.closed)) {
      batches.remove(batches.firstWhere((o) => o.closed));
    }
    batches.add(b);
    return b;
  }

  void _join(Xfer x) {
    final b = _openBatch(
      x.peerId,
      x.peerName,
      incoming: x.incoming,
      quiet: x.quiet,
    );
    final first = b.files.isEmpty;
    b
      ..peerName = x.peerName
      ..files[x.id] = x;
    // A send shows its dialog when it is confirmed; one nobody asked for (a widget, a retry) has none.
    if (first && x.incoming && !x.quiet) onBatch?.call(b);
  }

  /// A file of [b] ended, or never started: is that all of it?
  void _left(Batch b) {
    if (b.closed || !b.idle) return;
    _batchTimers.remove(b)?.cancel();
    // The sender knows how many there are; anything else waits a moment for a next one.
    if (b.expected > 0 && !b.incoming) return _closeBatch(b);
    _batchTimers[b] = Timer(batchGap(b), () => _closeBatch(b));
  }

  void _closeBatch(Batch b) {
    _batchTimers.remove(b)?.cancel();
    if (b.closed) return;
    b.closed = true;
    final done = b.ended.values.toList();
    final ok = done.where((d) => d.ok).toList();
    if (done.length == 1) {
      final d = done.single, n = d.x.name;
      messages.add(
        d.ok
            ? b.quiet && b.incoming
                  ? tr('Descargado: {}', [n])
                  : b.incoming
                  ? tr('Recibido: {} ({})', [
                      n,
                      d.where.isEmpty ? downloads : d.where,
                    ])
                  : tr('Enviado: {}', [n])
            : d.cancelled
            ? tr('Cancelado: {}', [n])
            : tr('Falló {}: {}', [n, d.error]),
      );
    } else if (done.isNotEmpty) {
      messages.add(
        ok.length == done.length
            ? b.incoming
                  ? tr('{} archivos recibidos ({})', [ok.length, downloads])
                  : tr('{} archivos enviados', [ok.length])
            : done.every((d) => d.cancelled)
            ? tr('{} archivos cancelados', [done.length])
            : tr('{} de {} archivos completados', [ok.length, done.length]),
      );
    }
    // Android: TransferNotices tells it, once per batch.
    if (b.incoming && ok.isNotEmpty && !b.quiet && !Platform.isAndroid) {
      Native.alert(
        tx('Archivo recibido'),
        ok.length == 1 ? ok.first.x.name : tr('{} archivos', [ok.length]),
      );
    }
    notifyListeners();
  }

  Future<void> cancelBatch(Batch b) async {
    for (final x in b.running.toList()) {
      await cancel(x.id);
    }
  }

  Future<void> _finished(pb.Event_TransferFinished e) async {
    offers.removeWhere((o) => o.id == e.id);
    final x = active.where((x) => x.id == e.id).firstOrNull;
    active = active.where((x) => x.id != e.id).toList();
    final fd = _fds.remove(e.id);
    if (fd != null) Native.closeFd(fd);
    // Recorded before the first await: the dialog sees the end in the same notification that drops it from `active`.
    Ended? end;
    final batch = batches.where((b) => b.files.containsKey(e.id)).lastOrNull;
    if (x != null && batch != null) {
      final cancelled = e.code == 'CANCELLED';
      end = Ended(
        x,
        e.ok,
        e.ok
            ? ''
            : cancelled
            ? tx('Cancelado')
            : explain(e.code, e.message),
        cancelled: cancelled,
      );
      batch.ended[e.id] = end;
      _left(batch);
    }
    // A screenshot we asked for: read it before the platform moves it to Downloads, so it can be shown at once.
    if (e.ok &&
        x?.incoming == true &&
        x?.peerId == shotWanted &&
        e.path.isNotEmpty &&
        (x?.name ?? '').startsWith('Captura-PC-')) {
      try {
        shot = Shot(File(e.path).readAsBytesSync(), x!.name, x.peerName);
        shotWanted = null;
      } catch (_) {
        // unreadable: it is still saved, only the preview is missing
      }
    }
    if (e.ok && x?.incoming == true && e.path.isNotEmpty) {
      // Before Android moves it. Decoded small from the file, off the UI thread: a lone picture at the height its
      // preview is shown, a group's to fill a tile. Reading a whole photo to decode it froze a 2 GB phone.
      final lone = (batch?.total ?? 0) <= 1;
      // A phone shows a lone file as its type's tile (send_preview.dart): nothing to decode.
      if (end != null && !x!.quiet && !(lone && isMobileOs)) {
        await _thumb(
          x.id,
          x.name,
          e.path,
          height: lone ? (arrivedHeight * _dpr).round() : null,
        );
      }
      final where = await Native.publish(e.path);
      end?.where = where;
    }
    final want = x != null && e.ok && x.incoming
        ? _expected.remove((x.peerId, x.name))
        : null;
    if (want != null) {
      if (want.$1 && e.path.isNotEmpty) {
        try {
          await Native.openFile(e.path);
        } on PlatformException catch (e) {
          messages.add(e.message ?? tr('No se pudo abrir {}.', [x!.name]));
        } catch (_) {
          messages.add(tr('No se pudo abrir {}.', [x!.name]));
        }
      }
    } else if (!e.ok && x != null) {
      _expected.remove((x.peerId, x.name));
    }
    await refresh();
  }

  /// Runs an engine call and turns its error into a message.
  Future<void> _run(Future<void> Function() f) async {
    try {
      await f();
    } catch (e) {
      messages.add(es('$e'));
    }
  }

  // --- app messages (pb.x.*) ---------------------------------------------------------------------------

  // Every send goes through sendMessage, so a test Hub that overrides it sees them all.
  Future<void> _send(String peerId, String kind, Map<String, Object?> body) =>
      sendMessage(peerId, kind, body);

  Future<void> sendMessage(
    String peerId,
    String kind,
    Map<String, Object?> body,
  ) async {
    try {
      await engineMessage(peerId, kind, jsonEncode(body));
    } catch (e) {
      // To a device that is gone, most messages are the app's own (a panel that closes, a request on connecting):
      // the screen already says it is offline.
      if (peers.any((p) => p.id == peerId && _online(p))) messages.add(es('$e'));
    }
  }

  @protected
  Future<void> engineMessage(String peerId, String kind, String body) =>
      pb.sendMessage(peerId: peerId, kind: kind, body: body);

  /// adb serial -> paired phone it belongs to, for the sessions that phone was told about.
  final _controlled = <String, String>{};

  /// Desktop: starts a scrcpy session. When it drives a paired phone, that phone shows a notice with "Detener".
  Future<void> startControl(
    String serial,
    String title,
    SessionOptions o, {
    String? peerId,
  }) async {
    await PhoneSessions.instance.start(serial, title, o);
    // ADB/scrcpy may be authorised even when Alero's own TLS session is
    // disconnected. The viewer must still launch; only notify the phone
    // about control when that separate Alero channel is actually online.
    if (peerId == null || !peers.any((p) => p.id == peerId && _online(p))) {
      return;
    }
    _controlled[serial] = peerId;
    await _send(peerId, 'pb.x.phonecontrol', {'active': true});
  }

  void _sessionsChanged() {
    for (final s in _controlled.keys.toList()) {
      if (!PhoneSessions.instance.running(s)) {
        _send(_controlled.remove(s)!, 'pb.x.phonecontrol', {'active': false});
      }
    }
  }

  /// On connect: ask for the other side's info (a computer's own info comes from its daemon, a phone's from its
  /// service; each answers by itself when it sees us connect, this covers a window opened later).
  void _hello(String peerId) {
    _send(peerId, 'pb.x.info.request', {});
    _announceIos(peerId);
    // A request sent the moment the link comes up can be lost, and the other side only pushes again when its info
    // changes: the phone asks again until the computer's info arrives.
    if (isMobileOs) {
      for (final s in const [2, 6, 15, 40]) {
        Future<void>.delayed(Duration(seconds: s), () {
          if (info[peerId] == null && peers.any((p) => p.id == peerId && _online(p))) {
            _send(peerId, 'pb.x.info.request', {});
          }
        });
      }
    }
  }

  /// iOS has no native service to answer `pb.x.info.request`: the app says what this device is, so the computer
  /// shows an iPhone (and not an unnamed computer).
  Future<void> _announceIos(String peerId) async {
    if (!Platform.isIOS) return;
    final d = await Native.iosInfo();
    final level = (d['battery'] as int?) ?? -1;
    await _send(peerId, 'pb.x.info', {
      'kind': 'phone',
      'manufacturer': 'Apple',
      'brand': 'Apple',
      'model': d['model'] ?? 'iPhone',
      'marketName': iphoneName('${d['machine'] ?? ''}'),
      'device': d['machine'] ?? '',
      'os': 'iOS',
      'osVersion': d['version'] ?? '',
      'battery': {'level': level < 0 ? -1 : level, 'charging': d['charging'] == true},
      'storage': {'free': d['storageFree'] ?? 0, 'total': d['storageTotal'] ?? 0},
      'screen': d['screen'],
      'network': 'wifi',
      'wallpaper': {'custom': await _iosWallpaper().exists()},
    });
    final paper = _iosWallpaper();
    if (await paper.exists()) {
      await _send(peerId, 'pb.x.wallpaper', {'jpeg': base64Encode(await paper.readAsBytes())});
    }
  }

  String _paperPath = '';
  File _iosWallpaper() => File(_paperPath);

  /// iOS: the photo the computer draws inside this iPhone's picture (iOS gives apps no access to the real wallpaper).
  /// null removes it. Goes to every connected computer right away.
  Future<void> setIosWallpaper(String? photo) async {
    final file = _iosWallpaper();
    if (photo == null) {
      if (await file.exists()) await file.delete();
    } else {
      final jpeg = await Native.scaleJpeg(photo);
      if (jpeg == null) return;
      await file.writeAsBytes(jpeg);
    }
    for (final p in peers.where(_online)) {
      _announceIos(p.id);
    }
  }

  /// iOS: photo library or camera instead of the file picker; what is chosen goes to [peerId].
  Future<void> sendPhotos(String peerId, {bool camera = false}) async {
    final paths = camera
        ? [?await Native.takePhoto()]
        : await Native.pickPhotos();
    if (paths.isNotEmpty) await sendPaths(peerId, paths);
  }

  /// How we reach a paired device, in words: a USB cable shows up as a loopback address.
  String routeOf(pb.Peer p) =>
      p.addr.startsWith('127.0.0.1') || p.addr.startsWith('[::1]')
      ? tx('Cable USB')
      : tx('Red local');

  void _message(String peerId, String kind, String raw) {
    final Map<String, dynamic> b;
    try {
      b = jsonDecode(raw) as Map<String, dynamic>;
    } catch (_) {
      return;
    }
    if (kind == 'alero.island.control') {
      final run = onIslandControl;
      return run == null
          ? islandQueue.add((peerId, '${b['what']}'))
          : run(peerId, '${b['what']}');
    }
    if (kind.startsWith('pb.x.fs.')) return fs.onMessage(peerId, kind, b);
    if (kind.startsWith('pb.x.pcfs.')) return pcFs.onMessage(peerId, kind, b);
    if (kind.startsWith('pb.x.sms.')) return sms.onMessage(peerId, kind, b);
    switch (kind) {
      case 'pb.x.call':
        final c = CallState(b);
        c.active ? calls[peerId] = c : calls.remove(peerId);
      case 'pb.x.phone.state':
        phoneState[peerId] = PhoneState(b);
      case 'pb.x.phone.calllog':
        callLog[peerId] = [
          for (final c in (b['items'] as List? ?? []))
            if (c is Map) CallEntry(c),
        ];
      case 'pb.x.phone.icons.result':
        (b['icons'] as Map? ?? {}).forEach((k, v) {
          if (k is String && v is String && v.isNotEmpty) {
            appIcons[k] = base64Decode(v);
          }
        });
      case 'pb.x.phone.contacts.result':
        contacts[peerId] = [
          for (final c in (b['items'] as List? ?? []))
            if (c is Map) CallEntry(c),
        ];
      case 'pb.x.phone.error':
        messages.add(switch (b['error']) {
          'dnd_access' => tx('En el teléfono, toca el aviso de Alero y permite el acceso a «No molestar».'),
          'no_permission' => tx('Falta un permiso en el teléfono.'),
          'not_allowed' => tx('Actívalo en el teléfono: Alero › Ajustes › Llamadas o Mensajes en el ordenador.'),
          _ => tx('El teléfono no pudo hacerlo.'),
        });
        return;
      case 'pb.x.call.result':
        if (b['ok'] != true) {
          messages.add(switch (b['error']) {
            'not_allowed' => tx('Activa las llamadas en el teléfono: Alero › Ajustes › Llamadas en el ordenador.'),
            'no_permission' => tx('Falta el permiso de llamadas en el teléfono.'),
            'bad_number' => tx('Ese número no es válido.'),
            _ => tx('El teléfono no pudo hacerlo.'),
          });
        }
        return;
      case 'pb.x.history.remove':
        // The engine already removed them; just show it.
        refresh();
        return;
      case 'pb.x.info':
        info[peerId] = PeerInfo(b);
        _resolveLook(peerId, info[peerId]!);
        _syncSms();
      case 'pb.x.power':
        final cur = info[peerId];
        if (cur != null) info[peerId] = cur.withPower(b);
      case 'pb.x.info.request':
        _announceIos(peerId);
        return; // the daemon (computer) or the service (phone) answers, window or not; on iOS it is this app
      case 'pb.x.remote.state':
        final cur = info[peerId];
        if (cur != null) info[peerId] = cur.withAllowed(b['allowed'] == true);
      case 'pb.x.remote.denied':
        final why = b['reason'] as String? ?? '';
        if (why == 'not_allowed') {
          final cur = info[peerId];
          if (cur != null) info[peerId] = cur.withAllowed(false);
          messages.add(
            tx('Ese ordenador no permite el control remoto. Actívalo en Alero › Ajustes del ordenador.'),
          );
        } else if (why == 'secure_desktop') {
          messages.add(
            tx('Windows muestra una pantalla protegida (permiso de administrador o bloqueo). Respóndela en el ordenador; el control vuelve solo.'),
          );
        } else {
          messages.add(
            why == 'unsupported'
                ? tx('Este ordenador no admite esa función todavía.')
                : tx('No se pudo completar la acción en el ordenador.'),
          );
        }
      case 'pb.x.phonecontrol.stop':
        // "Detener" on the phone's notice.
        for (final s in [
          for (final e in _controlled.entries)
            if (e.value == peerId) e.key,
        ]) {
          PhoneSessions.instance.stop(s);
        }
        messages.add(
          tr('{} detuvo el control desde el teléfono.', [_peerName(peerId)]),
        );
      case 'pb.x.remote.power.result':
        messages.add(
          b['ok'] == true ? tx('Hecho') : tx('El ordenador no pudo hacerlo'),
        );
        return;
      // Only the computer being viewed may draw in its window.
      case 'pb.x.screen.frame':
        if (screen?.peerId == peerId) screen?.onFrame(b); // notifies by itself: the whole app does not repaint five times a second
        return;
      case 'pb.x.screen.cursor':
        if (screen?.peerId == peerId) screen?.onCursor(b);
        return;
      case 'pb.x.screen.error':
        if (screen?.peerId == peerId) screen?.onError(b);
        return;
      case 'pb.x.pcmedia.state':
        media[peerId] = MediaState(b);
      case 'pb.x.chat.attach.result':
        attachResult['${b['id']}'] = '${b['how']}';
        while (attachResult.length > 100) {
          attachResult.remove(attachResult.keys.first);
        }
      case 'pb.x.notif.reply.result':
        onNotifReplyResult(peerId, b);
        return;
      case 'pb.x.notif.snapshot':
        notifs[peerId] = [
          for (final n in (b['items'] as List? ?? []))
            if (n is Map) _notif(n),
        ];
        chats(peerId).snapshot(notifs[peerId]!);
      case 'pb.x.notif.posted':
        final n = _notif(b);
        notifs[peerId] = [
          n,
          ...?notifs[peerId]?.where((o) => o.key != n.key),
        ].take(100).toList();
        chats(peerId).post(n);
      case 'pb.x.notif.removed':
        chats(peerId).gone('${b['key']}');
        _failReplies(
          peerId,
          tx('La notificación ya no está disponible.'),
          key: b['key'] as String?,
        );
        notifs[peerId] = [...?notifs[peerId]?.where((o) => o.key != b['key'])];
      case 'pb.x.wallpaper':
        final jpeg = b['jpeg'] as String? ?? '';
        try {
          if (jpeg.isEmpty) {
            wallpaper.remove(peerId);
          } else {
            wallpaper[peerId] = base64Decode(jpeg);
          }
        } catch (_) {
          return; // not valid base64: ignore it
        }
      case 'pb.x.media.state':
        final m = media[peerId] = MediaState(b);
        if (m.pkg.isNotEmpty &&
            !appIcons.containsKey(m.pkg) &&
            _iconAsked.add(m.pkg)) {
          phoneCmd(peerId, 'icons', {
            'pkgs': [m.pkg],
          });
        }
      case 'pb.x.clip':
        final text = b['text'] as String? ?? '';
        if (text.isEmpty) return;
        // Android: the service already wrote it to the clipboard (that also works without the UI).
        if (!Platform.isAndroid) Clipboard.setData(ClipboardData(text: text));
        _clip(ClipItem(text, _peerName(peerId), true));
        messages.add(tr('Portapapeles de {} copiado', [_peerName(peerId)]));
      default:
        return;
    }
    notifyListeners();
  }

  /// Asks the connected phone for its SMS as soon as it shares them: the Mensajes counter needs them too.
  void _syncSms() {
    if (isMobileOs) return;
    // Every connected phone that shares them: the page shows the picked one and the picked one may change.
    for (final p in peers) {
      if (p.trusted &&
          p.state == pb.PeerState.connected &&
          info[p.id]?.sms == true) {
        sms.start(p.id);
      }
    }
  }

  // --- clipboard history --------------------------------------------------------------------------------

  static const _clipsMax = 30;
  File? _clipsFile;

  /// The history outlives the window and the phone's process (Android ends it soon after a disconnection).
  @visibleForTesting
  Future<List<ClipItem>> loadClips(String dir) async {
    final file = _clipsFile = File('$dir/clips.json');
    List<ClipItem> read(File f) {
      try {
        return [
          for (final c in jsonDecode(f.readAsStringSync()) as List)
            if (c is Map) ?ClipItem.from(c),
        ];
      } catch (_) {
        return []; // none yet, or damaged
      }
    }

    // Copies that arrived while no window was open (the service wrote them down).
    final missed = File('$dir/clips-missed.json');
    final late = read(missed);
    final any = late.isNotEmpty;
    final kept = read(file);
    // A copy both sides wrote down (the window was just opening or closing) is one.
    late.removeWhere(
      (l) => kept.any(
        (k) =>
            k.text == l.text &&
            k.time.difference(l.time).inSeconds.abs() < 10,
      ),
    );
    final all = [...late, ...kept]..sort((a, b) => b.time.compareTo(a.time));
    if (any) {
      try {
        missed.deleteSync();
      } catch (_) {
        // read again next time
      }
    }
    final out = all.take(_clipsMax).toList();
    if (any) _saveClips(out);
    return out;
  }

  void _saveClips(List<ClipItem> list) {
    final f = _clipsFile;
    if (f == null) return;
    try {
      final tmp = File('${f.path}.tmp');
      tmp.writeAsStringSync(jsonEncode([for (final c in list) c.toJson()]));
      tmp.renameSync(f.path);
    } catch (_) {
      // kept in memory only
    }
  }

  void _clip(ClipItem c) {
    clips.insert(0, c);
    if (clips.length > _clipsMax) clips.removeLast();
    _saveClips(clips);
  }

  void clearClips() {
    clips.clear();
    _saveClips(clips);
    notifyListeners();
  }

  Future<void> requestInfo(String peerId) =>
      _send(peerId, 'pb.x.info.request', {});

  /// Sends this device's clipboard text. Android allows reading it only while the app is in front.
  Future<void> sendClipboard(String peerId) async {
    final text = (await Clipboard.getData('text/plain'))?.text ?? '';
    if (text.isEmpty) return messages.add(tx('El portapapeles está vacío'));
    await sendText(peerId, text);
  }

  Future<void> sendText(String peerId, String text) async {
    if (!peers.any((p) => p.id == peerId && _online(p))) {
      return messages.add(es('that device is disconnected: connect it first'));
    }
    await _send(peerId, 'pb.x.clip', {
      'text': text.length > 60000 ? text.substring(0, 60000) : text,
    });
    _clip(ClipItem(text, _peerName(peerId), false));
    messages.add(tr('Portapapeles enviado a {}', [_peerName(peerId)]));
    notifyListeners();
  }

  /// Copies a history item back to this device's clipboard.
  Future<void> copy(String text) async {
    await Clipboard.setData(ClipboardData(text: text));
    messages.add(tx('Copiado'));
  }

  /// Windows: the file itself goes to the clipboard (paste it in a folder or a chat); elsewhere, its path.
  Future<void> copyFile(String path) async {
    if (!Platform.isWindows) return copy(path);
    // The path travels in the environment, never inside the command text.
    final r = await Process.run(
      '${Platform.environment['SystemRoot'] ?? r'C:\Windows'}'
      r'\System32\WindowsPowerShell\v1.0\powershell.exe',
      [
        '-NoLogo',
        '-NoProfile',
        '-NonInteractive',
        '-Command',
        r'Set-Clipboard -LiteralPath $env:ALERO_COPY',
      ],
      environment: {'ALERO_COPY': path},
    );
    messages.add(
      r.exitCode == 0 ? tx('Archivo copiado') : tx('No se pudo copiar el archivo.'),
    );
  }

  /// `action`: toggle, play, pause, next, prev, seek (with [position] ms), volume (with [value]).
  Future<void> mediaCmd(
    String peerId,
    String action, {
    int? position,
    int? value,
  }) => _send(peerId, 'pb.x.media.cmd', {
    'action': action,
    'position': ?position,
    'value': ?value,
  });

  /// The only limit on a reply is the protocol's: one app message carries 256 KiB of JSON (core frame.rs
  /// MAX_APP_BODY), less room for the key and request id. That is tens of thousands of characters even with
  /// emoji. A longer reply is refused with a clear message, never cut.
  static const maxReplyBytes = 240 * 1024;

  /// Size the reply takes inside the message, as the engine measures it (UTF-8 JSON).
  static int replyBytes(String text) => utf8.encode(jsonEncode(text)).length;

  Future<void> replyNotif(String peerId, String key, String text) async {
    if (!peers.any((p) => p.id == peerId && _online(p))) {
      throw StateError(tx('El teléfono está sin conexión.'));
    }
    if (!(notifs[peerId]?.any((n) => n.key == key && n.replyable) ?? false)) {
      throw StateError(tx('La notificación ya no permite respuestas.'));
    }
    if (text.trim().isEmpty) throw StateError(tx('Escribe una respuesta.'));
    final size = replyBytes(text);
    if (size > maxReplyBytes) {
      throw StateError(
        tr('La respuesta ocupa {} KB y el máximo que Alero puede llevar al teléfono en un mensaje es {} KB. No se ha enviado ni recortado.', [(size / 1024).ceil(), maxReplyBytes ~/ 1024]),
      );
    }
    final request = '${DateTime.now().microsecondsSinceEpoch}:${_replyId++}';
    final done = Completer<void>();
    _replies[request] = (peerId, key, done);
    // Attach the timeout before sending so an immediate disconnect cannot leave an unhandled future.
    final waiting = done.future.timeout(const Duration(seconds: 12));
    try {
      unawaited(
        sendMessage(peerId, 'pb.x.notif.reply', {
          'key': key,
          'text': text,
          'request': request,
        }),
      );
      await waiting;
      chats(peerId)[key]?.reply(text);
      notifyListeners();
    } finally {
      _replies.remove(request);
    }
  }

  void onNotifReplyResult(String peerId, Map<String, dynamic> b) {
    final pending = _replies[b['request']];
    // Answered from Alero Island: the conversation here learns it too.
    if (pending == null && b['ok'] == true && b['text'] is String) {
      chats(peerId)['${b['key']}']?.reply(b['text'] as String);
      return notifyListeners();
    }
    if (pending == null ||
        pending.$1 != peerId ||
        pending.$2 != b['key'] ||
        pending.$3.isCompleted) {
      return;
    }
    if (b['ok'] == true) {
      pending.$3.complete();
    } else {
      pending.$3.completeError(
        StateError(switch (b['error']) {
          'expired' => tx('La notificación caducó o fue descartada.'),
          'no_access' => tx('Falta acceso a las notificaciones en el teléfono.'),
          'invalid_text' => tx('La respuesta no es válida.'),
          'too_large' => tx('Android rechazó la respuesta por su tamaño. No se envió; acórtala e inténtalo de nuevo.'),
          _ => tx('La app del teléfono no aceptó la respuesta.'),
        }),
      );
    }
  }

  void _failReplies(String peerId, String reason, {String? key}) {
    for (final pending in _replies.values) {
      if (pending.$1 == peerId &&
          (key == null || pending.$2 == key) &&
          !pending.$3.isCompleted) {
        pending.$3.completeError(StateError(reason));
      }
    }
  }

  Future<void> dismissNotif(String peerId, String key) async {
    notifs[peerId] = [...?notifs[peerId]?.where((n) => n.key != key)];
    chats(peerId).gone(key);
    notifyListeners();
    await _send(peerId, 'pb.x.notif.dismiss', {'key': key});
  }

  /// `read`, `mute` (the conversation, through the app) or `muteApp` (this app stops reaching computers).
  Future<void> notifAction(String peerId, PhoneNotif n, String action) async {
    if (action != 'mute') {
      bool off(PhoneNotif x) =>
          action == 'muteApp' ? x.pkg == n.pkg : x.key == n.key;
      final before = notifs[peerId] ?? const <PhoneNotif>[];
      before.where(off).forEach((x) => chats(peerId).gone(x.key));
      notifs[peerId] = [...before.where((x) => !off(x))];
      notifyListeners();
    }
    await _send(peerId, 'pb.x.notif.action', {'key': n.key, 'action': action});
  }

  Future<void> clearNotifs(String peerId) async {
    for (final n in [...?notifs[peerId]].where((n) => n.clearable)) {
      await dismissNotif(peerId, n.key);
    }
  }

  // --- Android share menu, permissions, folders, theme -------------------------------------------------

  /// What a home-screen widget asked to open; the shell carries it out once a computer is connected.
  String? widgetAction;

  /// True when the computer did not connect soon after a widget asked for something that needs it.
  bool widgetWaited = false;

  Future<void> takeShare() async {
    final s = await Native.takeShared();
    if (s != null && s.widget.isNotEmpty) {
      final a = widgetAction = s.widget;
      widgetWaited = false;
      // A cold start: the computer usually reconnects in a few seconds.
      Timer(const Duration(seconds: 12), () {
        if (widgetAction == a) {
          widgetWaited = true;
          notifyListeners();
        }
      });
      return notifyListeners();
    }
    if (s == null || (s.files.isEmpty && s.text.isEmpty)) return;
    share = s;
    notifyListeners();
  }

  Future<void> sendShare(String peerId) async {
    final s = share;
    share = null;
    notifyListeners();
    if (s == null) return;
    await _sendPicked(peerId, s.files);
    if (s.text.isNotEmpty && s.files.isEmpty) await sendText(peerId, s.text);
  }

  void dropShare() {
    for (final f in share?.files ?? const <Picked>[]) {
      if (f.fd != null) Native.closeFd(f.fd!);
    }
    share = null;
    notifyListeners();
  }

  Future<void> openHistory(pb.HistoryItem h) async {
    try {
      await Native.openFile(h.path, id: h.id);
    } catch (e) {
      messages.add(
        e is PlatformException
            ? (e.message ?? tx('No se pudo abrir el archivo.'))
            : tr('No se pudo abrir {}. Comprueba que sigue disponible.', [h.name]),
      );
    }
  }

  Future<void> checkPermissions() async {
    if (!Platform.isAndroid) return;
    allFiles = await Native.allFiles();
    notifAccess = await Native.notifAccess();
    notifPermission = await Native.notifPermission();
    background = await Native.background();
    customWallpaper = await Native.hasWallpaper();
    final f = await Native.files();
    filesAllowed = f.allowed;
    filesPermission = f.permission;
    filesFolders = f.folders;
    mutedApps = await Native.mutedApps();
    installAllowed = await Native.installPermission();
    final smsState = await Native.sms();
    smsAllowed = smsState.$1;
    smsPermission = smsState.$2;
    final callState = await Native.calls();
    callsAllowed = callState.$1;
    callsPermission = callState.$2;
    filesMedia = f.media;
    filesLimited = f.limited;
    notifyListeners();
  }

  Future<void> setFilesAllowed(bool on) async {
    await Native.setFiles(on);
    filesAllowed = on;
    notifyListeners();
    if (on) await requestMedia();
  }

  /// Ask for photos/videos/music; if Android will not show its dialog any more, open the app's permission page.
  Future<void> requestMedia() async {
    final blocked = await Native.requestMedia();
    await checkPermissions();
    if (blocked) {
      messages.add(
        tx('Android ya no puede preguntar: concede Fotos y vídeos o Música y audio en los permisos de la app.'),
      );
      await Native.openPermissions();
    }
  }

  Future<void> addFilesFolder() async {
    if (await Native.addFolder()) await checkPermissions();
  }

  Future<void> removeFilesFolder(int i) async {
    await Native.removeFolder(i);
    await checkPermissions();
  }

  /// `answer`, `decline` or `hangup` on the phone's current call.
  Future<void> callCmd(String peerId, String action) =>
      _send(peerId, 'pb.x.call.cmd', {'action': action});

  Future<void> dial(String peerId, String number) =>
      _send(peerId, 'pb.x.call.dial', {'number': number});

  /// Android: calls on the computer switched on / Android granted the call permissions.
  bool callsAllowed = false, callsPermission = false;

  Future<void> setCallsAllowed(bool on) async {
    await Native.setCalls(on);
    callsAllowed = on;
    notifyListeners();
    if (on && await Native.requestCalls()) {
      messages.add(
        tx('Android ya no puede preguntar: concede Teléfono en los permisos de la app.'),
      );
      await Native.openPermissions();
    }
    await checkPermissions();
  }

  Future<void> setSmsAllowed(bool on) async {
    await Native.setSms(on);
    smsAllowed = on;
    notifyListeners();
    if (on && await Native.requestSms()) {
      messages.add(
        tx('Android ya no puede preguntar: concede SMS y Contactos en los permisos de la app.'),
      );
      await Native.openPermissions();
    }
    await checkPermissions();
  }

  Future<void> unmuteApp(String pkg) async {
    await Native.unmuteApp(pkg);
    await checkPermissions();
  }

  Future<void> setBackground(bool on) async {
    await Native.setBackground(on);
    background = on;
    notifyListeners();
  }

  /// Opens the image picker; the phone draws it on the computer's view of this phone.
  Future<void> pickWallpaper() async {
    if (await Native.pickWallpaper()) {
      customWallpaper = true;
      messages.add(tx('Fondo enviado al ordenador'));
    }
    notifyListeners();
  }

  Future<void> clearWallpaper() async {
    await Native.clearWallpaper();
    customWallpaper = false;
    notifyListeners();
  }

  Future<void> openDownloads() => Native.openFolder(downloads);

  Future<void> openNotifAccess() => Native.openNotifAccess();

  void setAmoled(bool on) {
    amoled.value = on;
    saveSettings();
    notifyListeners();
  }

  void setColorStyle(String style) {
    colorStyle.value = style == 'expressive' ? 'expressive' : 'alero';
    saveSettings();
    notifyListeners();
  }

  void setColorSeed(String seed) {
    colorSeed.value = seed;
    saveSettings();
    notifyListeners();
  }

  void setBgColor(String color) {
    bgColor.value = color;
    saveSettings();
    notifyListeners();
  }

  void setAccentColor(String color) {
    accentColor.value = color;
    saveSettings();
    notifyListeners();
  }

  void setControlSpan(String label, int span) {
    span <= 1 ? controlSpans.remove(label) : controlSpans[label] = span;
    saveSettings();
    notifyListeners();
  }

  void setControls(List<String> order, Set<String> hidden) {
    controlOrder = order;
    controlHidden = hidden;
    saveSettings();
    notifyListeners();
  }

  void setHome(List<String> order, Set<String> hidden) {
    homeOrder = order;
    homeHidden = hidden;
    saveSettings();
    notifyListeners();
  }

  void selectPeer(String id) {
    activePeerId = id;
    saveSettings();
    notifyListeners();
  }

  void setTileSize(String size) {
    tileSize.value = size;
    saveSettings();
    notifyListeners();
  }

  void setTheme(String t) {
    themeMode.value = t;
    saveSettings();
    notifyListeners();
  }

  /// The Android side and the computer's background service show their own text: tell them the language.
  void _languageChanged() {
    Native.setLanguage(L10n.instance.pref);
    if (!Native.pc) return;
    try {
      final c = _readRemoteConfig();
      if (c['lang'] != L10n.instance.lang) _writeRemoteConfig({...c, 'lang': L10n.instance.lang});
    } catch (_) {
      // read-only data folder: the service falls back to the system language
    }
  }

  /// 'system' | 'es' | 'en' (see `L10n`). Screens listening to the hub rebuild, so their non-const strings follow.
  /// Windows, Linux or Android switched language: follow it now when the app is set to the system's language
  /// (the computer's background service and Alero Island too, through remote.json).
  void systemLocaleChanged() {
    if (L10n.instance.pref != 'system') return;
    L10n.instance.systemChanged();
    _languageChanged();
  }

  void setLanguage(String lang) {
    L10n.instance.set(lang);
    _languageChanged();
    saveSettings();
    notifyListeners();
  }

  Future<void> pair(String peerId) =>
      _run(() => pb.pairWithPeer(peerId: peerId));

  String? _qrId;

  String _diag(String prefix) => diagnostics
      .firstWhere((l) => l.startsWith(prefix), orElse: () => prefix)
      .substring(prefix.length)
      .trim();

  /// What this computer shows as a QR: where to reach it and the identity the phone must find there.
  String get qrPayload =>
      'pb:pair?h=${_diag('local address:')}&p=${_diag('listening on TCP')}&id=$myId';

  /// Phone: pair with the computer in a scanned QR.
  Future<void> pairQr(String text) async {
    final u = Uri.tryParse(text);
    final (h, p, id) = (
      u?.queryParameters['h'],
      u?.queryParameters['p'],
      u?.queryParameters['id'],
    );
    if (u == null ||
        u.scheme != 'pb' ||
        h == null ||
        p == null ||
        id == null ||
        id.length < 32) {
      return messages.add(tx('Ese QR no es de esta app.'));
    }
    _qrId = id;
    // An unpaired device is only listed while its announcements arrive, so that address is live; a QR may be old.
    final heard = peers
        .where((x) => x.id == id && !x.trusted && x.addr.isNotEmpty)
        .firstOrNull;
    await pairAddr(heard?.addr ?? '$h:$p');
  }

  /// Desktop: connect to the phone through the USB cable (no Wi-Fi). Pairs first if they have never met.
  Future<void> connectCable() async {
    messages.add(tx('Buscando el teléfono por el cable…'));
    final err = await Scrcpy.cable(
      phonePort: pb.defaultPort() + 1,
      pcPort: pb.defaultPort(),
    );
    if (err != null) return messages.add(err);
    await pairAddr('127.0.0.1:${pb.defaultPort() + 1}');
    _keepCable();
  }

  DateTime? _offlineSince;
  bool _autoCableBusy = false, _autoCableDone = false;

  /// Desktop, every ~10 s: a paired phone that stays offline for a while and one authorised USB phone → the cable,
  /// quietly (no message unless it connected). Tried once per offline spell; Wi-Fi coming back re-arms it.
  Future<void> _autoCable() async {
    if (_autoCableBusy || myId.isEmpty) return;
    final off = peers.any((p) => p.trusted && p.state != pb.PeerState.connected);
    if (!off) {
      _offlineSince = null;
      _autoCableDone = false;
      return;
    }
    final now = DateTime.now();
    _offlineSince ??= now;
    if (_autoCableDone ||
        !wantCable(offlineSince: _offlineSince, now: now, cableActive: _cableKeeper != null)) {
      return;
    }
    _autoCableBusy = true;
    try {
      final phone = pb.defaultPort() + 1, pc = pb.defaultPort();
      if (await Scrcpy.cable(phonePort: phone, pcPort: pc) != null) return;
      _autoCableDone = true;
      // Pairing verifies the TLS identity: a stranger's phone is asked about, never trusted silently.
      await pb.pairWithAddr(addr: '127.0.0.1:$phone');
      _keepCable();
      // Said only once the phone is really there over the cable (the handshake takes a moment).
      await Future<void>.delayed(const Duration(seconds: 4));
      if (peers.any((p) => p.trusted && p.state == pb.PeerState.connected && p.addr.startsWith('127.'))) {
        messages.add(tx('Conectado por cable USB'));
      }
    } catch (_) {
      // no cable, no adb or no phone right now: the next tick tries again
    } finally {
      _autoCableBusy = false;
    }
  }

  Timer? _cableKeeper;
  bool _cableBusy = false;

  /// Another adb on this PC (Android Studio, an old `adb.exe`) restarts the shared server and with it forgets the
  /// tunnels, which looked like the cable "disconnecting by itself". While the cable is in use, reopen them quietly.
  void _keepCable() {
    _cableKeeper ??= Timer.periodic(const Duration(seconds: 8), (_) async {
      if (_cableBusy) return;
      _cableBusy = true;
      try {
        final phone = pb.defaultPort() + 1, pc = pb.defaultPort();
        if (await Scrcpy.tunnelUp(phonePort: phone, pcPort: pc)) return;
        final err = await Scrcpy.cable(
          phonePort: phone,
          pcPort: pc,
          startServer: false,
        );
        if (err == null) {
          // Dials the paired phone at once.
          await pb.pairWithAddr(addr: '127.0.0.1:$phone');
        }
      } catch (_) {
        // no phone or no adb right now: try again at the next tick
      } finally {
        _cableBusy = false;
      }
    });
  }

  Future<void> pairAddr(String addr) => _run(() => pb.pairWithAddr(addr: addr));

  Future<void> answerPair(bool accept) async {
    final p = pairPrompt;
    if (p == null) return;
    // The question is answered either way; the engine reports the outcome with PairFinished.
    pairPrompt = null;
    notifyListeners();
    await _run(() => pb.respondPair(peerId: p.peerId, accept: accept));
  }

  /// Answers the question on screen, which is about every file waiting from that device.
  Future<void> answerOffer(bool accept) async {
    final group = offerGroup;
    offers.removeWhere(group.contains);
    notifyListeners();
    for (final o in group) {
      await _run(() => pb.respondTransfer(id: o.id, accept: accept));
    }
  }

  Future<void> forget(String peerId) => _run(() async {
    await pb.revoke(peerId: peerId);
    await refresh();
  });

  /// "Desconectar": ends the connection and this device's control sessions with it, keeping the pairing.
  /// The engine does not reconnect (not even after a restart) until [reconnect].
  Future<void> disconnect(String peerId) => _run(() async {
    for (final s in [
      for (final e in _controlled.entries)
        if (e.value == peerId) e.key,
    ]) {
      PhoneSessions.instance.stop(s);
    }
    // A local engine command, never sent to the other device (see the bridge's send_message).
    await pb.sendMessage(
      peerId: peerId,
      kind: 'pb.local.disconnect',
      body: '{}',
    );
    await refresh();
  });

  /// "Conectar": dials a paired device again now.
  Future<void> reconnect(String peerId) => _run(() async {
    await pb.sendMessage(peerId: peerId, kind: 'pb.local.connect', body: '{}');
    await refresh();
  });
  Future<void> cancel(String id) => _run(() => pb.cancelTransfer(id: id));
  Future<void> retry(String historyId) =>
      _run(() => pb.retry(historyId: historyId));

  /// Drops one record from the list (the file on disk stays). The list updates before the store answers.
  Future<void> removeHistory(String id) => _run(() async {
    _forgetOnPeers(history.where((h) => h.id == id));
    history = history.where((h) => h.id != id).toList();
    notifyListeners();
    await pb.removeHistory(id: id);
    await refresh();
  });

  Future<void> clearHistory() => _run(() async {
    _forgetOnPeers(history);
    await pb.clearHistory();
    await refresh();
  });

  /// The other device drops the same transfers from its list (files stay on both).
  /// shortcut: a peer that is offline now keeps its records; queue them if that matters.
  void _forgetOnPeers(Iterable<pb.HistoryItem> items) {
    final byPeer = <String, List<String>>{};
    for (final h in items) {
      (byPeer[h.peerId] ??= []).add(h.id);
    }
    for (final MapEntry(key: peer, value: ids) in byPeer.entries) {
      if (peers.any((p) => p.id == peer && p.state == pb.PeerState.connected)) {
        sendMessage(peer, 'pb.x.history.remove', {'ids': ids});
      }
    }
  }

  /// The phone a chat's attachment is being handed to the engine for: those transfers have their own status line.
  String? _attaching;
  final _attached = <String>{};

  /// Set by the shell: shows the files before they go (name, size, thumbnail). False cancels the send.
  Future<bool> Function(List<Picked> files, String to)? confirmSend;

  /// Desktop: real paths. Android: picks content URIs and sends their descriptors (no copy).
  /// True when at least one file started on its way (false: nothing picked, or the send was cancelled).
  Future<bool> send(String peerId) async =>
      _sendPicked(peerId, await Native.pickFiles());

  /// Desktop drag and drop: plain paths.
  Future<void> sendPaths(String peerId, List<String> paths) =>
      _sendPicked(peerId, [for (final p in paths) Picked(p, null)]);

  /// Desktop: pick a folder and send everything in it, keeping its subfolders.
  Future<void> sendFolder(String peerId) async {
    final dir = await Native.pickFolder();
    if (dir != null) await sendPaths(peerId, [dir]);
  }

  /// A folder becomes its files, each named `Folder/sub/file` so the receiver rebuilds the tree.
  /// shortcut: empty folders are not recreated; send a placeholder file if that ever matters.
  static List<Picked> expandFolders(List<Picked> picked) {
    final out = <Picked>[];
    for (final p in picked) {
      if (p.fd != null || !FileSystemEntity.isDirectorySync(p.path)) {
        out.add(p);
        continue;
      }
      final root = p.path
          .replaceAll(r'\', '/')
          .replaceFirst(RegExp(r'/+$'), '');
      final top = root.split('/').last;
      for (final f in Directory(
        root,
      ).listSync(recursive: true, followLinks: false).whereType<File>()) {
        final rel = f.path.replaceAll(r'\', '/').substring(root.length + 1);
        out.add(Picked(f.path, '$top/$rel'));
      }
    }
    return out;
  }

  Future<bool> _sendPicked(String peerId, List<Picked> picked) async {
    final files = expandFolders(picked);
    if (files.length > 5000) {
      messages.add(
        tr('La carpeta tiene {} archivos; el máximo por envío es 5000.', [files.length]),
      );
      return false;
    }
    if (files.isEmpty) return false;
    final to = peers.where((p) => p.id == peerId).firstOrNull?.name ?? '';
    if (confirmSend != null && !await confirmSend!(files, to)) {
      for (final f in files) {
        if (f.fd != null) Native.closeFd(f.fd!);
      }
      return false;
    }
    return await _sendAll(
          peerId,
          to,
          files,
          onOpen: onBatch,
        ) !=
        null;
  }

  @protected
  Future<String> engineSend(String peerId, String path, String? name) =>
      pb.sendFile(peerId: peerId, path: path, displayName: name);

  Future<Batch?> _sendAll(
    String peerId,
    String to,
    List<Picked> files, {
    bool quiet = false,
    void Function(Batch)? onOpen,
    void Function(String id)? onId,
  }) async {
    final batch = _openBatch(
      peerId,
      to,
      incoming: false,
      quiet: quiet,
      expected: files.length,
    );
    onOpen?.call(batch);
    notifyListeners();
    var started = false;
    for (final f in files) {
      if (quiet) _attaching = peerId;
      try {
        final id = await engineSend(peerId, f.path, f.name);
        started = true;
        // Its first event can be read before or after this answer: it comes by another way.
        if (quiet) _attached.add(id);
        onId?.call(id);
        if (!quiet && files.length > 1) {
          final name =
              f.name ?? f.path.replaceAll(r'\', '/').split('/').last;
          unawaited(
            _thumb(id, name, f.fd != null ? '/proc/self/fd/${f.fd}' : f.path),
          );
        }
        if (f.fd != null) {
          _fds[id] = f.fd!;
          await Native.rememberFile(id, f.fd!);
        }
      } catch (e) {
        if (f.fd != null) Native.closeFd(f.fd!);
        batch.expected--;
        messages.add(tr('No se pudo enviar: {}', [es('$e')]));
        _left(batch);
      } finally {
        _attaching = null;
      }
    }
    return started ? batch : null;
  }

  /// Answers a conversation of the phone with files, in those apps whose notification takes them ([PhoneNotif.files]).
  /// If it went away meanwhile the phone opens the chat with the file ready to send. `pb.x.chat.attach.result` says
  /// which ([attachResult]).
  Future<Batch?> attach(String peerId, String title, PhoneNotif chat) async {
    final files = expandFolders(await Native.pickFiles());
    if (files.isEmpty) return null;
    if (files.any((f) => !chat.takes(f.name ?? f.path))) {
      messages.add(tr('{} no acepta ese tipo de archivo.', [chat.app]));
      return null;
    }
    if (confirmSend != null && !await confirmSend!(files, title)) return null;
    return _sendAll(
      peerId,
      title,
      files,
      quiet: true,
      onId: (id) => sendMessage(peerId, 'pb.x.chat.attach', {
        'key': chat.key,
        'pkg': chat.pkg,
        'id': id,
        'title': title,
      }),
    );
  }

  /// What the phone did with an attachment, by its transfer id: `sent`, `opened`, `notice` or `failed`.
  final attachResult = <String, String>{};

  Future<void> setName(String n) async {
    final clean = n.trim();
    if (clean.isEmpty) return;
    name = clean.length > 64 ? clean.substring(0, 64) : clean;
    await _run(() => pb.setName(name: name));
    saveSettings();
    notifyListeners();
  }

  void setCheckUpdates(bool on) {
    checkUpdates = on;
    saveSettings();
    notifyListeners();
  }

  /// [haptics] is the phone's: vibration of transfers and touch response.
  Future<void> setCues({bool? sounds, bool? haptics}) async {
    this.sounds = sounds ?? this.sounds;
    Haptic.on = haptics ?? Haptic.on;
    saveSettings();
    notifyListeners();
    await Native.setCues(sounds: this.sounds, haptics: Haptic.on);
  }

  Future<void> setAutoAccept(bool on) async {
    autoAccept = on;
    await _run(() => pb.setAutoAccept(on_: on));
    saveSettings();
    notifyListeners();
  }

  @override
  void dispose() {
    // Release the Android lifecycle observer when the Hub is disposed.
    // Keeping the reference is intentional; it handles UI-only polling.
    _uiLifecycle?.dispose();
    for (final t in _batchTimers.values) {
      t.cancel();
    }
    super.dispose();
  }

  /// F10: every error code has a message and a next step.
  static String explain(String code, String message) => switch (code) {
    'NETWORK' => tx('se perdió la conexión. Se reintenta sola; comprueba que ambos estén en la misma red Wi-Fi'),
    'INTEGRITY' => tx('el archivo llegó dañado. Vuelve a enviarlo'),
    'REJECTED' => tx('el otro dispositivo no lo aceptó'),
    'PROTOCOL' =>
      tx('versiones incompatibles. Actualiza la app en ambos dispositivos'),
    'INVALID_NAME' => tx('el nombre del archivo no es válido'),
    'CANCELLED' => 'cancelado',
    _ => message.isEmpty ? code : es(message),
  };
}
