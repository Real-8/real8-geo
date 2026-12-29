<!--
SPDX-FileCopyrightText: Copyright Logically Magic Inc. <hello@logicallymagic.com>
SPDX-FileCopyrightText: Copyright Hamid Jahanzad <Hamid@Jahanzad.com>
SPDX-FileCopyrightText: Copyright Contributors to the Real8:Geo
SPDX-License-Identifier: Apache-2.0
-->

# Real8:Geo - geocoded place index

The geocoded place index. One normalized address digest resolves to one place with coordinates, a geohash and a stable sortable index.

## Use cases

- One place exists per `(env_id, address_digest)`.
- Coordinates must be within latitude -90 to 90 and longitude -180 to 180.
- The address digest is the SHA-256 of the lowercase, whitespace-collapsed address text.
- The place index is derived from the coordinates and the digest, never supplied by a caller.

## Full documentation

See [architecture](README.md), [detailed design](DESIGN.md), [business
requirements](BUSINESS.md) and the [security model](SECURITY.md).
