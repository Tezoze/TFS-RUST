//! The client packet parser must reject garbage with an error, never panic, for every
//! supported protocol version. Random bytes from a fixed seed, so a failure reproduces.

use tfs_rust_common::ProtocolVersion;
use tfs_rust_net::NetworkMessage;
use tfs_rust_net::game_parse::parse_game_packet;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

#[test]
fn random_packets_parse_or_fail_without_a_panic() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let mut parsed = 0u32;
    for version in [
        ProtocolVersion::V772,
        ProtocolVersion::V800,
        ProtocolVersion::V1098,
    ] {
        // Every opcode with every short length, then long random bodies.
        for opcode in 0..=255u8 {
            for len in 0..48usize {
                for _ in 0..8 {
                    let mut bytes = vec![opcode];
                    for _ in 0..len {
                        // Bias to small values so length prefixes often fit the body.
                        let b = rng.next();
                        bytes.push(if b & 0x300 == 0 {
                            (b & 7) as u8
                        } else {
                            b as u8
                        });
                    }
                    let mut msg = NetworkMessage::from_bytes(&bytes);
                    if parse_game_packet(&mut msg, version).is_ok() {
                        parsed += 1;
                    }
                }
            }
        }
        for _ in 0..20_000 {
            let len = (rng.next() % 600) as usize;
            let bytes: Vec<u8> = (0..len).map(|_| rng.next() as u8).collect();
            let mut msg = NetworkMessage::from_bytes(&bytes);
            if parse_game_packet(&mut msg, version).is_ok() {
                parsed += 1;
            }
        }
    }
    // Sanity: the generator does reach the success paths too.
    assert!(parsed > 1_000, "only {parsed} random packets parsed");
}
