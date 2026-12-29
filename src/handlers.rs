// SPDX-FileCopyrightText: Copyright Logically Magic Inc. <hello@logicallymagic.com>
// SPDX-FileCopyrightText: Copyright Hamid Jahanzad <Hamid@Jahanzad.com>
// SPDX-FileCopyrightText: Copyright Contributors to the Real8:Geo
// SPDX-License-Identifier: Apache-2.0

//! Real8:Geo HTTP handlers - place index reads and address resolution
//! (`DESIGN.md` §4).

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::Json;
use serde::{Deserialize, Serialize};
use sqlx::Row;
use uuid::Uuid;

use crate::config::GeoConfig;
use crate::policy::Engine;

/// Shared application state bound into the shell.
#[derive(Clone)]
pub struct AppState {
    /// Geo configuration.
    pub config: Arc<GeoConfig>,
    /// Capped PostgreSQL pool.
    pub pool: sqlx::PgPool,
    /// Shield policy engine - step 5 is the only gate.
    pub policy: Arc<Engine>,
    /// Certificate workload map for bearer-first fallback authentication.
    pub workload_registry: sentin8::auth::workload_registry::WorkloadMap,
}

/// Liveness payload returned by `GET /v1/health`.
#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct HealthBuild {
    /// `ok` while the process is live.
    pub status: String,
    /// Service short name.
    pub service: String,
    /// Build identity.
    pub version: String,
    /// Build hash.
    pub build: String,
}

/// One geocoded place as returned by the place reads.
#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct PlaceView {
    /// Place identifier.
    pub id: Uuid,
    /// Digest of the normalized address.
    pub address_digest: String,
    /// Formatted address.
    pub address: String,
    /// Country code, when resolved.
    pub country: Option<String>,
    /// Province or state code, when resolved.
    pub province: Option<String>,
    /// Municipality, when resolved.
    pub municipality: Option<String>,
    /// Postal code, when resolved.
    pub postal_code: Option<String>,
    /// Latitude in decimal degrees.
    pub latitude: f64,
    /// Longitude in decimal degrees.
    pub longitude: f64,
    /// Geohash of the coordinates.
    pub geohash: String,
    /// Stable sortable index derived from the coordinates and the digest.
    pub place_index: String,
}

/// Address resolve request body.
#[derive(Debug, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ResolveBody {
    /// Address text to resolve.
    pub address: String,
    /// Latitude supplied by the caller.
    pub latitude: f64,
    /// Longitude supplied by the caller.
    pub longitude: f64,
    /// Country code, when known.
    pub country: Option<String>,
    /// Province or state code, when known.
    pub province: Option<String>,
    /// Municipality, when known.
    pub municipality: Option<String>,
    /// Postal code, when known.
    pub postal_code: Option<String>,
}

/// Place search query.
#[derive(Debug, Deserialize, utoipa::IntoParams)]
pub struct PlaceQuery {
    /// Free-text fragment matched against the formatted address.
    pub q: Option<String>,
    /// Prefix matched against the geohash.
    pub geohash: Option<String>,
    /// Maximum rows returned (default 50).
    pub limit: Option<i64>,
}

/// Record a resolved place for an address digest. Idempotent on
/// `(env_id, address_digest)`: a repeat with the same coordinates returns the
/// existing place; different coordinates conflict.
#[utoipa::path(
    post,
    path = "/v1/places/resolve",
    request_body = ResolveBody,
    responses(
        (status = 200, description = "Resolved place", body = PlaceView),
        (status = 400, description = "Invalid coordinates"),
        (status = 409, description = "Digest already resolved to different coordinates"),
        (status = 403, description = "Missing real8:geo:places:write")
    ),
    security(("real8:geo:places:write" = [])),
    tag = "geo"
)]
pub async fn resolve_place(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<ResolveBody>,
) -> Result<Json<PlaceView>, (StatusCode, String)> {
    let a = authorize(&state, &headers, "real8:geo:places:write").await?;
    let address = body.address.trim().to_string();
    if address.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "address is required".into()));
    }
    if !(-90.0..=90.0).contains(&body.latitude) || !(-180.0..=180.0).contains(&body.longitude) {
        return Err((StatusCode::BAD_REQUEST, "coordinates out of range".into()));
    }
    let digest = crate::normalize::address_digest(&address);
    let id = Uuid::new_v4();
    let geohash = crate::normalize::geohash(body.latitude, body.longitude, 10);
    let place_index = crate::normalize::place_index(body.latitude, body.longitude, &digest);

    let mut conn = state.pool.begin().await.map_err(err_db)?;
    set_tenant_context(&mut conn, a.env_id())
        .await
        .map_err(err_db)?;

    let existing = sqlx::query(
        "SELECT id, address_digest, address, country, province, municipality, postal_code, \
         latitude, longitude, geohash, place_index FROM geo.places \
         WHERE env_id = $1 AND address_digest = $2",
    )
    .bind(a.env_id())
    .bind(&digest)
    .fetch_optional(&mut *conn)
    .await
    .map_err(err_db)?;

    if let Some(row) = existing {
        let lat: f64 = row.get("latitude");
        let lng: f64 = row.get("longitude");
        conn.commit().await.map_err(err_db)?;
        if (lat - body.latitude).abs() > 1e-6 || (lng - body.longitude).abs() > 1e-6 {
            return Err((
                StatusCode::CONFLICT,
                "address digest already resolved to different coordinates".into(),
            ));
        }
        return Ok(Json(PlaceView {
            id: row.get("id"),
            address_digest: row.get("address_digest"),
            address: row.get("address"),
            country: row.get("country"),
            province: row.get("province"),
            municipality: row.get("municipality"),
            postal_code: row.get("postal_code"),
            latitude: lat,
            longitude: lng,
            geohash: row.get("geohash"),
            place_index: row.get("place_index"),
        }));
    }

    sqlx::query(
        "INSERT INTO geo.address_digests (env_id, digest, address, postal_code) \
         VALUES ($1, $2, $3, $4) ON CONFLICT (env_id, digest) DO NOTHING",
    )
    .bind(a.env_id())
    .bind(&digest)
    .bind(&address)
    .bind(&body.postal_code)
    .execute(&mut *conn)
    .await
    .map_err(err_db)?;

    sqlx::query(
        "INSERT INTO geo.places \
         (id, env_id, address_digest, address, country, province, municipality, postal_code, \
          latitude, longitude, geohash, place_index) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)",
    )
    .bind(id)
    .bind(a.env_id())
    .bind(&digest)
    .bind(&address)
    .bind(&body.country)
    .bind(&body.province)
    .bind(&body.municipality)
    .bind(&body.postal_code)
    .bind(body.latitude)
    .bind(body.longitude)
    .bind(&geohash)
    .bind(&place_index)
    .execute(&mut *conn)
    .await
    .map_err(err_db)?;

    let payload = serde_json::json!({
        "place_id": id,
        "address_digest": digest,
        "latitude": body.latitude,
        "longitude": body.longitude,
        "postal_code": body.postal_code,
    });
    sentin8::bus::outbox::insert_outbox_row(
        &mut *conn,
        a.env_id(),
        "geo",
        "real8:geo:place:resolved",
        &payload,
    )
    .await
    .map_err(|_| err_db(()))?;

    let audit = sentin8::audit::AuditEvent::builder()
        .service("real8:geo")
        .action(sentin8::audit::AuditAction::Create)
        .resource("place", id.to_string())
        .actor(a.subject(), "user")
        .tenant(sentin8::config::SYSTEM_ORG_ID, a.env_id())
        .correlation_id(String::new())
        .message("place resolved")
        .details(payload)
        .build();
    sentin8::audit::journal_insert(&mut *conn, &audit)
        .await
        .map_err(err_db)?;

    conn.commit().await.map_err(err_db)?;

    Ok(Json(PlaceView {
        id,
        address_digest: digest,
        address,
        country: body.country,
        province: body.province,
        municipality: body.municipality,
        postal_code: body.postal_code,
        latitude: body.latitude,
        longitude: body.longitude,
        geohash,
        place_index,
    }))
}

/// List the most recently resolved places.
#[utoipa::path(
    get,
    path = "/v1/places",
    params(PlaceQuery),
    responses(
        (status = 200, description = "Places", body = Vec<PlaceView>),
        (status = 403, description = "Missing real8:geo:places:read")
    ),
    security(("real8:geo:places:read" = [])),
    tag = "geo"
)]
pub async fn list_places(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<PlaceQuery>,
) -> Result<Json<Vec<PlaceView>>, (StatusCode, String)> {
    let a = authorize(&state, &headers, "real8:geo:places:read").await?;
    let mut conn = state.pool.begin().await.map_err(err_db)?;
    set_tenant_context(&mut conn, a.env_id())
        .await
        .map_err(err_db)?;
    let limit = query.limit.unwrap_or(50).clamp(1, 200);
    let rows = sqlx::query(
        "SELECT id, address_digest, address, country, province, municipality, postal_code, \
         latitude, longitude, geohash, place_index FROM geo.places \
         WHERE env_id = $1 ORDER BY updated_at DESC LIMIT $2",
    )
    .bind(a.env_id())
    .bind(limit)
    .fetch_all(&mut *conn)
    .await
    .map_err(err_db)?;
    conn.commit().await.map_err(err_db)?;
    let out = rows.into_iter().map(row_to_place).collect();
    Ok(Json(out))
}

/// Search places by address fragment or geohash prefix.
#[utoipa::path(
    get,
    path = "/v1/places/search",
    params(PlaceQuery),
    responses(
        (status = 200, description = "Matching places", body = Vec<PlaceView>),
        (status = 403, description = "Missing real8:geo:places:read")
    ),
    security(("real8:geo:places:read" = [])),
    tag = "geo"
)]
pub async fn search_places(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<PlaceQuery>,
) -> Result<Json<Vec<PlaceView>>, (StatusCode, String)> {
    let a = authorize(&state, &headers, "real8:geo:places:read").await?;
    let mut conn = state.pool.begin().await.map_err(err_db)?;
    set_tenant_context(&mut conn, a.env_id())
        .await
        .map_err(err_db)?;
    let limit = query.limit.unwrap_or(50).clamp(1, 200);
    let text = query
        .q
        .as_deref()
        .map(|s| format!("%{}%", s.trim().to_lowercase()));
    let prefix = query.geohash.as_deref().map(|s| format!("{}%", s.trim()));
    let rows = sqlx::query(
        "SELECT id, address_digest, address, country, province, municipality, postal_code, \
         latitude, longitude, geohash, place_index FROM geo.places \
         WHERE env_id = $1 \
           AND ($2::TEXT IS NULL OR lower(address) LIKE $2) \
           AND ($3::TEXT IS NULL OR geohash LIKE $3) \
         ORDER BY updated_at DESC LIMIT $4",
    )
    .bind(a.env_id())
    .bind(text)
    .bind(prefix)
    .bind(limit)
    .fetch_all(&mut *conn)
    .await
    .map_err(err_db)?;
    conn.commit().await.map_err(err_db)?;
    let out = rows.into_iter().map(row_to_place).collect();
    Ok(Json(out))
}

/// Map a place row into the wire view.
fn row_to_place(row: sqlx::postgres::PgRow) -> PlaceView {
    PlaceView {
        id: row.get("id"),
        address_digest: row.get("address_digest"),
        address: row.get("address"),
        country: row.get("country"),
        province: row.get("province"),
        municipality: row.get("municipality"),
        postal_code: row.get("postal_code"),
        latitude: row.get("latitude"),
        longitude: row.get("longitude"),
        geohash: row.get("geohash"),
        place_index: row.get("place_index"),
    }
}

/// Set the transaction-local tenant context on a connection.
async fn set_tenant_context(
    conn: &mut sqlx::PgConnection,
    env_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT sentin8_set_tenant_context($1)")
        .bind(env_id)
        .execute(conn)
        .await
        .map(|_| ())
}

/// Map a database failure to a sanitized HTTP 500.
fn err_db<E>(_: E) -> (StatusCode, String) {
    (StatusCode::INTERNAL_SERVER_ERROR, "database error".into())
}

/// Authorize one geo action after identity verification.
async fn authorize(
    state: &AppState,
    headers: &HeaderMap,
    action: &str,
) -> Result<crate::auth::AuthContext, (StatusCode, String)> {
    let a = crate::auth::verify(&state.workload_registry, &state.config, headers).await?;
    crate::policy::require(
        &state.policy,
        &a,
        headers,
        sentin8::shield::EvalTarget::new(action),
    )
    .await?;
    Ok(a)
}

/// Liveness probe for Captain.
#[utoipa::path(
    get,
    path = "/v1/health",
    responses((status = 200, description = "Liveness", body = HealthBuild)),
    tag = "meta"
)]
pub async fn health() -> Json<HealthBuild> {
    Json(HealthBuild {
        status: "ok".into(),
        service: "geo".into(),
        version: sentin8::build_info::id(),
        build: sentin8::build_info::build_hash().to_string(),
    })
}

// ── School point set (DESIGN.md §4) ────────────────────────────────────────

/// A school point.
#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct SchoolView {
    /// School code.
    pub code: i32,
    /// School name.
    pub name: String,
    /// Level (elementary, secondary).
    pub level: String,
    /// Language.
    pub language: String,
    /// Grade range.
    pub grade: String,
    /// School type.
    pub school_type: String,
    /// Rating.
    pub rating: String,
    /// Latitude.
    pub latitude: f64,
    /// Longitude.
    pub longitude: f64,
}

/// A school write body.
#[derive(Debug, Serialize, Deserialize, utoipa::ToSchema)]
pub struct SchoolBody {
    /// School code.
    pub code: i32,
    /// School name.
    pub name: String,
    /// Level.
    pub level: Option<String>,
    /// Language.
    pub language: Option<String>,
    /// Grade range.
    pub grade: Option<String>,
    /// School type.
    pub school_type: Option<String>,
    /// Rating.
    pub rating: Option<String>,
    /// Latitude.
    pub latitude: f64,
    /// Longitude.
    pub longitude: f64,
}

/// Nearby query for point sets.
#[derive(Debug, Deserialize, utoipa::IntoParams)]
pub struct NearbyQuery {
    /// Latitude of the centre.
    pub lat: f64,
    /// Longitude of the centre.
    pub lng: f64,
    /// Search radius in kilometres (default 5).
    pub radius_km: Option<f64>,
    /// Maximum rows returned (default 100).
    pub limit: Option<i64>,
}

/// List the school point set.
///
/// # Errors
/// Returns `403` when the caller lacks the read scope.
#[utoipa::path(
    get,
    path = "/v1/schools",
    params(NearbyQuery),
    responses(
        (status = 200, description = "Schools", body = Vec<SchoolView>),
        (status = 403, description = "Missing real8:geo:places:read")
    ),
    security(("real8:geo:places:read" = [])),
    tag = "geo"
)]
pub async fn list_schools(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<NearbyQuery>,
) -> Result<Json<Vec<SchoolView>>, (StatusCode, String)> {
    let a = authorize(&state, &headers, "real8:geo:places:read").await?;
    let mut conn = state.pool.begin().await.map_err(err_db)?;
    set_tenant_context(&mut conn, a.env_id())
        .await
        .map_err(err_db)?;
    let radius = query.radius_km.unwrap_or(5.0).clamp(0.1, 100.0);
    let limit = query.limit.unwrap_or(100).clamp(1, 500);
    let rows = sqlx::query(
        "SELECT code, name, level, language, grade, type, rating, latitude, longitude \
         FROM geo.schools WHERE env_id = $1 \
           AND earth_distance(ll_to_earth($2, $3), ll_to_earth(latitude, longitude)) <= $4 * 1000 \
         ORDER BY earth_distance(ll_to_earth($2, $3), ll_to_earth(latitude, longitude)) \
         LIMIT $5",
    )
    .bind(a.env_id())
    .bind(query.lat)
    .bind(query.lng)
    .bind(radius)
    .bind(limit)
    .fetch_all(&mut *conn)
    .await;
    let rows = match rows {
        Ok(rows) => rows,
        Err(error) if is_missing_extension(&error) => {
            conn.commit().await.map_err(err_db)?;
            return Err((
                StatusCode::UNPROCESSABLE_ENTITY,
                "cube and earthdistance extensions are required for the nearby query".into(),
            ));
        }
        Err(error) => return Err(err_db(error)),
    };
    conn.commit().await.map_err(err_db)?;
    let out = rows
        .into_iter()
        .map(|row| SchoolView {
            code: row.get("code"),
            name: row.get("name"),
            level: row.get("level"),
            language: row.get("language"),
            grade: row.get("grade"),
            school_type: row.get("type"),
            rating: row.get("rating"),
            latitude: row.get("latitude"),
            longitude: row.get("longitude"),
        })
        .collect();
    Ok(Json(out))
}

/// Upsert a school point.
///
/// # Errors
/// Returns `400` for a missing name or out-of-range coordinate.
#[utoipa::path(
    post,
    path = "/v1/schools",
    request_body = SchoolBody,
    responses(
        (status = 200, description = "Stored school"),
        (status = 400, description = "Invalid school"),
        (status = 403, description = "Missing real8:geo:places:write")
    ),
    security(("real8:geo:places:write" = [])),
    tag = "geo"
)]
pub async fn upsert_school(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<SchoolBody>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let a = authorize(&state, &headers, "real8:geo:places:write").await?;
    if body.name.trim().is_empty() {
        return Err((StatusCode::BAD_REQUEST, "name is required".into()));
    }
    if !(-90.0..=90.0).contains(&body.latitude) || !(-180.0..=180.0).contains(&body.longitude) {
        return Err((StatusCode::BAD_REQUEST, "coordinates out of range".into()));
    }
    let mut conn = state.pool.begin().await.map_err(err_db)?;
    set_tenant_context(&mut conn, a.env_id())
        .await
        .map_err(err_db)?;
    sqlx::query(
        "INSERT INTO geo.schools \
         (env_id, code, name, level, language, grade, type, rating, latitude, longitude) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) \
         ON CONFLICT (env_id, code) DO UPDATE SET \
           name = EXCLUDED.name, level = EXCLUDED.level, language = EXCLUDED.language, \
           grade = EXCLUDED.grade, type = EXCLUDED.type, rating = EXCLUDED.rating, \
           latitude = EXCLUDED.latitude, longitude = EXCLUDED.longitude",
    )
    .bind(a.env_id())
    .bind(body.code)
    .bind(body.name.trim())
    .bind(body.level.as_deref().unwrap_or(""))
    .bind(body.language.as_deref().unwrap_or(""))
    .bind(body.grade.as_deref().unwrap_or(""))
    .bind(body.school_type.as_deref().unwrap_or(""))
    .bind(body.rating.as_deref().unwrap_or(""))
    .bind(body.latitude)
    .bind(body.longitude)
    .execute(&mut *conn)
    .await
    .map_err(err_db)?;
    conn.commit().await.map_err(err_db)?;
    Ok(Json(
        serde_json::json!({ "code": body.code, "stored": true }),
    ))
}

// ── Mall point set (DESIGN.md §4) ──────────────────────────────────────────

/// A mall point.
#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct MallView {
    /// Mall name.
    pub name: String,
    /// Address.
    pub address: String,
    /// Store count.
    pub stores: i32,
    /// Latitude.
    pub latitude: f64,
    /// Longitude.
    pub longitude: f64,
}

/// A mall write body.
#[derive(Debug, Serialize, Deserialize, utoipa::ToSchema)]
pub struct MallBody {
    /// Mall name.
    pub name: String,
    /// Address.
    pub address: Option<String>,
    /// Store count.
    pub stores: Option<i32>,
    /// Latitude.
    pub latitude: f64,
    /// Longitude.
    pub longitude: f64,
}

/// List the mall point set.
///
/// # Errors
/// Returns `403` when the caller lacks the read scope.
#[utoipa::path(
    get,
    path = "/v1/malls",
    params(NearbyQuery),
    responses(
        (status = 200, description = "Malls", body = Vec<MallView>),
        (status = 403, description = "Missing real8:geo:places:read")
    ),
    security(("real8:geo:places:read" = [])),
    tag = "geo"
)]
pub async fn list_malls(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<NearbyQuery>,
) -> Result<Json<Vec<MallView>>, (StatusCode, String)> {
    let a = authorize(&state, &headers, "real8:geo:places:read").await?;
    let mut conn = state.pool.begin().await.map_err(err_db)?;
    set_tenant_context(&mut conn, a.env_id())
        .await
        .map_err(err_db)?;
    let radius = query.radius_km.unwrap_or(5.0).clamp(0.1, 100.0);
    let limit = query.limit.unwrap_or(100).clamp(1, 500);
    let rows = sqlx::query(
        "SELECT name, address, stores, latitude, longitude FROM geo.malls WHERE env_id = $1 \
           AND earth_distance(ll_to_earth($2, $3), ll_to_earth(latitude, longitude)) <= $4 * 1000 \
         ORDER BY earth_distance(ll_to_earth($2, $3), ll_to_earth(latitude, longitude)) \
         LIMIT $5",
    )
    .bind(a.env_id())
    .bind(query.lat)
    .bind(query.lng)
    .bind(radius)
    .bind(limit)
    .fetch_all(&mut *conn)
    .await;
    let rows = match rows {
        Ok(rows) => rows,
        Err(error) if is_missing_extension(&error) => {
            conn.commit().await.map_err(err_db)?;
            return Err((
                StatusCode::UNPROCESSABLE_ENTITY,
                "cube and earthdistance extensions are required for the nearby query".into(),
            ));
        }
        Err(error) => return Err(err_db(error)),
    };
    conn.commit().await.map_err(err_db)?;
    let out = rows
        .into_iter()
        .map(|row| MallView {
            name: row.get("name"),
            address: row.get("address"),
            stores: row.get("stores"),
            latitude: row.get("latitude"),
            longitude: row.get("longitude"),
        })
        .collect();
    Ok(Json(out))
}

/// Upsert a mall point.
///
/// # Errors
/// Returns `400` for a missing name or out-of-range coordinate.
#[utoipa::path(
    post,
    path = "/v1/malls",
    request_body = MallBody,
    responses(
        (status = 200, description = "Stored mall"),
        (status = 400, description = "Invalid mall"),
        (status = 403, description = "Missing real8:geo:places:write")
    ),
    security(("real8:geo:places:write" = [])),
    tag = "geo"
)]
pub async fn upsert_mall(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<MallBody>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let a = authorize(&state, &headers, "real8:geo:places:write").await?;
    if body.name.trim().is_empty() {
        return Err((StatusCode::BAD_REQUEST, "name is required".into()));
    }
    if !(-90.0..=90.0).contains(&body.latitude) || !(-180.0..=180.0).contains(&body.longitude) {
        return Err((StatusCode::BAD_REQUEST, "coordinates out of range".into()));
    }
    let mut conn = state.pool.begin().await.map_err(err_db)?;
    set_tenant_context(&mut conn, a.env_id())
        .await
        .map_err(err_db)?;
    sqlx::query(
        "INSERT INTO geo.malls (env_id, name, address, stores, latitude, longitude) \
         VALUES ($1, $2, $3, $4, $5, $6) \
         ON CONFLICT (env_id, name) DO UPDATE SET address = EXCLUDED.address, \
           stores = EXCLUDED.stores, latitude = EXCLUDED.latitude, longitude = EXCLUDED.longitude",
    )
    .bind(a.env_id())
    .bind(body.name.trim())
    .bind(body.address.as_deref().unwrap_or(""))
    .bind(body.stores.unwrap_or(0))
    .bind(body.latitude)
    .bind(body.longitude)
    .execute(&mut *conn)
    .await
    .map_err(err_db)?;
    conn.commit().await.map_err(err_db)?;
    Ok(Json(
        serde_json::json!({ "name": body.name.trim(), "stored": true }),
    ))
}

// ── Building tile proxy (DESIGN.md §4) ─────────────────────────────────────

/// A building tile request path.
#[derive(Debug, Deserialize)]
pub struct TilePath {
    /// Zoom level.
    pub z: i32,
    /// Tile X.
    pub x: i32,
    /// Tile Y.
    pub y: i32,
}

/// Read a cached building tile.
///
/// The tile set is an external building-footprint source; the proxy caches a
/// fetched payload by zoom/x/y so a repeated view does not refetch and the
/// upstream account stays a credential reference.
///
/// # Errors
/// Returns `404` when the tile is not cached, `403` when the caller lacks the
/// read scope.
#[utoipa::path(
    get,
    path = "/v1/building-tiles/{z}/{x}/{y}",
    params(
        ("z" = i32, Path, description = "Zoom level"),
        ("x" = i32, Path, description = "Tile X"),
        ("y" = i32, Path, description = "Tile Y")
    ),
    responses(
        (status = 200, description = "Building tile payload"),
        (status = 404, description = "Tile not cached"),
        (status = 403, description = "Missing real8:geo:places:read")
    ),
    security(("real8:geo:places:read" = [])),
    tag = "geo"
)]
pub async fn building_tile(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(path): Path<TilePath>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let a = authorize(&state, &headers, "real8:geo:places:read").await?;
    if !(0..=22).contains(&path.z) {
        return Err((StatusCode::BAD_REQUEST, "zoom out of range".into()));
    }
    let mut conn = state.pool.begin().await.map_err(err_db)?;
    set_tenant_context(&mut conn, a.env_id())
        .await
        .map_err(err_db)?;
    let row = sqlx::query(
        "SELECT payload FROM geo.building_tiles \
         WHERE env_id = $1 AND zoom = $2 AND tile_x = $3 AND tile_y = $4",
    )
    .bind(a.env_id())
    .bind(path.z)
    .bind(path.x)
    .bind(path.y)
    .fetch_optional(&mut *conn)
    .await
    .map_err(err_db)?;
    conn.commit().await.map_err(err_db)?;
    let Some(row) = row else {
        return Err((StatusCode::NOT_FOUND, "tile not cached".into()));
    };
    Ok(Json(row.get::<serde_json::Value, _>("payload")))
}

/// Store a building tile payload in the cache.
///
/// # Errors
/// Returns `400` for an out-of-range zoom.
#[utoipa::path(
    post,
    path = "/v1/building-tiles/{z}/{x}/{y}",
    params(
        ("z" = i32, Path, description = "Zoom level"),
        ("x" = i32, Path, description = "Tile X"),
        ("y" = i32, Path, description = "Tile Y")
    ),
    request_body = serde_json::Value,
    responses(
        (status = 200, description = "Tile stored"),
        (status = 400, description = "Invalid tile"),
        (status = 403, description = "Missing real8:geo:places:write")
    ),
    security(("real8:geo:places:write" = [])),
    tag = "geo"
)]
pub async fn store_building_tile(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(path): Path<TilePath>,
    Json(body): Json<serde_json::Value>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let a = authorize(&state, &headers, "real8:geo:places:write").await?;
    if !(0..=22).contains(&path.z) {
        return Err((StatusCode::BAD_REQUEST, "zoom out of range".into()));
    }
    let mut conn = state.pool.begin().await.map_err(err_db)?;
    set_tenant_context(&mut conn, a.env_id())
        .await
        .map_err(err_db)?;
    sqlx::query(
        "INSERT INTO geo.building_tiles (env_id, zoom, tile_x, tile_y, payload) \
         VALUES ($1, $2, $3, $4, $5) \
         ON CONFLICT (env_id, zoom, tile_x, tile_y) DO UPDATE SET payload = EXCLUDED.payload",
    )
    .bind(a.env_id())
    .bind(path.z)
    .bind(path.x)
    .bind(path.y)
    .bind(&body)
    .execute(&mut *conn)
    .await
    .map_err(err_db)?;
    conn.commit().await.map_err(err_db)?;
    Ok(Json(serde_json::json!({
        "z": path.z, "x": path.x, "y": path.y, "stored": true
    })))
}

/// Whether a database error reports a missing extension.
fn is_missing_extension(error: &sqlx::Error) -> bool {
    let text = error.to_string();
    text.contains("cube") || text.contains("earthdistance") || text.contains("function ll_to_earth")
}
