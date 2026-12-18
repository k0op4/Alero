import 'dart:io' show Platform;

import 'package:flutter/material.dart' hide Icon, Text;
import 'package:flutter/services.dart' show Clipboard, ClipboardData;
import 'package:fluentui_system_icons/fluentui_system_icons.dart';

import '../hub.dart';
import '../native.dart';
import 'brand.dart';
import 'theme.dart';
import 'icon.dart';
import 'expressive.dart' show CookieBorder, Spring, motion;
import 'qollqe_motion.dart';
import '../l10n.dart';

/// Where the computer's Alero is downloaded from.
const pcDownloadUrl = 'https://github.com/k0op4/Alero/releases/latest';

/// The download link for the computer, on a phone: it is typed or opened on the computer, so it can be read,
/// sent to oneself or copied.
class PcDownload extends StatelessWidget {
  const PcDownload({super.key});

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.start,
    children: [
      SelectableText(
        pcDownloadUrl.substring('https://'.length),
        style: Theme.of(context).textTheme.titleSmall?.copyWith(
          color: Theme.of(context).colorScheme.primary,
        ),
      ),
      const SizedBox(height: Gap.s),
      Wrap(
        spacing: Gap.s,
        runSpacing: Gap.s,
        children: [
          FilledButton.tonalIcon(
            onPressed: () => Native.shareText(pcDownloadUrl),
            icon: const Icon(FluentIcons.share_24_regular, size: 18),
            label: const Text('Enviar enlace'),
          ),
          TextButton(
            onPressed: () async {
              await Clipboard.setData(
                const ClipboardData(text: pcDownloadUrl),
              );
              if (context.mounted) {
                ScaffoldMessenger.of(context)
                    .showSnackBar(const SnackBar(content: Text('Enlace copiado')));
              }
            },
            child: const Text('Copiar'),
          ),
          TextButton(
            onPressed: () => Native.openUrl(pcDownloadUrl),
            child: const Text('Abrir'),
          ),
        ],
      ),
    ],
  );
}

/// Explanations are visible before any button opens a system permission prompt.
class SetupScreen extends StatefulWidget {
  const SetupScreen(this.hub, {super.key, required this.onDone});
  final Hub hub;
  final void Function(bool pair) onDone;
  @override
  State<SetupScreen> createState() => _SetupScreenState();
}

class _SetupScreenState extends State<SetupScreen> {
  late final _name = TextEditingController(text: widget.hub.name);
  int _step = 0;
  final _scroll = ScrollController();
  bool _back = false;
  // _working: the main button's own action is running (it shows the spinner).
  bool _busy = false, _working = false, _startup = false;
  String? _error;
  // Kept so the message stays readable while its panel collapses.
  String? _lastError;

  // Permissions are granted in Android's own screens: read them again when Alero comes back.
  late final _life = AppLifecycleListener(
    onResume: () => widget.hub.checkPermissions(),
  );

  @override
  void initState() {
    super.initState();
    _life;
    widget.hub.checkPermissions();
    if (Native.pc) {
      _act(() async {
        _startup = await Native.startupEnabled();
      });
    }
  }

  @override
  void dispose() {
    _life.dispose();
    _name.dispose();
    _scroll.dispose();
    super.dispose();
  }

  Future<void> _act(Future<void> Function() action) async {
    if (_busy) return;
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      await action();
    } catch (_) {
      if (mounted) {
        _error = 'No se pudo completar. Puedes intentarlo desde Ajustes.';
      }
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  /// One permission: its card lights up and the icon turns into a check once Android granted it, so nothing is
  /// asked twice.
  Widget _permission(
    IconData icon,
    String title,
    String why,
    String action,
    Future<void> Function() onTap, {
    required bool ok,
  }) {
    final s = Theme.of(context).colorScheme;
    return Padding(
      padding: const EdgeInsets.only(top: Gap.m),
      child: AnimatedContainer(
        duration: QollqeMotion.micro(context, Fluent.d333),
        curve: Fluent.enter,
        padding: const EdgeInsets.all(Gap.l),
        decoration: BoxDecoration(
          color: Color.alphaBlend(
            s.primary.withValues(alpha: ok ? .08 : 0),
            s.surfaceContainerLow,
          ),
          borderRadius: BorderRadius.circular(Radii.card),
        ),
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Padding(
              padding: const EdgeInsets.only(right: Gap.m),
              child: AnimatedSwitcher(
                duration: motion(context, Spring.fast.settle),
                transitionBuilder: (c, a) => ScaleTransition(
                  scale: a.drive(CurveTween(curve: Spring.fast)),
                  child: c,
                ),
                child: Icon(
                  ok ? FluentIcons.checkmark_circle_24_regular : icon,
                  key: ValueKey(ok),
                  size: 24,
                  fill: ok ? 1 : 0,
                  color: ok ? s.primary : s.onSurfaceVariant,
                  semanticLabel: ok ? 'Concedido' : 'Sin conceder',
                ),
              ),
            ),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(title, style: Theme.of(context).textTheme.titleSmall),
                  const SizedBox(height: Gap.xs),
                  Text(why),
                  MotionFade(
                    start: true,
                    child: ok
                        ? Padding(
                            key: const ValueKey('ok'),
                            padding: const EdgeInsets.only(top: Gap.s),
                            child: Text(
                              'Concedido',
                              style: Theme.of(context).textTheme.labelLarge
                                  ?.copyWith(color: s.primary),
                            ),
                          )
                        : Padding(
                            key: const ValueKey('ask'),
                            padding: const EdgeInsets.only(top: Gap.s),
                            child: FilledButton.tonal(
                              onPressed: _busy ? null : () => _act(onTap),
                              child: Text(action),
                            ),
                          ),
                  ),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }

  /// The picture of each step: it pops in with a small turn; the welcome draws the mark.
  Widget _hero() {
    final s = Theme.of(context).colorScheme;
    return AnimatedSwitcher(
      duration: motion(context, Spring.spatial.settle),
      transitionBuilder: (c, a) => FadeTransition(
        opacity: a,
        child: ScaleTransition(
          scale: a.drive(
            Tween<double>(begin: .6, end: 1)
                .chain(CurveTween(curve: Spring.spatial)),
          ),
          child: RotationTransition(
            turns: a.drive(Tween<double>(begin: -.08, end: 0)),
            child: c,
          ),
        ),
      ),
      child: Container(
        key: ValueKey(_page),
        width: 96,
        height: 96,
        alignment: Alignment.center,
        decoration: ShapeDecoration(
          color: s.surfaceContainerLow,
          shape: const CookieBorder(),
        ),
        child: _page == 0
            ? const AleroIntro(size: 48)
            : Icon(
                switch (_page) {
                  1 => FluentIcons.laptop_24_regular,
                  2 => FluentIcons.shield_checkmark_24_regular,
                  _ => FluentIcons.qr_code_24_regular,
                },
                size: 40,
                color: s.primary,
              ),
      ),
    );
  }

  /// The rows of a step, each one rising a moment after the one above.
  List<Widget> _staggered(List<Widget> rows) => [
    for (final (i, row) in rows.indexed) QollqeMotion.reveal(context, i, row),
  ];

  /// One thin bar per step, filling as the setup advances; «Paso {} de {}» says the same to a screen reader.
  Widget _progress() => Padding(
    padding: const EdgeInsets.symmetric(horizontal: Gap.xl),
    child: ExcludeSemantics(
      child: Row(
        spacing: Gap.xs,
        children: [
          for (var i = 0; i <= _last; i++)
            Expanded(
              child: TweenValue(
                i <= _step ? 1 : 0,
                builder: (_, v) =>
                    LinearProgressIndicator(value: v, minHeight: 4),
              ),
            ),
        ],
      ),
    ),
  );

  Future<void> _next() async {
    if (_step == 0) await widget.hub.setName(_name.text);
    if (mounted) {
      _toTop();
      _back = false;
      _step++;
    }
  }

  Future<void> _forward() async {
    if (_step == _last && !isPhone) return widget.onDone(true);
    setState(() => _working = true);
    await _act(_step == _last ? _scan : _next);
    if (mounted) setState(() => _working = false);
  }

  /// The main button: full width on the phone, its label and icon fade to the next ones.
  Widget _main() {
    final (label, icon) = _step != _last
        ? (
            _page == 1 ? 'Ya lo instalé' : 'Continuar',
            FluentIcons.arrow_right_24_regular,
          )
        : isPhone
        ? ('Escanear código QR', FluentIcons.qr_code_24_regular)
        : ('Ir a Dispositivos', FluentIcons.arrow_right_24_regular);
    return SizedBox(
      width: isPhone ? double.infinity : null,
      child: FilledButton(
        onPressed: _busy || (_step == 0 && _name.text.trim().isEmpty)
            ? null
            : _forward,
        child: AnimatedSize(
          duration: motion(context, Spring.fast.settle),
          curve: Spring.fast,
          child: MotionFade(
            child: _working
                ? const SizedBox.square(
                    key: ValueKey('working'),
                    dimension: 18,
                    child: CircularProgressIndicator(strokeWidth: 2),
                  )
                : Row(
                    key: ValueKey(label),
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      Flexible(
                        child: Text(label, textAlign: TextAlign.center),
                      ),
                      const SizedBox(width: Gap.s),
                      Icon(icon, size: 18),
                    ],
                  ),
          ),
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: widget.hub,
    builder: (context, _) => _build(context),
  );

  /// The phone's extra step: Alero on the computer, without which there is nothing to connect to.
  int get _last => isPhone ? (_ios ? 2 : 3) : 2;

  /// iOS has the phone's steps without the Android permissions page.
  bool get _ios => Platform.isIOS;

  /// 0 welcome, 1 Alero on the computer (phone), 2 permissions or options, 3 pairing.
  int get _page => _ios
      ? (_step < 2 ? _step : 3)
      : isPhone || _step == 0
      ? _step
      : _step + 1;

  /// The pairing question and its errors belong to the app behind the setup: it is finished first.
  Future<void> _scan() async {
    final code = await Native.scanQr();
    if (code == null || code.isEmpty || !mounted) return;
    final hub = widget.hub;
    WidgetsBinding.instance.addPostFrameCallback((_) => hub.pairQr(code));
    widget.onDone(true);
  }

  void _toTop() {
    if (_scroll.hasClients) _scroll.jumpTo(0);
  }

  Widget _numbered(int n, String text) => Padding(
    padding: const EdgeInsets.only(top: Gap.m),
    child: Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        CircleAvatar(
          radius: 12,
          child: Text('$n', style: Theme.of(context).textTheme.labelMedium),
        ),
        const SizedBox(width: Gap.m),
        Expanded(child: Text(text)),
      ],
    ),
  );

  Widget _build(BuildContext context) {
    final hub = widget.hub;
    _lastError = _error ?? _lastError;
    return Scaffold(
      appBar: AppBar(
        title: const Text(
          'Configurar Alero',
          maxLines: 1,
          overflow: TextOverflow.ellipsis,
        ),
        actions: [
          TextButton(
            onPressed: _busy ? null : () => widget.onDone(false),
            child: const Text('Omitir'),
          ),
        ],
      ),
      body: SafeArea(
        child: Center(
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 640),
            // The buttons sit under the list, not in it: the next step is in sight however long the step is.
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                _progress(),
                Expanded(
                  child: ListView(
                    controller: _scroll,
                    padding: const EdgeInsets.all(Gap.xl),
                    children: [
                      Align(alignment: Alignment.centerLeft, child: _hero()),
                      const SizedBox(height: Gap.xl),
                      // Each step slides in sideways and its rows rise one after another.
                      AnimatedSwitcher(
                          duration: motion(
                            context,
                            const Duration(milliseconds: 250),
                          ),
                          switchInCurve: Curves.easeOutCubic,
                          switchOutCurve: Curves.easeInCubic,
                          layoutBuilder: (current, previous) => Stack(
                            fit: StackFit.passthrough,
                            alignment: Alignment.topLeft,
                            children: [...previous, ?current],
                          ),
                          transitionBuilder: (child, a) {
                            final entering = child.key == ValueKey(_step);
                            // Entering comes from the travel side; leaving goes out the other (shared axis X).
                            final dx = (entering != _back ? 1 : -1) * 28.0;
                            return FadeTransition(
                              opacity: a,
                              child: AnimatedBuilder(
                                animation: a,
                                builder: (_, c) => Transform.translate(
                                  offset: Offset((1 - a.value) * dx, 0),
                                  child: c,
                                ),
                                child: child,
                              ),
                            );
                          },
                          child: Column(
                            key: ValueKey(_step),
                            crossAxisAlignment: CrossAxisAlignment.start,
                            children: _staggered([
                              Text(
                                tr('Paso {} de {}', [_step + 1, _last + 1]),
                                style: Theme.of(context).textTheme.labelMedium
                                    ?.copyWith(
                                      color: Theme.of(context).colorScheme.primary,
                                    ),
                              ),
                              Text(switch (_page) {
                                0 => 'Bienvenido a Alero',
                                1 => 'Instala Alero en tu PC',
                                2 => 'Elige qué compartir',
                                _ => 'Conecta tus dispositivos',
                              }, style: Theme.of(context).textTheme.headlineSmall),
                              const SizedBox(height: Gap.m),
                              if (_page == 1) ...[
                                const Text(
                                  'Alero une tu teléfono con tu ordenador, así que necesita estar en los dos. Es gratis y sin cuentas.',
                                ),
                                _numbered(1, tx('En el PC, abre este enlace:')),
                                Padding(
                                  padding: const EdgeInsets.only(
                                    left: 24 + Gap.m,
                                    top: Gap.s,
                                  ),
                                  child: const PcDownload(),
                                ),
                                _numbered(
                                  2,
                                  tx('Descarga el instalador de Windows (.exe) o el paquete de Linux.'),
                                ),
                                _numbered(
                                  3,
                                  tx('Instálalo, ábrelo y vuelve aquí.'),
                                ),
                              ],
                              if (_page == 0) ...[
                                const Text(
                                  'Conecta tu teléfono y tu ordenador por Wi-Fi o USB. Tus archivos viajan directamente entre dispositivos emparejados.',
                                ),
                                const SizedBox(height: Gap.xl),
                                // Keep the label OUTSIDE the filled field. Flutter's floating
                                // label overlaid the default device name on both platforms,
                                // especially with Google Sans Flex and larger text scaling.
                                Text(
                                  'Nombre del dispositivo',
                                  style: Theme.of(context).textTheme.labelLarge,
                                ),
                                const SizedBox(height: Gap.s),
                                TextField(
                                  controller: _name,
                                  maxLength: 64,
                                  textAlignVertical: TextAlignVertical.center,
                                  textInputAction: TextInputAction.done,
                                  onChanged: (_) => setState(() {}),
                                  decoration: InputDecoration(
                                    counterText: '',
                                    hintText: tx('Escribe el nombre del equipo'),
                                    contentPadding: EdgeInsets.symmetric(
                                      horizontal: Gap.l,
                                      vertical: Gap.l,
                                    ),
                                  ),
                                ),
                                const SizedBox(height: Gap.s),
                                Text(
                                  'Así aparecerá en el otro equipo.',
                                  style: Theme.of(context).textTheme.bodySmall
                                      ?.copyWith(
                                        color: Theme.of(context)
                                            .colorScheme
                                            .onSurfaceVariant,
                                      ),
                                ),
                              ],
                              if (_page == 2 && isPhone) ...[
                                const Text(
                                  'Todo es opcional. Android te pedirá confirmar cada permiso; puedes cambiarlo después en Ajustes.',
                                ),
                                _permission(
                                  FluentIcons.alert_24_regular,
                                  'Avisos de Alero',
                                  'Para avisarte de transferencias y solicitudes de emparejamiento.',
                                  'Permitir avisos',
                                  Native.requestNotifications,
                                  ok: hub.notifPermission,
                                ),
                                _permission(
                                  FluentIcons.phone_24_regular,
                                  'Notificaciones del teléfono',
                                  'Muestra tus notificaciones y permite responder y controlar la música desde el PC.',
                                  'Revisar acceso',
                                  hub.openNotifAccess,
                                  ok: hub.notifAccess,
                                ),
                                _permission(
                                  FluentIcons.image_24_regular,
                                  'Fotos, vídeos y música',
                                  'Un ordenador emparejado podrá explorar y descargar los archivos que autorices.',
                                  'Elegir archivos compartidos',
                                  () => hub.setFilesAllowed(true),
                                  ok: hub.filesAllowed && hub.filesPermission,
                                ),
                                _permission(
                                  FluentIcons.folder_24_regular,
                                  'Todas las carpetas',
                                  'Comparte el almacenamiento común. Las carpetas privadas de otras apps siguen protegidas.',
                                  'Revisar acceso a carpetas',
                                  Native.requestAllFiles,
                                  ok: hub.allFiles,
                                ),
                                _permission(
                                  FluentIcons.apps_24_regular,
                                  'Instalar apps recibidas',
                                  'Abre el instalador al tocar un APK. Android seguirá pidiendo confirmar cada instalación.',
                                  'Revisar instalación de apps',
                                  Native.requestInstallPermission,
                                  ok: hub.installAllowed,
                                ),
                                _permission(
                                  FluentIcons.chat_24_regular,
                                  'Mensajes SMS',
                                  'Lee y envía tus SMS desde el ordenador. Incluye los nombres de tus contactos.',
                                  'Permitir mensajes',
                                  () => hub.setSmsAllowed(true),
                                  ok: hub.smsAllowed && hub.smsPermission,
                                ),
                                _permission(
                                  FluentIcons.call_24_regular,
                                  'Llamadas',
                                  'Contesta, cuelga y llama desde el ordenador; hablas por el teléfono.',
                                  'Permitir llamadas',
                                  () => hub.setCallsAllowed(true),
                                  ok: hub.callsAllowed && hub.callsPermission,
                                ),
                              ],
                              if (_page == 2 && !isPhone) ...[
                                const Text(
                                  'Solo los dispositivos emparejados pueden usar estas funciones. Puedes cambiarlas después en Ajustes.',
                                ),
                                SwitchListTile(
                                  contentPadding: EdgeInsets.zero,
                                  title: const Text('Permitir control remoto'),
                                  subtitle: const Text(
                                    'El teléfono podrá mover el ratón, escribir, controlar música y ver la pantalla.',
                                  ),
                                  value: hub.remoteAllow,
                                  onChanged: _busy
                                      ? null
                                      : (on) =>
                                            setState(() => hub.setRemoteAllow(on)),
                                ),
                                if (Native.pc)
                                  SwitchListTile(
                                    contentPadding: EdgeInsets.zero,
                                    title: const Text(
                                      'Abrir Alero al iniciar sesión',
                                    ),
                                    subtitle: const Text(
                                      'Inicia la app y su conexión al iniciar sesión.',
                                    ),
                                    value: _startup,
                                    onChanged: _busy
                                        ? null
                                        : (on) => _act(() async {
                                            await Native.setStartup(on);
                                            _startup = on;
                                          }),
                                  ),
                              ],
                              if (_page == 3 && isPhone) ...[
                                const Text(
                                  'El teléfono y el PC deben estar en la misma red Wi-Fi.',
                                ),
                                _numbered(1, tx('Abre Alero en el PC.')),
                                _numbered(
                                  2,
                                  tx('En el PC, entra en Dispositivos: verás un código QR.'),
                                ),
                                _numbered(
                                  3,
                                  tx('Pulsa «Escanear código QR» y confirma en el PC.'),
                                ),
                                if (_ios)
                                  const Text(
                                    'iOS te pedirá permiso para usar la red local: acéptalo.',
                                  ),
                              ],
                              if (_page == 3 && !isPhone)
                                const Text(
                                  'Abre Alero en el otro dispositivo y usa la misma red Wi-Fi o un cable USB. En Dispositivos, elige el equipo y comprueba el código en ambos.',
                                ),
                            ]),
                          ),
                        ),
                    ],
                  ),
                ),
                Padding(
                  padding: const EdgeInsets.fromLTRB(Gap.xl, Gap.s, Gap.xl, Gap.xl),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      ArcExpand(
                        expanded: _error != null,
                        child: Padding(
                          padding: const EdgeInsets.symmetric(vertical: Gap.m),
                          child: SizedBox(
                            width: double.infinity,
                            child: Text(
                              _lastError ?? '',
                              style: TextStyle(
                                color: Theme.of(context).colorScheme.error,
                              ),
                            ),
                          ),
                        ),
                      ),
                      Wrap(
                        alignment: isPhone
                            ? WrapAlignment.center
                            : WrapAlignment.start,
                        spacing: Gap.m,
                        runSpacing: Gap.s,
                        children: [
                          if (isPhone) _main(),
                          if (_step > 0)
                            TextButton(
                              onPressed: _busy
                                  ? null
                                  : () => setState(() {
                                      _toTop();
                                      _back = true;
                                      _step--;
                                    }),
                              child: const Text('Atrás'),
                            ),
                          if (!isPhone) _main(),
                          if (_step == _last && isPhone)
                            TextButton(
                              onPressed: () => widget.onDone(true),
                              child: const Text('Emparejar desde la lista'),
                            ),
                          if (_step == _last)
                            TextButton(
                              onPressed: () => widget.onDone(false),
                              child: const Text('Terminar sin emparejar'),
                            ),
                        ],
                      ),
                    ],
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
