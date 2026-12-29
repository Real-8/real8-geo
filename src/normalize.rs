// SPDX-FileCopyrightText: Copyright Logically Magic Inc. <hello@logicallymagic.com>
// SPDX-FileCopyrightText: Copyright Hamid Jahanzad <Hamid@Jahanzad.com>
// SPDX-FileCopyrightText: Copyright Contributors to the Real8:Geo
// SPDX-License-Identifier: Apache-2.0

//! Address normalization and place indexing rules (`DESIGN.md` §3).
//!
//! The same vectors are pinned in `real8-sdk/crates/wire` so a consumer and
//! this service cannot drift on how an address reduces to a digest.

use sha2::{Digest, Sha256};

/// Reduce an address to a stable digest.
///
/// The digest is the SHA-256 of the lowercase, whitespace-collapsed address
/// text. Two listings that write the same address differently produce one
/// digest and therefore one place.
#[must_use]
pub fn address_digest(address: &str) -> String {
    let normalized = address
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase();
    let mut hasher = Sha256::new();
    hasher.update(normalized.as_bytes());
    hex::encode(hasher.finalize())
}

/// Build the stable sortable place index from coordinates and an identifier.
#[must_use]
pub fn place_index(latitude: f64, longitude: f64, id: &str) -> String {
    let lat = (latitude * 100_000_000.0).round() as i64;
    let lng = (longitude * 100_000_000.0).round() as i64;
    format!("{lat}|{lng}|{id}")
}

/// Encode coordinates into a base32 geohash of the requested precision.
///
/// The geohash orders places by position and is the prefix search key.
#[must_use]
pub fn geohash(latitude: f64, longitude: f64, precision: usize) -> String {
    const BASE32: &[u8] = b"0123456789bcdefghjkmnpqrstuvwxyz";
    let (mut lat_min, mut lat_max) = (-90.0_f64, 90.0_f64);
    let (mut lng_min, mut lng_max) = (-180.0_f64, 180.0_f64);
    let mut out = String::with_capacity(precision);
    let mut is_lng = true;
    let mut bit = 0u8;
    let mut ch = 0u8;
    while out.len() < precision {
        if is_lng {
            let mid = (lng_min + lng_max) / 2.0;
            if longitude >= mid {
                ch |= 1 << (4 - bit);
                lng_min = mid;
            } else {
                lng_max = mid;
            }
        } else {
            let mid = (lat_min + lat_max) / 2.0;
            if latitude >= mid {
                ch |= 1 << (4 - bit);
                lat_min = mid;
            } else {
                lat_max = mid;
            }
        }
        is_lng = !is_lng;
        if bit < 4 {
            bit += 1;
        } else {
            out.push(BASE32[ch as usize] as char);
            bit = 0;
            ch = 0;
        }
    }
    out
}

/// Reduce a postal code to its uppercase alphanumeric form.
#[must_use]
pub fn normalize_postal_code(input: &str) -> String {
    input
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn address_digest_is_stable() {
        assert_eq!(
            address_digest("12 King  Street West"),
            address_digest("12 king street west")
        );
        assert_eq!(address_digest("12 King Street West").len(), 64);
    }

    #[test]
    fn address_digest_separates_different_addresses() {
        assert_ne!(
            address_digest("12 King Street"),
            address_digest("14 King Street")
        );
    }

    #[test]
    fn place_index_is_stable_and_sortable() {
        let a = place_index(43.653_226, -79.383_184, "abc");
        assert_eq!(a, place_index(43.653_226, -79.383_184, "abc"));
        assert!(a.starts_with("4365322600|-7938318400|"));
    }

    #[test]
    fn geohash_matches_known_toronto_prefix() {
        let hash = geohash(43.6487, -79.3818, 10);
        assert!(hash.starts_with("dpz"), "unexpected geohash {hash}");
        assert_eq!(hash.len(), 10);
    }

    #[test]
    fn postal_codes_normalize() {
        assert_eq!(normalize_postal_code("m5v 2t6"), "M5V2T6");
    }
}
