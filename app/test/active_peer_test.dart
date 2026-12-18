import 'package:flutter_test/flutter_test.dart';
import 'package:pb_app/hub.dart';
import 'package:pb_app/remote.dart' show PeerInfo;
import 'package:pb_app/src/rust/api/engine.dart' as pb;
import 'package:pb_app/ui/home.dart';

pb.Peer pc(String id, {pb.PeerState state = pb.PeerState.connected}) =>
    pb.Peer(id: id, name: id, addr: '', state: state, trusted: true, detail: '');

void main() {
  test('Home acts on the picked device, and falls back when it is gone', () {
    final hub = Hub()..peers = [pc('win'), pc('deb')];
    expect(mainPeer(hub)?.id, 'win'); // nothing picked: first online
    hub.activePeerId = 'deb';
    expect(mainPeer(hub)?.id, 'deb');
    hub.peers = [pc('win')]; // the picked one was forgotten
    expect(mainPeer(hub)?.id, 'win');
  });

  test('the phone pages show the picked phone, not the first connected one', () {
    PeerInfo phone() => PeerInfo({'kind': 'phone'});
    final hub = Hub()
      ..peers = [pc('pixel'), pc('zte'), pc('deb')]
      ..info['pixel'] = phone()
      ..info['zte'] = phone()
      ..info['deb'] = PeerInfo({'kind': 'desktop'});
    expect(hub.activePhone?.id, 'pixel'); // nothing picked: the first connected phone
    hub.activePeerId = 'zte';
    expect(hub.activePhone?.id, 'zte'); // each device shows its own data
    hub.activePeerId = 'deb';
    expect(hub.activePhone, isNull); // a computer has no messages or photos: never the Pixel's
    hub.peers = [pc('pixel'), pc('zte', state: pb.PeerState.disconnected), pc('deb')];
    hub.activePeerId = 'zte';
    expect(hub.activePhone, isNull); // offline: not another phone's either
  });
}
