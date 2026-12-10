//! Blessing names shared by the 772 quest flags and the later bitfield.
//!
//! Corpus: `TPlayer::Death` counts `GetQuestValue(101..105)` (`crplayer.cc:343-348`).
//! Announcer names: `moveuse.cc:1914-1936`. Quest 199 is Kawill's gate, not a blessing.
//! Later codecs store the same five, plus twist, as bits 0–5.

/// One blessing. Bit order is shielding, embrace, suns, spark, solitude, twist.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Blessing {
    Shielding,
    Embrace,
    Suns,
    Spark,
    Solitude,
    Twist,
}

impl Blessing {
    pub const ALL: [Self; 6] = [
        Self::Shielding,
        Self::Embrace,
        Self::Suns,
        Self::Spark,
        Self::Solitude,
        Self::Twist,
    ];

    /// The five blessings death loss counts. Twist is not one of them.
    pub const COUNTED: [Self; 5] = [
        Self::Shielding,
        Self::Embrace,
        Self::Suns,
        Self::Spark,
        Self::Solitude,
    ];

    pub fn word(self) -> &'static str {
        match self {
            Self::Shielding => "shielding",
            Self::Embrace => "embrace",
            Self::Suns => "suns",
            Self::Spark => "spark",
            Self::Solitude => "solitude",
            Self::Twist => "twist",
        }
    }

    /// 1-based index. `1` is shielding.
    pub fn index(self) -> i32 {
        self.bit() as i32 + 1
    }

    pub fn bit(self) -> u32 {
        match self {
            Self::Shielding => 0,
            Self::Embrace => 1,
            Self::Suns => 2,
            Self::Spark => 3,
            Self::Solitude => 4,
            Self::Twist => 5,
        }
    }

    pub fn mask(self) -> i8 {
        1i8.wrapping_shl(self.bit())
    }

    /// 772 quest id. Twist has none. Quest 199 is not a blessing.
    pub fn quest_id(self) -> Option<u32> {
        match self {
            Self::Solitude => Some(101),
            Self::Spark => Some(102),
            Self::Suns => Some(103),
            Self::Shielding => Some(104),
            Self::Embrace => Some(105),
            Self::Twist => None,
        }
    }

    pub fn from_word(word: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|blessing| blessing.word().eq_ignore_ascii_case(word))
    }

    pub fn from_index(index: i32) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|blessing| blessing.index() == index)
    }

    pub fn from_quest(storage_id: u32) -> Option<Self> {
        Self::COUNTED
            .into_iter()
            .find(|blessing| blessing.quest_id() == Some(storage_id))
    }
}
