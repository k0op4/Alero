import 'dart:async';
import 'dart:io';
import 'dart:math' as math;
import 'dart:ui' as ui show Image;

import 'package:flutter/material.dart' hide Icon, Text;
import 'package:fluentui_system_icons/fluentui_system_icons.dart';

import '../batch.dart';
import '../haptic.dart';
import '../hub.dart';
import '../native.dart';
import 'expressive.dart' show Spring, motion, showAleroDialog;
import 'qollqe_motion.dart';
import 'theme.dart';
import 'widgets.dart';
import 'icon.dart';
import '../l10n.dart';

/// Before a send: which files are going and to whom, with a thumbnail for pictures. True means send.
Future<bool> showSendPreview(
  BuildContext context,
  List<Picked> files,
  String to,
) async =>
    await showAleroDialog<bool>(
      context: context,
      builder: (c) => AlertDialog(
        title: Text(tr('Enviar a {}', [to])),
        content: SizedBox(
          width: 380,
          child: files.length == 1
              ? _One(files.first)
              : Column(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    for (final f in files.take(4)) _Row(f),
                    if (files.length > 4)
                      Padding(
                        padding: const EdgeInsets.only(top: Gap.s),
                        child: Text(
                          tr('y {} más ({} archivos)', [
                            files.length - 4,
                            files.length,
                          ]),
                          style: Theme.of(c).textTheme.bodySmall,
                        ),
                      ),
                  ],
                ),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(c, false),
            child: const Text('Cancelar'),
          ),
          FilledButton(
            autofocus: true,
            onPressed: () {
              Haptic.commit();
              Navigator.pop(c, true);
            },
            child: const Text('Enviar'),
          ),
        ],
      ),
    ) ??
    false;

/// A picture that fades in once decoded instead of popping.
Widget _fadeIn(BuildContext context, Widget child, int? frame, bool sync) =>
    sync
    ? child
    : AnimatedOpacity(
        opacity: frame == null ? 0 : 1,
        duration: QollqeMotion.micro(context, Fluent.d250),
        curve: Fluent.enter,
        child: child,
      );

String _name(Picked f) =>
    f.name ?? f.path.replaceAll(r'\', '/').split('/').last;

/// Android hands over a descriptor (`fd:N`); /proc reopens the same file without moving its offset.
File _file(Picked f) => File(f.fd != null ? '/proc/self/fd/${f.fd}' : f.path);

String _size(Picked f) {
  try {
    return size(_file(f).lengthSync());
  } catch (_) {
    return '';
  }
}

class _One extends StatelessWidget {
  const _One(this.f);
  final Picked f;

  @override
  Widget build(BuildContext context) {
    final name = _name(f);
    final t = Theme.of(context).textTheme;
    return Column(
      mainAxisSize: MainAxisSize.min,
      children: [
        if (fileKind(name) == FileKind.image)
          ClipRRect(
            borderRadius: BorderRadius.circular(Radii.chip),
            child: Image.file(
              _file(f),
              height: 200,
              fit: BoxFit.contain,
              cacheHeight:
                  400, // decode small: a 50 MP photo must not stall the dialog
              frameBuilder: (c, child, frame, sync) =>
                  _fadeIn(c, child, frame, sync),
              errorBuilder: (_, _, _) => FileTile(name, size: 72),
            ),
          )
        else
          FileTile(name, size: 72),
        const SizedBox(height: Gap.m),
        Text(
          name,
          style: t.titleSmall,
          textAlign: TextAlign.center,
          maxLines: 2,
          overflow: TextOverflow.ellipsis,
        ),
        Text(_size(f), style: t.bodySmall),
      ],
    );
  }
}

class _Row extends StatelessWidget {
  const _Row(this.f);
  final Picked f;

  @override
  Widget build(BuildContext context) {
    final name = _name(f);
    return ListTile(
      contentPadding: EdgeInsets.zero,
      leading: FileTile(name),
      title: Text(name, maxLines: 1, overflow: TextOverflow.ellipsis),
      subtitle: Text(_size(f)),
    );
  }
}

/// Transfers from start to end, in one window: the progress of all the files, then «Finalizado» once every one of
/// them is over, with a preview of the file or, if there are several, the mosaic of all of them. It stays until
/// closed, once for all; «Ocultar» while files are still moving leaves them in Actividad reciente. Batches that start
/// while it is open are added to [batches] and join it.
Future<void> showTransfer(
  BuildContext context,
  Hub hub,
  ValueNotifier<List<Batch>> batches,
) => showAleroDialog<void>(
  context: context,
  builder: (_) => _Transfer(hub, batches),
);

class _Transfer extends StatefulWidget {
  const _Transfer(this.hub, this.batches);
  final Hub hub;
  final ValueNotifier<List<Batch>> batches;

  @override
  State<_Transfer> createState() => _TransferState();
}

class _TransferState extends State<_Transfer> {
  Hub get hub => widget.hub;

  @override
  void initState() {
    super.initState();
    hub.addListener(_check);
    // It can be over before this is on screen.
    WidgetsBinding.instance.addPostFrameCallback((_) => _check());
  }

  /// A send that never started (every file refused): nothing to show.
  void _check() {
    if (!mounted ||
        widget.batches.value.any((b) => !b.closed || b.ended.isNotEmpty)) {
      return;
    }
    hub.removeListener(_check);
    _close();
  }

  void _close() {
    if (!mounted) return;
    // Another dialog may sit on top by now: remove this one, not whatever is current.
    final r = ModalRoute.of(context);
    if (r == null || !r.isActive) return;
    r.isCurrent
        ? Navigator.of(context).pop()
        : Navigator.of(context).removeRoute(r);
  }

  /// A receipt that went well closes by itself: having to press Cerrar every time is a chore.
  Timer? _autoClose;
  static const autoCloseAfter = Duration(seconds: 5);

  @override
  void dispose() {
    _autoClose?.cancel();
    hub.removeListener(_check);
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([hub, widget.batches]),
    builder: (context, _) {
      final b = Batch.joined(widget.batches.value);
      final mine = b.running.toList(), done = b.ended.values.toList();
      final finished = b.closed && done.isNotEmpty;
      final ok = done.where((d) => d.ok).toList();
      final last = ok.lastOrNull;
      // Failures stay on screen so they are read.
      if (finished && b.incoming && ok.length == done.length) {
        _autoClose ??= Timer(autoCloseAfter, _close);
      } else {
        // A batch that joined after the end starts the wait again once it is over.
        _autoClose?.cancel();
        _autoClose = null;
      }
      // The store lists it a moment after the end; until then the buttons wait.
      final h = last == null
          ? null
          : hub.history.where((h) => h.id == last.x.id).firstOrNull;
      final onDisk =
          !isPhone &&
          h != null &&
          h.path.isNotEmpty &&
          File(h.path).existsSync();
      final many = b.total > 1;
      final flight = SendFlight(
        incoming: b.incoming,
        progress: b.progress,
        done: finished,
        ok: ok.isNotEmpty,
      );
      final t = Theme.of(context).textTheme;
      return AlertDialog(
        title: MotionFade(
          start: true,
          child: Text(
            finished && ok.isNotEmpty
                ? (b.incoming
                      ? tr('Recibido de {}', [b.peerName])
                      : tr('Enviado a {}', [b.peerName]))
                : b.incoming
                ? tr('Recibiendo de {}', [b.peerName])
                : many
                ? tr('Enviando {} archivos', [b.total])
                : 'Enviando archivo',
            key: ValueKey('$finished|${b.peerName}|${b.total}'),
          ),
        ),
        content: SizedBox(
          width: 460,
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              flight,
              // The height follows the swap between moving and finished.
              AnimatedSize(
                alignment: Alignment.topCenter,
                duration: QollqeMotion.micro(context, Fluent.d250),
                curve: Fluent.enter,
                child: MotionSwitch(
                  axis: Axis.vertical,
                  child: KeyedSubtree(
                    key: ValueKey(
                      finished
                          ? 'done'
                          : b.files.isEmpty
                          ? 'wait'
                          : 'moving',
                    ),
                    child: Column(
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        if (finished) ...[
                          Semantics(
                            liveRegion: true,
                            child: Text(
                              ok.length == done.length
                                  ? (many
                                        ? tr('{} archivos finalizados', [
                                            ok.length,
                                          ])
                                        : 'Finalizado')
                                  : ok.isEmpty
                                  ? done.last.error
                                  : tr('{} de {} finalizados', [
                                      ok.length,
                                      done.length,
                                    ]),
                              style: t.titleMedium,
                            ),
                          ),
                          if (last != null && !many) ...[
                            const SizedBox(height: Gap.m),
                            _Arrived(
                              last,
                              onDisk ? h.path : null,
                              thumb: hub.thumbs[last.x.id],
                            ),
                          ],
                        ] else if (b.files.isEmpty) ...[
                          const SizedBox(height: Gap.s),
                          const Text('Preparando…'),
                        ] else if (many)
                          // The whole: one file ending must not read as everything ending.
                          BatchRow(b, hub)
                        else
                          for (final x in mine)
                            TransferRow(x, hub, key: ValueKey(x.id)),
                      ],
                    ),
                  ),
                ),
              ),
              // Outside the swap: the same tiles from the first byte to the end.
              if (many && b.files.isNotEmpty) ...[
                const SizedBox(height: Gap.m),
                TransferMosaic(b, hub, finished: finished),
              ],
            ],
          ),
        ),
        actions: [
          if (finished && last != null) ...[
            if (onDisk && !many && Platform.isWindows)
              TextButton(
                onPressed: () => hub.copyFile(h.path),
                child: const Text('Copiar'),
              ),
            if (onDisk)
              TextButton(
                onPressed: () => Native.showInFolder(h.path),
                child: const Text('Ver en carpeta'),
              )
            else if (isPhone && b.incoming)
              TextButton(
                onPressed: hub.openDownloads,
                child: const Text('Ver en Descargas'),
              ),
            if (!many)
              TextButton(
                onPressed: h == null ? null : () => hub.openHistory(h),
                child: const Text('Abrir'),
              ),
          ],
          // One button for all of it.
          FilledButton(
            onPressed: () => Navigator.of(context).pop(),
            child: MotionFade(
              child: Text(
                finished ? 'Cerrar' : 'Ocultar',
                key: ValueKey(finished),
              ),
            ),
          ),
        ],
      );
    },
  );
}

/// Every file of a batch as a tile: a photo shows itself, anything else its type. Each fills from the bottom as its
/// bytes move and gets a tick (or a cross) when it is over. Tiles fly out of the drawing above one after another, and
/// when all of them are done a wave runs through the mosaic. A tap opens a finished file.
class TransferMosaic extends StatelessWidget {
  const TransferMosaic(this.b, this.hub, {super.key, required this.finished});
  final Batch b;
  final Hub hub;
  final bool finished;

  static const _gap = 10.0;

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, box) {
      final files = b.files.values.toList();
      // Few files: bigger tiles, centred. Many: as many columns as fit.
      final fit = math.max(3, (box.maxWidth / 112).floor());
      final cols = math.min(fit, math.max(2, files.length));
      final side = math.min(
        120.0,
        (box.maxWidth - _gap * (cols - 1)) / cols,
      );
      final rows = (files.length / cols).ceil();
      // Two lines of text under each, at the user's text size.
      final tall = side + 8 + MediaQuery.textScalerOf(context).scale(34);
      final width = side * cols + _gap * (cols - 1);
      final room = (MediaQuery.sizeOf(context).height * .42).clamp(150.0, 420.0);
      final row = tall + _gap;
      // More than fit: the next row peeks in, so it reads as something to scroll.
      final max = rows * row - _gap <= room
          ? room
          : ((room / row - .4).floorToDouble().clamp(1, 99) + .4) * row;
      return AnimatedSize(
        duration: motion(context, Spring.spatial.settle),
        curve: Fluent.enter,
        alignment: Alignment.topCenter,
        child: SizedBox(
          width: width,
          height: math.min(max, rows * row - _gap),
          child: GridView.builder(
            // Two dialogs can overlap while one closes: neither may take the primary controller.
            primary: false,
            clipBehavior: rows * row - _gap > max ? Clip.hardEdge : Clip.none,
            padding: EdgeInsets.zero,
            gridDelegate: SliverGridDelegateWithFixedCrossAxisCount(
              crossAxisCount: cols,
              mainAxisSpacing: _gap,
              crossAxisSpacing: _gap,
              mainAxisExtent: tall,
            ),
            itemCount: files.length,
            itemBuilder: (_, i) => _MosaicTile(
              files[i],
              b.ended[files[i].id],
              hub,
              side: side,
              index: i,
              // Where the drawing is, from this tile.
              from: Offset(
                width / 2 - ((i % cols) + .5) * side - (i % cols) * _gap,
                -70 - (i ~/ cols) * (tall + _gap),
              ),
              finished: finished,
              key: ValueKey(files[i].id),
            ),
          ),
        ),
      );
    },
  );
}

class _MosaicTile extends StatefulWidget {
  const _MosaicTile(
    this.x,
    this.end,
    this.hub, {
    super.key,
    required this.side,
    required this.index,
    required this.from,
    required this.finished,
  });
  final Xfer x;
  final Ended? end;
  final Hub hub;
  final double side;
  final int index;
  final Offset from;
  final bool finished;

  @override
  State<_MosaicTile> createState() => _MosaicTileState();
}

class _MosaicTileState extends State<_MosaicTile>
    with TickerProviderStateMixin {
  late final _in = AnimationController(
    vsync: this,
    duration: const Duration(milliseconds: 520),
  );
  late final _hop = AnimationController(
    vsync: this,
    duration: const Duration(milliseconds: 420),
  );
  Timer? _wait, _wave;
  late final bool _still =
      MediaQuery.of(context).disableAnimations ||
      // Scrolled into view later: it is not arriving now.
      widget.index > 15;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_in.value > 0 || _wait != null) return;
    if (_still) {
      _in.value = 1;
      return;
    }
    _wait = Timer(Duration(milliseconds: 45 * (widget.index % 16)), () {
      if (mounted) _in.forward();
    });
  }

  @override
  void didUpdateWidget(_MosaicTile old) {
    super.didUpdateWidget(old);
    if (widget.finished && !old.finished && !_still) {
      _wave = Timer(Duration(milliseconds: 120 + 40 * widget.index), () {
        if (mounted) _hop.forward(from: 0);
      });
    }
  }

  @override
  void dispose() {
    _wait?.cancel();
    _wave?.cancel();
    _in.dispose();
    _hop.dispose();
    super.dispose();
  }

  void _open() {
    final h = widget.hub.history
        .where((h) => h.id == widget.x.id)
        .firstOrNull;
    if (h != null) widget.hub.openHistory(h);
  }

  @override
  Widget build(BuildContext context) {
    final t = Theme.of(context).textTheme;
    final s = Theme.of(context).colorScheme;
    final x = widget.x, end = widget.end, side = widget.side;
    final kind = kindColors(context, fileKind(x.name));
    final thumb = widget.hub.thumbs[x.id];
    final p = end != null
        ? 1.0
        : x.size == 0
        ? 0.0
        : (x.done / x.size).clamp(0.0, 1.0);
    final failed = end != null && !end.ok;
    final name = x.name.split('/').last;
    return AnimatedBuilder(
      animation: Listenable.merge([_in, _hop]),
      builder: (_, child) {
        final v = Curves.easeOutBack.transform(_in.value);
        final fly = 1 - Curves.easeOutCubic.transform(_in.value);
        return Opacity(
          opacity: Curves.easeOut.transform(_in.value),
          child: Transform.translate(
            offset:
                widget.from * fly +
                Offset(0, -9 * math.sin(_hop.value * math.pi)),
            child: Transform.scale(scale: .35 + .65 * v, child: child),
          ),
        );
      },
      child: Semantics(
        button: end?.ok == true,
        label: failed
            ? '$name: ${end.error}'
            : end != null
            ? tr('{}: listo', [name])
            : '$name: ${(p * 100).round()} %',
        excludeSemantics: true,
        child: Tooltip(
          message: failed ? '$name\n${end.error}' : name,
          child: QollqePress(
            radius: 16,
            onTap: end?.ok == true ? _open : null,
            child: Column(
              children: [
                SizedBox.square(
                  dimension: side,
                  child: ClipRRect(
                    borderRadius: BorderRadius.circular(16),
                    child: Stack(
                      fit: StackFit.expand,
                      children: [
                        MotionFade(
                          layoutBuilder: (current, previous) => Stack(
                            fit: StackFit.expand,
                            children: [...previous, ?current],
                          ),
                          child: thumb != null
                              ? RawImage(
                                  key: const ValueKey('photo'),
                                  image: thumb,
                                  fit: BoxFit.cover,
                                )
                              : ColoredBox(
                                  key: const ValueKey('type'),
                                  color: kind.bg,
                                  child: Center(
                                    child: Icon(
                                      fileIcon(x.name),
                                      size: side * .4,
                                      color: kind.fg,
                                    ),
                                  ),
                                ),
                        ),
                        // What is still to come is in the dark; it shrinks upwards as the file fills in.
                        TweenAnimationBuilder<double>(
                          tween: Tween(end: 1 - p),
                          duration: motion(
                            context,
                            const Duration(milliseconds: 450),
                          ),
                          curve: Curves.easeOutCubic,
                          builder: (_, d, _) => Align(
                            alignment: Alignment.topCenter,
                            heightFactor: 1,
                            child: FractionallySizedBox(
                              heightFactor: d,
                              widthFactor: 1,
                              child: ColoredBox(
                                color: Colors.black.withValues(alpha: .62),
                              ),
                            ),
                          ),
                        ),
                        Center(
                          child: AnimatedOpacity(
                            opacity: end == null ? 1 : 0,
                            duration: QollqeMotion.micro(context, Fluent.d167),
                            child: Text(
                              '${(p * 100).round()} %',
                              style: t.labelLarge?.copyWith(
                                color: Colors.white,
                                fontFeatures: tabular,
                                shadows: const [
                                  Shadow(blurRadius: 6, color: Colors.black87),
                                ],
                              ),
                            ),
                          ),
                        ),
                        if (failed)
                          ColoredBox(color: s.error.withValues(alpha: .35)),
                        Positioned(
                          right: 6,
                          bottom: 6,
                          child: AnimatedScale(
                            scale: end == null ? 0 : 1,
                            duration: motion(
                              context,
                              const Duration(milliseconds: 380),
                            ),
                            curve: Curves.easeOutBack,
                            child: DecoratedBox(
                              decoration: BoxDecoration(
                                color: failed ? s.error : s.primary,
                                shape: BoxShape.circle,
                              ),
                              child: Padding(
                                padding: const EdgeInsets.all(4),
                                child: Icon(
                                  failed
                                      ? FluentIcons.dismiss_24_regular
                                      : FluentIcons.checkmark_24_regular,
                                  size: 14,
                                  color: failed ? s.onError : s.onPrimary,
                                ),
                              ),
                            ),
                          ),
                        ),
                      ],
                    ),
                  ),
                ),
                const SizedBox(height: 4),
                Text(
                  name,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  textAlign: TextAlign.center,
                  style: t.labelSmall,
                ),
                Text(
                  size(x.size),
                  maxLines: 1,
                  style: t.labelSmall?.copyWith(
                    color: context.pal.muted,
                    fontSize: 10,
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

/// The file that just arrived or left: its picture when it is one, its type's tile otherwise.
class _Arrived extends StatelessWidget {
  const _Arrived(this.d, this.path, {this.thumb});
  final Ended d;

  /// Where it is on this computer; null on the phone or when it is gone.
  final String? path;

  /// A received picture, decoded small in the background ([Hub.thumbs]); null until it is ready.
  final ui.Image? thumb;

  @override
  Widget build(BuildContext context) {
    final t = Theme.of(context).textTheme;
    final name = d.x.name;
    final tile = FileTile(name, size: 72);
    final picture = fileKind(name) == FileKind.image;
    // A received picture keeps its room from the start and fades in when decoded: the dialog never jumps.
    // On a phone a received file lands as its type's tile; the picture is one tap away (Abrir).
    final phone = Platform.isAndroid && d.x.incoming;
    final Widget? image = phone
        ? null
        : picture && d.x.incoming
        ? SizedBox(
            height: arrivedHeight,
            width: double.infinity,
            child: AnimatedSwitcher(
              duration: QollqeMotion.micro(context, Fluent.d250),
              // Until then (or if it cannot be read) its type's tile, in the same room.
              child: thumb == null
                  ? Center(key: const ValueKey(0), child: tile)
                  : RawImage(
                      key: const ValueKey(1),
                      image: thumb,
                      fit: BoxFit.contain,
                    ),
            ),
          )
        : picture && path != null
        ? Image.file(
            File(path!),
            height: arrivedHeight,
            fit: BoxFit.contain,
            cacheHeight: 400,
            frameBuilder: (c, child, frame, sync) =>
                _fadeIn(c, child, frame, sync),
            errorBuilder: (_, _, _) => tile,
          )
        : null;
    return Column(
      mainAxisSize: MainAxisSize.min,
      children: [
        if (image != null)
          ClipRRect(
            borderRadius: BorderRadius.circular(Radii.chip),
            child: image,
          )
        else if (phone)
          _Landed(tile)
        else
          tile,
        const SizedBox(height: Gap.s),
        Text(
          name,
          style: t.titleSmall,
          textAlign: TextAlign.center,
          maxLines: 2,
          overflow: TextOverflow.ellipsis,
        ),
        Text(size(d.x.size), style: t.bodySmall),
      ],
    );
  }
}

/// A received file's tile drops in with a spring and a tick pops on its corner.
class _Landed extends StatelessWidget {
  const _Landed(this.tile);
  final Widget tile;

  @override
  Widget build(BuildContext context) {
    final s = Theme.of(context).colorScheme;
    return TweenAnimationBuilder<double>(
      tween: Tween(begin: 0, end: 1),
      duration: motion(context, const Duration(milliseconds: 520)),
      builder: (_, t, _) {
        final drop = Curves.easeOutBack.transform(Interval(0, .7).transform(t));
        final tick = Curves.easeOutBack.transform(Interval(.45, 1).transform(t));
        return SizedBox(
          width: 84,
          height: 84,
          child: Stack(
            alignment: Alignment.center,
            children: [
              Transform.translate(
                offset: Offset(0, 14 * (1 - drop)),
                child: Opacity(
                  opacity: Interval(0, .35).transform(t),
                  child: Transform.scale(scale: .7 + .3 * drop, child: tile),
                ),
              ),
              Positioned(
                right: 0,
                bottom: 0,
                child: Transform.scale(
                  scale: tick,
                  child: Container(
                    width: 26,
                    height: 26,
                    decoration: BoxDecoration(
                      color: s.primary,
                      shape: BoxShape.circle,
                      border: Border.all(color: s.surfaceContainerHigh, width: 2.5),
                    ),
                    child: Icon(FluentIcons.checkmark_24_regular, size: 15, fill: 1, color: s.onPrimary),
                  ),
                ),
              ),
            ],
          ),
        );
      },
    );
  }
}

/// The send, drawn as Alero Island draws it: the device that receives (the phone, or the computer) fills like
/// a glass as the bytes arrive, its surface rippling; on arrival a tick (or a cross) pops on the full screen.
/// Before the first byte an arrow bobs on the empty screen. Still (no ripple, bob or hop) when the system asks
/// for reduced motion. The island's card (daemon/src/island/airdrop.rs) is the same drawing: keep them in step.
class SendFlight extends StatefulWidget {
  const SendFlight({
    super.key,
    required this.progress,
    required this.done,
    this.incoming = false,
    this.ok = true,
  });

  /// The files come to this device (it is the one drawn); otherwise the other device is.
  final bool incoming;

  /// With [done]: it arrived (a tick) or it did not (a cross).
  final bool ok;

  /// 0..1 of everything being sent.
  final double progress;
  final bool done;

  @override
  State<SendFlight> createState() => _SendFlightState();
}

class _SendFlightState extends State<SendFlight> with TickerProviderStateMixin {
  late final _wave = AnimationController(
    vsync: this,
    duration: const Duration(milliseconds: 1400),
  );
  late final _pop = AnimationController(
    vsync: this,
    duration: const Duration(milliseconds: 520),
  );

  bool get _still => MediaQuery.of(context).disableAnimations;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _sync();
  }

  @override
  void didUpdateWidget(SendFlight old) {
    super.didUpdateWidget(old);
    _sync();
  }

  void _sync() {
    if (widget.done) {
      _wave.stop();
      if (_still) {
        _pop.value = 1;
      } else if (_pop.value == 0 && !_pop.isAnimating) {
        _pop.forward();
      }
      return;
    }
    _pop.value = 0;
    if (_still) {
      _wave.stop();
    } else if (!_wave.isAnimating) {
      _wave.repeat();
    }
  }

  @override
  void dispose() {
    _wave.dispose();
    _pop.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final s = Theme.of(context).colorScheme;
    // Sending from the computer or receiving on the phone: the phone fills; otherwise the computer does.
    final phone = widget.incoming == isPhone;
    return Semantics(
      label: widget.done
          ? 'Transferencia terminada'
          : widget.incoming
          ? 'Recibiendo'
          : 'Enviando',
      child: SizedBox(
        height: 112,
        width: double.infinity,
        child: TweenAnimationBuilder<double>(
          tween: Tween(end: widget.progress.clamp(0, 1).toDouble()),
          duration: motion(context, const Duration(milliseconds: 450)),
          curve: Curves.easeOutCubic,
          builder: (_, v, _) => RepaintBoundary(
            child: CustomPaint(
              painter: _Glass(
                _wave,
                _pop,
                v,
                phone: phone,
                done: widget.done,
                ok: widget.ok,
                still: _still,
                ink: s.onSurface,
                accent: widget.ok ? s.primary : s.error,
                on: widget.ok ? s.onPrimary : s.onError,
              ),
            ),
          ),
        ),
      ),
    );
  }
}

class _Glass extends CustomPainter {
  _Glass(
    this.wave,
    this.pop,
    this.progress, {
    required this.phone,
    required this.done,
    required this.ok,
    required this.still,
    required this.ink,
    required this.accent,
    required this.on,
  }) : super(repaint: Listenable.merge([wave, pop]));
  final Animation<double> wave, pop;
  final double progress;
  final bool phone, done, ok, still;
  final Color ink, accent, on;

  @override
  void paint(Canvas canvas, Size size) {
    canvas.translate(size.width / 2, size.height / 2);
    final p = pop.value;
    // The arrival makes it hop once.
    if (done && !still) canvas.scale(1 + .08 * math.sin(p * math.pi));
    final (body, screen) = phone
        ? (
            RRect.fromLTRBR(-24, -42, 24, 42, const Radius.circular(11)),
            RRect.fromLTRBR(-20, -38, 20, 38, const Radius.circular(8)),
          )
        : (
            RRect.fromLTRBR(-46, -38, 46, 22, const Radius.circular(8)),
            RRect.fromLTRBR(-42, -34, 42, 18, const Radius.circular(5)),
          );
    canvas.drawRRect(screen, Paint()..color = accent.withValues(alpha: .12));
    final level = done ? 1.0 : progress;
    if (level > 0) {
      final r = screen.outerRect;
      final y = r.bottom - r.height * level;
      final amp = done || still ? 0.0 : 2.4;
      final t = wave.value * 2 * math.pi;
      final glass = Path()..moveTo(r.left - 2, r.bottom + 2);
      for (var x = r.left - 2; x <= r.right + 2; x += 2) {
        glass.lineTo(x, y + math.sin(x / 5 + t) * amp);
      }
      glass
        ..lineTo(r.right + 2, r.bottom + 2)
        ..close();
      canvas
        ..save()
        ..clipRRect(screen)
        ..drawPath(glass, Paint()..color = accent)
        ..restore();
    }
    final pen = Paint()
      ..color = ink
      ..style = PaintingStyle.stroke
      ..strokeWidth = 2.4
      ..strokeCap = StrokeCap.round
      ..strokeJoin = StrokeJoin.round;
    canvas.drawRRect(body, pen);
    if (phone) {
      canvas.drawRRect(
        RRect.fromLTRBR(-6, -38, 6, -34.6, const Radius.circular(1.7)),
        Paint()..color = ink,
      );
    } else {
      canvas
        ..drawLine(const Offset(0, 22), const Offset(0, 34), pen)
        ..drawLine(const Offset(-16, 34), const Offset(16, 34), pen);
    }
    final c = screen.center;
    // Before the first byte: "it goes in here".
    if (!done && progress <= 0) {
      final b = still ? 0.0 : math.sin(wave.value * 2 * math.pi * 1.1) * 3;
      final arrow = Path()
        ..moveTo(c.dx, c.dy - 12 + b)
        ..lineTo(c.dx, c.dy + 10 + b)
        ..moveTo(c.dx - 8, c.dy + 3 + b)
        ..lineTo(c.dx, c.dy + 11 + b)
        ..lineTo(c.dx + 8, c.dy + 3 + b);
      canvas.drawPath(
        arrow,
        Paint.from(pen)
          ..color = accent
          ..strokeWidth = 2.6,
      );
    }
    if (done && p > 0) {
      final k = 30 * Curves.easeOutBack.transform(p);
      final mark = ok
          ? (Path()
              ..moveTo(c.dx - .32 * k, c.dy + .02 * k)
              ..lineTo(c.dx - .08 * k, c.dy + .26 * k)
              ..lineTo(c.dx + .34 * k, c.dy - .24 * k))
          : (Path()
              ..moveTo(c.dx - .24 * k, c.dy - .24 * k)
              ..lineTo(c.dx + .24 * k, c.dy + .24 * k)
              ..moveTo(c.dx + .24 * k, c.dy - .24 * k)
              ..lineTo(c.dx - .24 * k, c.dy + .24 * k));
      canvas.drawPath(
        mark,
        Paint.from(pen)
          ..color = on.withValues(alpha: p.clamp(0, 1).toDouble())
          ..strokeWidth = .14 * k,
      );
    }
  }

  @override
  bool shouldRepaint(_Glass old) =>
      old.progress != progress ||
      old.done != done ||
      old.ok != ok ||
      old.phone != phone ||
      old.still != still ||
      old.ink != ink ||
      old.accent != accent ||
      old.on != on;
}
