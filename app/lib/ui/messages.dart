import 'dart:async';

import 'package:flutter/material.dart' hide Icon, Text;
import 'package:flutter/services.dart';
import 'package:fluentui_system_icons/fluentui_system_icons.dart';

import '../batch.dart';
import '../chats.dart';
import '../convo.dart';
import '../hub.dart';
import '../remote.dart';
import '../sms_client.dart';
import '../src/rust/api/engine.dart' as pb;
import 'call_bar.dart';
import 'notifications.dart' show ago;
import 'phone_page.dart' show phoneSwap;
import 'qollqe_motion.dart';
import 'theme.dart';
import 'widgets.dart';
import 'icon.dart';
import '../l10n.dart';

class MessagesScreen extends StatefulWidget {
  const MessagesScreen(this.hub, {super.key});
  final Hub hub;

  @override
  State<MessagesScreen> createState() => _MessagesScreenState();
}

class _MessagesScreenState extends State<MessagesScreen> {
  Hub get hub => widget.hub;
  SmsClient get sms => hub.sms;
  String? _open;
  final _search = TextEditingController();

  String? _lastPhone;

  /// The connected phone; during a brief drop, the same phone while it stays paired, so the open chat and the
  /// text being typed survive a reconnection.
  pb.Peer? get _phone {
    final live = hub.activePhone;
    if (live != null) _lastPhone = live.id;
    final picked = hub.pickedPeer;
    return live ??
        hub.peers
            .where(
              (p) =>
                  p.trusted &&
                  p.id == _lastPhone &&
                  (picked == null || picked.id == p.id),
            )
            .firstOrNull;
  }

  @override
  void initState() {
    super.initState();
    // After this frame: starting notifies listeners (the shell's badge), which cannot happen mid-build.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _ensure();
    });
    hub.addListener(_ensure);
    sms.addListener(_look);
  }

  @override
  void dispose() {
    hub.removeListener(_ensure);
    sms.removeListener(_look);
    // The threads stay (the Mensajes counter reads them); only no conversation is open any more.
    sms.open = null;
    _search.dispose();
    super.dispose();
  }

  void _ensure() {
    final p = _phone;
    if (p != null && hub.info[p.id]?.sms == true) sms.start(p.id);
    _look();
  }

  /// What is on screen has been seen: the counter drops when a conversation is opened and while it stays open.
  void _look() {
    final open = _open;
    if (open == null || !hub.uiVisible) return;
    final id = _phone?.id;
    if (id == null) return;
    final c = Convo.inbox(hub, id).where((c) => c.key == open).firstOrNull;
    if (c == null || !c.unread) return;
    hub.seenConvo(id, chat: c.chat, thread: c.thread);
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([hub, sms]),
    builder: (context, _) {
      final t = Theme.of(context).textTheme;
      final phone = _phone;
      return SafeArea(
        child: Padding(
          padding: const EdgeInsets.fromLTRB(Gap.xxl, Gap.xl, Gap.xxl, Gap.xl),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Row(
                children: [
                  Expanded(
                    child: Semantics(
                      header: true,
                      child: Text('Mensajes', style: t.headlineMedium),
                    ),
                  ),
                  if (phone != null && hub.info[phone.id]?.calls == true)
                    SizeFade(
                      key: const ValueKey('dial'),
                      child: Padding(
                        padding: const EdgeInsets.only(right: Gap.s),
                        child: FilledButton.tonalIcon(
                          onPressed: () => dialDialog(context, hub, phone.id),
                          icon: const Icon(FluentIcons.dialpad_24_regular, size: 18),
                          label: const Text('Llamar'),
                        ),
                      ),
                    ),
                  if (phone != null && hub.unreadConvos > 0)
                    IconButton(
                      tooltip: tx('Marcar todo como leído'),
                      onPressed: () => hub.seenAllConvos(phone.id),
                      icon: const Icon(FluentIcons.mail_read_24_regular),
                    ),
                  if (phone != null && hub.info[phone.id]?.sms == true)
                    IconButton(
                      tooltip: tx('Actualizar'),
                      onPressed: sms.refresh,
                      icon: const Icon(FluentIcons.arrow_clockwise_24_regular),
                    ),
                ],
              ),
              const SizedBox(height: Gap.l),
              Expanded(
                child: phoneSwap(
                  context,
                  phone == null
                      ? const Align(
                          key: ValueKey('none'),
                          alignment: Alignment.topCenter,
                          child: EmptyState(
                            icon: FluentIcons.phone_24_regular,
                            title: 'Conecta un teléfono',
                            body: 'Aquí verás sus SMS, MMS y los chats de sus apps de mensajería.',
                          ),
                        )
                      : KeyedSubtree(
                          key: const ValueKey('inbox'),
                          child: _body(context, phone),
                        ),
                ),
              ),
            ],
          ),
        ),
      );
    },
  );

  Widget _body(BuildContext context, pb.Peer phone) {
    final s = Theme.of(context).colorScheme;
    final smsOn = hub.info[phone.id]?.sms == true;
    final all = Convo.inbox(hub, phone.id);
    final q = _search.text.trim();
    final list = q.isEmpty ? all : Convo.inbox(hub, phone.id, q);
    final open = all.where((c) => c.key == _open).firstOrNull;
    final notice = phone.state != pb.PeerState.connected
        ? 'El teléfono está sin conexión. Alero se reconecta solo.'
        : !smsOn
        ? 'Para ver los SMS, en el teléfono: Alero › Ajustes › Mensajes en el ordenador.'
        : switch (sms.error) {
            'no_permission' =>
              'Falta el permiso de SMS en el teléfono (Alero › Ajustes).',
            'offline' => 'El teléfono no responde.',
            null => null,
            _ => 'El teléfono no comparte sus SMS ahora mismo.',
          };
    return Card(
      clipBehavior: Clip.antiAlias,
      child: Row(
        children: [
          SizedBox(
            width: 340,
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Padding(
                  padding: const EdgeInsets.all(Gap.m),
                  child: TextField(
                    controller: _search,
                    onChanged: (_) => setState(() {}),
                    decoration: InputDecoration(
                      hintText: tx('Buscar conversaciones'),
                      prefixIcon: Icon(FluentIcons.search_24_regular),
                    ),
                  ),
                ),
                ArcExpand(
                  expanded: notice != null,
                  child: Padding(
                    padding: const EdgeInsets.fromLTRB(Gap.l, 0, Gap.l, Gap.s),
                    child: Text(
                      notice ?? '',
                      style: Theme.of(context).textTheme.bodySmall
                          ?.copyWith(color: s.onSurfaceVariant),
                    ),
                  ),
                ),
                // Unmounted once faded out: an indeterminate bar never stops drawing frames.
                MotionFade(
                  child: sms.loading && sms.threads.isEmpty
                      ? const LinearProgressIndicator(key: ValueKey('loading'))
                      : const SizedBox.shrink(key: ValueKey('idle')),
                ),
                Expanded(
                  child: phoneSwap(
                    context,
                    list.isEmpty
                        ? Center(
                            key: const ValueKey('empty'),
                            child: Text(
                              _search.text.isEmpty
                                  ? 'No hay conversaciones.'
                                  : 'Nada coincide con la búsqueda.',
                              style: TextStyle(color: s.onSurfaceVariant),
                            ),
                          )
                        : ListView.builder(
                            // Two lists overlap while switching: neither may grab the primary controller.
                            primary: false,
                            key: const ValueKey('list'),
                            padding: const EdgeInsets.symmetric(
                              horizontal: Gap.s,
                            ),
                            itemCount: list.length,
                            itemBuilder: (_, i) => QollqeMotion.reveal(
                              context,
                              i,
                              _ConvoRow(
                                hub,
                                list[i],
                                selected: list[i].key == _open,
                                key: ValueKey(list[i].key),
                                onTap: () {
                                  final th = list[i].thread;
                                  setState(() => _open = list[i].key);
                                  th != null
                                      ? sms.select(th.id)
                                      : sms.open = null;
                                  _look();
                                },
                              ),
                            ),
                          ),
                  ),
                ),
              ],
            ),
          ),
          VerticalDivider(width: 1, color: s.outlineVariant),
          Expanded(
            child: phoneSwap(
              context,
              open == null
                  ? const Center(
                      key: ValueKey('none'),
                      child: EmptyState(
                        card: false,
                        icon: FluentIcons.chat_multiple_24_regular,
                        title: 'Elige una conversación',
                        body: 'Los SMS y MMS vienen del teléfono; los chats de apps, de sus notificaciones.',
                      ),
                    )
                  : _Conversation(hub, phone.id, open, key: ValueKey(open.key)),
            ),
          ),
        ],
      ),
    );
  }
}

class _ConvoRow extends StatelessWidget {
  const _ConvoRow(
    this.hub,
    this.c, {
    super.key,
    required this.selected,
    required this.onTap,
  });
  final Hub hub;
  final Convo c;
  final bool selected;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final s = Theme.of(context).colorScheme;
    final t = Theme.of(context).textTheme;
    final icon = c.notif == null ? null : hub.appIcons[c.notif!.pkg];
    return Padding(
      padding: const EdgeInsets.only(bottom: 2),
      child: Material(
        color: selected ? s.secondaryContainer : Colors.transparent,
        borderRadius: BorderRadius.circular(Radii.tile),
        child: QollqePress(
          radius: Radii.tile,
          onTap: onTap,
          child: Padding(
            padding: const EdgeInsets.all(Gap.m),
            child: Row(
              children: [
                CircleAvatar(
                  radius: 20,
                  backgroundColor: s.tertiaryContainer,
                  foregroundColor: s.onTertiaryContainer,
                  backgroundImage: icon == null ? null : MemoryImage(icon),
                  child: icon != null
                      ? null
                      : c.thread?.group == true
                      ? const Icon(FluentIcons.people_24_regular, size: 20)
                      : Text(
                          c.title.isEmpty ? '#' : c.title.characters.first,
                          style: t.titleMedium?.copyWith(
                            color: s.onTertiaryContainer,
                          ),
                        ),
                ),
                const SizedBox(width: Gap.m),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Row(
                        children: [
                          Expanded(
                            child: Text(
                              c.title,
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                              style: c.unread
                                  ? t.titleSmall
                                  : weight(t.titleSmall, 500),
                            ),
                          ),
                          Text(
                            ago(c.time),
                            style: t.labelSmall?.copyWith(
                              color: s.onSurfaceVariant,
                            ),
                          ),
                        ],
                      ),
                      Row(
                        children: [
                          Expanded(
                            child: Text(
                              '${c.source} · ${c.snippet}',
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                              style: t.bodySmall?.copyWith(
                                color: c.unread
                                    ? s.onSurface
                                    : s.onSurfaceVariant,
                              ),
                            ),
                          ),
                          // The rows the counter counts.
                          if (c.unread)
                            Padding(
                              padding: const EdgeInsets.only(left: Gap.s),
                              child: Semantics(
                                label: tx('Sin leer'),
                                child: Badge(
                                  backgroundColor: s.primary,
                                  smallSize: 9,
                                ),
                              ),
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

/// The open conversation: its messages as bubbles and a field to answer.
class _Conversation extends StatefulWidget {
  const _Conversation(this.hub, this.peerId, this.c, {super.key});
  final Hub hub;
  final String peerId;
  final Convo c;

  @override
  State<_Conversation> createState() => _ConversationState();
}

class _ConversationState extends State<_Conversation> {
  final _text = TextEditingController();
  bool _sending = false;
  String? _status;

  /// The files being handed to this conversation.
  Batch? _files;
  Convo get c => widget.c;

  @override
  void dispose() {
    _text.dispose();
    super.dispose();
  }

  /// Why this conversation cannot be answered from here, or null.
  String? get _blocked {
    if (c.thread?.group == true) {
      return 'Los grupos se responden en el teléfono: Android solo deja enviar MMS a la app de mensajes predeterminada.';
    }
    if (c.notif != null) {
      final active =
          widget.hub.notifs[widget.peerId]?.any(
            (n) => n.key == c.notif!.key && n.replyable,
          ) ??
          false;
      if (!active) {
        return 'La notificación ya no permite responder. Puedes seguir leyendo lo disponible.';
      }
    }
    return null;
  }

  /// The chat's notification, when its answer takes files.
  PhoneNotif? get _takesFiles {
    final key = c.notif?.key;
    for (final n in widget.hub.notifs[widget.peerId] ?? const <PhoneNotif>[]) {
      if (n.key == key && n.files.isNotEmpty) return n;
    }
    return null;
  }

  Future<void> _attach(PhoneNotif chat) async {
    final b = await widget.hub.attach(widget.peerId, c.title, chat);
    if (b == null || !mounted) return;
    setState(() {
      _files = b;
      _status = null;
    });
  }

  /// What is going on with the files: on their way to the phone, then what the phone could do with them.
  String? get _fileStatus {
    final b = _files;
    if (b == null) return null;
    if (!b.closed) {
      return tr('Pasando al teléfono para {}… {} %', [
        c.title,
        (b.progress * 100).round(),
      ]);
    }
    if (b.okCount == 0) return b.ended.values.lastOrNull?.error;
    final how = [
      for (final e in b.ended.values)
        if (e.ok) widget.hub.attachResult[e.x.id],
    ];
    if (how.contains('failed')) {
      return tr('El teléfono recibió el archivo, pero no pudo abrir {}.', [
        c.source,
      ]);
    }
    if (how.contains('notice')) {
      return tr(
        'Listo en el teléfono: toca el aviso de Alero para adjuntarlo en {} y pulsa enviar.',
        [c.source],
      );
    }
    if (how.contains('opened')) {
      return tr(
        'Se abrió {} en el teléfono con el archivo: pulsa enviar allí.',
        [c.source],
      );
    }
    return how.contains(null)
        ? 'El teléfono prepara el archivo…'
        : tr('Enviado por {}.', [c.source]);
  }

  Future<void> _send() async {
    final text = _text.text;
    if (_sending || text.trim().isEmpty || _blocked != null) return;
    setState(() {
      _sending = true;
      _files = null;
      _status = 'Enviando…';
    });
    try {
      if (c.thread != null) {
        await widget.hub.sms.send(c.thread!.id, text);
        _status = null;
      } else {
        await widget.hub.replyNotif(widget.peerId, c.notif!.key, text);
        _status = tr('Android entregó la respuesta a {}.', [c.source]);
      }
      _text.clear();
    } on TimeoutException {
      _status = 'Sin confirmación del teléfono. Comprueba la conversación antes de repetir.';
    } on StateError catch (e) {
      _status = e.message;
    } catch (_) {
      _status = 'No se pudo enviar.';
    }
    if (mounted) setState(() => _sending = false);
  }

  @override
  Widget build(BuildContext context) {
    final s = Theme.of(context).colorScheme;
    final t = Theme.of(context).textTheme;
    final List<ChatMsg>? msgs = c.thread != null
        ? widget.hub.sms.messagesOf(c.thread!.id)
        : c.chat!.messages;
    final visibleMsgs = msgs ?? const <ChatMsg>[];
    final status = _status ?? _fileStatus;
    // A chat app names group conversations apart from the sender (title).
    final n = c.notif;
    final group =
        c.thread?.group == true ||
        (n != null && n.conversation.isNotEmpty && n.conversation != n.title);
    final blocked = _blocked;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(Gap.xl, Gap.l, Gap.xl, Gap.s),
          child: Row(
            children: [
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(c.title, style: t.titleLarge),
                    Text(
                      c.thread != null
                          ? c.thread!.addresses.join(', ')
                          : tr(
                              '{} · solo los últimos mensajes de la notificación',
                              [c.source],
                            ),
                      style: t.bodySmall?.copyWith(color: s.onSurfaceVariant),
                    ),
                  ],
                ),
              ),
              if (c.thread != null &&
                  !c.thread!.group &&
                  widget.hub.info[widget.peerId]?.calls == true)
                IconButton.filledTonal(
                  tooltip: tr('Llamar a {}', [c.title]),
                  onPressed: () => dialDialog(
                    context,
                    widget.hub,
                    widget.peerId,
                    c.thread!.addresses.first,
                  ),
                  icon: const Icon(FluentIcons.call_24_regular),
                ),
            ],
          ),
        ),
        Divider(color: s.outlineVariant),
        Expanded(
          child: phoneSwap(
            context,
            msgs == null
                ? const Center(
                    key: ValueKey('loading'),
                    child: CircularProgressIndicator(),
                  )
                : ListView.builder(
                    primary: false,
                    key: const ValueKey('messages'),
                    reverse: true,
                    padding: const EdgeInsets.all(Gap.l),
                    itemCount: visibleMsgs.length,
                    // Newest at the bottom (the list starts there). Keyed by message, with no entrance by position:
                    // a new one changes every other one's position.
                    findChildIndexCallback: (k) {
                      final at = visibleMsgs.indexWhere(
                        (m) => ValueKey(_bubbleKey(m)) == k,
                      );
                      return at < 0 ? null : visibleMsgs.length - 1 - at;
                    },
                    itemBuilder: (_, i) {
                      final m = visibleMsgs[visibleMsgs.length - 1 - i];
                      return _Bubble(
                        m,
                        showSender: group,
                        key: ValueKey(_bubbleKey(m)),
                      );
                    },
                  ),
          ),
        ),
        Padding(
          padding: const EdgeInsets.fromLTRB(Gap.l, Gap.s, Gap.l, Gap.l),
          child: phoneSwap(
            context,
            blocked != null
                ? Text(
                    blocked,
                    key: ValueKey(blocked),
                    style: t.bodySmall?.copyWith(color: s.onSurfaceVariant),
                  )
                : Column(
                    key: const ValueKey('composer'),
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      Row(
                        crossAxisAlignment: CrossAxisAlignment.end,
                        children: [
                          if (_takesFiles case final chat?) ...[
                            IconButton(
                              tooltip: tx('Adjuntar archivo'),
                              onPressed: _sending ? null : () => _attach(chat),
                              icon: const Icon(FluentIcons.attach_24_regular),
                            ),
                            const SizedBox(width: Gap.xs),
                          ],
                          Expanded(
                            // Enter sends; Shift+Enter is a line break.
                            child: CallbackShortcuts(
                              bindings: {
                                const SingleActivator(LogicalKeyboardKey.enter):
                                    _send,
                                const SingleActivator(
                                  LogicalKeyboardKey.numpadEnter,
                                ): _send,
                              },
                              child: TextField(
                                controller: _text,
                                readOnly: _sending,
                                minLines: 1,
                                maxLines: 5,
                                keyboardType: TextInputType.multiline,
                                onChanged: (_) => setState(() {}),
                                decoration: InputDecoration(
                                  hintText: c.thread != null
                                      ? 'SMS'
                                      : tr('Responder en {}', [c.source]),
                                ),
                              ),
                            ),
                          ),
                          const SizedBox(width: Gap.s),
                          IconButton.filled(
                            style: IconButton.styleFrom(
                              foregroundColor: Theme.of(context)
                                  .colorScheme
                                  .onPrimary,
                            ),
                            tooltip: tx('Enviar'),
                            onPressed: _sending || _text.text.trim().isEmpty
                                ? null
                                : _send,
                            icon: const Icon(FluentIcons.send_24_regular),
                          ),
                        ],
                      ),
                      ArcExpand(
                        expanded: status != null,
                        child: Padding(
                          padding: const EdgeInsets.only(top: Gap.xs),
                          child: Semantics(
                            liveRegion: true,
                            child: Text(status ?? '', style: t.bodySmall),
                          ),
                        ),
                      ),
                    ],
                  ),
          ),
        ),
      ],
    );
  }
}

String _bubbleKey(ChatMsg m) => m.id.isNotEmpty ? m.id : '${m.out}${msgKey(m)}';

class _Bubble extends StatelessWidget {
  const _Bubble(this.m, {super.key, required this.showSender});
  final ChatMsg m;
  final bool showSender;

  @override
  Widget build(BuildContext context) {
    final s = Theme.of(context).colorScheme;
    final t = Theme.of(context).textTheme;
    final fg = m.out ? s.onPrimary : s.onSurface;
    // Expressive: the corner toward the sender stays tight, the others round.
    const r = Radius.circular(20), tight = Radius.circular(6);
    return Align(
      alignment: m.out ? Alignment.centerRight : Alignment.centerLeft,
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 480),
        child: Container(
          margin: const EdgeInsets.symmetric(vertical: 3),
          padding: const EdgeInsets.symmetric(
            horizontal: Gap.l,
            vertical: Gap.s + 2,
          ),
          decoration: BoxDecoration(
            color: m.failed
                ? s.errorContainer
                : m.out
                ? s.primary
                : s.surfaceContainerHighest,
            borderRadius: BorderRadius.only(
              topLeft: r,
              topRight: r,
              bottomLeft: m.out ? r : tight,
              bottomRight: m.out ? tight : r,
            ),
          ),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              if (showSender && !m.out && m.sender.isNotEmpty)
                Text(
                  m.sender,
                  style: t.labelMedium?.copyWith(color: s.tertiary),
                ),
              if (m.body.isNotEmpty)
                SelectableText(
                  m.body,
                  style: t.bodyMedium?.copyWith(color: fg),
                ),
              if (m.media > 0)
                Text(
                  tr('{} (en el teléfono)', [
                    m.media == 1
                        ? tx('Un adjunto')
                        : tr('{} adjuntos', [m.media]),
                  ]),
                  style: t.bodySmall?.copyWith(
                    color: fg,
                    fontStyle: FontStyle.italic,
                  ),
                ),
              Text(
                '${m.failed ? 'No enviado · ' : ''}${ago(m.time)}',
                style: t.labelSmall?.copyWith(color: fg.withValues(alpha: 0.7)),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
