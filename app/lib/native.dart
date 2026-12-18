import 'dart:convert';
import 'dart:io';

import 'package:file_selector/file_selector.dart';
import 'package:flutter/services.dart';
import 'package:flutter/foundation.dart';
import 'package:window_manager/window_manager.dart';
import 'l10n.dart' show tx;

class Shared {
  Shared(this.files, this.text, {this.widget = ''});
  final List<Picked> files;
  final String text;

  /// A home-screen widget opened the app: what to open (`send`, `control`, …).
  final String widget;
}

class Picked {
  Picked(this.path, this.name, [this.fd]);
  final String path; // real path, or `fd:N` on Android
  final String? name;
  final int? fd;
}

/// A provider's file name made acceptable to the receiver (core `safe_name`): no Windows-hostile characters,
/// reserved device names or trailing dots/spaces, and short enough (UTF-8) to stay under 255 bytes with `.part`.
String cleanName(String name) {
  var s = [
    for (final r in name.runes)
      r < 32 ||
              (r >= 127 && r < 160) ||
              r'/\:*?"<>|'.contains(String.fromCharCode(r))
          ? '_'
          : String.fromCharCode(r),
  ].join().trim();
  final dot = s.lastIndexOf('.');
  final ext = dot > 0 && s.length - dot <= 16 ? s.substring(dot) : '';
  final stem = s.substring(0, s.length - ext.length).runes.toList();
  while (stem.isNotEmpty &&
      utf8.encode(String.fromCharCodes(stem)).length +
              utf8.encode(ext).length >
          200) {
    stem.removeLast();
  }
  s = '${String.fromCharCodes(stem)}$ext'.replaceAll(RegExp(r'[ .]+$'), '');
  if (s.isEmpty) return 'archivo';
  const reserved = ['CON', 'PRN', 'AUX', 'NUL', 'COM1', 'COM2', 'COM3', 'COM4', 'COM5', 'COM6', 'COM7', 'COM8', 'COM9', 'LPT1', 'LPT2', 'LPT3', 'LPT4', 'LPT5', 'LPT6', 'LPT7', 'LPT8', 'LPT9'];
  return reserved.contains(s.split('.').first.toUpperCase()) ? '_$s' : s;
}

/// Everything platform-specific. Android goes through a small Kotlin channel (MainActivity.kt);
/// desktop uses the window plugin (the tray lives in the daemon). Nothing here decides protocol or trust.
class Native {
  /// Vault contents stay encrypted on disk; Android uses a device-bound AES key.
  static Future<Uint8List> vaultSeal(Uint8List bytes) async =>
      await _ch.invokeMethod<Uint8List>('vaultSeal', bytes) ??
      (throw StateError(tx('No se pudo cifrar el archivo.')));

  static Future<Uint8List> vaultOpen(Uint8List bytes) async =>
      await _ch.invokeMethod<Uint8List>('vaultOpen', bytes) ??
      (throw StateError(tx('No se pudo abrir el archivo cifrado.')));

  /// Android: files of any size in the vault (VaultFiles.kt). [id] is the entry's, [key] the file's own.
  static Future<void> vaultPrepare() => _ch.invokeMethod('vaultPrepare');

  /// Encrypts a system-picker file, never an arbitrary external Android path.
  static Future<Map<String, Object?>> vaultImport(int fd, String id) async =>
      await _ch.invokeMapMethod<String, Object?>('vaultImport', {
        'fd': fd,
        'id': id,
      }) ??
      (throw StateError(tx('No se pudo leer el archivo seleccionado.')));
  static Future<bool> vaultVerify(
    String id,
    Uint8List key,
    int size,
    Uint8List sha,
  ) async =>
      await _ch.invokeMethod<bool>('vaultVerify', {
        'id': id,
        'key': key,
        'size': size,
        'sha': sha,
      }) ??
      false;

  /// Erases the originals the entries [ids] were made from. The ids of those still on the phone.
  static Future<List<String>> vaultErase(List<String> ids) async =>
      await _ch.invokeListMethod<String>('vaultErase', ids) ?? ids;
  static Future<Uint8List> vaultRead(String id, Uint8List key) async =>
      (await _ch.invokeMethod<Uint8List>('vaultRead', {'id': id, 'key': key}))!;
  static Future<void> vaultExport(
    String id,
    Uint8List key,
    String name,
    String mime,
  ) => _ch.invokeMethod('vaultExport', {
    'id': id,
    'key': key,
    'name': name,
    'mime': mime,
  });

  /// `done`, `left` (it was left for another app) or `failed`.
  static Future<String> vaultPlay(String id, Uint8List key) async =>
      await _ch.invokeMethod<String>('vaultPlay', {'id': id, 'key': key}) ??
      'done';
  static Future<void> vaultDrop(String id) =>
      _ch.invokeMethod('vaultDrop', id);
  static final lock = ValueNotifier(false);
  static MethodChannel get _lockCh => Platform.isIOS ? _io : _ch;
  static final _hasLock = _android || Platform.isIOS;
  static Future<void> loadLock() async {
    lock.value =
        _hasLock && (await _lockCh.invokeMethod<bool>('lockEnabled') ?? false);
  }

  static Future<bool> authenticate() async =>
      !_hasLock || (await _lockCh.invokeMethod<bool>('authenticate') ?? false);
  static Future<bool> setLock(bool on) async {
    final ok = await _lockCh.invokeMethod<bool>('setLock', on) ?? false;
    if (ok) lock.value = on;
    return ok;
  }

  static Future<void> requestNotifications() async =>
      _ch.invokeMethod('requestNotifications');
  static Future<bool> installPermission() async =>
      _android && (await _ch.invokeMethod<bool>('installPermission') ?? false);

  static Future<void> requestInstallPermission() async =>
      _ch.invokeMethod('requestInstallPermission');

  /// Android: installs a downloaded APK of Alero itself through a PackageInstaller session.
  static Future<void> installApk(String path) async =>
      _ch.invokeMethod('installApk', path);

  /// Windows and Linux: the computers that can run the remote controls, the daemon's file sharing and autostart.
  static final pc = Platform.isWindows || Platform.isLinux;

  /// Linux "open at login" is an XDG autostart entry; Windows keeps it in its registry (runner).
  static File get _autostart {
    final env = Platform.environment;
    final home = env['XDG_CONFIG_HOME'] ?? '${env['HOME']}/.config';
    return File('$home/autostart/dev.alero.app.desktop');
  }

  static Future<bool> startupEnabled() async => Platform.isLinux
      ? _autostart.existsSync()
      : await const MethodChannel('pb/windows')
                .invokeMethod<bool>('startupEnabled') ??
            false;
  static Future<void> setStartup(bool on) async {
    if (!Platform.isLinux) {
      return const MethodChannel('pb/windows').invokeMethod('setStartup', on);
    }
    if (!on) {
      if (_autostart.existsSync()) _autostart.deleteSync();
      return;
    }
    // Exec= quoting: the path goes in double quotes with \, ", $ and ` escaped.
    final exe = Platform.resolvedExecutable.replaceAllMapped(
      RegExp(r'[\\"$`]'),
      (m) => '\\${m[0]}',
    );
    _autostart.parent.createSync(recursive: true);
    _autostart.writeAsStringSync(
      '[Desktop Entry]\nType=Application\nName=Alero\nExec="$exe"\n'
      'Icon=dev.alero.app\nTerminal=false\nX-GNOME-Autostart-enabled=true\n',
    );
  }

  static Future<bool> allFiles() async =>
      _android && (await _ch.invokeMethod<bool>('allFiles') ?? false);
  static Future<void> requestAllFiles() async =>
      _ch.invokeMethod('requestAllFiles');
  static Future<void> rememberFile(String id, int fd) async {
    if (_android) await _ch.invokeMethod('rememberFile', {'id': id, 'fd': fd});
  }

  /// File types the desktop would run instead of open. The same list as the daemon's `runs_code`.
  static bool runsCode(String path) => const {
    'exe', 'msi', 'msix', 'msixbundle', 'appx', 'appxbundle', 'bat', 'cmd', 'com', 'scr', 'pif', 'ps1', 'psm1',
    'vbs', 'vbe', 'js', 'jse', 'wsf', 'wsh', 'hta', 'cpl', 'msc', 'jar', 'lnk', 'url', 'reg', 'inf', 'dll', 'sys',
    'appref-ms', 'application', 'gadget', 'settingcontent-ms', 'chm', 'msp', 'scf', 'sct', 'wsc', 'xll', 'website',
    'library-ms', 'search-ms', 'diagcab', 'iso', 'img', 'vhd', 'vhdx', 'py', 'pyw', 'sh', 'desktop', 'appimage',
    // Linux: scripts, installers and launchers the file manager would run or hand to a privileged installer.
    'run', 'bin', 'deb', 'rpm', 'flatpakref', 'flatpakrepo', 'snap', 'pl', 'rb', 'php', 'bash', 'zsh', 'fish', 'ksh',
    'csh', 'tcsh', 'command', 'workflow', 'service', 'timer', 'so', 'out',
    // Active content handed to a privileged handler (same additions as runs_code).
    'docm', 'dotm', 'xlsm', 'xltm', 'xlam', 'pptm', 'potm', 'ppam', 'ppsm', 'sldm', 'theme', 'themepack',
    'deskthemepack', 'rdp', 'appinstaller', 'jnlp', 'iqy', 'slk', 'psc1', 'ps1xml', 'psd1', 'shs', 'mht',
    'mhtml', 'xbap', 'vsto', 'mcl', 'mof', 'wsb',
    'pyz', 'pyzw', 'msu', 'appcontent-ms', 'accde', 'ade', 'flatpak',
    // The text after the last dot of the file name itself (folders may contain dots).
  }.contains(path.split(RegExp(r'[\\/]')).last.split('.').last.toLowerCase());

  static Future<void> openFile(String path, {String? id}) async {
    if (_android) {
      await _ch.invokeMethod('openFile', {'path': path, 'id': id});
    } else if (Platform.isIOS) {
      // The share sheet: open in another app or save to Files.
      await const MethodChannel('pb/ios').invokeMethod('shareFile', path);
    } else if (runsCode(path)) {
      // A file another device sent is never run from here: it is shown in its folder, and running it stays
      // a deliberate act of the user in the system's own file manager.
      await showInFolder(path);
      throw PlatformException(
        code: 'runs_code',
        message: tx('Por seguridad, Alero no ejecuta programas: te lo muestra en su carpeta.'),
      );
    } else if (Platform.isWindows) {
      await const MethodChannel('pb/windows').invokeMethod('openFile', path);
    } else {
      final result = await Process.run('xdg-open', [path]);
      if (result.exitCode != 0) {
        throw FileSystemException(tx('No se pudo abrir'), path);
      }
    }
  }

  static const _ch = MethodChannel('pb/android');
  static final _android = Platform.isAndroid;

  /// Tells Android's notifications, widgets and toasts which language the app is set to ('system' | 'es' | 'en').
  static Future<void> setLanguage(String lang) async {
    if (!_android) return;
    try {
      await _ch.invokeMethod('setLanguage', lang);
    } catch (_) {
      // an older native side: the system language applies
    }
  }

  /// iOS: name, model, system version and battery of this iPhone (AppDelegate.swift); empty if it cannot say.
  static Future<Map<String, Object?>> iosInfo() async {
    if (!Platform.isIOS) return const {};
    try {
      final m = await _io.invokeMapMethod<String, Object?>('info');
      return m ?? const {};
    } catch (_) {
      return const {};
    }
  }

  static const _io = MethodChannel('pb/ios');

  /// iOS: the system photo picker (no permission). Paths of copies (HEIC arrives as JPEG); empty if cancelled.
  static Future<List<String>> pickPhotos() async {
    if (!Platform.isIOS) return const [];
    return await _io.invokeListMethod<String>('pickPhotos') ?? const [];
  }

  /// iOS: one photo from the camera as a JPEG in a temporary folder; null if cancelled or there is no camera.
  static Future<String?> takePhoto() async =>
      Platform.isIOS ? _io.invokeMethod<String>('takePhoto') : null;

  /// iOS: a photo shrunk to a small JPEG (the wallpaper the computer draws inside this iPhone).
  static Future<Uint8List?> scaleJpeg(String path) async =>
      Platform.isIOS ? _io.invokeMethod<Uint8List>('scaleJpeg', path) : null;

  static Future<String> deviceName() async {
    if (_android) {
      return await _ch.invokeMethod<String>('deviceName') ?? 'Android';
    }
    if (Platform.isIOS) return '${(await iosInfo())['name'] ?? 'iPhone'}';
    return Platform.environment['COMPUTERNAME'] ??
        Platform.environment['HOSTNAME'] ??
        (Platform.isLinux || Platform.isIOS ? Platform.localHostname : tx('Ordenador'));
  }

  static Future<List<Picked>> pickFiles() async {
    if (!_android) {
      return [for (final f in await openFiles()) Picked(f.path, null)];
    }
    final l = await _ch.invokeListMethod<Map>('pickFiles') ?? [];
    return [
      for (final m in l)
        Picked('fd:${m['fd']}', cleanName(m['name'] as String), m['fd'] as int),
    ];
  }

  /// Desktop: a folder chosen with the system dialog, or null.
  static Future<String?> pickFolder() async =>
      !pc ? null : getDirectoryPath(confirmButtonText: tx('Enviar'));

  /// Windows: owner explicitly shares this folder with paired phones.
  static Future<String?> pickSharedPcFolder() async => !pc
      ? null
      : getDirectoryPath(confirmButtonText: tx('Compartir carpeta'));

  static void closeFd(int fd) => _ch.invokeMethod('closeFd', fd);

  /// Android share menu: what another app shared with us, once.
  static Future<Shared?> takeShared() async {
    if (!_android) return null;
    final m = await _ch.invokeMapMethod<String, Object?>('takeShared');
    if (m == null) return null;
    final widget = m['widget'] as String? ?? '';
    if (widget.isNotEmpty) return Shared(const [], '', widget: widget);
    final files = [
      for (final f in (m['files'] as List? ?? []))
        if (f is Map)
          Picked('fd:${f['fd']}', cleanName(f['name'] as String), f['fd'] as int),
    ];
    return Shared(files, m['text'] as String? ?? '');
  }

  /// Called when Android hands us a new share while the app is open.
  static void onShared(Future<void> Function() f) {
    if (!_android) return;
    _ch.setMethodCallHandler((call) async {
      if (call.method == 'shared') await f();
    });
  }

  /// Android special access for notifications and media sessions (granted in system settings).
  static Future<bool> notifAccess() async =>
      _android && (await _ch.invokeMethod<bool>('notifAccess') ?? false);
  static Future<void> openNotifAccess() async =>
      _android ? _ch.invokeMethod('openNotifAccess') : null;
  static Future<bool> notifPermission() async =>
      !_android || (await _ch.invokeMethod<bool>('notifPermission') ?? true);
  static Future<void> openAppSettings() async =>
      _android ? _ch.invokeMethod('openAppSettings') : null;

  /// Opens Android's USB screen if this maker has one reachable; otherwise the general settings. It can never
  /// change the USB mode itself: that choice belongs to the user.
  static Future<void> openUsbSettings() async =>
      _android ? _ch.invokeMethod('openUsbSettings') : null;

  /// Android: files the computer may browse. `allowed` is the owner's switch, `permission` whether Android's media
  /// permission is granted, `folders` the folders picked with the system picker.
  static Future<
    ({
      bool allowed,
      bool permission,
      List<String> folders,
      Set<String> media,
      bool limited,
    })
  >
  files() async {
    if (!_android) {
      return (
        allowed: false,
        permission: false,
        folders: <String>[],
        media: <String>{},
        limited: false,
      );
    }
    final m = await _ch.invokeMapMethod<String, Object?>('files') ?? {};
    return (
      allowed: m['allowed'] == true,
      permission: m['permission'] == true,
      folders: [for (final f in (m['folders'] as List? ?? [])) '$f'],
      media: {
        for (final e in ((m['media'] as Map?) ?? {}).entries)
          if (e.value == true && e.key != 'limited') '${e.key}',
      },
      limited: ((m['media'] as Map?) ?? {})['limited'] == true,
    );
  }

  static Future<void> setFiles(bool on) async =>
      _android ? _ch.invokeMethod('setFiles', on) : null;

  /// Asks Android for the media permissions still missing. True when it will not ask again (settings only).
  static Future<bool> requestMedia() async =>
      _android && (await _ch.invokeMethod<bool>('requestMedia') ?? false);

  /// The app's own permission page in system settings (photos, music and so on live there).
  static Future<void> openPermissions() async =>
      _android ? _ch.invokeMethod('openPermissions') : null;
  static Future<bool> addFolder() async =>
      _android && (await _ch.invokeMethod<bool>('addFolder') ?? false);
  static Future<void> removeFolder(int i) async =>
      _android ? _ch.invokeMethod('removeFolder', i) : null;

  static Future<(bool, bool)> sms() async {
    if (!_android) return (false, false);
    final m = await _ch.invokeMapMethod<String, Object?>('sms') ?? {};
    return (m['allowed'] == true, m['permission'] == true);
  }

  static Future<void> setSms(bool on) async =>
      _android ? _ch.invokeMethod('setSms', on) : null;

  /// Asks for SMS and contacts. True when Android will not ask again (settings only).
  static Future<bool> requestSms() async =>
      _android && (await _ch.invokeMethod<bool>('requestSms') ?? false);

  static Future<(bool, bool)> calls() async {
    if (!_android) return (false, false);
    final m = await _ch.invokeMapMethod<String, Object?>('calls') ?? {};
    return (m['allowed'] == true, m['permission'] == true);
  }

  static Future<void> setCalls(bool on) async =>
      _android ? _ch.invokeMethod('setCalls', on) : null;

  /// Asks for the call permissions. True when Android will not ask again (settings only).
  static Future<bool> requestCalls() async =>
      _android && (await _ch.invokeMethod<bool>('requestCalls') ?? false);

  static Future<List<(String, String)>> mutedApps() async => [
    if (_android)
      for (final a in await _ch.invokeListMethod<Map>('mutedApps') ?? <Map>[])
        ('${a['pkg']}', '${a['name']}'),
  ];
  static Future<void> unmuteApp(String pkg) async =>
      _android ? _ch.invokeMethod('unmuteApp', pkg) : null;

  static Future<void> openDevSettings() async =>
      _android ? _ch.invokeMethod('openDevSettings') : null;

  /// Android: scans a QR with the camera (ZXing, no Google services); iOS: AVFoundation. null if cancelled.
  static Future<String?> scanQr() async => _android
      ? _ch.invokeMethod<String>('scanQr')
      : Platform.isIOS
      ? _io.invokeMethod<String>('scanQr')
      : null;

  /// Android: pick an image (no permission: the system picker) to show as this phone's wallpaper on the computer.
  static Future<bool> pickWallpaper() async =>
      _android && (await _ch.invokeMethod<bool>('pickWallpaper') ?? false);
  static Future<void> clearWallpaper() async =>
      _android ? _ch.invokeMethod('clearWallpaper') : null;
  static Future<bool> hasWallpaper() async {
    final j = await deviceInfo();
    return j != null && jsonDecode(j)['wallpaper']?['custom'] == true;
  }

  /// This phone's own info (same JSON it sends as `pb.x.info`).
  static Future<String?> deviceInfo() async =>
      _android ? _ch.invokeMethod<String>('deviceInfo') : null;

  /// Android's share sheet with a text (to send a link to another device).
  static Future<void> shareText(String text) async => _android
      ? _ch.invokeMethod('shareText', text)
      : Platform.isIOS
      ? const MethodChannel('pb/ios').invokeMethod('shareText', text)
      : null;

  /// Opens an https page in the browser.
  static Future<void> openUrl(String url) async {
    if (_android) return _ch.invokeMethod('openUrl', url);
    if (Platform.isIOS) return const MethodChannel('pb/ios').invokeMethod('openUrl', url);
    await Process.start(Platform.isWindows ? 'explorer' : 'xdg-open', [url]);
  }

  /// Desktop: the file's folder, with the file selected where the file manager supports it (Windows Explorer).
  static Future<void> showInFolder(String path) async {
    if (Platform.isWindows) {
      await Process.start('explorer', ['/select,', path]);
    } else {
      await Process.start('xdg-open', [File(path).parent.path]);
    }
  }

  static Future<void> openFolder(String path) async {
    if (_android) return _ch.invokeMethod('openDownloads');
    Directory(path).createSync(recursive: true);
    await Process.start(Platform.isWindows ? 'explorer' : 'xdg-open', [path]);
  }

  /// Android: moves a received file to Downloads/Alero and returns where it went. Desktop: already there.
  static Future<String> publish(String path) async =>
      _android ? await _ch.invokeMethod<String>('publish', path) ?? '' : '';

  /// Android: keep listening in the background even with no computer connected (adds a silent notification).
  static Future<bool> background() async =>
      _android && (await _ch.invokeMethod<bool>('background') ?? false);
  static Future<void> setBackground(bool on) async =>
      _android ? _ch.invokeMethod('setBackground', on) : null;

  /// Android: the service plays the sound and the vibration of a transfer, also with the app closed.
  static Future<void> setCues({
    required bool sounds,
    required bool haptics,
  }) async => _android
      ? _ch.invokeMethod('setCues', {'sounds': sounds, 'haptics': haptics})
      : null;

  /// Something needs the user: a notification on Android, the window comes up on desktop.
  static void alert(String title, String text) {
    // Fire and forget: an alert that cannot be shown (no window yet, tests) must not surface as an error later.
    final f = _android
        ? _ch.invokeMethod<void>('alert', {'title': title, 'text': text})
        : pc
        ? showWindow()
        : Future<void>.value(); // iOS: no notifications of its own yet
    f.catchError((Object _) {});
  }

  static Future<void> showWindow() async {
    await windowManager.show();
    await windowManager.focus();
  }

  /// Desktop: closing the window ends this process; the engine keeps running in the tray daemon.
  static Future<void> initDesktop() async {
    if (!pc) return;
    await windowManager.ensureInitialized();
    await windowManager.waitUntilReadyToShow(
      const WindowOptions(
        title: 'Alero',
        size: Size(1200, 800),
        minimumSize: Size(900, 560), // the side menu (240) plus a usable page
      ),
      () => windowManager.show(),
    );
  }
}
