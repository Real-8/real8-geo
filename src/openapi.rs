// SPDX-FileCopyrightText: Copyright Logically Magic Inc. <hello@logicallymagic.com>
// SPDX-FileCopyrightText: Copyright Hamid Jahanzad <Hamid@Jahanzad.com>
// SPDX-FileCopyrightText: Copyright Contributors to the Real8:Geo
// SPDX-License-Identifier: Apache-2.0

//! OpenAPI document for Real8:Geo.

use crate::admin_ui;
use crate::handlers;
use utoipa::OpenApi;

/// The geo service's HTTP contract.
#[derive(OpenApi)]
#[openapi(
    paths(
        handlers::health,
        handlers::list_places,
        handlers::resolve_place,
        handlers::search_places,
        handlers::list_schools,
        handlers::upsert_school,
        handlers::list_malls,
        handlers::upsert_mall,
        handlers::building_tile,
        handlers::store_building_tile,
        admin_ui::get_admin_ui,
        admin_ui::admin_overview,
        admin_ui::admin_places,
        admin_ui::admin_addresses,
        admin_ui::admin_seed_addresses,
        admin_ui::admin_schools,
        admin_ui::admin_upsert_school,
        admin_ui::admin_seed_schools,
        admin_ui::admin_malls,
        admin_ui::admin_upsert_mall,
        admin_ui::admin_seed_malls,
        admin_ui::admin_settings,
    ),
    components(schemas(
        handlers::HealthBuild,
        handlers::PlaceView,
        handlers::ResolveBody,
        handlers::SchoolView,
        handlers::SchoolBody,
        handlers::MallView,
        handlers::MallBody,
    )),
    tags(
        (name = "geo", description = "Real8:Geo - geocoded place index"),
        (name = "meta", description = "Liveness"),
        (name = "admin-ui", description = "SDUI admin UI"),
    )
)]
pub struct GeoOpenApi;
