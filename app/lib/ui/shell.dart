import 'dart:async';
import 'dart:io';
import 'dart:math' as math;

import 'package:animations/animations.dart';
import 'package:desktop_drop/desktop_drop.dart';
import 'package:flutter/material.dart' hide Icon, Text;
import 'package:flutter/physics.dart';
import 'package:fluentui_system_icons/fluentui_system_icons.dart';
import 'package:window_manager/window_manager.dart';

import '../batch.dart';
import '../haptic.dart';
import '../hub.dart';
import '../native.dart';
import '../src/rust/api/engine.dart' as pb;
import 'brand.dart';
import 'clipboard.dart';
import 'controls.dart' show runIslandControl;
import 'devices.dart';
import 'explorer.dart';
import 'expressive.dart';
import 'home.dart';
import 'notifications.dart';
import 'qollqe_motion.dart';
import 'call_bar.dart';
import 'calls_screen.dart';
import 'vault.dart';
import 'messages.dart' show MessagesScreen;
import 'nav.dart';
import 'pc_control.dart';
import 'pc_screen.dart';
import 'send_preview.dart';
import 'settings.dart';
import 'theme.dart';
import 'widgets.dart';
import 'icon.dart';
import '../l10n.dart';

/// Four top-level places. Clipboard, notifications, media and screen are things you do with a device, so they
/// live on Home as panels and actions, not as destinations (fewer places, each with one purpose).
enum Section {
  home,
  messages,
  calls,
  notifications,
  photos,
  explorer,
  vault,
  devices,
  settings,
}

class _Dest {
  const _Dest(this.section, this.label, this.icon, {this.group});
  final Section section;
  final String label;
  final IconData icon;

  /// A small heading shown above the first destination of a group in the side menu.
  final String? group;
}

/// The phone's own file browser is a computer feature: it reads another device's files, so it has no place on a phone.
List<_Dest> get _dests => [
  const _Dest(Section.home, 'Inicio', FluentIcons.home_24_regular),
  if (!isPhone) ...const [
    _Dest(
      Section.messages,
      'Mensajes',
      FluentIcons.chat_24_regular,
      group: 'COMUNICACIÓN',
    ),
    _Dest(Section.calls, 'Llamadas', FluentIcons.call_24_regular),
    _Dest(
      Section.notifications,
      'Notificaciones',
      FluentIcons.alert_24_regular,
    ),
    _Dest(
      Section.photos,
      'Fotos',
      FluentIcons.image_multiple_24_regular,
      group: 'CONTENIDO',
    ),
    _Dest(Section.explorer, 'Explorador', FluentIcons.folder_24_regular),
  ],
  if (!isPhone)
    const _Dest(
      Section.vault,
      'Alero Vault',
      FluentIcons.lock_closed_24_regular,
    ),
  const _Dest(
    Section.devices,
    'Dispositivos',
    FluentIcons.phone_desktop_24_regular,
    group: 'SISTEMA',
  ),
  const _Dest(Section.settings, 'Ajustes', FluentIcons.options_24_regular),
];

/// App frame: side navigation on wide windows, floating glass bar on phones. Owns the questions the engine
/// asks the user (pairing code, incoming file), the share sheet and the toast messages. Reads Hub, never decides.
class Shell extends StatefulWidget {
  const Shell(
    this.hub, {
    super.key,
    this.onResume,
    this.initialSection = Section.home,
  });
  final Section initialSection;
  final Hub hub;
  final VoidCallback? onResume;

  @override
  State<Shell> createState() => _ShellState();
}

class _ShellState extends State<Shell>
    with
        WidgetsBindingObserver,
        WindowListener,
        SingleTickerProviderStateMixin {
  bool _sidebarCollapsed = false;

  /// The side menu's width, moved by a soft spring: it overshoots about 4 px and settles in ~620 ms.
  late final _menu = AnimationController.unbounded(
    vsync: this,
    value: _menuOpen,
  );
  static const _menuSpring = SpringDescription(
    mass: 1,
    stiffness: 180,
    damping: 2 * .75 * 13.416, // ratio 0.75: 2·ratio·√stiffness
  );

  void _toggleMenu() {
    Entrance.hush();
    setState(() => _sidebarCollapsed = !_sidebarCollapsed);
    final to = _sidebarCollapsed ? _menuShut : _menuOpen;
    if (MediaQuery.of(context).disableAnimations) {
      _menu.value = to;
    } else {
      _menu.animateWith(
        SpringSimulation(_menuSpring, _menu.value, to, _menu.velocity),
      );
    }
  }

  Hub get hub => widget.hub;
  // ALERO_SECTION=explorer (etc.) opens that screen first: handy for screenshots and manual checks.
  late Section _section =
      Section.values
          .where((s) => s.name == Platform.environment['ALERO_SECTION'])
          .firstOrNull ??
      widget.initialSection;
  late final StreamSubscription<String> _msgs;
  bool _shareOpen = false, _shotOpen = false;

  /// The windows showing transfers, at most one each way; more files that start meanwhile join the one open.
  final _transfers = <bool, ValueNotifier<List<Batch>>>{};

  /// Phone layout: true while the page is scrolled away from its top; the bottom bar shrinks meanwhile.
  final _compactBar = ValueNotifier<bool>(false);

  /// Scroll offsets where the phone's bottom bar and title bar go compact (past [compactOn]) and back (under
  /// [compactOff]), shared so both change on the same frame. Between them each keeps its state: no flicker.
  static const compactOn = 24.0, compactOff = 4.0;

  bool _onScroll(ScrollNotification n) {
    final m = n.metrics;
    if (m.axis != Axis.vertical ||
        n is! ScrollUpdateNotification && n is! ScrollEndNotification) {
      return false;
    }
    // A screen that fits without scrolling leaves the bar alone. Between 4 and 24 px it keeps its state, so a
    // finger resting near the top does not make it flicker.
    if (m.maxScrollExtent <= m.minScrollExtent) return false;
    final off = m.pixels - m.minScrollExtent;
    if (off > compactOn) {
      _compactBar.value = true;
    } else if (off < compactOff) {
      _compactBar.value = false;
    }
    return false;
  }

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    if (Native.pc) windowManager.addListener(this);
    _msgs = hub.messages.stream.listen((m) {
      if (mounted) {
        ScaffoldMessenger.of(context).showToast(SnackBar(content: Text(m)));
      }
    });
    hub.addListener(_questions);
    hub.confirmSend = (files, to) async =>
        !mounted || await showSendPreview(context, files, to);
    hub.onBatch = (b) {
      if (!mounted) return;
      final open = _transfers[b.incoming];
      if (open != null) {
        if (!open.value.contains(b)) open.value = [...open.value, b];
        return;
      }
      final shown = _transfers[b.incoming] = ValueNotifier([b]);
      showTransfer(
        context,
        hub,
        shown,
      ).whenComplete(() => _transfers.remove(b.incoming));
    };
    hub.onIslandControl = (id, what) {
      if (mounted) runIslandControl(context, hub, id, what);
    };
    // Once the phones are known (the island may have started the app for one of these).
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      // A cold-start share can arrive before the shell subscribes to Hub.
      _questions();
      for (final (id, what) in [...hub.islandQueue]) {
        hub.onIslandControl?.call(id, what);
      }
      hub.islandQueue.clear();
    });
  }

  @override
  void dispose() {
    hub.confirmSend = null;
    hub.onBatch = null;
    hub.onIslandControl = null;
    WidgetsBinding.instance.removeObserver(this);
    if (Native.pc) windowManager.removeListener(this);
    _msgs.cancel();
    hub.removeListener(_questions);
    _compactBar.dispose();
    _menu.dispose();
    super.dispose();
  }

  /// The window was resized: what rebuilds now is not new (no entrance animations).
  @override
  void didChangeMetrics() => Entrance.hush();

  /// Back from system settings or another app: permissions, shares and the system color may have changed.
  @override
  void didChangeLocales(List<Locale>? locales) => hub.systemLocaleChanged();

  @override
  void didChangeAppLifecycleState(AppLifecycleState s) {
    hub.remote.mediaForeground(s == AppLifecycleState.resumed);
    // In the background the phone needs its memory more than Alero needs decoded pictures it is not showing; the
    // ones on screen stay, and the rest decode again on return (as after minimising on the computer).
    if (isPhone && s == AppLifecycleState.paused) {
      PaintingBinding.instance.imageCache.clear();
    }
    if (s == AppLifecycleState.resumed) {
      hub.checkPermissions();
      hub.takeShare();
      widget.onResume?.call();
    }
  }

  @override
  void onWindowMinimize() {
    PaintingBinding.instance.imageCache.clear();
    PaintingBinding.instance.imageCache.clearLiveImages();
    hub.remote.mediaForeground(false);
  }

  @override
  void onWindowRestore() {
    hub.remote.mediaForeground(true);
  }

  void _go(Section s) {
    _compactBar.value = false; // a new screen starts at its top
    // The page fades in as one piece. Its cards must not each fade, slide and scale inside that at the same time:
    // every one is another full-size layer for the GPU, and the first frames of the change were dropped.
    if (s != _section) Entrance.hush();
    setState(() => _section = s);
  }

  /// Switches the device everything is about and shows it.
  void _pick(String id) {
    widget.hub.selectPeer(id);
    _go(Section.home);
  }

  /// Pairing code, incoming-file and share questions appear once each, and close by themselves when the
  /// engine no longer waits for an answer (the other side answered, it timed out, or it was answered by code).
  DialogRoute<bool>? _pairRoute, _offerRoute;

  /// A home-screen widget's button: the same screens the app's own buttons open.
  void _widgetAction() {
    final a = hub.widgetAction;
    if (a == null) return;
    final main = mainPeer(hub);
    final pc = main?.state == pb.PeerState.connected
        ? main
        : hub.peers
              .where((p) => p.trusted && p.state == pb.PeerState.connected)
              .firstOrNull;
    if (pc == null && const {'send', 'clip', 'control', 'screen'}.contains(a)) {
      if (!hub.widgetWaited) return; // still connecting
      hub.widgetAction = null;
      _go(Section.devices);
      hub.messages.add('Tu ordenador no está conectado.');
      return;
    }
    hub.widgetAction = null;
    switch (a) {
      case 'devices':
        _go(Section.devices);
      case 'files':
        hub.openDownloads();
      case 'send':
        hub.send(pc!.id);
      case 'clip':
        openClipboard(context, hub, pc!.id);
      case 'control':
        openPcControl(context, hub, pc!.id, pc.name);
      case 'screen':
        openPcScreen(context, hub, pc!.id, pc.name);
      default:
        _go(Section.home);
    }
  }

  void _questions() {
    _widgetAction();
    final p = hub.pairPrompt;
    if (p != null && _pairRoute == null) {
      final route = _pairRoute = DialogRoute<bool>(
        context: context,
        barrierDismissible: false,
        builder: (_) => _PairDialog(p),
      );
      Navigator.of(context).push(route).then((ok) {
        _pairRoute = null;
        if (hub.pairPrompt != null) hub.answerPair(ok ?? false);
      });
    } else if (p == null && _pairRoute != null && _pairRoute!.isActive) {
      Navigator.of(context).removeRoute(_pairRoute!);
    }
    final o = hub.offer;
    if (o != null && _offerRoute == null) {
      final route = _offerRoute = DialogRoute<bool>(
        context: context,
        barrierDismissible: false,
        builder: (_) => _OfferDialog(hub),
      );
      Navigator.of(context).push(route).then((ok) {
        _offerRoute = null;
        // The same question: another device's offer, waiting behind it, gets its own.
        if (hub.offer?.peerId == o.peerId) hub.answerOffer(ok ?? false);
        if (mounted) _questions();
      });
    } else if (o == null && _offerRoute != null && _offerRoute!.isActive) {
      Navigator.of(context).removeRoute(_offerRoute!);
    }
    if (hub.shot != null && !_shotOpen) {
      _shotOpen = true;
      showShot(context, hub).whenComplete(() => _shotOpen = false);
    }
    if (hub.share != null && !_shareOpen) {
      _shareOpen = true;
      showModalBottomSheet<void>(
        sheetAnimationStyle: sheetMotion(context),
        context: context,
        backgroundColor: Colors.transparent,
        builder: (_) => _ShareSheet(hub),
      ).whenComplete(() {
        _shareOpen = false;
        if (hub.share != null) hub.dropShare();
      });
    }
  }

  /// The phone sections show the picked device's own data. A picked computer, or an iPhone, has none of it: say so
  /// instead of showing another phone's messages and files.
  Widget? _noPhoneData() {
    final picked = hub.pickedPeer;
    final i = picked == null ? null : hub.info[picked.id];
    if (isPhone || picked == null || i == null) return null;
    if (!const {
      Section.messages,
      Section.calls,
      Section.notifications,
      Section.photos,
      Section.explorer,
    }.contains(_section)) {
      return null;
    }
    if (i.os == 'iOS') {
      return const Align(
        alignment: Alignment.topCenter,
        child: Padding(
          padding: EdgeInsets.all(Gap.xxl),
          child: EmptyState(
            icon: FluentIcons.phone_24_regular,
            title: 'Un iPhone no comparte esto',
            body: 'iOS no deja que una app comparta los mensajes, las llamadas, las notificaciones ni los archivos del teléfono con el ordenador. Con el iPhone puedes enviar archivos y usar el portapapeles.',
          ),
        ),
      );
    }
    if (!i.phone) {
      return Align(
        alignment: Alignment.topCenter,
        child: Padding(
          padding: const EdgeInsets.all(Gap.xxl),
          child: EmptyState(
            icon: FluentIcons.desktop_24_regular,
            title: tr('{} es un ordenador', [picked.name]),
            body: 'Elige un teléfono en Inicio para ver sus mensajes, llamadas, notificaciones y archivos.',
          ),
        ),
      );
    }
    return null;
  }

  Widget _page() => _noPhoneData() ?? _pageFor();

  Widget _pageFor() => switch (_section) {
    Section.home => HomeScreen(hub, go: _go),
    Section.messages => MessagesScreen(hub),
    Section.calls => CallsScreen(hub),
    Section.notifications => NotificationsScreen(hub),
    Section.photos => PhotosScreen(hub),
    Section.explorer => ExplorerScreen(hub),
    Section.vault => const VaultScreen(),
    Section.devices => DevicesScreen(hub),
    Section.settings => SettingsScreen(hub),
  };

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    // sms too: the Mensajes badge follows unread conversations.
    listenable: Listenable.merge([hub, hub.sms]),
    builder: (context, _) => LayoutBuilder(
      builder: (context, box) {
        // The computer always has the side menu: its phone sections do not fit a bottom bar.
        if (isPhone) {
          return _narrow(PhoneTabs(section: _section, page: _page()));
        }
        final page = PageTransitionSwitcher(
          duration: motion(context, Spring.spatial.settle),
          layoutBuilder: (entries) =>
              Stack(alignment: Alignment.topCenter, children: entries),
          transitionBuilder: orionTabTransition,
          child: KeyedSubtree(key: ValueKey(_section), child: _page()),
        );
        return _wide(page);
      },
    ),
  );

  int _badge(Section s) => switch (s) {
    Section.notifications => switch (notifPeer(hub)?.id) {
      final id? => hub.freshNotifs(id).length,
      null => 0,
    },
    Section.messages => hub.unreadConvos,
    _ => 0,
  };

  Widget _wide(Widget page) {
    final s = Theme.of(context).colorScheme;
    final t = Theme.of(context).textTheme;
    final online = hub.peers
        .where((p) => p.trusted && p.state == pb.PeerState.connected)
        .toList();
    // [o]: how open the menu reads, 0 (icons only) to 1 (names), eased from its width so labels, group titles and
    // counters cross-fade as it moves instead of swapping at a threshold.
    Widget menu(double w) {
      final o = _smooth((w - 96) / (_menuOpen - 96));
      return SafeArea(
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Padding(
              padding: const EdgeInsets.fromLTRB(12, 13, 10, 12),
              child: Row(
                children: [
                  const AleroMark(size: 22),
                  const SizedBox(width: 9),
                  Expanded(child: _MenuLabel(o, 'Alero', style: t.titleSmall)),
                ],
              ),
            ),
            Padding(
              padding: const EdgeInsets.symmetric(horizontal: 8),
              child: TextButton.icon(
                onPressed: _toggleMenu,
                // The two glyphs differ only in the arrow: cross-fade them with the width.
                icon: Stack(
                  children: [
                    Opacity(
                      opacity: o,
                      child: const Icon(
                        FluentIcons.panel_left_contract_24_regular,
                      ),
                    ),
                    Opacity(
                      opacity: 1 - o,
                      child: const Icon(
                        FluentIcons.panel_left_expand_24_regular,
                      ),
                    ),
                  ],
                ),
                label: _MenuLabel(
                  o,
                  _sidebarCollapsed ? 'Expandir menú' : 'Contraer menú',
                ),
                style: TextButton.styleFrom(
                  alignment: Alignment.centerLeft,
                  foregroundColor: s.onSurfaceVariant,
                ),
              ),
            ),
            const SizedBox(height: 10),
            Expanded(
              child: ListView(
                padding: const EdgeInsets.symmetric(horizontal: 7),
                children: [
                  // One highlight glides between destinations (group headers count as children too). While the
                  // menu moves it sticks to its item, which the folding group titles shift every frame.
                  SlidingSelection(
                    color: s.surfaceContainerHighest,
                    inset: const EdgeInsets.only(bottom: 2),
                    glide: !_menu.isAnimating,
                    selected: [
                      for (final d in _dests) ...[
                        if (d.group != null) null,
                        d.section,
                      ],
                    ].indexOf(_section),
                    children: [
                      for (final d in _dests) ...[
                        if (d.group != null) _GroupTitle(d.group!, o),
                        _NavItem(
                          icon: d.icon,
                          label: d.label,
                          reveal: o,
                          selected: d.section == _section,
                          badge: _badge(d.section),
                          onTap: () => _go(d.section),
                        ),
                      ],
                    ],
                  ),
                ],
              ),
            ),
            const SizedBox(height: 8),
            Padding(
              padding: const EdgeInsets.all(8),
              child: AnimatedSwitcher(
                duration: QollqeMotion.micro(context, Fluent.d167),
                child: o < .5
                    ? (online.length > 1
                          ? _DeviceMenu(
                              key: const ValueKey('icon'),
                              online,
                              hub,
                              folded: true,
                              onPick: _pick,
                              onManage: () => _go(Section.devices),
                            )
                          : IconButton(
                              key: const ValueKey('icon'),
                              icon: _deviceIcon(hub, online.firstOrNull),
                              onPressed: () => _go(Section.devices),
                              tooltip: tx('Dispositivos'),
                            ))
                    // Laid out at the open menu's width and clipped: while it fades out the menu is already
                    // narrower, and squeezing it overflowed the row.
                    : UnconstrainedBox(
                        key: const ValueKey('chip'),
                        constrainedAxis: Axis.vertical,
                        alignment: Alignment.centerLeft,
                        clipBehavior: Clip.hardEdge,
                        child: SizedBox(
                          width: _menuOpen - 16,
                          child: online.length > 1
                              ? _DeviceMenu(
                                  online,
                                  hub,
                                  onPick: _pick,
                                  onManage: () => _go(Section.devices),
                                )
                              : _PhoneChip(
                                  online,
                                  hub,
                                  onTap: () => _go(Section.devices),
                                ),
                        ),
                      ),
              ),
            ),
          ],
        ),
      );
    }

    return Scaffold(
      backgroundColor: s.surface,
      body: Row(
        children: [
          // The menu springs its width and the page slides with its edge, already laid out for where the menu is
          // going: one layout per fold, then only movement. Laying it out at every width in between made cards and
          // grids change their columns and heights mid-way, and cross-fading the two layouts showed both at once.
          Expanded(
            child: LayoutBuilder(
              builder: (context, box) => AnimatedBuilder(
                animation: _menu,
                builder: (context, content) {
                  // The spring overshoots a few px; never thinner than the icons need (a narrower row overflowed).
                  final w = math.max(_menu.value, _menuShut);
                  final rest = _sidebarCollapsed ? _menuShut : _menuOpen;
                  return Stack(
                    children: [
                      Positioned(
                        left: w,
                        top: 0,
                        bottom: 0,
                        width: box.maxWidth - rest,
                        child: content!,
                      ),
                      Positioned(
                        left: 0,
                        top: 0,
                        bottom: 0,
                        width: w,
                        child: ClipRect(
                          child: ColoredBox(color: s.surface, child: menu(w)),
                        ),
                      ),
                    ],
                  );
                },
                child: RepaintBoundary(
                  child: ColoredBox(
                    color: s.surface,
                    child: Column(
                      children: [
                        CallBar(hub),
                        Expanded(child: _Drop(hub, child: page)),
                      ],
                    ),
                  ),
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }

  Widget _narrow(Widget page) => Scaffold(
    extendBody: true,
    body: NotificationListener<ScrollNotification>(
      onNotification: _onScroll,
      child: page,
    ),
    bottomNavigationBar: SafeArea(
      minimum: const EdgeInsets.fromLTRB(Gap.l, 0, Gap.l, Gap.m),
      child: AleroNavBar(
        items: [
          for (final d in _dests)
            NavData(d.icon, d.label, badge: _badge(d.section)),
        ],
        selected: _dests.indexWhere((d) => d.section == _section),
        onSelect: (i) => _go(_dests[i].section),
        compact: _compactBar,
      ),
    ),
  );
}

/// The phone's few tabs stay built once seen: building a whole page took 70 to 110 ms on a 2 GB phone, a stall at
/// every tap of the bar. The page leaving fades out first and only then the one arriving fades in: two pages are
/// never on screen together (they read as one image over the other), and the GPU composites one layer. Hidden pages keep their state and scroll, run no animations and are not rebuilt until shown again.
@visibleForTesting
class PhoneTabs extends StatefulWidget {
  const PhoneTabs({super.key, required this.section, required this.page});
  final Section section;
  final Widget page;

  @override
  State<PhoneTabs> createState() => _PhoneTabsState();
}

class _PhoneTabsState extends State<PhoneTabs>
    with SingleTickerProviderStateMixin {
  final _pages = <Section, Widget>{};
  late final _fade = AnimationController(vsync: this, value: 1);
  Section? _leaving;

  /// How visible the leaving page was when it was left (a quick second tap leaves a page still arriving).
  double _from = 1;

  /// The share of the change the leaving page takes.
  static const _out = .25;

  Animation<double> get _arriving => _fade.drive(
    CurveTween(curve: const Interval(_out, 1, curve: Curves.easeOutCubic)),
  );

  @override
  void didUpdateWidget(PhoneTabs old) {
    super.didUpdateWidget(old);
    if (old.section == widget.section) return;
    _from = _arriving.value;
    _leaving = old.section;
    _fade
      ..duration = motion(context, Spring.spatial.settle)
      ..forward(from: 0).whenComplete(() {
        if (mounted) setState(() => _leaving = null);
      });
  }

  @override
  void dispose() {
    _fade.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    _pages[widget.section] = widget.page;
    final arriving = _arriving;
    final leaving = _fade.drive(
      Tween(begin: _from, end: 0.0).chain(
        CurveTween(curve: const Interval(0, _out)),
      ),
    );
    // Keys move pages without building them again.
    final order = [
      ..._pages.keys.where((s) => s != widget.section),
      widget.section,
    ];
    return Stack(
      fit: StackFit.expand,
      children: [
        for (final s in order)
          KeyedSubtree(
            key: ValueKey(s),
            child: TickerMode(
              enabled: s == widget.section,
              child: Offstage(
                offstage: s != widget.section && s != _leaving,
                child: IgnorePointer(
                  ignoring: s != widget.section,
                  child: FadeTransition(
                    opacity: s == widget.section ? arriving : leaving,
                    child: RepaintBoundary(child: _pages[s]!),
                  ),
                ),
              ),
            ),
          ),
      ],
    );
  }
}

/// Sidebar destination: a full-width pill with icon and label on one line, so they line up exactly.
/// The pill and the icon fill change with spring motion.
/// Side menu widths on the computer: open with names, and folded to its icons.
const _menuOpen = 226.0, _menuShut = 76.0;

double _smooth(double x) {
  final p = x.clamp(0.0, 1.0);
  return p * p * (3 - 2 * p);
}

/// A name in the side menu: fades with how open the menu is ([o], 0 to 1); kept on one line
/// and clipped, so a narrowing menu never wraps or overflows it.
class _MenuLabel extends StatelessWidget {
  const _MenuLabel(this.o, this.text, {this.style});
  final double o;
  final String text;
  final TextStyle? style;

  @override
  Widget build(BuildContext context) => Opacity(
    opacity: o.clamp(0.0, 1.0),
    child: Text(
      text,
      style: style,
      maxLines: 1,
      softWrap: false,
      overflow: TextOverflow.clip,
    ),
  );
}

/// A group title in the side menu ("COMUNICACIÓN"). As the menu folds it shrinks from 41 to 13 px and turns into a
/// short line, so the items below glide up instead of jumping when the titles go.
class _GroupTitle extends StatelessWidget {
  const _GroupTitle(this.text, this.o);
  final String text;
  final double o;

  @override
  Widget build(BuildContext context) {
    final s = Theme.of(context).colorScheme;
    final t = Theme.of(context).textTheme;
    final v = o.clamp(0.0, 1.0);
    return SizedBox(
      height: 13 + 28 * v,
      child: Stack(
        children: [
          Positioned(
            left: 12,
            bottom: 9,
            child: Opacity(
              opacity: v * v,
              child: Text(
                text,
                maxLines: 1,
                softWrap: false,
                style: t.labelSmall?.copyWith(
                  color: s.onSurfaceVariant,
                  letterSpacing: .8,
                ),
              ),
            ),
          ),
          Positioned(
            left: 12,
            bottom: 6,
            width: 38,
            height: 1,
            child: Opacity(
              opacity: 1 - v,
              child: ColoredBox(color: s.outlineVariant),
            ),
          ),
        ],
      ),
    );
  }
}

class _NavItem extends StatelessWidget {
  const _NavItem({
    required this.icon,
    required this.label,
    required this.selected,
    required this.onTap,
    this.badge = 0,
    this.reveal = 1,
  });
  final IconData icon;
  final String label;
  final bool selected;
  final int badge;
  final VoidCallback onTap;

  /// How open the menu is, 0 to 1: the name and counter fade with it, and the counter becomes a dot on the icon.
  final double reveal;

  /// Room for the name and counter when the menu is open (226 − list and item padding − icon and gap). They are
  /// laid out at this width always and clipped by the narrower menu, so nothing reflows or overflows mid-way.
  static const _labelRoom = 226.0 - 7 * 2 - Gap.m * 2 - 22 - Gap.m;

  @override
  Widget build(BuildContext context) {
    final s = Theme.of(context).colorScheme;
    final t = Theme.of(context).textTheme;
    final sel = selected;
    // The selected pill is drawn by the sliding highlight behind the list; hover is QollqePress's tint.
    return Padding(
      padding: const EdgeInsets.only(bottom: 2),
      child: Semantics(
        button: true,
        selected: sel,
        label: label,
        child: QollqePress(
          radius: 12,
          onTap: onTap,
          child: SizedBox(
            height: 40,
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: Gap.m),
              child: ExcludeSemantics(
                // Icon fill, color and label weight all follow the selection together.
                child: TweenAnimationBuilder<double>(
                  tween: Tween(end: sel ? 1 : 0),
                  duration: QollqeMotion.micro(context, Fluent.d167),
                  curve: Fluent.enter,
                  builder: (_, f, _) {
                    final fg = Color.lerp(s.onSurfaceVariant, s.onSurface, f)!;
                    final o = reveal.clamp(0.0, 1.0);
                    return Row(
                      children: [
                        Stack(
                          clipBehavior: Clip.none,
                          children: [
                            Icon(icon, size: 22, color: fg, fill: f),
                            if (badge > 0)
                              Positioned(
                                right: -3,
                                top: -2,
                                child: Opacity(
                                  opacity: 1 - o,
                                  child: Container(
                                    width: 9,
                                    height: 9,
                                    decoration: BoxDecoration(
                                      color: s.error,
                                      shape: BoxShape.circle,
                                      border: Border.all(
                                        color: s.surface,
                                        width: 1.5,
                                      ),
                                    ),
                                  ),
                                ),
                              ),
                          ],
                        ),
                        const SizedBox(width: Gap.m),
                        Expanded(
                          child: ClipRect(
                            child: OverflowBox(
                              alignment: Alignment.centerLeft,
                              minWidth: _labelRoom,
                              maxWidth: _labelRoom,
                              child: Opacity(
                                opacity: o,
                                child: Row(
                                  children: [
                                    Expanded(
                                      child: Text(
                                        label,
                                        maxLines: 1,
                                        overflow: TextOverflow.ellipsis,
                                        style: TextStyle.lerp(
                                          weight(t.labelLarge, 500),
                                          t.labelLarge,
                                          f,
                                        )?.copyWith(color: fg),
                                      ),
                                    ),
                                    if (badge > 0)
                                      Transform.scale(
                                        scale: .6 + .4 * o,
                                        child: Badge(label: Text('$badge')),
                                      ),
                                  ],
                                ),
                              ),
                            ),
                          ),
                        ),
                      ],
                    );
                  },
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// The device's own picture: the back cover of the exact model, or a plain phone or computer icon.
Widget _deviceIcon(Hub hub, pb.Peer? p) => SizedBox(
  width: 28,
  height: 36,
  child: Center(
    child: p == null || hub.info[p.id]?.phone == false
        ? const Icon(FluentIcons.phone_desktop_24_regular, size: 22)
        : PhoneCover(hub.look[p.id], p.name),
  ),
);

String _deviceName(Hub hub, pb.Peer p) => hub.look[p.id]?.name ?? p.name;

/// "Conectado · 82 %": the battery only when the device reports it.
String _deviceStatus(Hub hub, pb.Peer p) {
  final battery = hub.info[p.id]?.battery ?? -1;
  return [tx('Conectado'), if (battery >= 0) '$battery %'].join(' · ');
}

/// One device: picture, name, status and what a tap does ([trailing]).
class _DeviceRow extends StatelessWidget {
  const _DeviceRow(
    this.hub,
    this.peer, {
    this.onTap,
    this.trailing,
  });
  final Hub hub;
  final pb.Peer? peer;
  final VoidCallback? onTap;
  final IconData? trailing;

  @override
  Widget build(BuildContext context) {
    final s = Theme.of(context).colorScheme;
    final t = Theme.of(context).textTheme;
    final p = peer;
    final name = p == null ? tx('Sin conexión') : _deviceName(hub, p);
    final status = p == null
        ? tx('Conectar un dispositivo')
        : _deviceStatus(hub, p);
    final fg = s.onSurface;
    return Semantics(
      button: true,
      label: '$name · $status',
      child: Material(
        color: Colors.transparent,
        borderRadius: BorderRadius.circular(Radii.tile),
        child: InkWell(
          borderRadius: BorderRadius.circular(Radii.tile),
          onTap: onTap,
          child: Padding(
            padding: const EdgeInsets.fromLTRB(6, 6, 8, 6),
            child: ExcludeSemantics(
              child: Row(
                children: [
                  _deviceIcon(hub, p),
                  const SizedBox(width: Gap.s),
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text(
                          name,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: t.labelLarge?.copyWith(color: fg),
                        ),
                        Text(
                          status,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: t.labelSmall?.copyWith(
                            color: s.onSurfaceVariant,
                          ),
                        ),
                      ],
                    ),
                  ),
                  if (trailing != null) ...[
                    const SizedBox(width: 4),
                    Icon(
                      trailing,
                      size: 18,
                      color: s.onSurfaceVariant,
                    ),
                  ],
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// One device or none: who it is; one tap to Devices.
class _PhoneChip extends StatelessWidget {
  const _PhoneChip(this.online, this.hub, {required this.onTap});
  final List<pb.Peer> online;
  final Hub hub;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) => Material(
    color: Theme.of(context).colorScheme.surfaceContainerHigh,
    borderRadius: BorderRadius.circular(Radii.tile),
    child: _DeviceRow(
      hub,
      online.firstOrNull,
      onTap: onTap,
      trailing: FluentIcons.chevron_right_24_regular,
    ),
  );
}

/// Two or more connected: only the device in use, as a card (or its icon with the count, folded). A tap opens
/// the others in a floating menu, so the side menu stays the same height with two devices or six.
class _DeviceMenu extends StatelessWidget {
  const _DeviceMenu(
    this.online,
    this.hub, {
    super.key,
    required this.onPick,
    required this.onManage,
    this.folded = false,
  });
  final List<pb.Peer> online;
  final Hub hub;
  final void Function(String id) onPick;
  final VoidCallback onManage;
  final bool folded;

  @override
  Widget build(BuildContext context) {
    final s = Theme.of(context).colorScheme;
    final t = Theme.of(context).textTheme;
    final active = mainPeer(hub);
    final menu = PopupMenuButton<String>(
      tooltip: tx('Cambiar de dispositivo'),
      borderRadius: BorderRadius.circular(Radii.tile),
      constraints: const BoxConstraints(minWidth: _menuOpen - 16),
      // The empty value is the last entry: every device has an id.
      onSelected: (id) => id.isEmpty ? onManage() : onPick(id),
      itemBuilder: (_) => [
        for (final p in online)
          PopupMenuItem(
            value: p.id,
            child: Semantics(
              selected: p.id == active?.id,
              child: Row(
                children: [
                  SizedBox(
                    width: 24,
                    child: p.id == active?.id
                        ? Icon(
                            FluentIcons.checkmark_24_regular,
                            size: 18,
                            color: s.primary,
                          )
                        : null,
                  ),
                  _deviceIcon(hub, p),
                  const SizedBox(width: Gap.s),
                  Expanded(
                    child: Text(
                      _deviceName(hub, p),
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                    ),
                  ),
                  if ((hub.info[p.id]?.battery ?? -1) >= 0) ...[
                    const SizedBox(width: Gap.s),
                    Text(
                      '${hub.info[p.id]!.battery} %',
                      style: t.labelSmall?.copyWith(color: s.onSurfaceVariant),
                    ),
                  ],
                ],
              ),
            ),
          ),
        const PopupMenuDivider(),
        const PopupMenuItem(value: '', child: Text('Administrar dispositivos')),
      ],
      child: folded
          ? Badge(
              label: Text('${online.length}'),
              backgroundColor: s.primary,
              textColor: s.onPrimary,
              child: _deviceIcon(hub, active),
            )
          : _DeviceRow(
              hub,
              active,
              trailing: FluentIcons.arrow_swap_24_regular,
            ),
    );
    return folded
        ? menu
        : Material(
            color: s.surfaceContainerHigh,
            borderRadius: BorderRadius.circular(Radii.tile),
            child: menu,
          );
  }
}

/// Android share menu: pick the paired device that gets the files or text.
class _ShareSheet extends StatelessWidget {
  const _ShareSheet(this.hub);
  final Hub hub;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: hub,
    builder: (context, _) {
      final t = Theme.of(context).textTheme;
      final s = hub.share;
      final online = hub.peers
          .where((p) => p.trusted && p.state == pb.PeerState.connected)
          .toList();
      final what = s == null
          ? ''
          : s.files.isNotEmpty
          ? (s.files.length == 1
                ? s.files.first.name ?? 'Un archivo'
                : tr('{} archivos', [s.files.length]))
          : tr('Texto: «{}»', [
              s.text.length > 60 ? '${s.text.substring(0, 60)}…' : s.text,
            ]);
      return SafeArea(
        child: Padding(
          padding: const EdgeInsets.all(Gap.m),
          child: SolidSurface(
            padding: const EdgeInsets.all(Gap.xl),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Text('Enviar a…', style: t.titleLarge),
                const SizedBox(height: Gap.xs),
                Text(
                  what,
                  style: t.bodyMedium?.copyWith(color: context.pal.muted),
                  maxLines: 2,
                  overflow: TextOverflow.ellipsis,
                ),
                const SizedBox(height: Gap.l),
                if (online.isEmpty)
                  Text(
                    'Ningún dispositivo conectado. Abre la app en el ordenador.',
                    style: t.bodyMedium,
                  )
                else
                  for (final p in online)
                    Padding(
                      padding: const EdgeInsets.only(bottom: Gap.s),
                      child: FilledButton.icon(
                        onPressed: () {
                          Navigator.pop(context);
                          hub.sendShare(p.id);
                        },
                        icon: const Icon(FluentIcons.desktop_24_regular),
                        label: Text(p.name),
                      ),
                    ),
                TextButton(
                  onPressed: () => Navigator.pop(context),
                  child: const Text('Cancelar'),
                ),
              ],
            ),
          ),
        ),
      );
    },
  );
}

/// Same 6-digit code on both screens; the user confirms they match (SAS).
class _PairDialog extends StatelessWidget {
  const _PairDialog(this.p);
  final pb.Event_PairRequest p;

  @override
  Widget build(BuildContext context) {
    final t = Theme.of(context).textTheme;
    final s = Theme.of(context).colorScheme;
    final code = p.code.length == 6
        ? '${p.code.substring(0, 3)} ${p.code.substring(3)}'
        : p.code;
    return AlertDialog(
      icon: const Icon(FluentIcons.link_24_regular),
      title: Text(tr('Emparejar con {}', [p.name])),
      content: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          Text(
            tr('Comprueba que {} muestra este mismo código.', [p.name]),
            style: t.bodyMedium,
            textAlign: TextAlign.center,
          ),
          const SizedBox(height: Gap.l),
          Container(
            width: double.infinity,
            padding: const EdgeInsets.symmetric(vertical: Gap.l),
            decoration: BoxDecoration(
              color: s.secondaryContainer,
              borderRadius: BorderRadius.circular(Radii.tile),
            ),
            child: Semantics(
              label: tr('Código {}', [p.code.split('').join(' ')]),
              child: ExcludeSemantics(
                child: Text(
                  code,
                  textAlign: TextAlign.center,
                  style: t.headlineMedium?.copyWith(
                    fontFeatures: tabular,
                    letterSpacing: 4,
                    color: s.onSecondaryContainer,
                  ),
                ),
              ),
            ),
          ),
        ],
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context, false),
          child: const Text('No coinciden'),
        ),
        FilledButton(
          onPressed: () => Navigator.pop(context, true),
          child: const Text('Coinciden'),
        ),
      ],
    );
  }
}

class _OfferDialog extends StatefulWidget {
  const _OfferDialog(this.hub);
  final Hub hub;

  @override
  State<_OfferDialog> createState() => _OfferDialogState();
}

class _OfferDialogState extends State<_OfferDialog> {
  late var _group = widget.hub.offerGroup;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: widget.hub,
    builder: (context, _) {
      // More files of the same send join the question; once answered it keeps its text while it closes.
      final now = widget.hub.offerGroup;
      if (now.isNotEmpty &&
          (_group.isEmpty || now.first.peerId == _group.first.peerId)) {
        _group = now;
      }
      // Gone before it was ever drawn: the shell closes it.
      if (_group.isEmpty) return const SizedBox.shrink();
      final t = Theme.of(context).textTheme;
      final o = _group.first;
      final bytes = _group.fold<int>(0, (n, o) => n + o.size.toInt());
      return AlertDialog(
        icon: const Icon(FluentIcons.arrow_download_24_regular),
        title: Text(
          _group.length == 1 ? 'Archivo entrante' : 'Archivos entrantes',
        ),
        content: Row(
          children: [
            FileTile(o.name),
            const SizedBox(width: Gap.m),
            Expanded(
              child: Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(
                    _group.length == 1
                        ? o.name
                        : tr('{} y {} más', [o.name, _group.length - 1]),
                    style: t.titleSmall,
                  ),
                  Text(
                    tr('{} · de {}', [size(bytes), o.peerName]),
                    style: t.bodySmall?.copyWith(color: context.pal.muted),
                  ),
                ],
              ),
            ),
          ],
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: const Text('Rechazar'),
          ),
          FilledButton(
            onPressed: () {
              Haptic.commit();
              Navigator.pop(context, true);
            },
            child: Text(_group.length == 1 ? 'Aceptar' : 'Aceptar todos'),
          ),
        ],
      );
    },
  );
}

/// Asks before destructive actions. Returns true only on explicit confirmation.
Future<bool> confirm(
  BuildContext context,
  String title,
  String body,
  String yes,
) async =>
    await showAleroDialog<bool>(
      context: context,
      builder: (c) => AlertDialog(
        title: Text(title),
        content: Text(body),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(c, false),
            child: const Text('Cancelar'),
          ),
          FilledButton(
            style: FilledButton.styleFrom(
              backgroundColor: Theme.of(c).colorScheme.error,
              foregroundColor: Theme.of(c).colorScheme.onError,
            ),
            onPressed: () => Navigator.pop(c, true),
            child: Text(yes),
          ),
        ],
      ),
    ) ??
    false;

/// Page scaffold shared by the screens: title, max width, padding that clears the floating bar.
/// The title scrolls with the content (nothing stays pinned at the top), and on the phone each section fades up as
/// it scrolls into view ([ScrollReveal]).
class ScreenFrame extends StatefulWidget {
  const ScreenFrame({
    super.key,
    required this.title,
    required this.children,
    this.onRefresh,
    this.trailing,
    this.maxWidth = 1120,
    this.revealEach = true,
  });
  final String title;
  final double maxWidth;
  final List<Widget> children;
  final Future<void> Function()? onRefresh;
  final Widget? trailing;

  /// Off when the screen reveals its own pieces (Home on the phone wraps each tile), so nothing moves twice.
  final bool revealEach;

  /// Height of the phone's title row.
  static const titleHeight = 56.0;

  @override
  State<ScreenFrame> createState() => _ScreenFrameState();
}

class _ScreenFrameState extends State<ScreenFrame> {
  @override
  Widget build(BuildContext context) {
    final wide = MediaQuery.sizeOf(context).width >= wideLayout;
    final phone = isPhone && !wide;
    final side = wide ? Gap.xxl : Gap.l;
    final style = wide
        ? Theme.of(context).textTheme.headlineMedium
        : Theme.of(context).textTheme.headlineSmall;
    final title = Semantics(
      header: true,
      child: Text(widget.title, style: style),
    );
    // Sections fade up as they scroll into view on the phone and, since Beta 2.5, on the computer too (no pinned
    // bar there, so nothing to clear at the top). Narrow windows keep the list reveal.
    Widget reveal(int i, Widget c) => !widget.revealEach
        ? c
        : phone
        ? ScrollReveal(topInset: 0, child: c)
        : wide && !isPhone
        ? ScrollReveal(topInset: 0, bottomInset: 0, replay: false, child: c)
        : Reveal(index: i, child: c);
    final list = ListView(
      padding: EdgeInsets.fromLTRB(
        side,
        phone ? Gap.s : Gap.xl,
        side,
        wide ? Gap.xxl : 112,
      ),
      children: [
        Align(
          alignment: Alignment.topCenter,
          child: ConstrainedBox(
            constraints: BoxConstraints(maxWidth: widget.maxWidth),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                // The title scrolls away with the page: no pinned header on any screen.
                SizedBox(
                  height: phone ? ScreenFrame.titleHeight : null,
                  child: Row(
                    children: [
                      Expanded(child: title),
                      ?widget.trailing,
                    ],
                  ),
                ),
                SizedBox(height: phone ? Gap.s : Gap.l),
                for (final (i, c) in widget.children.indexed) reveal(i, c),
              ],
            ),
          ),
        ),
      ],
    );
    return SafeArea(
      bottom: false,
      child: widget.onRefresh == null || !isPhone
          ? list
          : RefreshIndicator(onRefresh: widget.onRefresh!, child: list),
    );
  }
}

/// Desktop: drop files anywhere on the window to send them to the connected device.
class _Drop extends StatefulWidget {
  const _Drop(this.hub, {required this.child});
  final Hub hub;
  final Widget child;

  @override
  State<_Drop> createState() => _DropState();
}

class _DropState extends State<_Drop> {
  bool _over = false;

  List<pb.Peer> get _online => widget.hub.peers
      .where((p) => p.trusted && p.state == pb.PeerState.connected)
      .toList();

  Future<void> _done(DropDoneDetails d) async {
    setState(() => _over = false);
    final files = [
      for (final f in d.files)
        if (FileSystemEntity.isFileSync(f.path)) f.path,
    ];
    if (files.length < d.files.length) {
      widget.hub.messages.add(
        'Las carpetas aún no se pueden enviar; se envían solo los archivos.',
      );
    }
    if (files.isEmpty) return;
    final online = _online;
    if (online.isEmpty) {
      return widget.hub.messages.add('Ningún dispositivo conectado.');
    }
    var target = online.first;
    if (online.length > 1) {
      final pick = await showAleroDialog<pb.Peer>(
        context: context,
        builder: (c) => SimpleDialog(
          title: const Text('Enviar a…'),
          children: [
            for (final p in online)
              SimpleDialogOption(
                onPressed: () => Navigator.pop(c, p),
                child: Text(p.name),
              ),
          ],
        ),
      );
      if (pick == null) return;
      target = pick;
    }
    await widget.hub.sendPaths(target.id, files);
  }

  @override
  Widget build(BuildContext context) {
    final online = _online;
    final s = Theme.of(context).colorScheme;
    return DropTarget(
      onDragEntered: (_) => setState(() => _over = true),
      onDragExited: (_) => setState(() => _over = false),
      onDragDone: _done,
      child: Stack(
        children: [
          widget.child,
          Positioned.fill(
            child: IgnorePointer(
              child: AnimatedOpacity(
                opacity: _over ? 1 : 0,
                duration: motion(context, const Duration(milliseconds: 180)),
                child: AnimatedScale(
                  scale: _over ? 1 : 0.96,
                  duration: motion(context, Spring.spatial.settle),
                  curve: Spring.spatial,
                  child: Padding(
                    padding: const EdgeInsets.all(Gap.xl),
                    child: SolidSurface(
                      child: Center(
                        child: Column(
                          mainAxisSize: MainAxisSize.min,
                          children: [
                            Container(
                              width: 88,
                              height: 88,
                              decoration: ShapeDecoration(
                                color: s.primaryContainer,
                                shape: const CookieBorder(),
                              ),
                              child: Icon(
                                FluentIcons.arrow_upload_24_regular,
                                size: 36,
                                color: s.onPrimaryContainer,
                              ),
                            ),
                            const SizedBox(height: Gap.l),
                            Text(
                              online.isEmpty
                                  ? 'Conecta un dispositivo para enviar'
                                  : tr('Suelta para enviar a {}', [
                                      online.length == 1
                                          ? online.first.name
                                          : '…',
                                    ]),
                              style: Theme.of(context).textTheme.titleLarge,
                            ),
                          ],
                        ),
                      ),
                    ),
                  ),
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }
}
