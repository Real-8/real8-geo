<!--
SPDX-FileCopyrightText: Copyright Logically Magic Inc. <hello@logicallymagic.com>
SPDX-FileCopyrightText: Copyright Hamid Jahanzad <Hamid@Jahanzad.com>
SPDX-FileCopyrightText: Copyright Contributors to the Real8:Geo
SPDX-License-Identifier: Apache-2.0
-->

# Real8:Geo - Business Requirements & Functionality

> Audience: product owners and business analysts. See [architecture](README.md)
> and [detailed design](DESIGN.md).

## 1. Business Purpose

The geocoded place index. One normalized address digest resolves to one place with coordinates, a geohash and a stable sortable index.

## 2. Business Scope (What the service Provides)

- One place exists per `(env_id, address_digest)`.
- Coordinates must be within latitude -90 to 90 and longitude -180 to 180.
- The address digest is the SHA-256 of the lowercase, whitespace-collapsed address text.
- The place index is derived from the coordinates and the digest, never supplied by a caller.
- Every table carries forced row-level security on `env_id`.
- A building tile is addressed by zoom, x and y; a tile with no stored geometry is 404, never an empty 200.
- School and mall rows are operator-provisioned data; the service never recomputes them from a listing.

## 3. Business Capabilities

| Capability | Business rule |
|---|---|
| One place exists per `(env_id | One place exists per `(env_id, address_digest)`. |
| Coordinates must be within latitude -90 to 90 and longitude -180 to 180 | Coordinates must be within latitude -90 to 90 and longitude -180 to 180. |
| The address digest is the SHA-256 of the lowercase | The address digest is the SHA-256 of the lowercase, whitespace-collapsed address text. |
| The place index is derived from the coordinates and the digest | The place index is derived from the coordinates and the digest, never supplied by a caller. |
| Every table carries forced row-level security on `env_id` | Every table carries forced row-level security on `env_id`. |
| A building tile is 404 when never stored | A building tile is addressed by zoom, x and y; a tile with no stored geometry is 404, never an empty 200. |
| Schools and malls are operator data | School and mall rows are operator-provisioned data; the service never recomputes them from a listing. |

## 4. Business Events (Outbound)

| Event | Fires when |
|---|---|
| `real8:geo:place:resolved` | An address digest resolves to a place |

## 5. Business Rules & Invariants

- One place exists per `(env_id, address_digest)`.
- Coordinates must be within latitude -90 to 90 and longitude -180 to 180.
- The address digest is the SHA-256 of the lowercase, whitespace-collapsed address text.
- The place index is derived from the coordinates and the digest, never supplied by a caller.
- Every table carries forced row-level security on `env_id`.

## 6. Target-User Roles & Use Cases

| Role | Use case |
|---|---|
| Real estate agent | Reads and updates the records this service owns |
| Operator | Reviews the service's operator page in the console |
| Model operator | Loads the provisioned rows this service reads |

## 7. KPIs / Success Criteria

- A write commits in one transaction with its outbox and audit rows.
- A repeated request with the same key does not create a duplicate.
- Every operator page resolves and reads a served data endpoint.

## 8. Dependencies & Reliance on Other Services

| Dependency | Purpose |
|---|---|
| Sentin8:Auth | Token verification and workload identity |
| Shield | Authorization decisions |
| Sentin8:Bus | Domain events |
| Sentin8:Sys | Audit journal ingest |
| Sentin8:BFF | Ingress for the app and console |

## 9. Acceptance Criteria

- The unit tests pass.
- The router and the OpenAPI document stay in parity.
- Every registered SDUI page resolves and its data endpoint is served.

## 10. Open Business Questions

- See the group [BUSINESS.md](../BUSINESS.md) section 10.
