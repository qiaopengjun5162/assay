//! 查询后端（只读）。
//!
//! 边界：**这里不存证据**。原始响应、SHA-256、Lean 证明都是静态对象，
//! 浏览器/买方可以直接下载、离线校验。这个服务只回答「哪一次体检、每条多少分、
//! 随时间怎么变」——也就是静态站装不下的那部分（见 D20）。
//!
//! 所以对外只有四个 GET，没有写接口、没有账号、没有任务队列。
//! 加 HTTP 写接口之前先想清楚：写进来的东西要不要也进证据链？如果要，先设计签名。
//!
//! 唯一的写路径是 [`ingest`]：把一次跑批的产物灌进库。它是**运维/CI 用的 CLI**，
//! 不监听端口、不接受网络请求——「谁能写库」只需要一个人，「谁能查询」才需要一个服务。
//!
//! # 对外错误码
//!
//! 错误响应固定两个字段：`code`（机器分支用，只增不改）与 `error`（中文，给人看）。
//! 状态码由码决定，不另算一条路径（见 [`ApiCode::status`]）。
//!
//! | code | HTTP | 什么时候 |
//! |---|---|---|
//! | `not_ingested` | 404 | 库里一次体检记录都没有（还没灌数） |
//! | `run_not_found` | 404 | 指定的 run 不存在 |
//! | `dataset_not_found` | 404 | 指定数据集没有记录 |
//! | `invalid_query` | 400 | 查询参数不合法；**不回** axum/serde 原文 |
//! | `internal` | 500 | 数据库不可用等；响应里不含任何内部细节 |
//!
//! 内部错误的原文只进日志。这条不是洁癖：sqlx 的错误里带表名、列名甚至参数值，
//! 直接回给调用方等于把库结构送出去。

pub mod ingest;
pub mod query;

use axum::extract::rejection::QueryRejection;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use query::DatasetQuery;
use serde::Serialize;
use sqlx::postgres::PgPoolOptions;
use sqlx::{FromRow, PgPool};
use std::time::Duration;

/// 浙江省平台的固定主键，与 migrations 里的 insert 对应。
const PLATFORM_ZJ: i16 = 1;

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
}

#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    /// 数据库不可用 / 查询失败。**不对外暴露原文**：里面可能带表名与参数。
    #[error("数据库错误：{0}")]
    Db(#[from] sqlx::Error),
    /// 库里一次体检记录都没有（还没灌数）。前端该显示「还没跑过」，
    /// 而不是一个空榜——空榜会被读成「这个平台没有任何问题」。
    #[error("还没有任何体检记录")]
    NotIngested,
    #[error("没有 id={0} 的体检记录")]
    RunNotFound(i64),
    #[error("没有数据集 {0} 的体检记录")]
    DatasetNotFound(String),
    /// 参数不合法。**只回固定文案**：axum/serde 的拒绝原文里有结构体名与字段名，
    /// 那是实现细节，不该出现在 HTTP 响应里。
    #[error("{0}")]
    InvalidQuery(&'static str),
}

/// 对外错误码。**这是契约，不是文案**：调用方按码分支，不解析中文。
///
/// 码只增不改——改一个码等于让已部署的前端静默走错分支，而它不会报错。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApiCode {
    /// 404 库里还没有任何体检记录
    NotIngested,
    /// 404 指定的 run 不存在
    RunNotFound,
    /// 404 指定的数据集没有记录
    DatasetNotFound,
    /// 400 查询参数不合法
    InvalidQuery,
    /// 500 内部错误（数据库不可用等），响应里不含任何内部细节
    Internal,
}

impl ApiCode {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            ApiCode::NotIngested => "not_ingested",
            ApiCode::RunNotFound => "run_not_found",
            ApiCode::DatasetNotFound => "dataset_not_found",
            ApiCode::InvalidQuery => "invalid_query",
            ApiCode::Internal => "internal",
        }
    }

    #[must_use]
    pub fn status(self) -> StatusCode {
        match self {
            ApiCode::NotIngested | ApiCode::RunNotFound | ApiCode::DatasetNotFound => {
                StatusCode::NOT_FOUND
            }
            ApiCode::InvalidQuery => StatusCode::BAD_REQUEST,
            ApiCode::Internal => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}

impl ApiError {
    /// 这一条错误对应哪个对外码。状态码也从这里出，避免「码和 HTTP 状态各说一套」。
    #[must_use]
    pub fn code(&self) -> ApiCode {
        match self {
            ApiError::Db(_) => ApiCode::Internal,
            ApiError::NotIngested => ApiCode::NotIngested,
            ApiError::RunNotFound(_) => ApiCode::RunNotFound,
            ApiError::DatasetNotFound(_) => ApiCode::DatasetNotFound,
            ApiError::InvalidQuery(_) => ApiCode::InvalidQuery,
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let code = self.code();
        // 内部错误对外只有一句固定话：`Display` 里带的是 sqlx 原文，
        // 直接 `to_string()` 就等于把表名、列名、参数值送出去。
        let msg = match &self {
            ApiError::Db(_) => "内部错误".to_string(),
            other => other.to_string(),
        };
        if matches!(code, ApiCode::Internal) {
            // 原文只进日志；响应里一个字都不带
            tracing::error!(error = %self, "接口内部错误");
        }
        (
            code.status(),
            // `code` 是给机器看的（稳定），`error` 是给人看的（可改文案）。
            // 两个都放，前端换分支不用去正则解析中文。
            Json(serde_json::json!({ "code": code.as_str(), "error": msg })),
        )
            .into_response()
    }
}

pub fn app(state: AppState) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/v1/runs", get(list_runs))
        .route("/v1/datasets", get(list_datasets))
        .route("/v1/datasets/{id}/history", get(dataset_history))
        // 每个请求记一条日志（方法/路径/状态/耗时）。线上排障时，
        // 「哪个查询慢」比「服务挂了」更需要现场证据。
        .layer(tower_http::trace::TraceLayer::new_for_http())
        .with_state(state)
}

pub async fn connect(database_url: &str) -> Result<PgPool, sqlx::Error> {
    PgPoolOptions::new()
        .max_connections(8)
        .acquire_timeout(Duration::from_secs(5))
        .connect(database_url)
        .await
}

#[derive(Serialize)]
struct Health {
    ok: bool,
    version: &'static str,
}

async fn health() -> Json<Health> {
    Json(Health {
        ok: true,
        version: env!("CARGO_PKG_VERSION"),
    })
}

#[derive(Debug, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
struct RunRow {
    id: i64,
    captured_at: String,
    audited: i32,
    with_preview: i32,
    commit_sha: Option<String>,
}

async fn list_runs(State(st): State<AppState>) -> Result<Json<Vec<RunRow>>, ApiError> {
    let rows = sqlx::query_as::<_, RunRow>(
        "select id, captured_at, audited, with_preview, commit_sha
           from run where platform_id = $1
          order by captured_at desc limit 52",
    )
    .bind(PLATFORM_ZJ)
    .fetch_all(&st.pool)
    .await?;
    Ok(Json(rows))
}

/// 榜单行。**字段集与 `web/index.json` 的单行完全一致**——前端从读静态文件换成
/// 调接口时，改的只是 fetch 那一行，`Row` 结构体不用动。
#[derive(Debug, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct DatasetRow {
    /// 平台原始 id（不是库里的自增主键）
    pub id: String,
    pub name: String,
    pub dept: String,
    pub update_cycle: String,
    pub lag_days: Option<i32>,
    pub stopped: bool,
    pub declared_cols: i32,
    pub sample_cols: i32,
    pub empty_rate: f32,
    pub all_empty_cols: i32,
    pub schema_kind: String,
    pub score: f32,
    pub has_proof: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Page {
    run_id: i64,
    captured_at: String,
    total: i64,
    page: u32,
    size: u32,
    items: Vec<DatasetRow>,
}

/// 把提取器的拒绝换成我们自己的错误。
///
/// 抽成纯函数是为了能在**不起服务、不连库**的情况下断言「参数写错时回的是
/// 我们的话」——起路由要 tower，连库要 postgres，两样都不该是这条断言的入场券。
fn query_of(query: Result<Query<DatasetQuery>, QueryRejection>) -> Result<DatasetQuery, ApiError> {
    query
        .map_err(|_| ApiError::InvalidQuery("查询参数不合法"))
        .map(|Query(q)| q)
}

async fn list_datasets(
    State(st): State<AppState>,
    // 收成 `Result` 而不是直接 `Query<DatasetQuery>`：直接收的话，参数写错时
    // axum 默认回一条纯文本，里面带结构体名和字段名（`Failed to deserialize
    // query string: ... DatasetQuery ...`）——实现细节不该出现在响应里。
    query: Result<Query<DatasetQuery>, QueryRejection>,
) -> Result<Json<Page>, ApiError> {
    let raw = query_of(query)?;
    if raw.run.is_some_and(|id| id <= 0) {
        return Err(ApiError::InvalidQuery("run 必须是正整数"));
    }
    let run = match raw.run {
        Some(id) => latest_run_date(&st.pool, id).await?,
        None => {
            let id = latest_run_id(&st.pool).await?;
            latest_run_date(&st.pool, id).await?
        }
    };
    let q = raw.normalize();

    let where_sql = query::Normalized::where_clause();

    // 计数与取页用同一段 where，避免「总数和实际行对不上」这种翻页鬼故事
    let count_sql = format!(
        "select count(*) from observation o join dataset d on d.id = o.dataset_id where {where_sql}"
    );
    let total: i64 = sqlx::query_scalar(&count_sql)
        .bind(run.0)
        .bind(q.q.as_deref())
        .bind(q.dept.as_deref())
        .bind(q.stopped)
        .bind(q.mismatch)
        .bind(q.min_empty)
        .fetch_one(&st.pool)
        .await?;

    let sql = format!(
        "select d.ext_id as id, d.name, coalesce(d.dept, '') as dept,
                o.update_cycle, o.lag_days, o.stopped, o.declared_cols,
                o.sample_cols, o.empty_rate, o.all_empty_cols,
                o.schema_kind, o.score, o.has_proof
           from observation o
           join dataset d on d.id = o.dataset_id
          where {where_sql}
          order by {}
          limit $7 offset $8",
        q.sort.order_by()
    );
    let items = sqlx::query_as::<_, DatasetRow>(&sql)
        .bind(run.0)
        .bind(q.q.as_deref())
        .bind(q.dept.as_deref())
        .bind(q.stopped)
        .bind(q.mismatch)
        .bind(q.min_empty)
        .bind(i64::from(q.size))
        .bind(q.offset())
        .fetch_all(&st.pool)
        .await?;

    Ok(Json(Page {
        run_id: run.0,
        captured_at: run.1,
        total,
        page: q.page,
        size: q.size,
        items,
    }))
}

#[derive(Debug, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
struct HistoryPoint {
    captured_at: String,
    score: f32,
    lag_days: Option<i32>,
    empty_rate: f32,
    stopped: bool,
}

/// 单条数据集的时间序列。**这是静态托管做不到的那件事**：一周一个点，
/// 想查哪条就查哪条，不需要为每个数据集预生成一份文件。
async fn dataset_history(
    State(st): State<AppState>,
    Path(ext_id): Path<String>,
) -> Result<Json<Vec<HistoryPoint>>, ApiError> {
    let rows = sqlx::query_as::<_, HistoryPoint>(
        "select r.captured_at, o.score, o.lag_days, o.empty_rate, o.stopped
           from observation o
           join run r on r.id = o.run_id
           join dataset d on d.id = o.dataset_id
          where d.platform_id = $1 and d.ext_id = $2
          order by r.captured_at",
    )
    .bind(PLATFORM_ZJ)
    .bind(&ext_id)
    .fetch_all(&st.pool)
    .await?;
    if rows.is_empty() {
        return Err(ApiError::DatasetNotFound(ext_id));
    }
    Ok(Json(rows))
}

async fn latest_run_id(pool: &PgPool) -> Result<i64, ApiError> {
    // 按 captured_at 取最近一次，**不用 max(id)**：`run.id` 是 serial，
    // 而 upsert 冲突（同一天重灌）也会消耗序列，所以 id 顺序不等于日期顺序。
    // 重灌一次旧日期就会让 max(id) 指到旧数据上，接口默认返回的榜单会悄悄退版本。
    // captured_at 是 ISO 文本，字符串排序即时间排序。
    let id: Option<i64> = sqlx::query_scalar(
        "select id from run where platform_id = $1 order by captured_at desc limit 1",
    )
    .bind(PLATFORM_ZJ)
    // 必须 fetch_optional：fetch_one 在空表时返回 RowNotFound，
    // 会被映射成 500「内部错误」，而这里该给的是「还没跑过体检」。
    .fetch_optional(pool)
    .await?;
    // 空表不是 500：这里该给的是「还没跑过」，前端照着显示引导文案
    id.ok_or(ApiError::NotIngested)
}

async fn latest_run_date(pool: &PgPool, run_id: i64) -> Result<(i64, String), ApiError> {
    let row: Option<(i64, String)> =
        sqlx::query_as("select id, captured_at from run where id = $1 and platform_id = $2")
            .bind(run_id)
            .bind(PLATFORM_ZJ)
            .fetch_optional(pool)
            .await?;
    row.ok_or(ApiError::RunNotFound(run_id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dataset_row_serializes_to_index_json_shape() {
        // 前端 `Row` 反序列化靠这些名字；改名会让前端静默丢字段
        let r = DatasetRow {
            id: "HuZoVx_QGmxtyEgbHu_Ulw==".into(),
            name: "少数民族行政村信息".into(),
            dept: "省民宗委".into(),
            update_cycle: "-1".into(),
            lag_days: Some(522),
            stopped: true,
            declared_cols: 4,
            sample_cols: 3,
            empty_rate: 0.6667,
            all_empty_cols: 2,
            schema_kind: "列数不一致".into(),
            score: 9.0,
            has_proof: true,
        };
        let v = serde_json::to_value(&r).unwrap();
        for key in [
            "id",
            "name",
            "dept",
            "updateCycle",
            "lagDays",
            "stopped",
            "declaredCols",
            "sampleCols",
            "emptyRate",
            "allEmptyCols",
            "schemaKind",
            "score",
            "hasProof",
        ] {
            assert!(v.get(key).is_some(), "缺字段 {key}，前端会静默拿到默认值");
        }
    }

    async fn body_text(r: Response) -> String {
        let b = axum::body::to_bytes(r.into_body(), 64 * 1024)
            .await
            .expect("读响应体");
        String::from_utf8_lossy(&b).to_string()
    }

    /// 码 ↔ 状态码是一张契约表。改这张表等于改对外行为，而调用方不会编译失败。
    #[test]
    fn each_code_has_exactly_one_status() {
        let cases = [
            (ApiError::NotIngested, StatusCode::NOT_FOUND, "not_ingested"),
            (
                ApiError::RunNotFound(7),
                StatusCode::NOT_FOUND,
                "run_not_found",
            ),
            (
                ApiError::DatasetNotFound("abc".into()),
                StatusCode::NOT_FOUND,
                "dataset_not_found",
            ),
            (
                ApiError::InvalidQuery("查询参数不合法"),
                StatusCode::BAD_REQUEST,
                "invalid_query",
            ),
            (
                ApiError::Db(sqlx::Error::RowNotFound),
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
            ),
        ];
        for (err, status, code) in cases {
            assert_eq!(err.code().as_str(), code);
            assert_eq!(err.code().status(), status, "{code} 的状态码变了");
        }
    }

    /// 码之间不许撞车——两个错误同一个码，前端就分不出该显示什么。
    #[test]
    fn codes_do_not_collide() {
        let codes: Vec<&str> = [
            ApiCode::NotIngested,
            ApiCode::RunNotFound,
            ApiCode::DatasetNotFound,
            ApiCode::InvalidQuery,
            ApiCode::Internal,
        ]
        .iter()
        .map(|c| c.as_str())
        .collect();
        let mut uniq = codes.clone();
        uniq.sort_unstable();
        uniq.dedup();
        assert_eq!(uniq.len(), codes.len(), "有重复的错误码：{codes:?}");
    }

    /// 空表不是 500：前端凭码区分「还没跑过」和「查坏了」。
    /// 混成一个，运营会去查数据库而不是去灌数。
    #[test]
    fn empty_table_is_not_ingested_not_broken() {
        assert_eq!(ApiError::NotIngested.code(), ApiCode::NotIngested);
        assert_eq!(
            ApiError::NotIngested.code().status(),
            StatusCode::NOT_FOUND
        );
    }

    /// 404 要带上「为什么没有」，否则前端只能显示一个空榜。
    #[tokio::test]
    async fn run_not_found_says_which_run_and_carries_the_code() {
        let r = ApiError::RunNotFound(7).into_response();
        assert_eq!(r.status(), StatusCode::NOT_FOUND);
        let body = body_text(r).await;
        assert!(body.contains("id=7"), "{body}");
        assert!(body.contains("\"run_not_found\""), "缺稳定码：{body}");
    }

    /// 参数写错时把 axum/serde 的原文回出去，等于对外公布结构体名与字段名。
    #[tokio::test]
    async fn invalid_query_hides_extractor_detail() {
        let r = ApiError::InvalidQuery("查询参数不合法").into_response();
        assert_eq!(r.status(), StatusCode::BAD_REQUEST);
        let body = body_text(r).await;
        assert!(body.contains("\"invalid_query\""), "缺稳定码：{body}");
        assert!(
            !body.contains("deserialize") && !body.contains("DatasetQuery"),
            "把提取器的原文透出去了：{body}"
        );
    }

    /// 真的喂一条坏查询串进提取器（`Query::try_from_uri` 就是
    /// `from_request_parts` 内部走的那条路），而不是手搓一个错误值——
    /// 手搓的测不到「原文到底带不带结构体名」。
    #[test]
    fn extractor_rejection_becomes_our_invalid_query() {
        let uri: axum::http::Uri = "/v1/datasets?run=abc".parse().unwrap();
        let rejected = Query::<DatasetQuery>::try_from_uri(&uri);
        assert!(rejected.is_err(), "run=abc 本该被提取器拒掉");
        let err = query_of(rejected).unwrap_err();
        assert_eq!(err.code(), ApiCode::InvalidQuery);
        assert_eq!(err.to_string(), "查询参数不合法", "文案里不许带提取器细节");
    }

    /// 500 **不许**把数据库错误原文放出去——里面可能带表名、列名甚至参数值。
    /// 这条以前只写在注释里（「不外泄 SQL 细节」），没人测过。
    #[tokio::test]
    async fn db_error_is_500_and_leaks_nothing() {
        let r = ApiError::Db(sqlx::Error::RowNotFound).into_response();
        assert_eq!(r.status(), StatusCode::INTERNAL_SERVER_ERROR);

        let body = body_text(r).await;
        assert!(body.contains("内部错误"), "{body}");
        assert!(body.contains("\"internal\""), "缺稳定码：{body}");
        assert!(
            !body.contains("no rows") && !body.contains("row") && !body.contains("数据库错误"),
            "数据库错误原文不能出现在响应里：{body}"
        );
    }
}
