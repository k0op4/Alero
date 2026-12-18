import 'dart:async';
import 'dart:math' as math;
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/material.dart' hide Icon, Text;
import 'package:fluentui_system_icons/fluentui_system_icons.dart';

import '../hub.dart';
import '../remote.dart';
import '../src/rust/api/engine.dart' as pb;
import 'expressive.dart';
import 'qollqe_motion.dart';
import 'theme.dart';
import 'widgets.dart';
import 'icon.dart';
import '../l10n.dart';

/// Read the cover dimensions without decoding another full bitmap just for its aspect ratio.
Future<double> mediaAspectRatio(Uint8List bytes) async {
  final buffer = await ui.ImmutableBuffer.fromUint8List(bytes);
  try {
    final descriptor = await ui.ImageDescriptor.encoded(buffer);
    try {
      return descriptor.width / descriptor.height.clamp(1, 1 << 20);
    } finally {
      descriptor.dispose();
    }
  } finally {
    buffer.dispose();
  }
}

String _clock(int ms) {
  final s = ms ~/ 1000;
  final h = s ~/ 3600,
      m = (s % 3600) ~/ 60,
      ss = (s % 60).toString().padLeft(2, '0');
  return h > 0 ? '$h:${m.toString().padLeft(2, '0')}:$ss' : '$m:$ss';
}

/// "Reproduciendo": what the phone is playing, with transport controls. A panel on Home, not a destination.
class MediaPanel extends StatefulWidget {
  const MediaPanel(
    this.hub,
    this.peerId, {
    super.key,
    this.computer = false,
    this.hideInactive = true,
    this.compact = false,
  });
  final bool computer, hideInactive, compact;
  final Hub hub;
  final String peerId;

  @override
  State<MediaPanel> createState() => _MediaPanelState();
}

class _MediaPanelState extends State<MediaPanel> with WidgetsBindingObserver {
  bool _foreground = true;
  Timer? _tick;
  double? _seek, _vol;
  // The computer's volume bar: it follows the finger live, and keeps the chosen value until the next state.
  Timer? _volHold;
  bool? _mutedTap;
  final _volSent = Stopwatch();

  // What the cover is: its width/height (a video thumbnail is wide) and, in the Expressive color style, a
  // palette taken from it. Worked out once per cover, off the build.
  Uint8List? _artOf, _schemeOf;
  double? _ratio;
  ColorScheme? _artScheme;
  Brightness? _schemeFor;

  void _inspect(Uint8List? art, Brightness b, bool expressive) {
    if (art == null) {
      _artOf = _schemeOf = null;
      _ratio = null;
      _artScheme = null;
      return;
    }
    if (!identical(art, _artOf)) {
      _artOf = art;
      _ratio = null;
      mediaAspectRatio(art).then((ratio) {
        if (!mounted || !identical(art, _artOf)) return;
        setState(() => _ratio = ratio);
      }, onError: (_) {});
    }
    if (expressive && (!identical(art, _schemeOf) || b != _schemeFor)) {
      _schemeOf = art;
      _schemeFor = b;
      ColorScheme.fromImageProvider(
        provider: MemoryImage(art),
        brightness: b,
      ).then((cs) {
        if (mounted && identical(art, _schemeOf) && b == _schemeFor) {
          setState(() => _artScheme = cs);
        }
      }, onError: (_) {});
    }
  }

  /// Only the phone's Expressive style takes the cover's colors; the computer keeps the app's neutral card.
  bool get _coverColors =>
      isPhone && widget.hub.colorStyle.value == 'expressive';

  /// Expressive style: the player's card and buttons take the cover's colors (a tint over the card, the
  /// cover's primary on the play button). The Alero style keeps the app's own colors.
  Widget _tinted(BuildContext context, Widget child) {
    final cs = _artScheme;
    if (!_coverColors || cs == null) return child;
    final th = Theme.of(context);
    final scheme = th.brightness == Brightness.dark
        ? cs.copyWith(surface: th.colorScheme.surface)
        : cs;
    final card = Color.alphaBlend(
      scheme.primaryContainer.withValues(alpha: .55),
      th.colorScheme.surfaceContainerLow,
    );
    return AnimatedTheme(
      duration: motion(context, const Duration(milliseconds: 400)),
      data: th.copyWith(
        colorScheme: scheme,
        cardTheme: th.cardTheme.copyWith(color: card),
        extensions: [Palette.of(scheme)],
      ),
      child: child,
    );
  }

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    _watch();
  }

  void _watchRefresh() {
    if (widget.computer) {
      widget.hub.sendMessage(widget.peerId, 'pb.x.pcmedia.watch', {});
    } else {
      widget.hub.sendMessage(widget.peerId, 'pb.x.media.request', {});
    }
  }

  void _watch() {
    if (widget.computer) {
      widget.hub.remote.watchMedia(widget.peerId);
    } else {
      widget.hub.sendMessage(widget.peerId, 'pb.x.media.request', {});
    }
  }

  @override
  void didUpdateWidget(MediaPanel old) {
    super.didUpdateWidget(old);
    if (old.peerId != widget.peerId ||
        old.hub != widget.hub ||
        old.computer != widget.computer) {
      if (old.computer) old.hub.remote.unwatchMedia(old.peerId);
      _watch();
    }
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _tick?.cancel();
    _volHold?.cancel();
    if (widget.computer) widget.hub.remote.unwatchMedia(widget.peerId);
    super.dispose();
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    setState(() => _foreground = state == AppLifecycleState.resumed);
  }

  void _command(String action, {int? position, int? value}) {
    if (widget.computer) {
      widget.hub.remote.media(widget.peerId, action, value: value);
    } else {
      widget.hub.mediaCmd(
        widget.peerId,
        action,
        position: position,
        value: value,
      );
    }
  }

  void _dragVolume(double v) {
    _volHold?.cancel();
    setState(() {
      _vol = v;
      _mutedTap = null;
    });
    if (widget.computer &&
        (!_volSent.isRunning || _volSent.elapsedMilliseconds >= 100)) {
      _volSent
        ..reset()
        ..start();
      _command('volume', value: v.round());
    }
  }

  void _dropVolume(double v) {
    _command('volume', value: v.round());
    if (!widget.computer) {
      setState(() => _vol = null);
      return;
    }
    _holdVolume();
  }

  /// What the finger chose stays on screen until the computer's next state says it.
  void _holdVolume() {
    _volHold?.cancel();
    _volHold = Timer(const Duration(seconds: 2), () {
      if (mounted) {
        setState(() {
          _vol = null;
          _mutedTap = null;
        });
      }
    });
  }

  /// The computer's volume: a bar next to mute, whose icon says what is heard now. Older computers do not say
  /// their level: buttons then.
  Widget _pcVolume(MediaState? m) {
    if (m == null || m.volumeMax <= 0) return _pcVolumeButtons();
    final level = _vol ?? m.volume.toDouble();
    final muted = _mutedTap ?? (_vol == null && m.muted);
    return Row(
      children: [
        IconButton(
          tooltip: tx(muted ? 'Quitar silencio' : 'Silenciar'),
          onPressed: () {
            _command('mute');
            setState(() => _mutedTap = !muted);
            _holdVolume();
          },
          icon: Icon(
            muted || level <= 0
                ? FluentIcons.speaker_mute_24_regular
                : level < m.volumeMax / 2
                ? FluentIcons.speaker_1_24_regular
                : FluentIcons.speaker_2_24_regular,
          ),
        ),
        Expanded(
          child: Slider(
            value: level.clamp(0, m.volumeMax.toDouble()),
            max: m.volumeMax.toDouble(),
            semanticFormatterCallback: (v) =>
                tr('Volumen {} de {}', [v.round(), m.volumeMax]),
            onChanged: _dragVolume,
            onChangeEnd: _dropVolume,
          ),
        ),
        Text(
          '${level.round()}%',
          style: Theme.of(context).textTheme.labelSmall?.copyWith(
            color: Theme.of(context).colorScheme.onSurfaceVariant,
          ),
        ),
      ],
    );
  }

  Widget _pcVolumeButtons() => Row(
    mainAxisAlignment: MainAxisAlignment.center,
    children: [
      IconButton(
        tooltip: tx('Bajar volumen'),
        onPressed: () => _command('volume_down'),
        icon: const Icon(FluentIcons.speaker_1_24_regular),
      ),
      IconButton(
        tooltip: tx('Silenciar'),
        onPressed: () => _command('mute'),
        icon: const Icon(FluentIcons.speaker_mute_24_regular),
      ),
      IconButton(
        tooltip: tx('Subir volumen'),
        onPressed: () => _command('volume_up'),
        icon: const Icon(FluentIcons.speaker_2_24_regular),
      ),
    ],
  );

  /// A slider value that glides to its new one, but only when it jumps by more than [jump] (a normal one-second
  /// playback tick, or a drag, goes straight through). Always the same widgets, so a drag never remounts the slider.
  Widget _glide(
    double value,
    bool dragging,
    Duration over,
    double max,
    Widget Function(double) build, {
    double jump = 1.5,
  }) => _Glide(
    value: value,
    dragging: dragging,
    over: QollqeMotion.micro(context, over),
    jump: jump,
    builder: (v) => build(v.clamp(0, max)),
  );

  /// Rebuild once a second while playing, so the extrapolated position moves.
  void _ticking(bool playing) {
    if (playing && _tick == null) {
      _tick = Timer.periodic(
        const Duration(seconds: 1),
        (_) => mounted ? setState(() {}) : null,
      );
    } else if (!playing) {
      _tick?.cancel();
      _tick = null;
    }
  }

  @override
  Widget build(BuildContext context) {
    final hub = widget.hub, id = widget.peerId;
    final m = hub.media[id];
    final access = widget.computer || (hub.info[id]?.notifAccess ?? false);
    final online = hub.peers.any(
      (p) => p.id == id && p.state == pb.PeerState.connected,
    );
    _ticking(
      _foreground && (m?.playing ?? false) && (!widget.computer || online),
    );
    if (widget.computer &&
        (!online ||
            hub.info[id]?.remoteAllowed != true ||
            (widget.hideInactive && m?.active != true))) {
      return const SizedBox.shrink();
    }
    final t = Theme.of(context).textTheme;
    final s = Theme.of(context).colorScheme;

    // Dashboard reference: an intentionally compact horizontal media card.
    // Uses the same real media state/commands as the expanded player.
    if (widget.compact) {
      final cm = m ?? MediaState(const {});
      final active = access && cm.active;
      // Nothing playing: one quiet line, not a player with dead buttons.
      if (!active) {
        return Panel(
          title: 'Reproductor',
          icon: FluentIcons.music_note_2_24_regular,
          child: MotionFade(
            child: Text(
              'No se está reproduciendo música.',
              key: const ValueKey('idle'),
              style: t.bodyMedium?.copyWith(color: s.onSurfaceVariant),
            ),
          ),
        );
      }
      _inspect(cm.art, Theme.of(context).brightness, _coverColors);
      return _tinted(context, Panel(
        title: 'Reproductor',
        icon: FluentIcons.music_note_2_24_regular,
        child: MotionFade(
          child: Column(
            key: const ValueKey('playing'),
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              if (active)
                Row(
                  children: [
                    _Art(
                      cm,
                      size: 64,
                      appIcon: cm.icon ?? hub.appIcons[cm.pkg],
                      computer: widget.computer,
                    ),
                    const SizedBox(width: 12),
                    Expanded(
                      child: Align(
                        alignment: Alignment.centerLeft,
                        child: MotionFade(
                          start: true,
                          child: Column(
                            key: ValueKey('${cm.title}|${cm.artist}'),
                            crossAxisAlignment: CrossAxisAlignment.start,
                            children: [
                              Text(
                                cm.title.isEmpty ? 'Sin título' : cm.title,
                                maxLines: 2,
                                overflow: TextOverflow.ellipsis,
                                style: t.titleSmall,
                              ),
                              const SizedBox(height: 4),
                              Text(
                                [
                                  cm.artist,
                                  cm.app,
                                ].where((x) => x.isNotEmpty).join(' · '),
                                maxLines: 1,
                                overflow: TextOverflow.ellipsis,
                                style: t.bodySmall?.copyWith(
                                  color: s.onSurfaceVariant,
                                ),
                              ),
                            ],
                          ),
                        ),
                      ),
                    ),
                  ],
                )
              else
                const Padding(
                  padding: EdgeInsets.symmetric(vertical: 20),
                  child: Text('No se está reproduciendo música.'),
                ),
              const SizedBox(height: 12),
              if (active) ...[
                _glide(
                  _seek ?? cm.positionNow.toDouble(),
                  _seek != null,
                  Fluent.d250,
                  cm.duration > 0 ? cm.duration.toDouble() : 1.0,
                  (v) => Slider(
                    padding: EdgeInsets.zero,
                    value: v,
                    max: cm.duration > 0 ? cm.duration.toDouble() : 1.0,
                    onChanged: cm.duration > 0 && cm.supports(256)
                        ? (value) => setState(() => _seek = value)
                        : null,
                    onChangeEnd: (value) {
                      _command('seek', position: value.toInt());
                      setState(() => _seek = null);
                    },
                  ),
                ),
                Row(
                  children: [
                    QollqeMotion.number(_clock(cm.positionNow), t.labelSmall),
                    const Spacer(),
                    Text(_clock(cm.duration), style: t.labelSmall),
                  ],
                ),
              ],
              const SizedBox(height: 8),
              Row(
                mainAxisAlignment: MainAxisAlignment.center,
                children: [
                  IconButton(
                    tooltip: tx('Anterior'),
                    onPressed: active && cm.supports(16)
                        ? () => _command('prev')
                        : null,
                    icon: const Icon(FluentIcons.previous_24_filled),
                  ),
                  const SizedBox(width: 8),
                  IconButton.filled(
                    style: IconButton.styleFrom(
                      foregroundColor: Theme.of(context).colorScheme.onPrimary,
                    ),
                    iconSize: 27,
                    tooltip: tx(active && cm.playing ? 'Pausar' : 'Reproducir'),
                    onPressed: active ? () => _command('toggle') : null,
                    icon: Icon(
                      active && cm.playing
                          ? FluentIcons.pause_24_filled
                          : FluentIcons.play_24_filled,
                    ),
                  ),
                  const SizedBox(width: 8),
                  IconButton(
                    tooltip: tx('Siguiente'),
                    onPressed: active && cm.supports(32)
                        ? () => _command('next')
                        : null,
                    icon: const Icon(FluentIcons.next_24_filled),
                  ),
                  // One volume button that stretches into a slider (like Alero Island's), instead of two.
                  if (cm.volumeMax > 0) ...[
                    const SizedBox(width: 8),
                    VolumePill(
                      value: _vol ?? cm.volume.toDouble(),
                      max: cm.volumeMax.toDouble(),
                      onChanged: _dragVolume,
                      onChangeEnd: _dropVolume,
                    ),
                  ],
                ],
              ),
            ],
          ),
        ),
      ));
    }

    Widget body;
    if (!access) {
      body = const EmptyState(
        key: ValueKey('no-access'),
        card: false,
        icon: FluentIcons.music_note_off_2_24_regular,
        title: 'Falta un permiso en el teléfono',
        body: 'Abre la app en el teléfono y pulsa «Activar» en el aviso de acceso a notificaciones.',
      );
    } else if (m == null || !m.active) {
      body = Column(
        key: const ValueKey('idle'),
        children: [
          EmptyState(
            card: false,
            icon: FluentIcons.music_note_2_24_regular,
            title: 'No suena nada',
            body: widget.computer
                ? 'Reproduce música o un vídeo en el ordenador.'
                : 'Reproduce música o un vídeo en el teléfono y aparecerá aquí.',
          ),
          if (widget.computer) _pcVolume(m),
        ],
      );
    } else {
      _inspect(m.art, Theme.of(context).brightness, _coverColors);
      final pos = _seek?.round() ?? m.positionNow;
      final name = hub.peers.where((p) => p.id == id).firstOrNull?.name ?? '';
      final where = widget.computer
          ? tr('En {}', [name])
          : m.cast
          ? tr('Transmitiendo desde {}', [name])
          : tr('En {}', [name]);
      final swap = motion(context, const Duration(milliseconds: 350));
      final thin = SliderTheme.of(context).copyWith(
        trackHeight: 6,
        thumbShape: const RoundSliderThumbShape(enabledThumbRadius: 7),
        overlayShape: const RoundSliderOverlayShape(overlayRadius: 16),
        inactiveTrackColor: s.onSurface.withValues(alpha: 0.12),
        thumbColor: s.primary,
      );
      Widget info({required bool center}) => Column(
        crossAxisAlignment: center
            ? CrossAxisAlignment.center
            : CrossAxisAlignment.start,
        children: [
          Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              _Bars(playing: m.playing, color: s.primary),
              const SizedBox(width: Gap.s),
              Icon(
                widget.computer
                    ? FluentIcons.desktop_24_regular
                    : m.cast
                    ? FluentIcons.cast_24_regular
                    : FluentIcons.phone_24_regular,
                size: 16,
                color: s.primary,
              ),
              const SizedBox(width: Gap.xs),
              Flexible(
                child: Text(
                  where,
                  style: t.labelMedium?.copyWith(color: s.primary),
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                ),
              ),
            ],
          ),
          const SizedBox(height: Gap.xs),
          // A new song slides in; the same song only updates in place.
          AnimatedSwitcher(
            duration: swap,
            transitionBuilder: (c, a) => FadeTransition(
              opacity: a,
              child: SlideTransition(
                position: Tween(
                  begin: const Offset(0, 0.3),
                  end: Offset.zero,
                ).animate(a),
                child: c,
              ),
            ),
            layoutBuilder: (cur, prev) => Stack(
              alignment: center ? Alignment.center : Alignment.centerLeft,
              children: [...prev, ?cur],
            ),
            child: Column(
              key: ValueKey('${m.title}|${m.artist}'),
              crossAxisAlignment: center
                  ? CrossAxisAlignment.center
                  : CrossAxisAlignment.start,
              children: [
                Text(
                  m.title.isEmpty ? 'Sin título' : m.title,
                  style: weight(t.titleLarge, 600),
                  textAlign: center ? TextAlign.center : TextAlign.start,
                  maxLines: 2,
                  overflow: TextOverflow.ellipsis,
                ),
                Text(
                  [m.artist, m.app].where((x) => x.isNotEmpty).join(' · '),
                  style: t.bodyMedium?.copyWith(color: s.onSurfaceVariant),
                  textAlign: center ? TextAlign.center : TextAlign.start,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                ),
              ],
            ),
          ),
        ],
      );
      final transport = Row(
        mainAxisAlignment: MainAxisAlignment.center,
        children: [
          IconButton.filledTonal(
            tooltip: tx('Anterior'),
            iconSize: 28,
            style: IconButton.styleFrom(minimumSize: const Size(52, 52)),
            onPressed: m.supports(16) ? () => _command('prev') : null,
            icon: const Icon(FluentIcons.previous_24_filled),
          ),
          const SizedBox(width: Gap.m),
          MorphButton(
            icon: m.playing
                ? FluentIcons.pause_24_filled
                : FluentIcons.play_24_filled,
            label: tx(m.playing ? 'Pausar' : 'Reproducir'),
            on: m.playing,
            size: 64,
            onPressed: m.supports(512 | (m.playing ? 2 : 4))
                ? () => _command('toggle')
                : null,
          ),
          const SizedBox(width: Gap.m),
          IconButton.filledTonal(
            tooltip: tx('Siguiente'),
            iconSize: 28,
            style: IconButton.styleFrom(minimumSize: const Size(52, 52)),
            onPressed: m.supports(32) ? () => _command('next') : null,
            icon: const Icon(FluentIcons.next_24_filled),
          ),
        ],
      );
      final progress = m.duration <= 0
          ? null
          : Column(
              children: [
                // M3 Expressive: the played part waves while it plays and lies flat when paused.
                WavePhase(
                  active: m.playing,
                  builder: (context, phase, amount) => SliderTheme(
                  data: thin.copyWith(
                    trackShape: WavyTrackShape(phase: phase, amplitude: 3 * amount),
                  ),
                  child: _glide(
                    pos.clamp(0, m.duration).toDouble(),
                    _seek != null,
                    Fluent.d250,
                    m.duration.toDouble(),
                    (v) => Slider(
                      padding: EdgeInsets.zero,
                      value: v,
                      max: m.duration.toDouble(),
                      semanticFormatterCallback: (v) => _clock(v.round()),
                      onChanged: !widget.computer && m.supports(256)
                          ? (v) => setState(() => _seek = v)
                          : null,
                      onChangeEnd: (v) {
                        _command('seek', position: v.round());
                        setState(() => _seek = null);
                      },
                    ),
                  ),
                ),
                ),
                const SizedBox(height: Gap.xs),
                Row(
                  children: [
                    QollqeMotion.number(
                      _clock(pos),
                      t.labelSmall?.copyWith(fontFeatures: tabular),
                    ),
                    const Spacer(),
                    Text(
                      _clock(m.duration),
                      style: t.labelSmall?.copyWith(fontFeatures: tabular),
                    ),
                  ],
                ),
              ],
            );
      final volume = widget.computer
          ? _pcVolume(m)
          : m.volumeMax <= 0
          ? null
          : Row(
              children: [
                Icon(
                  FluentIcons.speaker_1_24_regular,
                  size: 18,
                  color: s.onSurfaceVariant,
                ),
                Expanded(
                  // The volume is a bar like every other one; only the song's progress keeps the thin wave.
                  child: SliderTheme(
                    data: SliderTheme.of(context),
                    child: _glide(
                      _vol ?? m.volume.toDouble(),
                      _vol != null,
                      Fluent.d167,
                      m.volumeMax.toDouble(),
                      (v) => Slider(
                        value: v,
                        max: m.volumeMax.toDouble(),
                        divisions: m.volumeMax,
                        semanticFormatterCallback: (v) =>
                            tr('Volumen {} de {}', [v.round(), m.volumeMax]),
                        onChanged: (v) => setState(() => _vol = v),
                        onChangeEnd: (v) {
                          _command('volume', value: v.round());
                          setState(() => _vol = null);
                        },
                      ),
                      jump: 0,
                    ),
                  ),
                ),
                Icon(
                  FluentIcons.speaker_2_24_regular,
                  size: 18,
                  color: s.onSurfaceVariant,
                ),
              ],
            );
      // One layout everywhere: a square cover beside the text, controls underneath (a cover filling the card
      // looked stretched and crowded on phones).
      body = LayoutBuilder(
        key: const ValueKey('playing'),
        builder: (context, box) {
          final w = box.maxWidth;
          final art = _Art(
            m,
            size: w < 480 ? 84.0 : (w * 0.2).clamp(88.0, 128.0),
            appIcon: m.icon ?? hub.appIcons[m.pkg],
            computer: widget.computer,
          );
          // A video (YouTube in the browser, VLC…) sends a wide thumbnail: it is shown whole, 16:9, above the
          // text instead of cropped into a square.
          if ((_ratio ?? 1) > 1.3 && m.art != null) {
            return Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                _WideArt(m, appIcon: m.icon ?? hub.appIcons[m.pkg], computer: widget.computer),
                const SizedBox(height: Gap.m),
                info(center: false),
                const SizedBox(height: Gap.m),
                ?progress,
                const SizedBox(height: Gap.m),
                transport,
                if (volume != null) ...[const SizedBox(height: Gap.s), volume],
              ],
            );
          }
          return Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Row(
                children: [
                  art,
                  SizedBox(width: w < 480 ? Gap.l : Gap.xl),
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      children: [
                        info(center: false),
                        const SizedBox(height: Gap.m),
                        ?progress,
                      ],
                    ),
                  ),
                ],
              ),
              const SizedBox(height: Gap.m),
              transport,
              if (volume != null) ...[const SizedBox(height: Gap.s), volume],
            ],
          );
        },
      );
    }
    return _tinted(context, Panel(
      title: 'Reproduciendo',
      icon: FluentIcons.music_note_2_24_regular,
      action: IconButton(
        tooltip: tx('Sincronizar reproducción'),
        onPressed: _watchRefresh,
        icon: const Icon(FluentIcons.arrow_clockwise_24_regular),
      ),
      child: AnimatedSize(
        duration: motion(context, Spring.spatial.settle),
        curve: Spring.spatial,
        alignment: Alignment.topCenter,
        child: MotionFade(child: body),
      ),
    ));
  }
}

/// A video's thumbnail, whole and wide (16:9), with the app that plays it in a corner. Like the square cover it
/// sinks to 90 % while paused and crossfades when the video changes.
class _WideArt extends StatelessWidget {
  const _WideArt(this.m, {this.appIcon, this.computer = false});
  final MediaState m;
  final Uint8List? appIcon;
  final bool computer;

  @override
  Widget build(BuildContext context) {
    final s = Theme.of(context).colorScheme;
    return AnimatedScale(
      scale: m.playing ? 1 : 0.94,
      duration: motion(context, const Duration(milliseconds: 400)),
      curve: Curves.easeOutBack,
      child: AspectRatio(
        aspectRatio: 16 / 9,
        child: Stack(
          fit: StackFit.expand,
          children: [
            ClipRRect(
              borderRadius: BorderRadius.circular(18),
              child: AnimatedSwitcher(
                duration: motion(context, const Duration(milliseconds: 400)),
                child: Image.memory(
                  m.art!,
                  key: ValueKey(m.title),
                  fit: BoxFit.cover,
                  gaplessPlayback: true,
                  cacheWidth: (MediaQuery.sizeOf(context).width *
                          MediaQuery.devicePixelRatioOf(context))
                      .round(),
                  semanticLabel: tx('Portada'),
                ),
              ),
            ),
            Positioned(
              right: 8,
              bottom: 8,
              child: Container(
                width: 30,
                height: 30,
                padding: const EdgeInsets.all(2),
                decoration: BoxDecoration(
                  color: s.surfaceContainerHigh,
                  shape: BoxShape.circle,
                ),
                child: appIcon != null
                    ? ClipOval(child: Image.memory(appIcon!, semanticLabel: m.app))
                    : Icon(
                        computer
                            ? FluentIcons.desktop_24_regular
                            : FluentIcons.video_24_regular,
                        size: 18,
                        color: s.onSurfaceVariant,
                      ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}

/// Equalizer bars that dance while something plays and rest when it pauses.
class _Bars extends StatefulWidget {
  const _Bars({required this.playing, required this.color});
  final bool playing;
  final Color color;

  @override
  State<_Bars> createState() => _BarsState();
}

class _BarsState extends State<_Bars> with SingleTickerProviderStateMixin {
  late final _c = AnimationController(
    vsync: this,
    duration: const Duration(milliseconds: 1400),
  );

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _sync();
  }

  @override
  void didUpdateWidget(_Bars old) {
    super.didUpdateWidget(old);
    _sync();
  }

  void _sync() {
    final move = widget.playing && !MediaQuery.disableAnimationsOf(context);
    if (move && !_c.isAnimating) _c.repeat();
    if (!move) _c.stop();
  }

  @override
  void dispose() {
    _c.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => ExcludeSemantics(
    child: SizedBox(
      width: 18,
      height: 14,
      child: AnimatedBuilder(
        animation: _c,
        builder: (context, _) => Row(
          crossAxisAlignment: CrossAxisAlignment.end,
          mainAxisAlignment: MainAxisAlignment.spaceBetween,
          children: [
            for (var i = 0; i < 4; i++)
              Container(
                width: 3,
                height: widget.playing
                    ? 4 +
                          10 *
                              (0.5 +
                                  0.5 *
                                      math.sin(
                                        _c.value *
                                                2 *
                                                math.pi *
                                                (i.isEven ? 2 : 3) +
                                            i * 1.7,
                                      ))
                    : 4,
                decoration: BoxDecoration(
                  color: widget.color,
                  borderRadius: BorderRadius.circular(2),
                ),
              ),
          ],
        ),
      ),
    ),
  );
}

class _Art extends StatelessWidget {
  const _Art(this.m, {required this.size, this.appIcon, this.computer = false});
  final MediaState m;
  final double size;
  final Uint8List? appIcon;
  final bool computer;

  @override
  Widget build(BuildContext context) {
    final s = Theme.of(context).colorScheme;
    final badge = (size * 0.3).clamp(22.0, 34.0);
    return SizedBox(
      width: size + badge * 0.2,
      height: size + badge * 0.2,
      child: Stack(
        children: [
          AnimatedScale(
            scale: m.playing ? 1 : 0.9,
            duration: motion(context, const Duration(milliseconds: 400)),
            curve: Curves.easeOutBack,
            child: ClipRRect(
              borderRadius: BorderRadius.circular(size * 0.22),
              child: SizedBox(
                width: size,
                height: size,
                child: AnimatedSwitcher(
                  duration: motion(context, const Duration(milliseconds: 400)),
                  child: m.art != null
                      ? Image.memory(
                          m.art!,
                          key: ValueKey(m.title),
                          fit: BoxFit.cover,
                          width: size,
                          height: size,
                          // Decode at the size shown, not the cover's full resolution.
                          cacheWidth:
                              (size * MediaQuery.devicePixelRatioOf(context))
                                  .round(),
                          gaplessPlayback: true,
                          semanticLabel: tx('Portada'),
                        )
                      : ColoredBox(
                          color: s.tertiaryContainer,
                          child: Center(
                            child: Icon(
                              FluentIcons.music_note_2_24_regular,
                              size: size * 0.4,
                              color: s.onTertiaryContainer,
                            ),
                          ),
                        ),
                ),
              ),
            ),
          ),
          // The app that plays it (the phone sends its icon; a computer shows a computer).
          Positioned(
            right: 0,
            bottom: 0,
            child: Container(
              width: badge,
              height: badge,
              padding: const EdgeInsets.all(2),
              decoration: BoxDecoration(
                color: s.surfaceContainerHigh,
                border: Border.all(color: s.surface, width: 2),
                shape: BoxShape.circle,
              ),
              child: MotionFade(
                child: appIcon != null
                    ? ClipOval(
                        key: ValueKey(identityHashCode(appIcon)),
                        child: Image.memory(
                          appIcon!,
                          semanticLabel: m.app,
                          filterQuality: FilterQuality.medium,
                        ),
                      )
                    : Icon(
                        computer
                            ? FluentIcons.desktop_24_regular
                            : FluentIcons.music_note_2_24_regular,
                        key: ValueKey(computer),
                        size: badge * 0.6,
                        color: s.onSurfaceVariant,
                      ),
              ),
            ),
          ),
        ],
      ),
    );
  }
}

class _Glide extends StatefulWidget {
  const _Glide({
    required this.value,
    required this.dragging,
    required this.over,
    required this.jump,
    required this.builder,
  });
  final double value, jump;
  final bool dragging;
  final Duration over;
  final Widget Function(double) builder;

  @override
  State<_Glide> createState() => _GlideState();
}

class _GlideState extends State<_Glide> {
  bool _direct = true;

  @override
  void didUpdateWidget(_Glide o) {
    super.didUpdateWidget(o);
    // Right after a drag the value returns to the real position: no sliding back.
    _direct =
        widget.dragging ||
        o.dragging ||
        (widget.value - o.value).abs() <= widget.jump;
  }

  @override
  Widget build(BuildContext context) => TweenAnimationBuilder<double>(
    tween: Tween(end: widget.value),
    duration: _direct ? Duration.zero : widget.over,
    curve: Fluent.enter,
    builder: (_, v, _) => widget.builder(v),
  );
}


/// A speaker button that stretches into a volume slider on a spring and folds back a few seconds after the last
/// touch. While dragging, the track thickens, the handle narrows and the value shows above it.
class VolumePill extends StatefulWidget {
  const VolumePill({
    super.key,
    required this.value,
    required this.max,
    required this.onChanged,
    required this.onChangeEnd,
  });
  final double value, max;
  final ValueChanged<double> onChanged, onChangeEnd;

  @override
  State<VolumePill> createState() => _VolumePillState();
}

class _VolumePillState extends State<VolumePill> {
  bool _open = false, _drag = false;
  Timer? _fold;

  void _later() {
    _fold?.cancel();
    _fold = Timer(const Duration(seconds: 3), () {
      if (mounted && !_drag) setState(() => _open = false);
    });
  }

  @override
  void dispose() {
    _fold?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final s = Theme.of(context).colorScheme;
    final v = widget.value.clamp(0, widget.max).toDouble();
    final icon = v <= 0
        ? FluentIcons.speaker_mute_24_regular
        : v < widget.max * .45
        ? FluentIcons.speaker_1_24_regular
        : FluentIcons.speaker_2_24_regular;
    final pct = widget.max <= 0 ? 0 : (v / widget.max * 100).round();
    return AnimatedContainer(
      duration: motion(context, Spring.spatial.settle * 2),
      curve: Spring.spatial,
      width: _open ? 220 : 44,
      height: 40,
      clipBehavior: Clip.antiAlias,
      decoration: BoxDecoration(
        borderRadius: BorderRadius.circular(20),
        color: _open ? s.primary.withValues(alpha: .12) : Colors.transparent,
      ),
      child: OverflowBox(
        alignment: Alignment.centerLeft,
        minWidth: 220,
        maxWidth: 220,
        child: Row(
          children: [
            IconButton(
              tooltip: tx('Volumen'),
              onPressed: () {
                setState(() => _open = !_open);
                if (_open) _later();
              },
              icon: Icon(icon),
            ),
            Expanded(
              child: AnimatedOpacity(
                opacity: _open ? 1 : 0,
                duration: QollqeMotion.micro(context, Fluent.d167),
                child: SliderTheme(
                  data: SliderTheme.of(context).copyWith(
                    trackHeight: _drag ? 10 : 6,
                    thumbShape: _Handle(_drag),
                    overlayShape: SliderComponentShape.noOverlay,
                    showValueIndicator: ShowValueIndicator.onDrag,
                    activeTrackColor: s.primary,
                    inactiveTrackColor: s.primary.withValues(alpha: .25),
                    thumbColor: s.primary,
                  ),
                  child: Slider(
                    value: v,
                    max: widget.max,
                    label: '$pct %',
                    semanticFormatterCallback: (_) => '$pct %',
                    onChangeStart: (_) {
                      _fold?.cancel();
                      setState(() => _drag = true);
                    },
                    onChanged: _open ? widget.onChanged : null,
                    onChangeEnd: (x) {
                      setState(() => _drag = false);
                      widget.onChangeEnd(x);
                      _later();
                    },
                  ),
                ),
              ),
            ),
            const SizedBox(width: 10),
          ],
        ),
      ),
    );
  }
}

/// The slider's handle: a short bar, thinner and taller while dragging.
class _Handle extends SliderComponentShape {
  const _Handle(this.drag);
  final bool drag;

  @override
  Size getPreferredSize(bool isEnabled, bool isDiscrete) => const Size(6, 22);

  @override
  void paint(
    PaintingContext context,
    Offset center, {
    required Animation<double> activationAnimation,
    required Animation<double> enableAnimation,
    required bool isDiscrete,
    required TextPainter labelPainter,
    required RenderBox parentBox,
    required SliderThemeData sliderTheme,
    required TextDirection textDirection,
    required double value,
    required double textScaleFactor,
    required Size sizeWithOverflow,
  }) {
    final w = drag ? 4.0 : 6.0, h = drag ? 26.0 : 22.0;
    context.canvas.drawRRect(
      RRect.fromRectAndRadius(
        Rect.fromCenter(center: center, width: w, height: h),
        Radius.circular(w / 2),
      ),
      Paint()..color = sliderTheme.thumbColor ?? const Color(0xFF808080),
    );
  }
}
