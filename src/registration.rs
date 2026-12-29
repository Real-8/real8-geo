// SPDX-FileCopyrightText: Copyright Logically Magic Inc. <hello@logicallymagic.com>
// SPDX-FileCopyrightText: Copyright Hamid Jahanzad <Hamid@Jahanzad.com>
// SPDX-FileCopyrightText: Copyright Contributors to the Real8:Geo
// SPDX-License-Identifier: Apache-2.0

//! Service self-registration data for Real8:Geo (`DESIGN.md` §8).

use sentin8::registration::{
    AdminScope, AdminUi, AdminUiPage, ErrorCode, M2mGrant, PgRole, PolicySetDecl, Registration,
    SqlMigration,
};

const PG_ROLES: &[PgRole] = &[PgRole {
    scope: "real8:geo:read,real8:geo:write",
    role: "real8_geo_service",
    bypass_rls: false,
    database: "real8",
    cross_schema_grants: &[],
}];

const M2M_GRANTS: &[M2mGrant] = &[
    M2mGrant {
        workload: "real8:geo",
        scopes: &[
            "sentin8:bus:produce",
            "sentin8:bus:consume",
            "sentin8:stat:measure",
            "real8:geo:admin",
        ],
    },
    M2mGrant {
        workload: "geo",
        scopes: &[
            "sentin8:bus:produce",
            "sentin8:bus:consume",
            "sentin8:stat:measure",
            "real8:geo:admin",
        ],
    },
    M2mGrant {
        workload: "geo-audit",
        scopes: &["sentin8:sys:audit:write"],
    },
    M2mGrant {
        workload: "real8:geo-policy",
        scopes: &["sentin8:bus:consume", "sentin8:stat:measure"],
    },
    M2mGrant {
        workload: "geo-policy",
        scopes: &["sentin8:stat:measure"],
    },
    M2mGrant {
        workload: "real8-geo-tls",
        scopes: &["sentin8:sys:instances:read"],
    },
];

const ADMIN_SCOPES: &[AdminScope] = &[
    AdminScope::Typed {
        role: "real8:geo:admin",
        scope: "real8:geo:places:read",
    },
    AdminScope::Typed {
        role: "real8:geo:admin",
        scope: "real8:geo:places:write",
    },
];

const SCOPE_MIRROR_POLICIES: &str = "permit(principal, action == Action::\"real8:geo:places:read\", resource) when { principal.scopes.contains(\"real8:geo:places:read\") };\n\
permit(principal, action == Action::\"real8:geo:places:read\", resource) when { principal.scopes.contains(\"sentin8:sys:admin\") };\n\
permit(principal, action == Action::\"real8:geo:places:write\", resource) when { principal.scopes.contains(\"real8:geo:places:write\") };\n\
permit(principal, action == Action::\"real8:geo:places:write\", resource) when { principal.scopes.contains(\"sentin8:sys:admin\") };\n";

const ADMIN_UI_PAGES: &[AdminUiPage] = &[
    AdminUiPage {
        route: "overview",
        label: "Overview",
        ui_endpoint: "/v1/admin/ui/overview",
        data_endpoint: "/v1/admin/overview",
        icon: "0xe1b1",
    },
    AdminUiPage {
        route: "places",
        label: "Places",
        ui_endpoint: "/v1/admin/ui/places",
        data_endpoint: "/v1/admin/places",
        icon: "0xe55f",
    },
    AdminUiPage {
        route: "addresses",
        label: "Address Digests",
        ui_endpoint: "/v1/admin/ui/addresses",
        data_endpoint: "/v1/admin/addresses",
        icon: "0xe8b0",
    },
    AdminUiPage {
        route: "addresses/new",
        label: "Resolve Address",
        ui_endpoint: "/v1/admin/ui/addresses/new",
        data_endpoint: "/v1/admin/addresses",
        icon: "0xe148",
    },
    AdminUiPage {
        route: "schools",
        label: "Schools",
        ui_endpoint: "/v1/admin/ui/schools",
        data_endpoint: "/v1/admin/schools",
        icon: "0xe80c",
    },
    AdminUiPage {
        route: "malls",
        label: "Malls",
        ui_endpoint: "/v1/admin/ui/malls",
        data_endpoint: "/v1/admin/malls",
        icon: "0xe54e",
    },
    AdminUiPage {
        route: "settings",
        label: "Settings",
        ui_endpoint: "/v1/admin/ui/settings",
        data_endpoint: "/v1/admin/settings",
        icon: "0xe8b8",
    },
];

/// The admin UI page routes this service publishes (contract-test input).
#[allow(dead_code)]
pub fn admin_ui_pages() -> Vec<&'static str> {
    ADMIN_UI_PAGES.iter().map(|page| page.route).collect()
}

const POLICIES: &[PolicySetDecl] = &[PolicySetDecl {
    policy_set_name: "scope-mirror",
    description: "Action-granular scope permits for real8:geo over the live effective scope set.",
    policies: SCOPE_MIRROR_POLICIES,
    schema: None,
    mode: "enforced",
    default_enabled: true,
}];

const ERROR_CODES: &[ErrorCode] = &[
    ErrorCode {
        enum_name: "Invalid",
        error_code: "real8.geo.invalid",
        status_code: 400,
    },
    ErrorCode {
        enum_name: "Conflict",
        error_code: "real8.geo.conflict",
        status_code: 409,
    },
];

const SQL_1_INIT: &str = include_str!("../sql/init.sql");

/// Static service identity used by registration and drift tests.
#[allow(dead_code)]
pub fn service_info() -> (&'static str, &'static str, &'static str, &'static str) {
    ("real8:geo", "real8-geo", "/v1/health", "/openapi.json")
}

/// Print the registration JSON for a requested section.
pub fn print(section: Option<String>) -> anyhow::Result<()> {
    #[cfg(not(test))]
    let dump: fn() -> serde_json::Value = crate::OPENAPI_DUMP;
    #[cfg(test)]
    let dump: fn() -> serde_json::Value = || serde_json::Value::Null;

    let reg = Registration {
        service_type: "real8:geo",
        subdomain: "real8-geo",
        exposure: "internal",
        health_path: "/v1/health",
        admin_scopes: ADMIN_SCOPES,
        error_codes: ERROR_CODES,
        consent_providers: &[],
        consent_flows: &[],
        admin_ui: Some(AdminUi {
            label: "Geo",
            icon: "0xe55f",
            service_flag: "real8:geo",
            pages: ADMIN_UI_PAGES,
        }),
        sql_migrations: vec![SqlMigration {
            version: 1,
            name: "init",
            sql: SQL_1_INIT,
        }],
        pg_roles: PG_ROLES,
        policies: POLICIES,
        relations: &[],
        event_triggers: &[],
        schedules: &[],
        audit_findings: None,
        service_actions: None,
        m2m_grants: Some(M2M_GRANTS),
        openapi_url: "/openapi.json",
        openapi: dump,
    };
    sentin8::registration::print_registration(section, &reg, dump)
}
