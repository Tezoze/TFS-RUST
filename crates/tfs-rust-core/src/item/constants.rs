//! Depot, mail, and document type ids. Catalog keys are the client ids.
//! C++ reference: `const.h` `item_t`. Document is this catalog's 2834, not parchment 2819.

/// Map depot locker — `ITEM_LOCKER1`.
pub const ITEM_LOCKER1: tfs_rust_common::ItemTypeId = tfs_rust_common::ItemTypeId(3497);
/// Depot chest item inside universal depot container — `ITEM_DEPOT`.
pub const ITEM_DEPOT: tfs_rust_common::ItemTypeId = tfs_rust_common::ItemTypeId(3502);
/// Player inbox — `ITEM_INBOX`, a row of the 10.98 catalog only.
pub const ITEM_INBOX: u16 = 12902;
/// "your store inbox", in slot 11 of the 10.98 client.
pub const ITEM_STORE_INBOX: u16 = 23396;
/// Unstamped parcel — TFS `ITEM_PARCEL` (`const.h`); 772 `PARCEL_NEW`.
pub const ITEM_PARCEL: tfs_rust_common::ItemTypeId = tfs_rust_common::ItemTypeId(3503);
/// Stamped parcel — TFS `ITEM_PARCEL_STAMPED` (`const.h`); 772 `PARCEL_STAMPED`.
pub const ITEM_PARCEL_STAMPED: tfs_rust_common::ItemTypeId = tfs_rust_common::ItemTypeId(3504);
/// Unstamped letter — TFS `ITEM_LETTER` (`const.h`); 772 `LETTER_NEW`.
pub const ITEM_LETTER: tfs_rust_common::ItemTypeId = tfs_rust_common::ItemTypeId(3505);
/// Stamped letter — `ITEM_LETTER_STAMPED` (`const.h`); 772 `LETTER_STAMPED`.
pub const ITEM_LETTER_STAMPED: tfs_rust_common::ItemTypeId = tfs_rust_common::ItemTypeId(3506);
/// Parcel label — TFS `ITEM_LABEL` (`const.h`); 772 `PARCEL_LABEL`.
pub const ITEM_LABEL: tfs_rust_common::ItemTypeId = tfs_rust_common::ItemTypeId(3507);
/// House transfer document. Catalog id 2834 (`const.h` lists parchment 2819).
pub const ITEM_DOCUMENT_RO: tfs_rust_common::ItemTypeId = tfs_rust_common::ItemTypeId(2834);
/// Market slot inside virtual depot locker — `ITEM_MARKET`, a row of the 10.98 catalog only.
pub const ITEM_MARKET: u16 = 12903;
