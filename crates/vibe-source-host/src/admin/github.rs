//! Admin-Endpunkte für GitHub: Releases auflisten, importieren (ein Asset oder Einzeldateien laut
//! `manifest.json`), Verknüpfungen (Auto-Import) verwalten.

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::{json, Value};
use vibe_source_protocol::LaunchConfig;

use crate::admin::games::get_game_row;
use crate::admin::session::AdminSession;
use crate::error::{AppError, AppResult};
use crate::github::{self, LinkDto, LinkRow, ReleasesResult, LINK_COLS};
use crate::jobs::{self, BuildImportParams, BuildSource, NewVersion};
use crate::release_manifest;
use crate::state::AppState;
use crate::util::{self, ClientIp, JsonBody, PathParams, QueryParams};

#[derive(Deserialize)]
pub(crate) struct RepoQuery {
    repo: String,
}

fn normalize_repo(repo: &str) -> String {
    repo.trim()
        .trim_start_matches("https://github.com/")
        .trim_end_matches('/')
        .to_string()
}

pub(crate) async fn releases(
    State(state): State<AppState>,
    _s: AdminSession,
    QueryParams(q): QueryParams<RepoQuery>,
) -> AppResult<Response> {
    let repo = normalize_repo(&q.repo);
    let items = match state.github.releases(&repo, 30, None).await? {
        ReleasesResult::Releases { items, .. } => items,
        ReleasesResult::NotModified => vec![],
    };
    let imported: Vec<(String, String, String, String)> =
        sqlx::query_as("SELECT tag, platform, game_id, version FROM github_imports WHERE repo = ?")
            .bind(repo.to_lowercase())
            .fetch_all(&state.db)
            .await?;
    let out: Vec<Value> = items
        .into_iter()
        .map(|r| {
            let imp: Vec<Value> = imported
                .iter()
                .filter(|(t, ..)| *t == r.tag_name)
                .map(|(_, p, g, v)| json!({ "platform": p, "gameId": g, "version": v }))
                .collect();
            json!({
                "id": r.id,
                "tag": r.tag_name,
                "version": util::version_from_tag(&r.tag_name),
                "name": r.name,
                "body": r.body,
                "prerelease": r.prerelease,
                "draft": r.draft,
                "publishedAt": r.published_at,
                "htmlUrl": r.html_url,
                "assets": r.assets.iter().map(|a| json!({
                    "id": a.id, "name": a.name, "size": a.size, "contentType": a.content_type, "digest": a.digest,
                    "platformGuess": util::guess_platform(&a.name),
                })).collect::<Vec<_>>(),
                "imported": imp,
                "manifestAssetId": release_manifest::find_manifest_asset(&r.assets).map(|a| a.id),
            })
        })
        .collect();
    Ok(axum::Json(json!({ "items": out, "repo": repo })).into_response())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ManifestQuery {
    repo: String,
    release_id: u64,
    #[serde(default)]
    asset_id: Option<u64>,
}

/// `GET /github/manifest?repo=&releaseId=&assetId=` – liest die `manifest.json` eines Releases und
/// zeigt, welche Dateien beim Import geladen würden.
pub(crate) async fn manifest(
    State(state): State<AppState>,
    _s: AdminSession,
    QueryParams(q): QueryParams<ManifestQuery>,
) -> AppResult<Response> {
    let repo = normalize_repo(&q.repo);
    github::validate_repo(&repo)?;
    let preview = release_manifest::preview(&state, &repo, q.release_id, q.asset_id).await?;
    Ok(axum::Json(preview).into_response())
}

#[derive(Deserialize, Default, PartialEq, Eq, Clone, Copy)]
#[serde(rename_all = "lowercase")]
pub(crate) enum ImportMode {
    /// Ein Asset (ZIP oder Einzeldatei).
    #[default]
    Asset,
    /// Einzeldateien laut `manifest.json`; `assetId` ist dann das Manifest-Asset.
    Manifest,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ImportBody {
    repo: String,
    asset_id: u64,
    #[serde(default)]
    mode: ImportMode,
    /// Pflicht bei `mode = "manifest"`.
    #[serde(default)]
    release_id: Option<u64>,
    platform: String,
    version: String,
    #[serde(default)]
    tag: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    changelog: Option<String>,
    #[serde(default)]
    channel: Option<String>,
    #[serde(default)]
    released_at: Option<String>,
    #[serde(default)]
    publish: bool,
    #[serde(default)]
    replace: bool,
    #[serde(default)]
    launch: Option<LaunchConfig>,
}

pub(crate) async fn import(
    State(state): State<AppState>,
    s: AdminSession,
    ip: ClientIp,
    PathParams(game_id): PathParams<String>,
    JsonBody(b): JsonBody<ImportBody>,
) -> AppResult<Response> {
    get_game_row(&state, &game_id).await?;
    github::validate_repo(&b.repo)?;
    let source = match b.mode {
        ImportMode::Asset => BuildSource::Github {
            repo: b.repo.clone(),
            asset_id: b.asset_id,
        },
        ImportMode::Manifest => BuildSource::GithubManifest {
            repo: b.repo.clone(),
            release_id: b.release_id.ok_or_else(|| {
                AppError::validation("`releaseId` fehlt (nötig für den Import per manifest.json)")
            })?,
            manifest_asset_id: b.asset_id,
        },
    };
    let params = BuildImportParams {
        game_id: game_id.clone(),
        version: b.version.trim().to_string(),
        platform: b.platform,
        source,
        format: Default::default(),
        launch: b.launch,
        replace: b.replace,
        base_build_id: None,
        create_version: Some(NewVersion {
            title: b.title,
            changelog: b.changelog,
            channel: b.channel,
            released_at: b.released_at,
            publish: b.publish,
        }),
        github_tag: b.tag.filter(|t| !t.trim().is_empty()),
        github_link_id: None,
    };
    let job = jobs::enqueue_build_import(&state, params.clone(), Some(&s.admin_id)).await?;
    state
        .audit(
            s.actor(),
            "github.import",
            Some(&format!("{game_id}@{}", params.version)),
            json!({ "repo": b.repo, "assetId": b.asset_id, "manifest": b.mode == ImportMode::Manifest, "job": job.id }),
            ip.to_opt_string(),
        )
        .await;
    Ok((StatusCode::ACCEPTED, axum::Json(json!({ "job": job }))).into_response())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LinkQuery {
    #[serde(default)]
    game_id: Option<String>,
}

pub(crate) async fn list_links(
    State(state): State<AppState>,
    _s: AdminSession,
    QueryParams(q): QueryParams<LinkQuery>,
) -> AppResult<Response> {
    let rows: Vec<LinkRow> =
        sqlx::query_as(&format!("SELECT {LINK_COLS} FROM github_links WHERE (?1 IS NULL OR game_id = ?1) ORDER BY game_id, created_at"))
            .bind(q.game_id)
            .fetch_all(&state.db)
            .await?;
    Ok(
        axum::Json(json!({ "items": rows.into_iter().map(LinkDto::from).collect::<Vec<_>>() }))
            .into_response(),
    )
}

async fn get_link(state: &AppState, id: &str) -> AppResult<LinkRow> {
    sqlx::query_as::<_, LinkRow>(&format!(
        "SELECT {LINK_COLS} FROM github_links WHERE id = ?"
    ))
    .bind(id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::not_found("Verknüpfung nicht gefunden"))
}

fn check_pattern(p: &str) -> AppResult<()> {
    if p.trim().is_empty() || p.len() > 200 {
        return Err(AppError::validation(
            "Asset-Muster fehlt (z. B. `*-windows.zip`)",
        ));
    }
    Ok(())
}

fn check_platform(p: &str) -> AppResult<()> {
    if vibe_source_protocol::platform::is_known_platform(p) {
        Ok(())
    } else {
        Err(AppError::validation(format!("Unbekannte Plattform `{p}`")))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CreateLink {
    game_id: String,
    repo: String,
    asset_pattern: String,
    platform: String,
    #[serde(default)]
    channel: Option<String>,
    #[serde(default = "yes")]
    auto_import: bool,
    #[serde(default)]
    prereleases_as_beta: bool,
    #[serde(default = "yes")]
    publish: bool,
    /// `asset` oder `manifest`; ohne Angabe `manifest`, wenn das Muster `manifest.json` ist.
    #[serde(default)]
    mode: Option<String>,
}

fn yes() -> bool {
    true
}

pub(crate) async fn create_link(
    State(state): State<AppState>,
    s: AdminSession,
    ip: ClientIp,
    JsonBody(b): JsonBody<CreateLink>,
) -> AppResult<Response> {
    get_game_row(&state, &b.game_id).await?;
    let repo = b.repo.trim().to_string();
    github::validate_repo(&repo)?;
    check_pattern(&b.asset_pattern)?;
    check_platform(&b.platform)?;
    let mode = github::resolve_link_mode(b.mode.as_deref(), &b.asset_pattern)?;
    let channel = b
        .channel
        .map(|c| c.trim().to_string())
        .filter(|c| !c.is_empty())
        .unwrap_or_else(|| "stable".into());
    let id = util::new_id();
    sqlx::query(
        "INSERT INTO github_links (id, game_id, repo, asset_pattern, platform, channel, auto_import, prereleases_as_beta, publish, mode, created_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(&b.game_id)
    .bind(&repo)
    .bind(b.asset_pattern.trim())
    .bind(&b.platform)
    .bind(&channel)
    .bind(b.auto_import)
    .bind(b.prereleases_as_beta)
    .bind(b.publish)
    .bind(&mode)
    .bind(util::now())
    .execute(&state.db)
    .await?;
    state
        .audit(
            s.actor(),
            "github.link_create",
            Some(&b.game_id),
            json!({ "repo": repo, "pattern": b.asset_pattern, "mode": mode }),
            ip.to_opt_string(),
        )
        .await;
    Ok((
        StatusCode::CREATED,
        axum::Json(LinkDto::from(get_link(&state, &id).await?)),
    )
        .into_response())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PatchLink {
    repo: Option<String>,
    asset_pattern: Option<String>,
    platform: Option<String>,
    channel: Option<String>,
    auto_import: Option<bool>,
    prereleases_as_beta: Option<bool>,
    publish: Option<bool>,
    mode: Option<String>,
}

pub(crate) async fn patch_link(
    State(state): State<AppState>,
    s: AdminSession,
    PathParams(id): PathParams<String>,
    JsonBody(p): JsonBody<PatchLink>,
) -> AppResult<Response> {
    let mut l = get_link(&state, &id).await?;
    let mut reset_etag = false;
    if let Some(r) = p.repo {
        let r = r.trim().to_string();
        github::validate_repo(&r)?;
        reset_etag = r != l.repo;
        l.repo = r;
    }
    if let Some(a) = p.asset_pattern {
        check_pattern(&a)?;
        reset_etag = true;
        l.asset_pattern = a.trim().to_string();
    }
    if let Some(pl) = p.platform {
        check_platform(&pl)?;
        l.platform = pl;
    }
    if let Some(c) = p.channel {
        let c = c.trim().to_string();
        if c.is_empty() {
            return Err(AppError::validation("Kanal fehlt"));
        }
        l.channel = c;
    }
    if let Some(v) = p.auto_import {
        l.auto_import = v;
    }
    if let Some(v) = p.prereleases_as_beta {
        reset_etag |= v != l.prereleases_as_beta;
        l.prereleases_as_beta = v;
    }
    if let Some(v) = p.publish {
        l.publish = v;
    }
    if let Some(m) = p.mode {
        let m = github::resolve_link_mode(Some(&m), &l.asset_pattern)?;
        reset_etag |= m != l.mode;
        l.mode = m;
    }
    if reset_etag {
        l.etag = None;
    }
    sqlx::query(
        "UPDATE github_links SET repo = ?, asset_pattern = ?, platform = ?, channel = ?, auto_import = ?, prereleases_as_beta = ?, publish = ?, mode = ?, etag = ? WHERE id = ?",
    )
    .bind(&l.repo)
    .bind(&l.asset_pattern)
    .bind(&l.platform)
    .bind(&l.channel)
    .bind(l.auto_import)
    .bind(l.prereleases_as_beta)
    .bind(l.publish)
    .bind(&l.mode)
    .bind(&l.etag)
    .bind(&id)
    .execute(&state.db)
    .await?;
    state
        .audit(
            s.actor(),
            "github.link_update",
            Some(&l.game_id),
            json!({ "id": id }),
            None,
        )
        .await;
    Ok(axum::Json(LinkDto::from(get_link(&state, &id).await?)).into_response())
}

pub(crate) async fn delete_link(
    State(state): State<AppState>,
    s: AdminSession,
    PathParams(id): PathParams<String>,
) -> AppResult<StatusCode> {
    let l = get_link(&state, &id).await?;
    sqlx::query("DELETE FROM github_links WHERE id = ?")
        .bind(&id)
        .execute(&state.db)
        .await?;
    state
        .audit(
            s.actor(),
            "github.link_delete",
            Some(&l.game_id),
            json!({ "repo": l.repo }),
            None,
        )
        .await;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn poll_link(
    State(state): State<AppState>,
    s: AdminSession,
    PathParams(id): PathParams<String>,
) -> AppResult<Response> {
    let l = get_link(&state, &id).await?;
    let res = github::poll_link(&state, &l, false).await;
    state
        .audit(
            s.actor(),
            "github.poll",
            Some(&l.game_id),
            json!({ "repo": l.repo }),
            None,
        )
        .await;
    let jobs = res?;
    Ok(
        axum::Json(json!({ "link": LinkDto::from(get_link(&state, &id).await?), "jobs": jobs }))
            .into_response(),
    )
}
