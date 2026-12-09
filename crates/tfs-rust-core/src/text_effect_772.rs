//! Anonymous map text from moveuse rules: 7.72 `Text`/`TextEffect` actions
//! (`moveuse.cc` 922-944, `TextualEffect`), sent as `TALK_ANIMAL_LOW` with no speaker.

use tfs_rust_common::Position;
use tfs_rust_net::codec::wire::CreatureSayWire;

use crate::game_world::GameWorld;
use crate::idle_stimulus::TALKTYPE_MONSTER_SAY as TALK_ANIMAL_LOW;

impl GameWorld {
    /// `TextualEffect(Pos, Radius, Text)`: every player within `radius` squares sees the
    /// text; floors are crossed only for radius > 30, or radius > 7 above ground.
    pub(crate) fn text_effect_772(&mut self, text: &str, at: Position, radius: i32) {
        let r = radius.max(0) as u16;
        let viewers = self.spectator_players_in_box(at, r, r, true);
        for (conn, _viewer, viewer_pos) in viewers {
            let same = viewer_pos.z == at.z;
            let far = radius > 30 || (radius > 7 && viewer_pos.z <= 7 && at.z <= 7);
            if !(same || far) {
                continue;
            }
            let pkt = self.codec.encode_creature_say(
                0,
                &CreatureSayWire {
                    speaker_name: String::new(),
                    level: 0,
                    speak_type: TALK_ANIMAL_LOW,
                    pos: at,
                    text: text.into(),
                },
            );
            self.enqueue_outgoing(conn, pkt.into_bytes());
        }
    }
}
