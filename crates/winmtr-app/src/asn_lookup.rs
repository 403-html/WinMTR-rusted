// SPDX-License-Identifier: GPL-2.0-only
//! Looks up a hop's AS through Team Cymru's DNS service (see
//! [`winmtr_domain::asn`] for the query and answer formats).

use std::net::IpAddr;

use winmtr_domain::asn::{AsInfo, origin_query, owner_query, parse_origin, parse_owner};

use crate::ports::TxtLookup;

/// The AS `addr` belongs to, with its owner when the second query answers.
/// `None` for non-public addresses (nothing is sent) and unknown ones.
pub fn lookup_as(txt: &dyn TxtLookup, addr: IpAddr) -> Option<AsInfo> {
    let query = origin_query(addr)?;
    let number = txt.txt(&query).iter().find_map(|t| parse_origin(t))?;
    let owner = txt.txt(&owner_query(number)).iter().find_map(|t| parse_owner(t));
    Some(AsInfo { number, owner })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::FakeTxt;

    fn cloudflare() -> FakeTxt {
        FakeTxt::default()
            .record("1.1.1.1.origin.asn.cymru.com", "13335 | 1.1.1.0/24 | AU | apnic | 2011-08-11")
            .record(
                "AS13335.asn.cymru.com",
                "13335 | US | arin | 2010-07-14 | CLOUDFLARENET - Cloudflare, Inc., US",
            )
    }

    #[test]
    fn finds_number_and_owner() {
        let info = lookup_as(&cloudflare(), IpAddr::from([1, 1, 1, 1])).unwrap();
        assert_eq!(info.full(), "AS13335 CLOUDFLARENET - Cloudflare, Inc., US");
    }

    #[test]
    fn number_alone_when_the_owner_query_fails() {
        let txt =
            FakeTxt::default().record("1.1.1.1.origin.asn.cymru.com", "13335 | 1.1.1.0/24 | AU | apnic |");
        assert_eq!(lookup_as(&txt, IpAddr::from([1, 1, 1, 1])), Some(AsInfo { number: 13335, owner: None }));
    }

    #[test]
    fn unknown_address_has_no_as() {
        assert_eq!(lookup_as(&cloudflare(), IpAddr::from([9, 9, 9, 9])), None);
    }

    #[test]
    fn private_address_is_not_sent() {
        let txt = cloudflare();
        assert_eq!(lookup_as(&txt, IpAddr::from([192, 168, 1, 1])), None);
        assert_eq!(*txt.asked.lock().unwrap(), Vec::<String>::new());
    }
}
