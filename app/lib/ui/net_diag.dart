import 'package:flutter/material.dart' hide Icon, Text;
import 'package:fluentui_system_icons/fluentui_system_icons.dart';

import '../hub.dart';
import '../net_check.dart';
import 'theme.dart';
import 'icon.dart';
import 'expressive.dart';
import '../l10n.dart';

/// "Diagnóstico de red": runs the quick checks and lists each with a pass/fail mark and a fix when it fails.
void showNetDiag(BuildContext context, Hub hub) => showAleroDialog<void>(
  context: context,
  builder: (ctx) {
    final s = Theme.of(ctx).colorScheme;
    return AlertDialog(
      title: const Text('Diagnóstico de red'),
      content: SizedBox(
        width: 420,
        child: FutureBuilder<List<NetCheck>>(
          future: runNetChecks(hub.diagnostics, hub.peers),
          builder: (_, snap) {
            if (!snap.hasData) {
              return const Padding(
                padding: EdgeInsets.all(Gap.l),
                child: Center(child: CircularProgressIndicator()),
              );
            }
            return SingleChildScrollView(
              child: Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  for (final c in snap.data!)
                    Padding(
                      padding: const EdgeInsets.only(bottom: Gap.m),
                      child: Row(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Icon(
                            c.ok
                                ? FluentIcons.checkmark_circle_24_filled
                                : FluentIcons.dismiss_circle_24_filled,
                            size: 20,
                            color: c.ok ? s.primary : s.error,
                          ),
                          const SizedBox(width: Gap.s),
                          Expanded(
                            child: Column(
                              crossAxisAlignment: CrossAxisAlignment.start,
                              children: [
                                Text(c.title),
                                if (!c.ok)
                                  Text(
                                    c.hint,
                                    style: Theme.of(ctx).textTheme.bodySmall?.copyWith(
                                      color: s.onSurfaceVariant,
                                    ),
                                  ),
                              ],
                            ),
                          ),
                        ],
                      ),
                    ),
                ],
              ),
            );
          },
        ),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(ctx),
          child: const Text('Cerrar'),
        ),
      ],
    );
  },
);
