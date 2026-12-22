//! Which version's rules and data the server runs, separate from the client's packets.
//!
//! Most servers use the rules of their client. 7.4 has no codec of its own: its rules run
//! on the 7.72 client (`clientVersion = 772`, `mechanicsVersion = 740`).

use std::fmt;

use crate::ProtocolVersion;

/// Rules and data version. Selects `MechanicsProfile`, `data/formulas/<version>.lua` and the
/// `data/versions/` overlays. [`ProtocolVersion`] keeps selecting packets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MechanicsVersion(u16);

impl MechanicsVersion {
    /// 7.4 rules, played on the 7.72 client.
    pub const V740: Self = Self(740);

    pub fn raw(self) -> u16 {
        self.0
    }

    /// The client these rules are played on. Item ids and packets must match it, so no other
    /// pairing is accepted.
    pub fn client(self) -> ProtocolVersion {
        if self == Self::V740 {
            return ProtocolVersion::V772;
        }
        ProtocolVersion::try_from(self.0).expect("built from a ProtocolVersion")
    }

    /// `mechanicsVersion` from the config, checked against the client version.
    pub fn for_client(raw: i64, client: ProtocolVersion) -> Result<Self, String> {
        let version = if raw == i64::from(Self::V740.0) {
            Self::V740
        } else {
            u16::try_from(raw)
                .ok()
                .and_then(|v| ProtocolVersion::try_from(v).ok())
                .map(Self::from)
                .ok_or_else(|| {
                    format!(
                        "unsupported mechanicsVersion `{raw}` (supported: 740, 772, 800, 860, 1098)"
                    )
                })?
        };
        if version.client() != client {
            return Err(format!(
                "mechanicsVersion {version} needs clientVersion {}, not {client}",
                version.client()
            ));
        }
        Ok(version)
    }
}

impl From<ProtocolVersion> for MechanicsVersion {
    fn from(client: ProtocolVersion) -> Self {
        Self(client.raw())
    }
}

impl fmt::Display for MechanicsVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLIENTS: [ProtocolVersion; 4] = [
        ProtocolVersion::V772,
        ProtocolVersion::V800,
        ProtocolVersion::V860,
        ProtocolVersion::V1098,
    ];

    #[test]
    fn every_client_runs_its_own_rules() {
        for client in CLIENTS {
            let v = MechanicsVersion::for_client(i64::from(client.raw()), client).expect("own");
            assert_eq!(v, MechanicsVersion::from(client));
            assert_eq!((v.raw(), v.client()), (client.raw(), client));
        }
    }

    #[test]
    fn only_the_772_client_runs_740_rules() {
        for client in CLIENTS {
            let v = MechanicsVersion::for_client(740, client);
            if client == ProtocolVersion::V772 {
                assert_eq!(v, Ok(MechanicsVersion::V740));
            } else {
                assert!(v.unwrap_err().contains("needs clientVersion 772"));
            }
        }
    }

    #[test]
    fn other_pairs_and_unknown_versions_are_refused() {
        assert!(MechanicsVersion::for_client(860, ProtocolVersion::V772).is_err());
        assert!(MechanicsVersion::for_client(772, ProtocolVersion::V860).is_err());
        for raw in [-1, 0, 741, 70_000] {
            let err = MechanicsVersion::for_client(raw, ProtocolVersion::V772).unwrap_err();
            assert!(err.contains("unsupported mechanicsVersion"), "{err}");
        }
    }
}
