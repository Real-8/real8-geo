// SPDX-FileCopyrightText: Copyright Logically Magic Inc. <hello@logicallymagic.com>
// SPDX-FileCopyrightText: Copyright Hamid Jahanzad <Hamid@Jahanzad.com>
// SPDX-FileCopyrightText: Copyright Contributors to the Real8:Geo
// SPDX-License-Identifier: Apache-2.0

//! Real8:Geo operator surface - SDUI page and data definitions (`DESIGN.md`
//! §4).
//!
//! The console renders what this service describes here; the sidebar entries
//! are published by the `admin_ui` block of the service registration.

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::Json;
use sentin8::sdui::page::{AdminPage, AdminUiPage};
use sentin8::sdui::response::AdminUiResponse;
use sentin8::sdui::widget::{
    FormFieldType, FormMethod, SduiWidget, TextAlign, WidgetCard, WidgetDataTable,
    WidgetDataTableColumn, WidgetForm, WidgetFormField, WidgetText, WidgetTextType,
};
use sqlx::Row;
use uuid::Uuid;

use crate::handlers::AppState;

/// Scopes that may open the geo operator surface.
const READ_SCOPES: &[&str] = &["real8:geo:places:read", "real8:geo:places:write"];

/// Authorize any one of the given Shield actions after identity verification.
async fn authorize_any(
    state: &AppState,
    headers: &HeaderMap,
    actions: &[&str],
) -> Result<crate::auth::AuthContext, (StatusCode, String)> {
    let a = crate::auth::verify(&state.workload_registry, &state.config, headers).await?;
    let mut last = None;
    for action in actions {
        match crate::policy::require(
            &state.policy,
            &a,
            headers,
            sentin8::shield::EvalTarget::new(*action),
        )
        .await
        {
            Ok(_) => return Ok(a),
            Err(error) => last = Some(error),
        }
    }
    Err(last.unwrap_or((
        StatusCode::FORBIDDEN,
        "missing a real8:geo read scope".into(),
    )))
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

fn db_err() -> (StatusCode, String) {
    (StatusCode::INTERNAL_SERVER_ERROR, "database error".into())
}

fn float_value(value: &serde_json::Value) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| value.as_str().and_then(|s| s.trim().parse::<f64>().ok()))
}

fn text_value(value: &serde_json::Value) -> Option<String> {
    value
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn col(key: &str, label: &str, sortable: bool) -> WidgetDataTableColumn {
    WidgetDataTableColumn {
        key: key.into(),
        label: label.into(),
        sortable,
        width: None,
        format: None,
    }
}

fn table(columns: Vec<WidgetDataTableColumn>, endpoint: &str, empty: &str) -> SduiWidget {
    SduiWidget::DataTable(WidgetDataTable {
        columns,
        data_endpoint: endpoint.into(),
        sortable: true,
        filterable: true,
        page_size: 50,
        empty_message: Some(empty.into()),
        row_link: None,
        row_actions: vec![],
    })
}

fn card(title: &str, body: &str) -> SduiWidget {
    SduiWidget::Card(WidgetCard {
        title: Some(title.into()),
        subtitle: None,
        children: vec![SduiWidget::Text(WidgetText {
            text: body.into(),
            text_type: WidgetTextType::Body,
            align: TextAlign::Left,
            max_lines: None,
        })],
        actions: vec![],
    })
}

fn form_field(
    key: &str,
    label: &str,
    field_type: FormFieldType,
    required: bool,
    placeholder: Option<&str>,
    help_text: Option<&str>,
) -> WidgetFormField {
    WidgetFormField {
        key: key.into(),
        label: label.into(),
        field_type,
        required,
        placeholder: placeholder.map(Into::into),
        default_value: None,
        options: None,
        validation: None,
        width: None,
        help_text: help_text.map(Into::into),
        visible_if: None,
    }
}

/// Resolve one admin page definition, or `None` for an unknown route.
///
/// Pure: no state, no authentication. The handler authorizes and then calls
/// this; the contract test asserts every registered page resolves.
pub fn page_definition(page: &str) -> Option<AdminUiPage> {
    match page {
        "overview" => Some(
            AdminPage::new("Geo Overview")
                .widget(card(
                    "Place index",
                    "Real8:Geo resolves one normalized address digest to one geocoded \
                 place. The place index is derived from the coordinates and the digest, \
                 so map, listing and valuation reads agree on the same position.",
                ))
                .widget(table(
                    vec![col("metric", "Metric", true), col("value", "Value", true)],
                    "/overview",
                    "No place activity yet.",
                ))
                .build(),
        ),
        "places" => Some(
            AdminPage::new("Places")
                .widget(card(
                    "Resolved places",
                    "Every resolved address appears here. A repeated resolve with the \
                 same coordinates returns the existing place; different coordinates \
                 under one digest conflict.",
                ))
                .widget(table(
                    vec![
                        col("address", "Address", true),
                        col("municipality", "Municipality", true),
                        col("postal_code", "Postal code", true),
                        col("latitude", "Latitude", true),
                        col("longitude", "Longitude", true),
                        col("geohash", "Geohash", true),
                    ],
                    "/places",
                    "No places resolved yet.",
                ))
                .build(),
        ),
        "addresses" => Some(
            AdminPage::new("Address Digests")
                .widget(card(
                    "Address registry",
                    "An address digest is the SHA-256 of the lowercase, whitespace-collapsed \
                 address text. Two listings that write the same address differently share \
                 one digest and therefore one place.",
                ))
                .widget(table(
                    vec![
                        col("address", "Address", true),
                        col("digest", "Digest", false),
                        col("postal_code", "Postal code", true),
                    ],
                    "/addresses",
                    "No address digests recorded yet.",
                ))
                .build(),
        ),
        "addresses/new" => Some(
            AdminPage::new("Resolve Address")
                .widget(card(
                    "Resolve one address",
                    "Resolve an address to a geocoded place. The digest is computed \
                 server-side from the address text; the caller never supplies it.",
                ))
                .widget(SduiWidget::Form(WidgetForm {
                    fields: vec![
                        form_field(
                            "address",
                            "Address",
                            FormFieldType::Text,
                            true,
                            Some("12 King Street, Toronto, ON"),
                            None,
                        ),
                        form_field(
                            "latitude",
                            "Latitude",
                            FormFieldType::Decimal,
                            true,
                            Some("43.6487"),
                            None,
                        ),
                        form_field(
                            "longitude",
                            "Longitude",
                            FormFieldType::Decimal,
                            true,
                            Some("-79.3818"),
                            None,
                        ),
                        form_field(
                            "postal_code",
                            "Postal code",
                            FormFieldType::Text,
                            false,
                            None,
                            None,
                        ),
                        form_field(
                            "municipality",
                            "Municipality",
                            FormFieldType::Text,
                            false,
                            None,
                            None,
                        ),
                    ],
                    submit_endpoint: "/v1/admin/addresses".into(),
                    submit_label: "Resolve address".into(),
                    cancel_label: "Cancel".into(),
                    method: FormMethod::Post,
                }))
                .build(),
        ),
        "schools" => Some(
            AdminPage::new("Schools")
                .widget(card(
                    "School point set",
                    "Schools are operator rows, not code constants. Load the deployment \
                 list once, then edit a school through the form; the nearby route reads \
                 the same rows for the map and the listing detail.",
                ))
                .widget(table(
                    vec![
                        col("code", "Code", true),
                        col("name", "Name", true),
                        col("level", "Level", true),
                        col("grade", "Grades", true),
                        col("school_type", "Type", true),
                        col("rating", "Rating", true),
                        col("latitude", "Latitude", true),
                        col("longitude", "Longitude", true),
                    ],
                    "/schools",
                    "No schools loaded yet.",
                ))
                .widget(SduiWidget::Form(WidgetForm {
                    fields: vec![
                        form_field(
                            "code",
                            "Code",
                            FormFieldType::Number,
                            true,
                            Some("157909"),
                            None,
                        ),
                        form_field(
                            "name",
                            "Name",
                            FormFieldType::Text,
                            true,
                            Some("Micheline-Saint-Cyr"),
                            None,
                        ),
                        form_field(
                            "level",
                            "Level",
                            FormFieldType::Text,
                            false,
                            Some("1"),
                            None,
                        ),
                        form_field(
                            "grade",
                            "Grades",
                            FormFieldType::Text,
                            false,
                            Some("JK-6"),
                            None,
                        ),
                        form_field(
                            "school_type",
                            "Type",
                            FormFieldType::Text,
                            false,
                            None,
                            None,
                        ),
                        form_field("rating", "Rating", FormFieldType::Text, false, None, None),
                        form_field(
                            "latitude",
                            "Latitude",
                            FormFieldType::Decimal,
                            true,
                            Some("43.58995"),
                            None,
                        ),
                        form_field(
                            "longitude",
                            "Longitude",
                            FormFieldType::Decimal,
                            true,
                            Some("-79.54403"),
                            None,
                        ),
                    ],
                    submit_endpoint: "/v1/admin/schools".into(),
                    submit_label: "Save school".into(),
                    cancel_label: "Cancel".into(),
                    method: FormMethod::Post,
                }))
                .build(),
        ),
        "malls" => Some(
            AdminPage::new("Malls")
                .widget(card(
                    "Mall point set",
                    "Malls are operator rows. Load the deployment list once, then edit a \
                 mall through the form; the nearby route reads the same rows.",
                ))
                .widget(table(
                    vec![
                        col("name", "Name", true),
                        col("address", "Address", true),
                        col("stores", "Stores", true),
                        col("latitude", "Latitude", true),
                        col("longitude", "Longitude", true),
                    ],
                    "/malls",
                    "No malls loaded yet.",
                ))
                .widget(SduiWidget::Form(WidgetForm {
                    fields: vec![
                        form_field(
                            "name",
                            "Name",
                            FormFieldType::Text,
                            true,
                            Some("10 Dundas East"),
                            None,
                        ),
                        form_field(
                            "address",
                            "Address",
                            FormFieldType::Text,
                            false,
                            Some("10 Dundas St E, Toronto, ON M5B 2G9, Canada"),
                            None,
                        ),
                        form_field(
                            "stores",
                            "Stores",
                            FormFieldType::Number,
                            false,
                            Some("35"),
                            None,
                        ),
                        form_field(
                            "latitude",
                            "Latitude",
                            FormFieldType::Decimal,
                            true,
                            Some("43.656693"),
                            None,
                        ),
                        form_field(
                            "longitude",
                            "Longitude",
                            FormFieldType::Decimal,
                            true,
                            Some("-79.380691"),
                            None,
                        ),
                    ],
                    submit_endpoint: "/v1/admin/malls".into(),
                    submit_label: "Save mall".into(),
                    cancel_label: "Cancel".into(),
                    method: FormMethod::Post,
                }))
                .build(),
        ),
        "settings" => Some(
            AdminPage::new("Geo Settings")
                .widget(card(
                    "Geo posture",
                    "The geocoder provider account is an operator choice; its credential \
                 is a secret reference resolved at call time and is never stored or shown.",
                ))
                .widget(table(
                    vec![col("key", "Setting", true), col("value", "Value", false)],
                    "/settings",
                    "No settings.",
                ))
                .build(),
        ),
        _ => None,
    }
}

/// `GET /v1/admin/ui/{page}` - SDUI page definitions for the geo surface.
///
/// # Errors
/// Returns `403` when the caller holds no geo read scope and `404` for an
/// unknown page route.
#[utoipa::path(
    get,
    path = "/v1/admin/ui/{page}",
    params(("page" = String, Path, description = "Admin UI page route")),
    responses(
        (status = 200, description = "SDUI page definition", body = sentin8::sdui::AdminUiResponse),
        (status = 403, description = "Caller lacks a real8:geo read scope"),
        (status = 404, description = "Unknown page")
    ),
    security(("real8:geo:places:read" = [])),
    tag = "admin-ui"
)]
pub async fn get_admin_ui(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(page): Path<String>,
) -> Result<Json<AdminUiResponse>, (StatusCode, String)> {
    let _ = authorize_any(&state, &headers, READ_SCOPES).await?;
    let Some(def) = page_definition(&page) else {
        return Err((
            StatusCode::NOT_FOUND,
            format!("Unknown admin UI page: {page}"),
        ));
    };
    Ok(Json(AdminUiResponse::page(def)))
}

/// `GET /v1/admin/overview` - the geo counters.
#[utoipa::path(
    get,
    path = "/v1/admin/overview",
    responses(
        (status = 200, description = "Overview metrics"),
        (status = 403, description = "Caller lacks a real8:geo read scope")
    ),
    security(("real8:geo:places:read" = [])),
    tag = "admin-ui"
)]
pub async fn admin_overview(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let a = authorize_any(&state, &headers, READ_SCOPES).await?;
    let env_id = a.env_id();
    let mut conn = state.pool.begin().await.map_err(|_| db_err())?;
    set_tenant_context(&mut conn, env_id)
        .await
        .map_err(|_| db_err())?;
    let metrics: Vec<(&str, &str)> = vec![
        (
            "Places",
            "SELECT count(*)::BIGINT FROM geo.places WHERE env_id = $1",
        ),
        (
            "Address digests",
            "SELECT count(*)::BIGINT FROM geo.address_digests WHERE env_id = $1",
        ),
        (
            "Listing links",
            "SELECT count(*)::BIGINT FROM geo.place_listings WHERE env_id = $1",
        ),
    ];
    let mut rows = Vec::with_capacity(metrics.len());
    for (metric, sql) in metrics {
        let value: i64 = sqlx::query_scalar(sql)
            .bind(env_id)
            .fetch_one(&mut *conn)
            .await
            .map_err(|_| db_err())?;
        rows.push(serde_json::json!({ "id": metric, "metric": metric, "value": value }));
    }
    conn.commit().await.map_err(|_| db_err())?;
    Ok(Json(serde_json::Value::Array(rows)))
}

/// `GET /v1/admin/places` - the place table rows.
#[utoipa::path(
    get,
    path = "/v1/admin/places",
    responses(
        (status = 200, description = "Places"),
        (status = 403, description = "Caller lacks a real8:geo read scope")
    ),
    security(("real8:geo:places:read" = [])),
    tag = "admin-ui"
)]
pub async fn admin_places(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let a = authorize_any(&state, &headers, READ_SCOPES).await?;
    let env_id = a.env_id();
    let mut conn = state.pool.begin().await.map_err(|_| db_err())?;
    set_tenant_context(&mut conn, env_id)
        .await
        .map_err(|_| db_err())?;
    let rows = sqlx::query(
        "SELECT id, address_digest, address, municipality, postal_code, latitude, longitude, geohash \
         FROM geo.places WHERE env_id = $1 ORDER BY updated_at DESC LIMIT 200",
    )
    .bind(env_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(|_| db_err())?;
    conn.commit().await.map_err(|_| db_err())?;
    let out: Vec<serde_json::Value> = rows
        .iter()
        .map(|row| {
            let id: Uuid = row.get("id");
            serde_json::json!({
                "id": id.to_string(),
                "address_digest": row.get::<String, _>("address_digest"),
                "address": row.get::<String, _>("address"),
                "municipality": row.get::<Option<String>, _>("municipality"),
                "postal_code": row.get::<Option<String>, _>("postal_code"),
                "latitude": row.get::<f64, _>("latitude"),
                "longitude": row.get::<f64, _>("longitude"),
                "geohash": row.get::<String, _>("geohash"),
            })
        })
        .collect();
    Ok(Json(serde_json::Value::Array(out)))
}

/// `GET /v1/admin/addresses` - the recorded address digests.
#[utoipa::path(
    get,
    path = "/v1/admin/addresses",
    responses(
        (status = 200, description = "Address digests"),
        (status = 403, description = "Caller lacks a real8:geo read scope")
    ),
    security(("real8:geo:places:read" = [])),
    tag = "admin-ui"
)]
pub async fn admin_addresses(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let a = authorize_any(&state, &headers, READ_SCOPES).await?;
    let env_id = a.env_id();
    let mut conn = state.pool.begin().await.map_err(|_| db_err())?;
    set_tenant_context(&mut conn, env_id)
        .await
        .map_err(|_| db_err())?;
    let rows = sqlx::query(
        "SELECT digest, address, postal_code FROM geo.address_digests \
         WHERE env_id = $1 ORDER BY created_at DESC LIMIT 200",
    )
    .bind(env_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(|_| db_err())?;
    conn.commit().await.map_err(|_| db_err())?;
    let out: Vec<serde_json::Value> = rows
        .iter()
        .map(|row| {
            let digest: String = row.get("digest");
            serde_json::json!({
                "id": digest,
                "digest": digest,
                "address": row.get::<String, _>("address"),
                "postal_code": row.get::<Option<String>, _>("postal_code"),
            })
        })
        .collect();
    Ok(Json(serde_json::Value::Array(out)))
}

/// `POST /v1/admin/addresses` - resolve one address from the SDUI form.
///
/// # Errors
/// Returns `400` when a required field is missing or out of range.
#[utoipa::path(
    post,
    path = "/v1/admin/addresses",
    request_body = serde_json::Value,
    responses(
        (status = 200, description = "Redirect to places"),
        (status = 400, description = "Invalid form input"),
        (status = 403, description = "Caller lacks real8:geo:places:write")
    ),
    security(("real8:geo:places:write" = [])),
    tag = "admin-ui"
)]
pub async fn admin_seed_addresses(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<serde_json::Value>,
) -> Result<Json<AdminUiResponse>, (StatusCode, String)> {
    let _ = authorize_any(&state, &headers, &["real8:geo:places:write"]).await?;
    let address = text_value(&body["address"])
        .ok_or_else(|| (StatusCode::BAD_REQUEST, "address is required".to_string()))?;
    let latitude = float_value(&body["latitude"])
        .ok_or_else(|| (StatusCode::BAD_REQUEST, "latitude is required".to_string()))?;
    let longitude = float_value(&body["longitude"])
        .ok_or_else(|| (StatusCode::BAD_REQUEST, "longitude is required".to_string()))?;
    let request = crate::handlers::ResolveBody {
        address,
        latitude,
        longitude,
        country: text_value(&body["country"]),
        province: text_value(&body["province"]),
        municipality: text_value(&body["municipality"]),
        postal_code: text_value(&body["postal_code"]),
    };
    let _ = crate::handlers::resolve_place(State(state), headers, Json(request)).await?;
    Ok(Json(AdminUiResponse::redirect("places")))
}

/// `GET /v1/admin/schools` - the school point set.
#[utoipa::path(
    get,
    path = "/v1/admin/schools",
    responses(
        (status = 200, description = "Schools"),
        (status = 403, description = "Caller lacks a real8:geo read scope")
    ),
    security(("real8:geo:places:read" = [])),
    tag = "admin-ui"
)]
pub async fn admin_schools(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let a = authorize_any(&state, &headers, READ_SCOPES).await?;
    let env_id = a.env_id();
    let mut conn = state.pool.begin().await.map_err(|_| db_err())?;
    set_tenant_context(&mut conn, env_id)
        .await
        .map_err(|_| db_err())?;
    let rows = sqlx::query(
        "SELECT code, name, level, grade, type, rating, latitude, longitude \
         FROM geo.schools WHERE env_id = $1 ORDER BY name LIMIT 500",
    )
    .bind(env_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(|_| db_err())?;
    let out: Vec<serde_json::Value> = rows
        .iter()
        .map(|row| {
            serde_json::json!({
                "id": row.get::<i32, _>("code"),
                "code": row.get::<i32, _>("code"),
                "name": row.get::<String, _>("name"),
                "level": row.get::<String, _>("level"),
                "grade": row.get::<String, _>("grade"),
                "school_type": row.get::<String, _>("type"),
                "rating": row.get::<String, _>("rating"),
                "latitude": row.get::<f64, _>("latitude"),
                "longitude": row.get::<f64, _>("longitude"),
            })
        })
        .collect();
    Ok(Json(serde_json::Value::Array(out)))
}

/// `POST /v1/admin/schools` - store one school from the SDUI form.
///
/// # Errors
/// Returns `400` for a missing or invalid form field.
#[utoipa::path(
    post,
    path = "/v1/admin/schools",
    request_body = serde_json::Value,
    responses(
        (status = 200, description = "Redirect to schools"),
        (status = 400, description = "Invalid form input"),
        (status = 403, description = "Caller lacks real8:geo:places:write")
    ),
    security(("real8:geo:places:write" = [])),
    tag = "admin-ui"
)]
pub async fn admin_upsert_school(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<serde_json::Value>,
) -> Result<Json<AdminUiResponse>, (StatusCode, String)> {
    let _ = authorize_any(&state, &headers, &["real8:geo:places:write"]).await?;
    let code = body["code"]
        .as_i64()
        .or_else(|| body["code"].as_str().and_then(|s| s.trim().parse::<i64>().ok()))
        .ok_or_else(|| (StatusCode::BAD_REQUEST, "code is required".to_string()))?;
    let code = i32::try_from(code)
        .map_err(|_| (StatusCode::BAD_REQUEST, "code is out of range".to_string()))?;
    let request = crate::handlers::SchoolBody {
        code,
        name: text_value(&body["name"])
            .ok_or_else(|| (StatusCode::BAD_REQUEST, "name is required".to_string()))?,
        level: text_value(&body["level"]),
        language: text_value(&body["language"]),
        grade: text_value(&body["grade"]),
        school_type: text_value(&body["school_type"]),
        rating: text_value(&body["rating"]),
        latitude: float_value(&body["latitude"])
            .ok_or_else(|| (StatusCode::BAD_REQUEST, "latitude is required".to_string()))?,
        longitude: float_value(&body["longitude"])
            .ok_or_else(|| (StatusCode::BAD_REQUEST, "longitude is required".to_string()))?,
    };
    let _ = crate::handlers::upsert_school(State(state), headers, Json(request)).await?;
    Ok(Json(AdminUiResponse::redirect("schools")))
}

/// `POST /v1/admin/schools/seed` - apply the embedded school list.
///
/// Idempotent: a school already stored is left untouched.
#[utoipa::path(
    post,
    path = "/v1/admin/schools/seed",
    request_body = serde_json::Value,
    responses(
        (status = 200, description = "Redirect to schools"),
        (status = 400, description = "Invalid seed list"),
        (status = 403, description = "Caller lacks real8:geo:places:write")
    ),
    security(("real8:geo:places:write" = [])),
    tag = "admin-ui"
)]
pub async fn admin_seed_schools(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(_body): Json<serde_json::Value>,
) -> Result<Json<AdminUiResponse>, (StatusCode, String)> {
    let a = authorize_any(&state, &headers, &["real8:geo:places:write"]).await?;
    let seed = crate::seed::school_profile().map_err(|error| (StatusCode::BAD_REQUEST, error))?;
    let mut conn = state.pool.begin().await.map_err(|_| db_err())?;
    set_tenant_context(&mut conn, a.env_id())
        .await
        .map_err(|_| db_err())?;
    for school in &seed.rows {
        let code: i32 = school
            .number
            .trim()
            .parse()
            .map_err(|_| (StatusCode::BAD_REQUEST, "invalid school number".to_string()))?;
        sqlx::query(
            "INSERT INTO geo.schools \
             (env_id, code, name, level, language, grade, type, rating, latitude, longitude) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) \
             ON CONFLICT (env_id, code) DO NOTHING",
        )
        .bind(a.env_id())
        .bind(code)
        .bind(&school.name)
        .bind(&school.level)
        .bind(&school.language)
        .bind(&school.grades)
        .bind(&school.kind)
        .bind(school.score.to_string())
        .bind(school.latitude)
        .bind(school.longitude)
        .execute(&mut *conn)
        .await
        .map_err(|_| db_err())?;
    }
    conn.commit().await.map_err(|_| db_err())?;
    Ok(Json(AdminUiResponse::redirect("schools")))
}

/// `GET /v1/admin/malls` - the mall point set.
#[utoipa::path(
    get,
    path = "/v1/admin/malls",
    responses(
        (status = 200, description = "Malls"),
        (status = 403, description = "Caller lacks a real8:geo read scope")
    ),
    security(("real8:geo:places:read" = [])),
    tag = "admin-ui"
)]
pub async fn admin_malls(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let a = authorize_any(&state, &headers, READ_SCOPES).await?;
    let env_id = a.env_id();
    let mut conn = state.pool.begin().await.map_err(|_| db_err())?;
    set_tenant_context(&mut conn, env_id)
        .await
        .map_err(|_| db_err())?;
    let rows = sqlx::query(
        "SELECT name, address, stores, latitude, longitude \
         FROM geo.malls WHERE env_id = $1 ORDER BY name LIMIT 500",
    )
    .bind(env_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(|_| db_err())?;
    let out: Vec<serde_json::Value> = rows
        .iter()
        .map(|row| {
            serde_json::json!({
                "id": row.get::<String, _>("name"),
                "name": row.get::<String, _>("name"),
                "address": row.get::<String, _>("address"),
                "stores": row.get::<i32, _>("stores"),
                "latitude": row.get::<f64, _>("latitude"),
                "longitude": row.get::<f64, _>("longitude"),
            })
        })
        .collect();
    Ok(Json(serde_json::Value::Array(out)))
}

/// `POST /v1/admin/malls` - store one mall from the SDUI form.
///
/// # Errors
/// Returns `400` for a missing or invalid form field.
#[utoipa::path(
    post,
    path = "/v1/admin/malls",
    request_body = serde_json::Value,
    responses(
        (status = 200, description = "Redirect to malls"),
        (status = 400, description = "Invalid form input"),
        (status = 403, description = "Caller lacks real8:geo:places:write")
    ),
    security(("real8:geo:places:write" = [])),
    tag = "admin-ui"
)]
pub async fn admin_upsert_mall(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<serde_json::Value>,
) -> Result<Json<AdminUiResponse>, (StatusCode, String)> {
    let _ = authorize_any(&state, &headers, &["real8:geo:places:write"]).await?;
    let request = crate::handlers::MallBody {
        name: text_value(&body["name"])
            .ok_or_else(|| (StatusCode::BAD_REQUEST, "name is required".to_string()))?,
        address: text_value(&body["address"]),
        stores: body["stores"]
            .as_i64()
            .or_else(|| body["stores"].as_str().and_then(|s| s.trim().parse::<i64>().ok()))
            .map(|v| v as i32),
        latitude: float_value(&body["latitude"])
            .ok_or_else(|| (StatusCode::BAD_REQUEST, "latitude is required".to_string()))?,
        longitude: float_value(&body["longitude"])
            .ok_or_else(|| (StatusCode::BAD_REQUEST, "longitude is required".to_string()))?,
    };
    let _ = crate::handlers::upsert_mall(State(state), headers, Json(request)).await?;
    Ok(Json(AdminUiResponse::redirect("malls")))
}

/// `POST /v1/admin/malls/seed` - apply the embedded mall list.
///
/// Idempotent: a mall already stored is left untouched.
#[utoipa::path(
    post,
    path = "/v1/admin/malls/seed",
    request_body = serde_json::Value,
    responses(
        (status = 200, description = "Redirect to malls"),
        (status = 400, description = "Invalid seed list"),
        (status = 403, description = "Caller lacks real8:geo:places:write")
    ),
    security(("real8:geo:places:write" = [])),
    tag = "admin-ui"
)]
pub async fn admin_seed_malls(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(_body): Json<serde_json::Value>,
) -> Result<Json<AdminUiResponse>, (StatusCode, String)> {
    let a = authorize_any(&state, &headers, &["real8:geo:places:write"]).await?;
    let rows = crate::seed::mall_profile().map_err(|error| (StatusCode::BAD_REQUEST, error))?;
    let mut conn = state.pool.begin().await.map_err(|_| db_err())?;
    set_tenant_context(&mut conn, a.env_id())
        .await
        .map_err(|_| db_err())?;
    for mall in &rows {
        sqlx::query(
            "INSERT INTO geo.malls (env_id, name, address, stores, latitude, longitude) \
             VALUES ($1, $2, $3, $4, $5, $6) \
             ON CONFLICT (env_id, name) DO NOTHING",
        )
        .bind(a.env_id())
        .bind(&mall.name)
        .bind(&mall.address)
        .bind(mall.stores)
        .bind(mall.latitude)
        .bind(mall.longitude)
        .execute(&mut *conn)
        .await
        .map_err(|_| db_err())?;
    }
    conn.commit().await.map_err(|_| db_err())?;
    Ok(Json(AdminUiResponse::redirect("malls")))
}

/// `GET /v1/admin/settings` - the geo posture rows.
#[utoipa::path(
    get,
    path = "/v1/admin/settings",
    responses(
        (status = 200, description = "Settings"),
        (status = 403, description = "Caller lacks a real8:geo read scope")
    ),
    security(("real8:geo:places:read" = [])),
    tag = "admin-ui"
)]
pub async fn admin_settings(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let a = authorize_any(&state, &headers, READ_SCOPES).await?;
    let rows = vec![
        serde_json::json!({
            "id": "environment",
            "key": "Environment",
            "value": a.env_id().to_string(),
        }),
        serde_json::json!({
            "id": "digest",
            "key": "Address digest",
            "value": "SHA-256 of the lowercase, whitespace-collapsed address text",
        }),
        serde_json::json!({
            "id": "credential",
            "key": "Geocoder credential",
            "value": "secret reference only - the credential value is never stored",
        }),
    ];
    Ok(Json(serde_json::Value::Array(rows)))
}
