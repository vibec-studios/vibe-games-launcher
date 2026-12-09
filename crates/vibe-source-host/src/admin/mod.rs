//! Admin-API unter `/admin/api/…` (siehe `docs/ADMIN-API.md`).

pub mod session;

pub(crate) mod games;
pub(crate) mod github;
pub(crate) mod misc;
pub(crate) mod uploads;

use axum::extract::DefaultBodyLimit;
use axum::routing::{get, post, put};
use axum::Router;

use crate::early_access as ea;
use crate::state::AppState;

pub(crate) fn routes(state: AppState) -> Router {
    let chunk_limit = state.config.upload_chunk_bytes as usize + (1 << 20);
    let media_limit = state.config.max_media_bytes as usize + (1 << 20);
    let a = |p: &str| format!("/admin/api{p}");

    let protected = Router::new()
        .route(&a("/auth/me"), get(session::me))
        .route(&a("/auth/password"), post(session::change_password))
        .route(&a("/auth/totp/setup"), post(session::totp_setup))
        .route(&a("/auth/totp/enable"), post(session::totp_enable))
        .route(&a("/auth/totp/disable"), post(session::totp_disable))
        .route(
            &a("/admins"),
            get(misc::list_admins).post(misc::create_admin),
        )
        .route(
            &a("/admins/{id}"),
            axum::routing::delete(misc::delete_admin),
        )
        .route(
            &a("/admins/{id}/password"),
            post(misc::reset_admin_password),
        )
        .route(&a("/overview"), get(misc::overview))
        .route(
            &a("/settings"),
            get(misc::get_settings).patch(misc::patch_settings),
        )
        .route(&a("/audit"), get(misc::audit_log))
        .route(&a("/jobs"), get(misc::list_jobs))
        .route(&a("/jobs/{id}"), get(misc::get_job))
        .route(&a("/storage"), get(misc::storage))
        .route(&a("/storage/gc"), post(misc::run_gc))
        .route(&a("/storage/retention"), put(misc::put_retention))
        .route(
            &a("/storage/retention/preview"),
            get(misc::retention_preview),
        )
        .route(&a("/storage/cdn/{id}"), put(misc::put_cdn))
        .route(
            &a("/early-access"),
            get(ea::list_programs).post(ea::create_program),
        )
        .route(
            &a("/early-access/{id}"),
            get(ea::get_program)
                .patch(ea::patch_program)
                .delete(ea::delete_program),
        )
        .route(&a("/early-access/{id}/invites"), post(ea::create_invite))
        .route(
            &a("/early-access/{id}/invites/{invite}"),
            axum::routing::delete(ea::revoke_invite),
        )
        .route(&a("/early-access/{id}/members"), get(ea::list_members))
        .route(
            &a("/early-access/{id}/members/{principal}"),
            put(ea::decide_member).delete(ea::delete_member),
        )
        .route(&a("/blobs/{sha}"), get(misc::download_blob))
        .route(
            &a("/access-keys"),
            get(misc::list_keys).post(misc::create_key),
        )
        .route(
            &a("/access-keys/{id}"),
            axum::routing::delete(misc::delete_key),
        )
        .route(&a("/access-keys/{id}/revoke"), post(misc::revoke_key))
        .route(
            &a("/games"),
            get(games::list_games).post(games::create_game),
        )
        .route(&a("/games/order"), put(games::order_games))
        .route(
            &a("/games/{id}"),
            get(games::get_game)
                .patch(games::patch_game)
                .delete(games::delete_game),
        )
        .route(
            &a("/games/{id}/gallery"),
            post(games::add_gallery).put(games::order_gallery),
        )
        .route(
            &a("/games/{id}/gallery/{item}"),
            axum::routing::patch(games::patch_gallery).delete(games::delete_gallery),
        )
        .route(
            &a("/games/{id}/versions"),
            get(games::list_versions).post(games::create_version),
        )
        .route(
            &a("/games/{id}/versions/{version}"),
            get(games::get_version)
                .patch(games::patch_version)
                .delete(games::delete_version),
        )
        .route(
            &a("/games/{id}/versions/{version}/builds"),
            post(games::create_build),
        )
        .route(&a("/games/{id}/github-import"), post(github::import))
        .route(
            &a("/builds/{id}"),
            get(games::get_build)
                .patch(games::patch_build)
                .delete(games::delete_build),
        )
        .route(&a("/uploads"), post(uploads::create))
        .route(
            &a("/uploads/{id}"),
            get(uploads::get)
                .put(uploads::put_chunk)
                .delete(uploads::delete)
                .layer(DefaultBodyLimit::max(chunk_limit)),
        )
        .route(&a("/uploads/{id}/complete"), post(uploads::complete))
        .route(
            &a("/media"),
            post(uploads::upload_media).layer(DefaultBodyLimit::max(media_limit)),
        )
        .route(&a("/media/{id}"), get(uploads::get_media_handler))
        .route(&a("/github/releases"), get(github::releases))
        .route(&a("/github/manifest"), get(github::manifest))
        .route(
            &a("/github/links"),
            get(github::list_links).post(github::create_link),
        )
        .route(
            &a("/github/links/{id}"),
            axum::routing::patch(github::patch_link).delete(github::delete_link),
        )
        .route(&a("/github/links/{id}/poll"), post(github::poll_link))
        .route_layer(session::RequireAdminLayer {
            state: state.clone(),
        });

    let open = Router::new()
        .route(&a("/meta"), get(misc::meta))
        .route(&a("/auth/login"), post(session::login))
        .route(&a("/auth/logout"), post(session::logout));

    protected
        .merge(open)
        .layer(DefaultBodyLimit::max(2 << 20))
        .with_state(state)
}
