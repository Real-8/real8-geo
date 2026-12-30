<!--
SPDX-FileCopyrightText: Copyright Logically Magic Inc. <hello@logicallymagic.com>
SPDX-FileCopyrightText: Copyright Hamid Jahanzad <Hamid@Jahanzad.com>
SPDX-FileCopyrightText: Copyright Contributors to the Real8:Geo
SPDX-License-Identifier: Apache-2.0
-->

# Real8:Geo - Detailed Design Document

## 1. Scope & Context

The service owns the `geo` schema of the `real8` database and the `real8:geo` service identity. It owns no platform infrastructure and no other service's tables.

```mermaid
graph TD
    Caller -->|\"user token via BFF\"| Svc[Real8:Geo]
    Svc -->|\"FORCE RLS / geo schema\"| PG[(real8 database)]
    Svc -->|\"outbox / POST /v1/produce\"| Bus[Sentin8:Bus]
    Svc -->|\"POST /v1/audit\"| Sys[Sentin8:Sys]
    Svc -->|\"verify token\"| Auth[Sentin8:Auth]
    Svc -->|\"step-5 policy\"| Shield[Shield]
```

## 2. Runtime Architecture

```mermaid
graph TD
    subgraph Service
        Handle[HTTP handlers] --> State[AppState: config, pool, policy, workload map]
        Handle --> Store[(geo schema)]
        Store --> Outbox[outbox row]
        Store --> Audit[audit journal]
        Admin[SDUI admin surface] --> Store
    end
```

The service boots on `sentin8::shell` and loads the workload registry map for the certificate-fallback identity path. The shield policy engine is the one the shell booted; every handler verifies the identity then evaluates the action.

## 3. Data Model

- `geo.address_digests` - keyed by `(env_id, digest)`; The normalized address registry
- `geo.places` - keyed by `(env_id, address_digest)`; One place per digest
- `geo.place_listings` - keyed by `(env_id, place_id, listing_id)`; Listing links
- `geo.schools` - keyed by `(env_id, school_id)`; name, address, board, coordinates
- `geo.malls` - keyed by `(env_id, mall_id)`; name, address, coordinates
- `geo.building_tiles` - keyed by `(env_id, z, x, y)`; vector tile geometry with content type

Every table enables and forces row-level security on `env_id`; the handler sets the tenant context on the connection before any statement. The `geo.outbox` and `geo.audit_journal` tables are created by the same `init.sql` and drained by the shell.

## 4. API Surface

| Route | Gate | Notes |
|---|---|---|
| `GET /v1/health` | none | Liveness |
| `POST /v1/places/resolve` | `real8:geo:places:write` | Resolve an address to a place |
| `GET /v1/places` | `real8:geo:places:read` | List places |
| `GET /v1/places/search` | `real8:geo:places:read` | Search places |
| `GET /v1/schools` | `real8:geo:places:read` | Nearby schools for a coordinate or place |
| `POST /v1/schools` | `real8:geo:places:write` | Upsert an operator school row |
| `GET /v1/malls` | `real8:geo:places:read` | Nearby malls |
| `POST /v1/malls` | `real8:geo:places:write` | Upsert an operator mall row |
| `GET /v1/building-tiles/{z}/{x}/{y}` | `real8:geo:places:read` | Cached building footprint tile |

The operator surface (`/v1/admin/ui/{*page}` and the admin data routes) reads the same schema; the page path is a wildcard so a two-segment page (`addresses/new`) resolves. `POST /v1/admin/{schools,malls}` stores one form row and `POST /v1/admin/{schools,malls}/seed` applies the embedded profile. Emitted events:

| Event | When |
|---|---|
| `real8:geo:place:resolved` | An address digest resolves to a place |

### Building tiles and operator places

The app's map and 3D globe read school, mall and building-footprint data from this service instead of a client-side spreadsheet. `GET /v1/building-tiles/{z}/{x}/{y}` answers a `404` when the tile was never stored (the `is_missing_extension` rule); the caller renders "no data" rather than an empty layer. The nearby queries share one radius contract with the listing search.

## 5. Cross-Cutting Concerns

### Authentication and authorization

Every handler verifies the bearer token (or the certificate workload identity) then evaluates the Shield action. The scope names are `real8:geo:*`.

### Tenant resolution and RLS

The handler resolves `env_id` from the verified identity, opens a transaction, and calls `sentin8_set_tenant_context` before any statement.

### Idempotency

A write is keyed by the entity's natural key; a repeated request with the same facts returns the existing row. The outbox writes in the same transaction.

### Audit journaling

A mutation writes an audit event in the same transaction. The shell pushes pending journal rows to `Sentin8:Sys` and retries on failure.

### Health and readiness

`/v1/health` returns status, service name, version and build hash.

## 6. Failure Modes & Recovery

| Situation | Behavior |
|---|---|
| Bus outage | The outbox row persists and the relay retries |
| Sys audit outage | Journal rows persist and the push loop retries |
| Database outage | The transaction rolls back; the handler returns 500 |
| Missing registry row | The handler refuses or reports the absence, never a fabricated value |

## 7. Concurrency & Performance Model

Reads are bounded by a limit on the list routes; writes are single-transaction. No handler calls another service on the request path.

## 8. Invariants, Insecure-Defaults Rejected, Unsafe Rationale

- One place exists per `(env_id, address_digest)`.
- Coordinates must be within latitude -90 to 90 and longitude -180 to 180.
- The address digest is the SHA-256 of the lowercase, whitespace-collapsed address text.
- The place index is derived from the coordinates and the digest, never supplied by a caller.
- Every table carries forced row-level security on `env_id`.

No `unsafe` code exists; the build forbids it.

## 9. Testing Strategy

- Unit tests pin the pure validation rules.
- Contract tests pin the SDUI surface and router-spec parity.
- The end-to-end suite drives the BFF proxy only.

## 10. Open Questions

- The tile store is a plain table; a production deployment may swap the storage behind the same route without changing the app.

- See the group [DESIGN.md](../DESIGN.md) section 10.
