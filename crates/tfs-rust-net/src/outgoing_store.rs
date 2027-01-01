//! What the server sends for the Store of 10.98.
//!
//! Read off the original client: 0xDF, 0xE0 at 0x43bbc0, 0xE1 at 0x43b950, 0xFB at 0x439230,
//! 0xFC at 0x43a1e0, 0xFD at 0x43af60 and 0xFE at 0x43b360.

use tfs_rust_common::store::{CoinBalance, CoinEntry};

use crate::message::NetworkMessage;

/// 0xE0: what went wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum StoreError {
    Purchase = 0,
    Transfer = 2,
    History = 3,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StoreCategoryWire<'a> {
    pub name: &'a str,
    pub description: &'a str,
    pub icons: &'a [String],
    /// Empty for one at the top.
    pub parent: &'a str,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StoreOfferWire<'a> {
    pub id: u64,
    pub name: &'a str,
    pub description: &'a str,
    pub price: u64,
    /// Why this character cannot buy it.
    pub refusal: Option<String>,
    pub icons: &'a [String],
}

/// The client counts in four bytes.
fn quad(value: u64) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

fn signed(value: i64) -> u32 {
    value.clamp(i32::MIN.into(), i32::MAX.into()) as i32 as u32
}

fn write_balance(m: &mut NetworkMessage, balance: CoinBalance) {
    m.write_u32(quad(balance.total));
    m.write_u32(quad(balance.transferable));
}

fn write_icons(m: &mut NetworkMessage, icons: &[String]) {
    let n = icons.len().min(usize::from(u8::MAX));
    m.write_u8(n as u8);
    for icon in &icons[..n] {
        m.write_string(icon);
    }
}

/// 0xDF: the coins changed.
pub fn send_coin_balance(balance: CoinBalance) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0xDF);
    m.write_u8(1);
    write_balance(&mut m, balance);
    m
}

/// 0xE0.
pub fn send_store_error(kind: StoreError, text: &str) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0xE0);
    m.write_u8(kind as u8);
    m.write_string(text);
    m
}

/// 0xE1: asks for the new name before an offer is bought.
pub fn send_store_name_request(offer: u64) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0xE1);
    m.write_u32(quad(offer));
    m.write_u8(1);
    m
}

/// 0xFB: opens the window.
pub fn send_store_open(balance: CoinBalance, categories: &[StoreCategoryWire]) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0xFB);
    m.write_u8(1);
    write_balance(&mut m, balance);
    let n = categories.len().min(usize::from(u16::MAX));
    m.write_u16(n as u16);
    for category in &categories[..n] {
        m.write_string(category.name);
        m.write_string(category.description);
        m.write_u8(0);
        write_icons(&mut m, category.icons);
        m.write_string(category.parent);
    }
    m
}

/// 0xFC: the offers of a category. Nothing here has parts of its own.
pub fn send_store_offers(category: &str, offers: &[StoreOfferWire]) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0xFC);
    m.write_string(category);
    let n = offers.len().min(usize::from(u16::MAX));
    m.write_u16(n as u16);
    for offer in &offers[..n] {
        m.write_u32(quad(offer.id));
        m.write_string(offer.name);
        m.write_string(offer.description);
        m.write_u32(quad(offer.price));
        m.write_u8(0);
        match &offer.refusal {
            Some(reason) => {
                m.write_u8(1);
                m.write_string(reason);
            }
            None => m.write_u8(0),
        }
        write_icons(&mut m, offer.icons);
        m.write_u16(0);
    }
    m
}

/// 0xFD: a page of the history, from 0.
pub fn send_store_history(page: u64, pages: u64, entries: &[CoinEntry]) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0xFD);
    m.write_u32(quad(page));
    m.write_u32(quad(pages));
    let n = entries.len().min(usize::from(u8::MAX));
    m.write_u8(n as u8);
    for entry in &entries[..n] {
        m.write_u32(quad(entry.time));
        m.write_u8(entry.kind);
        m.write_u32(signed(entry.amount));
        m.write_string(&entry.description);
    }
    m
}

/// 0xFE: something was bought, or with `gift` coins were given away.
pub fn send_store_success(gift: bool, text: &str, balance: CoinBalance) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0xFE);
    m.write_u8(u8::from(gift));
    m.write_string(text);
    write_balance(&mut m, balance);
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_offer_that_is_refused_says_why_and_a_history_entry_is_signed() {
        let offer = StoreOfferWire {
            id: 7,
            name: "A",
            price: 9,
            refusal: Some("B".into()),
            ..Default::default()
        };
        assert_eq!(
            send_store_offers("C", &[offer]).as_bytes(),
            [
                0xFC, 1, 0, b'C', 1, 0, 7, 0, 0, 0, 1, 0, b'A', 0, 0, 9, 0, 0, 0, 0, 1, 1, 0, b'B',
                0, 0, 0
            ]
        );
        let entry = CoinEntry {
            time: 1,
            kind: 2,
            amount: -2,
            description: String::new(),
        };
        let page = send_store_history(0, 1, &[entry]);
        assert_eq!(
            page.as_bytes()[9..],
            [1, 1, 0, 0, 0, 2, 0xFE, 0xFF, 0xFF, 0xFF, 0, 0]
        );
    }
}
