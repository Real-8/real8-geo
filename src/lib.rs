// SPDX-FileCopyrightText: Copyright Logically Magic Inc. <hello@logicallymagic.com>
// SPDX-FileCopyrightText: Copyright Hamid Jahanzad <Hamid@Jahanzad.com>
// SPDX-FileCopyrightText: Copyright Contributors to the Real8:Geo
// SPDX-License-Identifier: Apache-2.0

//! Geocoded place index keyed by address digest. See DESIGN.md.
pub mod admin_ui;
pub mod auth;
pub mod config;
pub mod handlers;
pub mod normalize;
pub mod openapi;
pub mod policy;
pub mod registration;
pub mod seed;
pub mod server;

#[allow(dead_code)]
static OPENAPI_DUMP: fn() -> serde_json::Value = || {
    use utoipa::OpenApi as _;
    serde_json::to_value(openapi::GeoOpenApi::openapi()).unwrap_or(serde_json::Value::Null)
};
