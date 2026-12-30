// SPDX-FileCopyrightText: Copyright Logically Magic Inc. <hello@logicallymagic.com>
// SPDX-FileCopyrightText: Copyright Hamid Jahanzad <Hamid@Jahanzad.com>
// SPDX-FileCopyrightText: Copyright Contributors to the Real8:Geo
// SPDX-License-Identifier: Apache-2.0

//! Axum server setup for Real8:Geo - state binding and routes (`DESIGN.md` §4).

use crate::handlers::{self, AppState};
use axum::routing::{get, post};

/// Build the geo service state from the shell core.
pub async fn build_state(core: sentin8::shell::ServiceCore) -> anyhow::Result<AppState> {
    let config = crate::config::GeoConfig::from_env();
    let workload_registry = match sentin8::auth::workload_registry::WorkloadMap::boot_load(
        "real8:geo",
    )
    .await
    {
        Ok(map) => map,
        Err(error) => {
            tracing::warn!(%error, "geo: workload registry map unavailable at boot - certificate fallback fails closed");
            sentin8::auth::workload_registry::WorkloadMap::boot_load_empty("real8:geo")
        }
    };
    Ok(AppState {
        config: std::sync::Arc::new(config),
        pool: core.pool.clone(),
        policy: core.admin.policy.clone(),
        workload_registry,
    })
}

/// Add geo routes onto the shell router.
pub fn routes(router: axum::Router<AppState>) -> axum::Router<AppState> {
    router
        .route("/v1/health", get(handlers::health))
        .route("/v1/places", get(handlers::list_places))
        .route("/v1/places/resolve", post(handlers::resolve_place))
        .route("/v1/places/search", get(handlers::search_places))
        .route(
            "/v1/schools",
            get(handlers::list_schools).post(handlers::upsert_school),
        )
        .route(
            "/v1/malls",
            get(handlers::list_malls).post(handlers::upsert_mall),
        )
        .route(
            "/v1/building-tiles/{z}/{x}/{y}",
            get(handlers::building_tile).post(handlers::store_building_tile),
        )
        // Operator surface (SDUI, DESIGN.md §4)
        .route("/v1/admin/ui/{*page}", get(crate::admin_ui::get_admin_ui))
        .route("/v1/admin/overview", get(crate::admin_ui::admin_overview))
        .route("/v1/admin/places", get(crate::admin_ui::admin_places))
        .route(
            "/v1/admin/addresses",
            get(crate::admin_ui::admin_addresses).post(crate::admin_ui::admin_seed_addresses),
        )
        .route(
            "/v1/admin/schools",
            get(crate::admin_ui::admin_schools).post(crate::admin_ui::admin_upsert_school),
        )
        .route(
            "/v1/admin/schools/seed",
            post(crate::admin_ui::admin_seed_schools),
        )
        .route(
            "/v1/admin/malls",
            get(crate::admin_ui::admin_malls).post(crate::admin_ui::admin_upsert_mall),
        )
        .route(
            "/v1/admin/malls/seed",
            post(crate::admin_ui::admin_seed_malls),
        )
        .route("/v1/admin/settings", get(crate::admin_ui::admin_settings))
}
