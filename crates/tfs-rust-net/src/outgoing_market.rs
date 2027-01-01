//! What the server sends for the Market of 10.98 (TFS `ProtocolGame::sendMarket*`).
//!
//! Read off the original client: 0xF6 at 0x438160, 0xF7 at 0x438360, 0xF8 at 0x438510 and
//! 0xF9 at 0x438a30.

use crate::message::NetworkMessage;

/// 0xF9 answers with this instead of an item for the player's own offers.
pub const MARKET_OWN_OFFERS: u16 = 0xFFFE;
/// The same for the player's history.
pub const MARKET_OWN_HISTORY: u16 = 0xFFFF;

/// One offer in 0xF9. Which of the optional parts are there goes by the request.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MarketOfferWire {
    /// When it ends, and with `counter` the offer's name.
    pub ends: u32,
    pub counter: u16,
    /// Own offers and history.
    pub item: Option<u16>,
    pub amount: u16,
    pub price: u32,
    /// The offers for an item.
    pub player_name: Option<String>,
    /// History.
    pub state: Option<u8>,
}

/// The trades of one day in 0xF8.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MarketDayWire {
    pub transactions: u32,
    pub total: u32,
    pub highest: u32,
    pub lowest: u32,
}

/// 0xF6: opens the window, or brings an open one up to date.
pub fn send_market_enter(balance: u64, active_offers: u8, goods: &[(u16, u16)]) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0xF6);
    m.write_u64(balance);
    m.write_u8(active_offers);
    let n = goods.len().min(usize::from(u16::MAX));
    m.write_u16(n as u16);
    for &(ware, count) in &goods[..n] {
        m.write_u16(ware);
        m.write_u16(count);
    }
    m
}

/// 0xF7: closes the window.
pub fn send_market_leave() -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0xF7);
    m
}

/// 0xF8: the 15 lines about an item (empty ones are not shown), then the offers to buy and
/// those to sell that were taken, by day.
pub fn send_market_detail(
    item: u16,
    lines: &[String; 15],
    days: [&[MarketDayWire]; 2],
) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0xF8);
    m.write_u16(item);
    for line in lines {
        m.write_string(line);
    }
    for side in days {
        let n = side.len().min(usize::from(u8::MAX));
        m.write_u8(n as u8);
        for day in &side[..n] {
            m.write_u32(day.transactions);
            m.write_u32(day.total);
            m.write_u32(day.highest);
            m.write_u32(day.lowest);
        }
    }
    m
}

/// 0xF9: the offers to buy, then those to sell. `request` is the item,
/// [`MARKET_OWN_OFFERS`] or [`MARKET_OWN_HISTORY`].
pub fn send_market_browse(
    request: u16,
    buy: &[MarketOfferWire],
    sell: &[MarketOfferWire],
) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0xF9);
    m.write_u16(request);
    for side in [buy, sell] {
        m.write_u32(side.len() as u32);
        for o in side {
            m.write_u32(o.ends);
            m.write_u16(o.counter);
            if let Some(item) = o.item {
                m.write_u16(item);
            }
            m.write_u16(o.amount);
            m.write_u32(o.price);
            if let Some(name) = &o.player_name {
                m.write_string(name);
            }
            if let Some(state) = o.state {
                m.write_u8(state);
            }
        }
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_parts_of_an_offer_go_by_the_request() {
        let offer = MarketOfferWire {
            ends: 1,
            counter: 2,
            amount: 3,
            price: 4,
            ..Default::default()
        };
        let named = MarketOfferWire {
            player_name: Some("Ab".into()),
            ..offer
        };
        assert_eq!(
            send_market_browse(3288, &[named], &[]).as_bytes(),
            [
                0xF9, 0xD8, 0x0C, 1, 0, 0, 0, 1, 0, 0, 0, 2, 0, 3, 0, 4, 0, 0, 0, 2, 0, b'A', b'b',
                0, 0, 0, 0
            ]
        );
        let ended = MarketOfferWire {
            item: Some(5),
            state: Some(3),
            ..offer
        };
        assert_eq!(
            send_market_browse(MARKET_OWN_HISTORY, &[], &[ended]).as_bytes(),
            [
                0xF9, 0xFF, 0xFF, 0, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 2, 0, 5, 0, 3, 0, 4, 0, 0, 0,
                3
            ]
        );
    }
}
