// SPDX-License-Identifier: GPL-2.0-only
//! Conversions between `std::net` addresses and Winsock structures.
#![allow(unsafe_code)] // reading a Winsock union in a test.

use std::net::{Ipv4Addr, Ipv6Addr};

use windows::Win32::Networking::WinSock::{
    AF_INET, AF_INET6, IN_ADDR, IN_ADDR_0, IN6_ADDR, IN6_ADDR_0, SOCKADDR_IN, SOCKADDR_IN6,
};

pub fn v4(addr: Ipv4Addr) -> SOCKADDR_IN {
    SOCKADDR_IN {
        sin_family: AF_INET,
        sin_port: 0,
        sin_addr: IN_ADDR { S_un: IN_ADDR_0 { S_addr: u32::from_ne_bytes(addr.octets()) } },
        sin_zero: [0; 8],
    }
}

pub fn v6(addr: Ipv6Addr) -> SOCKADDR_IN6 {
    SOCKADDR_IN6 {
        sin6_family: AF_INET6,
        sin6_addr: IN6_ADDR { u: IN6_ADDR_0 { Byte: addr.octets() } },
        ..SOCKADDR_IN6::default()
    }
}

/// An address held as eight 16-bit words in network byte order
/// (`IPV6_ADDRESS_EX::sin6_addr`).
pub fn ipv6_from_words(words: [u16; 8]) -> Ipv6Addr {
    let mut bytes = [0_u8; 16];
    for (chunk, word) in bytes.chunks_exact_mut(2).zip(words) {
        chunk.copy_from_slice(&word.to_ne_bytes());
    }
    Ipv6Addr::from(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn network_order_words_become_the_address() {
        let addr: Ipv6Addr = "2001:db8::1".parse().unwrap();
        let mut words = [0_u16; 8];
        for (w, chunk) in words.iter_mut().zip(addr.octets().chunks_exact(2)) {
            *w = u16::from_ne_bytes([chunk[0], chunk[1]]);
        }
        assert_eq!(ipv6_from_words(words), addr);
    }

    #[test]
    fn v6_sockaddr_carries_family_and_bytes() {
        let addr: Ipv6Addr = "2001:db8::1".parse().unwrap();
        let sa = v6(addr);
        assert_eq!(sa.sin6_family, AF_INET6);
        // SAFETY: the union was written through `Byte`.
        assert_eq!(unsafe { sa.sin6_addr.u.Byte }, addr.octets());
    }
}
