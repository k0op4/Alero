import 'dart:math' as math;

import 'hub.dart' show Ended, Xfer;

/// Files that travel together: everything sent to (or received from) one device in one go. It is over when all of
/// them are, never when the first one is; the dialogs, the toasts and the progress bars talk about the batch.
class Batch {
  Batch(
    this.peerId,
    this.peerName, {
    required this.incoming,
    this.quiet = false,
    this.expected = 0,
  });

  /// Several batches seen as one: what came while their window was open.
  factory Batch.joined(List<Batch> all) {
    if (all.length == 1) return all.single;
    final b = Batch(
      all.last.peerId,
      all.last.peerName,
      incoming: all.last.incoming,
      expected: all.fold(0, (n, o) => n + o.total),
    )..closed = all.every((o) => o.closed);
    for (final o in all) {
      b.files.addAll(o.files);
      b.ended.addAll(o.ended);
    }
    return b;
  }
  final String peerId;
  String peerName;
  final bool incoming;

  /// Files the app asked for itself (explorer downloads, an attachment of a chat): no dialog.
  final bool quiet;

  /// How many files are known to be coming. Only the sender knows; a receiver learns as they start.
  int expected;
  final files = <String, Xfer>{};
  final ended = <String, Ended>{};
  bool closed = false;

  int get total => math.max(expected, files.length);
  int get okCount => ended.values.where((e) => e.ok).length;
  Iterable<Xfer> get running =>
      files.values.where((x) => !ended.containsKey(x.id));

  /// Nothing moves and nothing known is missing.
  bool get idle => ended.length >= total;

  int get bytes => files.values.fold(0, (n, x) => n + x.size);
  int get bytesDone => files.values.fold(
    0,
    (n, x) => n + (ended.containsKey(x.id) ? x.size : math.min(x.done, x.size)),
  );
  int get rate => running.fold(0, (n, x) => n + x.rate);

  /// 0..1 of the whole batch. Files that have not started yet count as average ones.
  double get progress {
    if (total == 0) return 0;
    if (idle) return 1;
    if (files.isEmpty) return 0;
    final started = bytes == 0
        ? ended.length / files.length
        : bytesDone / bytes;
    return (started * files.length / total).clamp(0.0, 1.0);
  }
}
