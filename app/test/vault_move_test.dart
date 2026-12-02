import 'package:flutter_test/flutter_test.dart';
import 'package:pb_app/vault.dart';

void main() {
  /// Moves [items]; what was erased, in order.
  Future<(List<String>, List<String>, List<String>, int)> run(
    List<String> items, {
    Set<String> cannotKeep = const {},
    Set<String> notWhole = const {},
    Set<String> checkThrows = const {},
    Set<String> stays = const {},
    bool eraseThrows = false,
  }) async {
    final erased = <String>[];
    final r = await moveIn<String, String>(
      items,
      keep: (i) async => cannotKeep.contains(i) ? throw StateError(i) : 'e$i',
      check: (i, _) async =>
          checkThrows.contains(i) ? throw StateError(i) : !notWhole.contains(i),
      erase: (all) async {
        if (eraseThrows) throw StateError('erase');
        erased.addAll(all);
        return [
          for (final e in all)
            if (stays.contains(e.substring(1))) e,
        ];
      },
    );
    return (erased, r.failed, r.kept, r.moved);
  }

  test('only originals whose copy was kept and proven whole are erased', () async {
    final (erased, failed, kept, moved) = await run(
      ['a', 'b', 'c', 'd'],
      cannotKeep: {'b'},
      notWhole: {'c'},
      checkThrows: {'d'},
    );
    expect(erased, ['ea']);
    expect(failed, ['b']);
    expect(kept, ['c', 'd']);
    expect(moved, 1);
  });

  test('an original that could not be erased is said, never counted as moved', () async {
    final (_, _, kept, moved) = await run(['a', 'b'], stays: {'b'});
    expect([kept, moved], [['b'], 1]);
    final (erased, _, all, none) = await run(['a', 'b'], eraseThrows: true);
    expect([erased, all, none], [<String>[], ['a', 'b'], 0]);
  });

  test('nothing proven: nothing is even asked to be erased', () async {
    final (erased, _, kept, _) = await run(['a'], notWhole: {'a'}, eraseThrows: true);
    expect([erased, kept], [<String>[], ['a']]);
  });

  test('a blob record keeps what its contents need, and a file of before still opens', () {
    final e = VaultEntry(
      id: '0123456789abcdefghijklmN',
      name: 'v.mp4',
      kind: 'blob',
      data: 'AQID',
      created: DateTime.utc(2026, 12, 1),
      size: 5000000000,
      sha: 'BAUG',
      mime: 'video/mp4',
      thumb: 'BwgJ',
    );
    final r = VaultEntry.fromMap(e.id, e.toMap());
    expect([r.size, r.sha, r.mime, r.thumb, r.key], [e.size, e.sha, e.mime, e.thumb, [1, 2, 3]]);
    expect((r.isVideo, r.isPicture, r.bytes), (true, false, 5000000000));
    final old = VaultEntry.fromMap(e.id, {
      'kind': 'file',
      'name': 'foto.jpg',
      'data': 'AQID',
      'created': '2026-11-05T00:00:00Z',
    });
    expect([old.isPicture, old.isBlob, old.fileBytes], [true, false, [1, 2, 3]]);
  });
}
