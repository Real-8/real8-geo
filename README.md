<!--
SPDX-FileCopyrightText: Copyright Logically Magic Inc. <hello@logicallymagic.com>
SPDX-FileCopyrightText: Copyright Hamid Jahanzad <Hamid@Jahanzad.com>
SPDX-FileCopyrightText: Copyright Contributors to the Real8:Geo
SPDX-License-Identifier: Apache-2.0
-->

# Real8:Geo - geocoded place index

[![License: Apache 2.0](https://img.shields.io/badge/License-Apache_2.0-blue.svg)](LICENSE)

## 1. Summary

The geocoded place index. One normalized address digest resolves to one place with coordinates, a geohash and a stable sortable index.

## 2. Motivation

Real estate data arrives from many boards in many shapes. The Geo service owns one piece of that data behind one schema and one PostgreSQL role, so a board is a registry row, a model is a provisioned row, and a place is a shared index rather than something every feature recomputes.

## 3. Architecture & High-Level Design

```mermaid
graph TD
    subgraph platform[\"Sentin8 platform\"]
        AUTH[\"Sentin8:Auth\"]
        SHIELD[\"Shield\"]
        BUS[\"Sentin8:Bus\"]
        SYS[\"Sentin8:Sys\"]
        BFF[\"Sentin8:BFF /proxy/real8-geo/*\"]
    end
    subgraph real8[\"real8 vertical\"]
        SVC[\"Real8:Geo\"]
        PEER[\"other real8 services\"]
    end
    PG[(real8 database, schema geo)]
    BFF -->|\"user token\"| SVC
    SVC <-->|\"FORCE RLS / geo schema\"| PG
    SVC -->|\"verify token\"| AUTH
    SVC -->|\"step-5 policy\"| SHIELD
    SVC -->|\"outbox relay / POST /v1/produce\"| BUS
    SVC -->|\"M2M / POST /v1/audit\"| SYS
    PEER -->|\"events\"| BUS
    BUS -->|\"events\"| PEER
```

The service runs as the `real8-geo` binary on the Sentin8 shell. It exposes its public routes and its SDUI operator surface over the `geo` schema. [DESIGN.md](DESIGN.md) documents the schema, the routes, the registration and the recovery behavior.

## 4. Key Traits and Data Structures

- `geo.address_digests` - keyed by `(env_id, digest)`; The normalized address registry
- `geo.places` - keyed by `(env_id, address_digest)`; One place per digest
- `geo.place_listings` - keyed by `(env_id, place_id, listing_id)`; Listing links
- `geo.schools` - keyed by `(env_id, school_id)`; Operator-provisioned school rows
- `geo.malls` - keyed by `(env_id, mall_id)`; Operator-provisioned mall rows
- `geo.building_tiles` - keyed by `(env_id, z, x, y)`; Cached building footprints per tile

## 5. Rationale, Trade-offs, and Alternatives

- **One schema and one role per service.** Cross-schema writes never happen; a change is a row plus its owner API or the Bus event.
- **Operator-provisioned rows over code constants.** A board, a regression prefix or a detector is a row an operator loads; a new one is data, not a release.
- **Outbox-first events.** The event row commits in the same transaction as the domain change; a Bus outage delays delivery but never loses it.
- **Rejected:** sharing one schema across services, geocoding or recomputing on the request path, storing credentials as values, and treating a missing row as a zero or default answer.

## 6. Internal Implementation & Invariants

- One place exists per `(env_id, address_digest)`.
- Coordinates must be within latitude -90 to 90 and longitude -180 to 180.
- The address digest is the SHA-256 of the lowercase, whitespace-collapsed address text.
- The place index is derived from the coordinates and the digest, never supplied by a caller.
- Every table carries forced row-level security on `env_id`.
- A building tile is addressed by `(z, x, y)`; a tile with no stored geometry is a 404, never an empty 200.
- School and mall rows are operator-provisioned data; the service never recomputes them from a listing.

## 7. Unresolved Questions / Future Designs

- See the group [DESIGN.md](../DESIGN.md) section 10 and the vertical [BUSINESS.md](../BUSINESS.md) section 10.

## Full documentation

See [architecture](README.md), [detailed design](DESIGN.md), [business requirements](BUSINESS.md), [product](PRODUCT.md) and the [security model](SECURITY.md).
