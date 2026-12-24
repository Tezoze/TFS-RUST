//! Creature and item light, mixed as 7.72 `GetCreatureLight` does (`info.cc:1218-1286`).

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LightInfo {
    pub level: u8,
    pub color: u8,
}

/// Several lights seen as one: the highest level, and the strongest red, green and blue.
/// A light's red is its level times the red digit of its colour, `red * 36 + green * 6 + blue`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LightMix {
    pub level: u8,
    rgb: [u16; 3],
}

impl LightMix {
    #[must_use]
    pub fn with(self, light: LightInfo) -> Self {
        let digits = [light.color / 36, light.color % 36 / 6, light.color % 6];
        Self {
            level: self.level.max(light.level),
            rgb: std::array::from_fn(|i| {
                self.rgb[i].max(u16::from(digits[i]) * u16::from(light.level))
            }),
        }
    }

    /// The light to show. Every channel is divided by the highest level, rounded down.
    pub fn info(self) -> LightInfo {
        let Self { level, rgb } = self;
        if level == 0 {
            return LightInfo::default();
        }
        let color = rgb
            .into_iter()
            .fold(0, |color, channel| color * 6 + channel / u16::from(level));
        LightInfo {
            level,
            color: u8::try_from(color).unwrap_or(u8::MAX),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{LightInfo, LightMix};

    fn mix(lights: &[(u8, u8)]) -> (u8, u8) {
        let mixed = lights
            .iter()
            .fold(LightMix::default(), |mix, &(level, color)| {
                mix.with(LightInfo { level, color })
            })
            .info();
        (mixed.level, mixed.color)
    }

    #[test]
    fn one_light_keeps_its_colour() {
        for color in 0..216 {
            assert_eq!(mix(&[(7, color)]), (7, color));
        }
        assert_eq!(mix(&[]), (0, 0));
        assert_eq!(mix(&[(0, 215)]), (0, 0));
    }

    /// The first two were seen on the original server (`light_blend_items`,
    /// `light_blend_spell`).
    #[test]
    fn lights_mix_by_channel_in_any_order() {
        const TORCH: (u8, u8) = (7, 206);
        const STARLIGHT: (u8, u8) = (6, 29);
        for (lights, seen) in [
            ([TORCH, STARLIGHT], (7, 208)),
            ([(2, 23), (2, 26)], (2, 29)),
            // The light spell is white: it brings out the torch's weak blue.
            ([(6, 215), TORCH], (7, 208)),
            // A dim white rune changes nothing next to a torch.
            ([TORCH, (2, 215)], TORCH),
        ] {
            assert_eq!(mix(&lights), seen);
            assert_eq!(mix(&[lights[1], lights[0]]), seen);
        }
    }
}
