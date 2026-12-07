import 'dart:convert';
import 'dart:io';

import 'package:file_selector/file_selector.dart';
import 'package:flutter/foundation.dart' show listEquals;
import 'package:flutter/material.dart' hide Icon, Text;
import 'package:flutter/services.dart';
import 'package:fluentui_system_icons/fluentui_system_icons.dart';
import 'package:path_provider/path_provider.dart';

import '../native.dart';
import '../vault.dart';
import 'icon.dart';
import 'theme.dart';
import '../l10n.dart';
import 'expressive.dart';
import 'qollqe_motion.dart';
import 'controls.dart' show Presence;

/// A local vault on each device, deliberately separate from normal Alero
/// transfers. Encryption keys stay in Android Keystore or Windows DPAPI.
class VaultScreen extends StatefulWidget {
  const VaultScreen({super.key});

  @override
  State<VaultScreen> createState() => _VaultScreenState();
}

class _VaultScreenState extends State<VaultScreen> with WidgetsBindingObserver {
  final _vault = VaultStore();
  final _key = TextEditingController(), _again = TextEditingController();
  List<VaultEntry> _items = const [];
  bool _busy = false, _loading = false;
  String? _error;

  /// Originals that are still outside the vault: said until the next action.
  String? _notice;

  /// Left while busy: the vault locks when the work ends.
  bool _left = false;

  /// A system screen of our own is on top (a picker, the fingerprint): the vault was not left.
  bool _ours = false;

  Future<T> _asking<T>(Future<T> Function() f) async {
    _ours = true;
    try {
      return await f();
    } finally {
      _ours = false;
    }
  }

  /// Nothing is read or shown until the owner proves who they are, every time the vault is opened.
  bool _unlocked = false;

  /// Windows: null until we know whether a vault key exists yet.
  bool? _hasKey;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    if (isPhone) {
      WidgetsBinding.instance.addPostFrameCallback((_) => _unlock());
    } else {
      _vault.hasKey().then((v) {
        if (mounted) setState(() => _hasKey = v);
      });
    }
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _lock();
    _key.dispose();
    _again.dispose();
    super.dispose();
  }

  /// Leaving the app (or minimising the window) locks the vault again. Not while a picker or the
  /// fingerprint prompt of our own is on top.
  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (_ours) return;
    // Not `hidden` on a phone: coming back from a picker passes through it too.
    if (state ==
        (isPhone ? AppLifecycleState.paused : AppLifecycleState.hidden)) {
      // Windows' key is needed by the work in hand: there it locks when that ends.
      if (_busy && !isPhone) {
        _left = true;
        return;
      }
      _closeDialogs();
      _lock();
      if (mounted) setState(() {});
    }
  }

  /// The vault's open dialogs: they show or can export what was decrypted, so they go when it locks.
  final _dialogs = <Route<Object?>>{};

  Future<T?> _dialog<T>(WidgetBuilder builder) async {
    Route<Object?>? route;
    try {
      return await showAleroDialog<T>(
        context: context,
        builder: (ctx) {
          _dialogs.add(route = ModalRoute.of(ctx)!);
          return builder(ctx);
        },
      );
    } finally {
      _dialogs.remove(route);
    }
  }

  /// Removed, not popped: no closing animation showing the contents on the way back. Not from [dispose].
  void _closeDialogs() {
    for (final r in _dialogs.toList()) {
      if (r.isActive) r.navigator?.removeRoute(r);
    }
    _dialogs.clear();
  }

  void _lock() {
    _vault.lock();
    _items = const [];
    _unlocked = false;
    _key.clear();
    _again.clear();
  }

  Future<void> _unlock() async {
    if (_busy) return;
    setState(() {
      _busy = true;
      _error = null;
    });
    String? error;
    var ok = false;
    try {
      if (isPhone) {
        ok = await _asking(Native.authenticate);
        if (!ok) error = 'No se confirmó tu identidad.';
      } else if (_hasKey == true) {
        ok = await _vault.unlock(_key.text);
        if (!ok) error = 'Clave incorrecta.';
      } else if (_key.text != _again.text) {
        error = 'Las dos claves no coinciden.';
      } else {
        await _vault.createKey(_key.text);
        _hasKey = ok = true;
      }
    } on FormatException catch (e) {
      error = e.message;
    } catch (e) {
      // Android without a screen lock says so in its own words.
      error = e is PlatformException
          ? (e.message ?? 'No se pudo comprobar tu identidad.')
          : 'No se pudo abrir la bóveda.';
    }
    if (!mounted) return;
    setState(() {
      _busy = false;
      _unlocked = ok;
      _error = error;
      _key.clear();
      _again.clear();
    });
    if (ok) await _refresh();
  }

  Future<void> _refresh() async {
    if (mounted) setState(() => _loading = true);
    try {
      final items = await _vault.list();
      if (mounted) {
        setState(() {
          _items = items;
          _error = _vault.unreadable == 0
              ? null
              : tr(
                  'No se pudieron abrir {} elementos. Siguen cifrados en este dispositivo; no se eliminó ninguno.',
                  [_vault.unreadable],
                );
        });
      }
    } catch (_) {
      if (mounted) {
        setState(() {
          _error = 'No se pudo descifrar la bóveda de este dispositivo. No se eliminó ningún dato.';
        });
      }
    } finally {
      if (mounted) setState(() => _loading = false);
    }
  }

  Future<void> _act(Future<void> Function() work) async {
    if (_busy) return;
    setState(() {
      _busy = true;
      _error = _notice = null;
    });
    try {
      await work();
      if (_unlocked) await _refresh();
    } catch (e) {
      if (mounted) {
        setState(
          () => _error = e is FormatException ? e.message : 'No se pudo completar la operación. Los elementos existentes permanecen cifrados.',
        );
      }
    } finally {
      if (mounted) {
        if (_left) _closeDialogs();
        setState(() {
          _busy = false;
          if (_left) _lock();
          _left = false;
        });
      }
    }
  }

  Future<void> _note([VaultEntry? existing]) async {
    final title = TextEditingController(text: existing?.name ?? '');
    final body = TextEditingController(text: existing?.data ?? '');
    try {
      final save = await _dialog<bool>(
        (ctx) => AlertDialog(
          title: Text(
            existing == null ? 'Nueva nota cifrada' : 'Editar nota cifrada',
          ),
          content: SizedBox(
            width: 460,
            child: SingleChildScrollView(
              child: Column(
                mainAxisSize: MainAxisSize.min,
                children: [
                  TextField(
                    controller: title,
                    maxLength: 180,
                    autofocus: true,
                    decoration: InputDecoration(labelText: tx('Título')),
                  ),
                  const SizedBox(height: 10),
                  TextField(
                    controller: body,
                    minLines: 5,
                    maxLines: 12,
                    decoration: InputDecoration(
                      labelText: tx('Contenido'),
                      border: OutlineInputBorder(),
                    ),
                  ),
                ],
              ),
            ),
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(ctx, false),
              child: const Text('Cancelar'),
            ),
            FilledButton(
              onPressed: () {
                if (title.text.trim().isEmpty) {
                  ScaffoldMessenger.of(ctx).showToast(
                    const SnackBar(
                      content: Text('Escribe un título para guardar la nota.'),
                    ),
                  );
                  return;
                }
                Navigator.pop(ctx, true);
              },
              child: const Text('Guardar cifrada'),
            ),
          ],
        ),
      );
      if (save == true) {
        await _act(() async {
          await _vault.saveNote(title.text, body.text, existing: existing);
        });
      }
    } finally {
      title.dispose();
      body.dispose();
    }
  }

  Future<void> _importFiles() => _act(() async {
    final picked = await _asking(Native.pickFiles);
    try {
      if (picked.isEmpty || !mounted || !await _confirmMove(picked)) return;
      if (isPhone) await _asking(Native.vaultPrepare);
      final done = isPhone ? await _moveBlobs(picked) : await _moveFiles(picked);
      if (!mounted) return;
      setState(() {
        _notice = [
          if (done.failed.isNotEmpty)
            tr('No se guardaron (siguen donde estaban): {}.', [
              done.failed.map(_nameOf).join(', '),
            ]),
          if (done.kept.isNotEmpty)
            tr(
              'Guardados, pero el original SIGUE en el dispositivo; bórralo tú: {}.',
              [done.kept.map(_nameOf).join(', ')],
            ),
        ].join('\n');
      });
    } finally {
      for (final item in picked) {
        if (item.fd case final int fd) Native.closeFd(fd);
      }
    }
  });

  static String _nameOf(Picked p) =>
      p.name ?? p.path.split(Platform.pathSeparator).last;

  Future<({int moved, List<Picked> failed, List<Picked> kept})> _moveBlobs(
    List<Picked> picked,
  ) => moveIn<Picked, ({VaultEntry entry, bool whole})>(
    picked,
    keep: (p) => _vault.saveBlob(_nameOf(p), p.fd!),
    check: (_, e) async => e.whole && await _vault.verifyBlob(e.entry.id),
    erase: (all) async {
      final left = await _asking(
        () => Native.vaultErase([for (final e in all) e.entry.id]),
      );
      return [
        for (final e in all)
          if (left.contains(e.entry.id)) e,
      ];
    },
  );

  Future<({int moved, List<Picked> failed, List<Picked> kept})> _moveFiles(
    List<Picked> picked,
  ) => moveIn<Picked, (String, VaultEntry)>(
    picked,
    keep: (p) async {
      final file = File(p.path);
      if (await file.length() > VaultStore.maxFileBytes) {
        throw const FormatException('Archivo demasiado grande (máximo 8 MB).');
      }
      return (
        p.path,
        await _vault.saveFile(_nameOf(p), await file.readAsBytes()),
      );
    },
    // What the vault gives back is what the file holds now.
    check: (p, e) async => listEquals(
      (await _vault.reread(e.$2.id)).fileBytes,
      await File(p.path).readAsBytes(),
    ),
    erase: (all) async {
      final left = <(String, VaultEntry)>[];
      for (final e in all) {
        try {
          // Through a link only the link would go; and what changed meanwhile is not what was kept.
          if (await FileSystemEntity.isLink(e.$1) ||
              !listEquals(e.$2.fileBytes, await File(e.$1).readAsBytes())) {
            left.add(e);
            continue;
          }
          await File(e.$1).delete();
        } catch (_) {
          left.add(e);
        }
      }
      return left;
    },
  );

  Future<bool> _confirmMove(List<Picked> picked) async =>
      await _dialog<bool>(
        (ctx) => AlertDialog(
          title: Text(
            picked.length == 1
                ? 'Mover a la bóveda'
                : tr('Mover {} archivos a la bóveda', [picked.length]),
          ),
          content: Text(
            isPhone
                ? 'Se cifran, se comprueba que la copia está completa y entonces se borran del teléfono, también de la galería. Desde ese momento la única copia es la de la bóveda: si desinstalas Alero o borras sus datos, se pierde. Las copias de Google Fotos u otra nube no se tocan: bórralas allí.'
                : 'Se cifran, se comprueba que la copia está completa y entonces se borran de este equipo, sin pasar por la Papelera. Desde ese momento la única copia es la de la bóveda: si olvidas la clave o pierdes tu cuenta de Windows, se pierde. Las copias de OneDrive u otra nube no se tocan: bórralas allí. Máximo 8 MB por archivo.',
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(ctx, false),
              child: const Text('Cancelar'),
            ),
            FilledButton(
              onPressed: () => Navigator.pop(ctx, true),
              child: const Text('Mover y borrar'),
            ),
          ],
        ),
      ) ??
      false;

  Future<void> _export(VaultEntry entry) async {
    final confirmed = await _dialog<bool>(
      (ctx) => AlertDialog(
        title: const Text('Exportar sin cifrado'),
        content: const Text(
          'El archivo exportado se guardará fuera de Alero Vault SIN cifrado. '
          'Cualquier aplicación con acceso al archivo podrá leerlo.',
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(ctx, false),
            child: const Text('Cancelar'),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(ctx, true),
            child: const Text('Exportar'),
          ),
        ],
      ),
    );
    if (confirmed != true || !_unlocked) return;
    await _act(() async {
      final filename = entry.name.replaceAll(RegExp(r'[\\/]'), '_');
      if (entry.isBlob) {
        await Native.vaultExport(
          entry.id,
          entry.key,
          filename.isEmpty ? 'archivo' : filename,
          entry.mime,
        );
      } else if (isPhone) {
        final root = await getApplicationSupportDirectory();
        final dir = await Directory('${root.path}/incoming')
            .create(recursive: true);
        final file = File(
          '${dir.path}/${filename.isEmpty ? 'archivo' : filename}',
        );
        await file.writeAsBytes(entry.fileBytes, flush: true);
        await Native.publish(file.path);
      } else {
        final location = await _asking(
          () => getSaveLocation(suggestedName: filename),
        );
        if (location == null) return;
        await File(location.path).writeAsBytes(entry.fileBytes, flush: true);
      }
    });
  }

  Future<void> _openEntry(VaultEntry entry) async {
    if (entry.isNote) return _note(entry);
    if (entry.isVideo) return _play(entry);
    if (!entry.isPicture) return _export(entry);
    Uint8List? bytes;
    await _act(() async {
      bytes = entry.isBlob
          ? await Native.vaultRead(entry.id, entry.key)
          : entry.fileBytes;
    });
    if (bytes != null && mounted && _unlocked) await _view(entry, bytes!);
  }

  Future<void> _play(VaultEntry entry) async {
    if (_busy) return;
    setState(() {
      _busy = true;
      _error = _notice = null;
    });
    var how = 'failed';
    try {
      how = await _asking(() => Native.vaultPlay(entry.id, entry.key));
    } catch (_) {
      // said below
    }
    if (!mounted) return;
    if (how == 'left') _closeDialogs();
    setState(() {
      _busy = false;
      // Left for another app while it played: as if the vault itself had been left.
      if (how == 'left') _lock();
      if (how == 'failed') _error = 'Este vídeo no se puede reproducir aquí. Puedes exportarlo.';
    });
  }

  /// A protected picture is looked at here, decrypted in memory only; nothing is written outside the vault.
  Future<void> _view(VaultEntry entry, Uint8List bytes) => _dialog<void>(
    (ctx) => Dialog(
      child: Padding(
        padding: const EdgeInsets.all(16),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            Flexible(
              child: ClipRRect(
                borderRadius: BorderRadius.circular(12),
                child: InteractiveViewer(
                  maxScale: 6,
                  child: Image.memory(
                    bytes,
                    fit: BoxFit.contain,
                    semanticLabel: entry.name,
                  ),
                ),
              ),
            ),
            const SizedBox(height: 12),
            Row(
              children: [
                Expanded(
                  child: Text(
                    entry.name,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                  ),
                ),
                TextButton(
                  onPressed: () {
                    Navigator.pop(ctx);
                    _export(entry);
                  },
                  child: const Text('Exportar'),
                ),
                FilledButton(
                  onPressed: () => Navigator.pop(ctx),
                  child: const Text('Cerrar'),
                ),
              ],
            ),
          ],
        ),
      ),
    ),
  );

  /// What stands between anyone holding this device and the vault's contents.
  Widget _gate(ThemeData theme) {
    final android = isPhone;
    final create = !android && _hasKey == false;
    return Center(
      child: SingleChildScrollView(
        // The list takes the primary controller while this one leaves.
        primary: false,
        padding: const EdgeInsets.all(24),
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 380),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              const Icon(FluentIcons.lock_closed_24_regular, size: 44),
              const SizedBox(height: 16),
              MotionFade(
                child: Text(
                  create
                      ? 'Crea la clave de tu bóveda'
                      : 'Alero Vault está bloqueado',
                  key: ValueKey(create),
                  style: theme.textTheme.titleLarge,
                  textAlign: TextAlign.center,
                ),
              ),
              const SizedBox(height: 8),
              MotionFade(
                child: Text(
                  android
                      ? 'Usa tu huella o el PIN del teléfono para ver lo que guardaste.'
                      : create
                      ? 'Tus notas y archivos se cifran con esta clave y con tu cuenta de Windows. '
                            'Alero no la guarda: si la olvidas, nadie puede recuperar el contenido.'
                      : 'Escribe la clave de tu bóveda.',
                  key: ValueKey(create),
                  textAlign: TextAlign.center,
                  style: theme.textTheme.bodyMedium?.copyWith(
                    color: theme.colorScheme.onSurfaceVariant,
                  ),
                ),
              ),
              const SizedBox(height: 20),
              Presence(
                child: !android && _hasKey != null
                    ? Column(
                        children: [
                          TextField(
                            controller: _key,
                            obscureText: true,
                            autofocus: true,
                            enabled: !_busy,
                            decoration: InputDecoration(labelText: tx('Clave')),
                            onSubmitted: (_) => create ? null : _unlock(),
                          ),
                          Presence(
                            child: create
                                ? Padding(
                                    padding: const EdgeInsets.only(top: 10),
                                    child: TextField(
                                      controller: _again,
                                      obscureText: true,
                                      enabled: !_busy,
                                      decoration: InputDecoration(
                                        labelText: tx('Repite la clave'),
                                      ),
                                      onSubmitted: (_) => _unlock(),
                                    ),
                                  )
                                : null,
                          ),
                          const SizedBox(height: 16),
                        ],
                      )
                    : null,
              ),
              Presence(
                child: _error == null
                    ? null
                    : Padding(
                        padding: const EdgeInsets.only(bottom: 12),
                        child: Semantics(
                          liveRegion: true,
                          child: Text(
                            _error!,
                            textAlign: TextAlign.center,
                            style: TextStyle(color: theme.colorScheme.error),
                          ),
                        ),
                      ),
              ),
              MotionFade(
                child: _busy
                    ? const CircularProgressIndicator(key: ValueKey('busy'))
                    : android || _hasKey != null
                    ? FilledButton.icon(
                        key: ValueKey('go-$create'),
                        onPressed: _unlock,
                        icon: const Icon(FluentIcons.lock_open_24_regular, size: 18),
                        label: Text(create ? 'Crear y abrir' : 'Desbloquear'),
                      )
                    : const SizedBox.shrink(key: ValueKey('none')),
              ),
            ],
          ),
        ),
      ),
    );
  }

  /// The small picture of a blob, or an older photo itself.
  static Uint8List? _preview(VaultEntry e) => e.isBlob
      ? (e.thumb.isEmpty ? null : base64Decode(e.thumb))
      : e.isPicture
      ? e.fileBytes
      : null;

  Future<void> _delete(VaultEntry entry) async {
    final ok = await _dialog<bool>(
      (ctx) => AlertDialog(
        title: const Text('Eliminar de Alero Vault'),
        content: Text(
          tr('¿Eliminar «{}» de este dispositivo? No se puede deshacer.', [
            entry.name,
          ]),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(ctx, false),
            child: const Text('Cancelar'),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(ctx, true),
            child: const Text('Eliminar'),
          ),
        ],
      ),
    );
    if (ok == true) await _act(() => _vault.remove(entry));
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final color = theme.colorScheme;
    return Scaffold(
      appBar: AppBar(
        title: const Text('Alero Vault'),
        actions: [
          Presence(
            alignment: Alignment.centerRight,
            child: _unlocked
                ? IconButton(
                    tooltip: tx('Bloquear ahora'),
                    onPressed: _busy ? null : () => setState(_lock),
                    icon: const Icon(FluentIcons.lock_closed_24_regular),
                  )
                : null,
          ),
        ],
      ),
      body: SafeArea(
        child: MotionSwitch(
          axis: Axis.vertical,
          child: KeyedSubtree(
            key: ValueKey(_unlocked),
            child: !_unlocked
                ? _gate(theme)
                : ListView(
                    padding: const EdgeInsets.all(20),
                    children: [
                      Text(
                        'Tus archivos y notas privados',
                        style: theme.textTheme.titleLarge,
                      ),
                      const SizedBox(height: 8),
                      Text(
                        'Solo se ven tras desbloquear, y se vuelven a bloquear al salir de aquí o de Alero. '
                        'Se cifran en este dispositivo y no se sincronizan ni se comparten con el otro. '
                        'Desinstalar Alero o restablecer el sistema puede hacer imposible recuperarlos.',
                        style: theme.textTheme.bodyMedium?.copyWith(
                          color: color.onSurfaceVariant,
                        ),
                      ),
                      const SizedBox(height: 18),
                      Wrap(
                        spacing: 12,
                        runSpacing: 10,
                        children: [
                          FilledButton.icon(
                            onPressed: _busy ? null : () => _note(),
                            icon: const Icon(FluentIcons.note_add_24_regular),
                            label: const Text('Nueva nota'),
                          ),
                          FilledButton.tonalIcon(
                            onPressed: _busy ? null : _importFiles,
                            icon: const Icon(FluentIcons.cloud_add_24_regular),
                            label: const Text('Proteger fotos y archivos'),
                          ),
                        ],
                      ),
                      const SizedBox(height: 12),
                      Presence(
                        child: _error == null
                            ? null
                            : Padding(
                                padding: const EdgeInsets.symmetric(
                                  vertical: 8,
                                ),
                                child: Text(
                                  _error!,
                                  style: TextStyle(color: color.error),
                                ),
                              ),
                      ),
                      Presence(
                        child: (_notice ?? '').isEmpty
                            ? null
                            : Padding(
                                padding: const EdgeInsets.symmetric(
                                  vertical: 8,
                                ),
                                child: Semantics(
                                  liveRegion: true,
                                  child: Text(
                                    _notice!,
                                    style: TextStyle(color: color.error),
                                  ),
                                ),
                              ),
                      ),
                      Presence(
                        child: _loading || _busy
                            ? const LinearProgressIndicator()
                            : null,
                      ),
                      Presence(
                        child: !_loading && _items.isEmpty && _error == null
                            ? const Padding(
                                padding: EdgeInsets.symmetric(vertical: 32),
                                child: Center(
                                  child: Text('Tu bóveda está vacía.'),
                                ),
                              )
                            : null,
                      ),
                      MotionList(
                        children: [
                          for (final entry in _items)
                            Card(
                              key: ValueKey(entry.id),
                              child: QollqePress(
                                onTap: _busy ? null : () => _openEntry(entry),
                                child: ListTile(
                                  leading: _preview(entry) != null
                                      ? ClipRRect(
                                          borderRadius: BorderRadius.circular(
                                            8,
                                          ),
                                          child: Image.memory(
                                            _preview(entry)!,
                                            width: 44,
                                            height: 44,
                                            fit: BoxFit.cover,
                                            cacheWidth: 132,
                                            excludeFromSemantics: true,
                                            errorBuilder: (_, _, _) =>
                                                const Icon(
                                                  FluentIcons.image_24_regular,
                                                ),
                                          ),
                                        )
                                      : Icon(
                                          entry.isNote
                                              ? FluentIcons.note_24_regular
                                              : entry.isVideo
                                              ? FluentIcons.video_24_regular
                                              : entry.isPicture
                                              ? FluentIcons.image_24_regular
                                              : FluentIcons.document_24_regular,
                                        ),
                                  title: Text(
                                    entry.name,
                                    maxLines: 1,
                                    overflow: TextOverflow.ellipsis,
                                  ),
                                  subtitle: Text(
                                    entry.isNote
                                        ? 'Nota cifrada'
                                        : entry.isPicture
                                        ? 'Foto cifrada · toca para verla'
                                        : entry.isVideo
                                        ? 'Vídeo cifrado · toca para verlo'
                                        : 'Archivo cifrado · toca para exportarlo',
                                  ),
                                  trailing: Row(
                                    mainAxisSize: MainAxisSize.min,
                                    children: [
                                      if (!entry.isNote)
                                        IconButton(
                                          tooltip: tx('Exportar'),
                                          icon: const Icon(
                                            FluentIcons.arrow_export_24_regular,
                                          ),
                                          onPressed: _busy
                                              ? null
                                              : () => _export(entry),
                                        ),
                                      IconButton(
                                        tooltip: tx('Eliminar'),
                                        icon: const Icon(
                                          FluentIcons.delete_24_regular,
                                        ),
                                        onPressed: _busy
                                            ? null
                                            : () => _delete(entry),
                                      ),
                                    ],
                                  ),
                                ),
                              ),
                            ),
                        ],
                      ),
                    ],
                  ),
          ),
        ),
      ),
    );
  }
}
