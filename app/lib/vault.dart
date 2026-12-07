import 'dart:convert';
import 'dart:io';
import 'dart:math';
import 'dart:typed_data';

import 'package:flutter/foundation.dart' show visibleForTesting;
import 'package:path_provider/path_provider.dart';

import 'native.dart';
import 'l10n.dart' show tx;

/// Local, device-bound encryption: Android Keystore AES-256-GCM; Windows
/// DPAPI CurrentUser. The plaintext title and content are both encrypted.
/// No vault content is ever transmitted to a paired Alero device.
class VaultEntry {
  const VaultEntry({
    required this.id,
    required this.name,
    required this.kind,
    required this.data,
    required this.created,
    this.size = 0,
    this.sha = '',
    this.mime = '',
    this.thumb = '',
  });

  final String id;
  final String name;
  final String kind; // note | file | blob
  /// Note text, base64-encoded file content, or (a blob: its contents are in a file of their own) the key they open with.
  final String data;
  final DateTime created;

  /// A blob's: what its contents are, checked before the original is erased, and a small picture of them.
  final int size;
  final String sha, mime, thumb;
  bool get isNote => kind == 'note';
  bool get isBlob => kind == 'blob';
  bool get isVideo => isBlob && mime.startsWith('video/');
  bool get isPicture => isBlob
      ? mime.startsWith('image/')
      : !isNote &&
            RegExp(
              r'\.(jpe?g|png|gif|webp|bmp)$',
              caseSensitive: false,
            ).hasMatch(name);
  int get bytes => isBlob
      ? size
      : isNote
      ? utf8.encode(data).length
      : (data.length * 3 ~/ 4);
  Uint8List get fileBytes => base64Decode(data);
  Uint8List get key => base64Decode(data);

  factory VaultEntry.fromMap(String id, Map<String, dynamic> map) {
    final kind = map['kind'] as String?;
    if (kind != 'note' && kind != 'file' && kind != 'blob') {
      throw FormatException(tx('Formato de bóveda no admitido'));
    }
    return VaultEntry(
      id: id,
      name: map['name'] as String? ?? tx('Sin nombre'),
      kind: kind!,
      data: map['data'] as String? ?? '',
      created: DateTime.parse(map['created'] as String),
      size: int.tryParse('${map['size']}') ?? 0,
      sha: map['sha'] as String? ?? '',
      mime: map['mime'] as String? ?? '',
      thumb: map['thumb'] as String? ?? '',
    );
  }

  Map<String, String> toMap() => {
    'name': name,
    'kind': kind,
    'data': data,
    'created': created.toUtc().toIso8601String(),
    if (isBlob) ...{'size': '$size', 'sha': sha, 'mime': mime, 'thumb': thumb},
  };
}

/// Moves files into the vault: the original of each is erased only once its copy is [keep]t, read back and found whole
/// ([check]). Whatever fails on the way leaves that original where it was.
Future<({int moved, List<T> failed, List<T> kept})> moveIn<T, E>(
  List<T> items, {
  required Future<E> Function(T) keep,
  required Future<bool> Function(T, E) check,

  /// Erases the originals; those still there.
  required Future<List<E>> Function(List<E>) erase,
}) async {
  final safe = <(T, E)>[];
  final failed = <T>[], kept = <T>[];
  for (final i in items) {
    try {
      final e = await keep(i);
      var whole = false;
      try {
        whole = await check(i, e);
      } catch (_) {
        // not proven: the original stays
      }
      whole ? safe.add((i, e)) : kept.add(i);
    } catch (_) {
      failed.add(i);
    }
  }
  if (safe.isNotEmpty) {
    List<E> left;
    try {
      left = await erase([for (final s in safe) s.$2]);
    } catch (_) {
      left = [for (final s in safe) s.$2];
    }
    kept.addAll([
      for (final s in safe)
        if (left.contains(s.$2)) s.$1,
    ]);
  }
  return (
    moved: items.length - failed.length - kept.length,
    failed: failed,
    kept: kept,
  );
}

class VaultStore {
  static const maxFileBytes = 8 * 1024 * 1024;
  static const minKeyLength = 4;

  /// Windows: the vault key the user typed. It goes into DPAPI as extra entropy, so the records open only
  /// with this Windows account AND this key; Alero keeps it in memory while the vault is open and nowhere
  /// else. Android asks the system for the fingerprint or PIN instead (see the vault screen).
  String? _key;

  Future<File> _check() async =>
      File('${(await _folder()).path}${Platform.pathSeparator}vault.key');

  /// Whether a vault key was ever set on this computer.
  Future<bool> hasKey() async => (await _check()).exists();

  /// Sets the key for the first time and seals again, under it, whatever the vault already held.
  Future<void> createKey(String key) async {
    if (key.length < minKeyLength) {
      throw FormatException(tx('La clave necesita al menos 4 caracteres.'));
    }
    final old = await list();
    // Sealed again under the key or lost: none may be skipped.
    if (unreadable > 0) {
      throw FormatException(
        tx('No se pudo proteger o abrir el contenido de la bóveda.'),
      );
    }
    _key = key;
    for (final entry in old) {
      await store(entry);
    }
    await (await _check()).writeAsBytes(
      await _seal(Uint8List.fromList(utf8.encode('alero-vault'))),
      flush: true,
    );
  }

  /// True when [key] opens the vault. A wrong key opens nothing: there is no stored copy to compare with.
  Future<bool> unlock(String key) async {
    _key = key;
    try {
      await _open(await (await _check()).readAsBytes());
      return true;
    } catch (_) {
      _key = null;
      return false;
    }
  }

  void lock() => _key = null;

  Future<Directory> _folder() async {
    final base = await getApplicationSupportDirectory();
    return Directory('${base.path}${Platform.pathSeparator}secure-vault-v1')
        .create(recursive: true);
  }

  static String _newId() {
    final random = Random.secure();
    return base64UrlEncode(
      Uint8List.fromList(List<int>.generate(18, (_) => random.nextInt(256))),
    ).replaceAll('=', '');
  }

  static bool _validId(String id) =>
      RegExp(r'^[A-Za-z0-9_-]{24}$').hasMatch(id);

  /// Screenshots: stands in for DPAPI / the Android keystore so no real secret store is touched.
  @visibleForTesting
  static Future<Uint8List> Function(Uint8List data, bool seal)? fakeCrypt;

  Future<Uint8List> _seal(Uint8List data) async {
    if (fakeCrypt != null) return fakeCrypt!(data, true);
    if (Platform.isAndroid) return Native.vaultSeal(data);
    if (Platform.isWindows) return _windowsCrypt(data, true, _key);
    throw UnsupportedError(tx('Alero Vault solo admite Android y Windows.'));
  }

  Future<Uint8List> _open(Uint8List data) async {
    if (fakeCrypt != null) return fakeCrypt!(data, false);
    if (Platform.isAndroid) return Native.vaultOpen(data);
    if (Platform.isWindows) return _windowsCrypt(data, false, _key);
    throw UnsupportedError(tx('Alero Vault solo admite Android y Windows.'));
  }

  /// PowerShell receives the secret on standard input, never in arguments.
  /// DPAPI binds encrypted data to the current Windows user profile.
  static Future<Uint8List> _windowsCrypt(
    Uint8List input,
    bool seal,
    String? key,
  ) async {
    final api = seal ? 'Protect' : 'Unprotect';
    final script = [
      "\$ErrorActionPreference = 'Stop'",
      // Windows PowerShell does not load this assembly by itself: without it the type below does not exist.
      "Add-Type -AssemblyName System.Security",
      "\$b = [Convert]::FromBase64String([Console]::In.ReadLine())",
      "\$k = [Console]::In.ReadLine()",
      "\$e = if (\$k) { [Convert]::FromBase64String(\$k) } else { \$null }",
      "\$out = [System.Security.Cryptography.ProtectedData]::$api(\$b, \$e, [System.Security.Cryptography.DataProtectionScope]::CurrentUser)",
      "[Console]::Out.Write([Convert]::ToBase64String(\$out))",
    ].join('; ');
    // Full path: a powershell.exe planted next to the app or in the working folder must not get the contents.
    final process = await Process.start('${Platform.environment['SystemRoot'] ?? r'C:\Windows'}'
        r'\System32\WindowsPowerShell\v1.0\powershell.exe', [
      '-NoLogo',
      '-NoProfile',
      '-NonInteractive',
      '-Command',
      script,
    ]);
    process.stdin.writeln(base64Encode(input));
    process.stdin.writeln(key == null ? '' : base64Encode(utf8.encode(key)));
    await process.stdin.close();
    final stdoutText = await process.stdout.transform(utf8.decoder).join();
    await process.stderr.drain<void>();
    if (await process.exitCode != 0) {
      throw FormatException(
        tx('No se pudo proteger o abrir el contenido de la bóveda.'),
      );
    }
    return base64Decode(stdoutText.trim());
  }

  /// Records the last [list] could not open. One that is damaged must not keep the others out of reach.
  int unreadable = 0;

  Future<VaultEntry> _read(File item, String id) async {
    final decoded = jsonDecode(
      utf8.decode(await _open(await item.readAsBytes())),
    );
    if (decoded is! Map<String, dynamic>) {
      throw FormatException(tx('Registro cifrado inválido'));
    }
    return VaultEntry.fromMap(id, decoded);
  }

  Future<List<VaultEntry>> list() async {
    final root = await _folder();
    unreadable = 0;
    final entries = <VaultEntry>[];
    await for (final item in root.list(followLinks: false)) {
      if (item is! File || !item.path.endsWith('.avlt')) continue;
      final name = item.uri.pathSegments.last;
      final id = name.substring(0, name.length - '.avlt'.length);
      if (!_validId(id)) continue;
      // Failed authentication and corrupt records are counted, and the screen says so.
      try {
        entries.add(await _read(item, id));
      } catch (_) {
        unreadable++;
      }
    }
    entries.sort((a, b) => b.created.compareTo(a.created));
    return entries;
  }

  Future<void> store(VaultEntry entry) async {
    if (!_validId(entry.id)) throw FormatException(tx('ID inválido'));
    if (entry.name.trim().isEmpty || entry.name.length > 180) {
      throw FormatException(tx('Nombre inválido'));
    }
    final root = await _folder();
    final sealed = await _seal(
      Uint8List.fromList(utf8.encode(jsonEncode(entry.toMap()))),
    );
    final target = File(
      '${root.path}${Platform.pathSeparator}${entry.id}.avlt',
    );
    final tmp = File('${target.path}.partial');
    try {
      await tmp.writeAsBytes(sealed, flush: true);
      if (await target.exists()) await target.delete();
      await tmp.rename(target.path);
    } finally {
      if (await tmp.exists()) await tmp.delete();
    }
  }

  Future<VaultEntry> saveNote(
    String name,
    String text, {
    VaultEntry? existing,
  }) async {
    final entry = VaultEntry(
      id: existing?.id ?? _newId(),
      name: name.trim(),
      kind: 'note',
      data: text,
      created: existing?.created ?? DateTime.now().toUtc(),
    );
    await store(entry);
    return entry;
  }

  Future<File> _file(String id) async {
    if (!_validId(id)) throw FormatException(tx('ID inválido'));
    return File('${(await _folder()).path}${Platform.pathSeparator}$id.avlt');
  }

  /// The record as it is on the disk now, not as it was meant to be written.
  Future<VaultEntry> reread(String id) async => _read(await _file(id), id);

  /// Android: a file picked in the system's dialog, of any size. Also whether all of it was read.
  Future<({VaultEntry entry, bool whole})> saveBlob(String name, int fd) async {
    final id = _newId();
    try {
      final m = await Native.vaultImport(fd, id);
      final entry = VaultEntry(
        id: id,
        name: name,
        kind: 'blob',
        data: base64Encode(m['key']! as Uint8List),
        created: DateTime.now().toUtc(),
        size: m['size']! as int,
        sha: base64Encode(m['sha']! as Uint8List),
        mime: m['mime']! as String,
        thumb: base64Encode(m['thumb']! as Uint8List),
      );
      await store(entry);
      return (entry: entry, whole: m['whole'] == true);
    } catch (_) {
      // Contents without a record cannot be opened by anyone.
      if (!await (await _file(id)).exists()) await Native.vaultDrop(id);
      rethrow;
    }
  }

  /// Does what is on the disk, opened with what is on the disk, give the whole file back?
  Future<bool> verifyBlob(String id) async {
    final e = await reread(id);
    return e.isBlob &&
        await Native.vaultVerify(id, e.key, e.size, base64Decode(e.sha));
  }

  Future<VaultEntry> saveFile(String name, Uint8List bytes) async {
    if (bytes.length > maxFileBytes) {
      throw FormatException(tx('Archivo demasiado grande (máximo 8 MB).'));
    }
    final entry = VaultEntry(
      id: _newId(),
      name: name,
      kind: 'file',
      data: base64Encode(bytes),
      created: DateTime.now().toUtc(),
    );
    await store(entry);
    return entry;
  }

  Future<void> remove(VaultEntry entry) async {
    final file = await _file(entry.id);
    if (await file.exists()) await file.delete();
    if (entry.isBlob) await Native.vaultDrop(entry.id);
  }
}
