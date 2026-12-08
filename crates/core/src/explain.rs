//! 解释层：模型写人话，数字必须过护栏。
//!
//! 位置约定：模型只看事实字典，拿不到原始数据；输出里的每个数字都要能在事实里找到，
//! 不合格重写一次，仍不合格标记 `rejected`，页面上不展示。

use crate::aggregate::{lag_days, load_catalog};
use crate::config::{LlmConfig, Protocol, Provider};
use crate::guard::{check, dataset_facts, extract};
use crate::model::{Dataset, Explanation};
use crate::util::now_iso8601;
use crate::{Error, Result};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::time::Instant;

/// 一条解读最多能引用几个数字。生产护栏与评测台共用，杜绝两处阈值漂移。
pub const MAX_EXPLANATION_NUMBERS: usize = 3;
/// 一条解读至少多少字才算写完整。同上。
pub const MIN_EXPLANATION_CHARS: usize = 15;

const SYSTEM: &str = "你是数据质量报告的解释员，写给要用这份数据的人看。规则：\
1) 只能依据给定事实，不得引入外部知识，不推测原因；\
2) 不得出现事实之外的数字；全文最多引用 3 个数字，能不用就不用；\
3) 不要罗列事实，不要复述字段清单；\
4) 固定三句：第一句说最要紧的问题，第二句说这对使用者意味着什么，第三句给一个可执行的建议；\
5) 不用 markdown，不用『我』，不超过 120 字。";

pub struct ExplainOptions<'a> {
    pub items_path: &'a str,
    pub catalog_path: &'a str,
    pub out_dir: &'a str,
    pub top: usize,
    pub threads: usize,
    /// 显式选择的提供商（`--provider`）；None 则退回 env / URL 启发式。
    pub provider: Option<Provider>,
}

pub struct ExplainOutcome {
    pub passed: usize,
    pub total: usize,
    pub elapsed_secs: f64,
    /// 实际用的模型名，写进 `explanations.json` 与本行日志。
    pub model: String,
}

/// 单次调用自检：只发一个问题，验证端点 / 模型 / key / 代理这四件事是否都通。
///
/// 存在的理由：`explain --top 100` 要跑几分钟，配置错了要等几分钟才知道；
/// 而且失败信息往往只有一句 HTTP 401，看不出到底是地址错了还是渠道不认这个模型。
pub struct ProbeReport {
    pub endpoint: String,
    pub model: String,
    pub protocol: &'static str,
    /// 生效的提供商：显式选了印其名，没选印 `auto`（走 URL 启发式）。
    pub provider: &'static str,
    pub source: String,
    pub masked_key: String,
    pub proxy: Option<String>,
    pub reply: String,
    pub latency_secs: f64,
}

pub fn probe(provider: Option<Provider>) -> Result<ProbeReport> {
    let cfg = LlmConfig::resolve_with_provider(provider).map_err(Error::Other)?;
    let t0 = Instant::now();
    let reply = call_once(&cfg, "只回复两个字：可以", 16)?;
    Ok(ProbeReport {
        endpoint: cfg.endpoint(),
        model: cfg.model.clone(),
        protocol: cfg.protocol().as_str(),
        provider: cfg.provider.map(Provider::as_str).unwrap_or("auto"),
        source: describe_source(&cfg),
        masked_key: cfg.masked_key(),
        proxy: cfg.proxy.clone(),
        reply,
        latency_secs: t0.elapsed().as_secs_f64(),
    })
}

fn describe_source(cfg: &LlmConfig) -> String {
    match &cfg.source {
        crate::config::Source::Env => "环境变量".to_string(),
        crate::config::Source::File(p) => format!("配置文件 {p}"),
        crate::config::Source::Default => "兜底值".to_string(),
    }
}

fn client(cfg: &LlmConfig) -> Result<ureq::Agent> {
    let mut b = ureq::AgentBuilder::new().timeout(std::time::Duration::from_secs(90));
    if let Some(p) = &cfg.proxy {
        b = b.proxy(
            ureq::Proxy::new(p).map_err(|e| Error::Http(format!("代理地址 {p} 无效: {e}")))?,
        );
    }
    Ok(b.build())
}

pub fn explain(opts: &ExplainOptions<'_>) -> Result<ExplainOutcome> {
    let cfg = LlmConfig::resolve_with_provider(opts.provider).map_err(Error::Other)?;
    let all = crate::audit::read_items(opts.items_path)?;
    let items = crate::scoring::pick_top(&all, opts.top);

    let catalog = load_catalog(opts.catalog_path)?;
    // 基准日与 export / aggregate 同一来源：这一批的 run.json。
    let base = match Path::new(opts.items_path).parent() {
        Some(dir) => crate::aggregate::base_date_of(&dir.join("run.json").to_string_lossy())?,
        None => {
            return Err(Error::Other(format!(
                "{} 没有上级目录，找不到这一批的 run.json：滞后天数缺基准日就不算",
                opts.items_path
            )))
        }
    };
    let lags: HashMap<String, i64> = catalog
        .iter()
        .filter_map(|r| {
            r.update_time
                .as_deref()
                .and_then(|t| lag_days(t, base))
                .map(|d| (r.id.clone(), d))
        })
        .collect();

    let t0 = Instant::now();

    let list: Vec<Explanation> = crate::util::parallel_fill(0, items.len(), opts.threads, |i| {
        let d = items[i];
        let facts = facts_for(d, &lags);
        Some(run_one(d, &facts, &cfg))
    })
    .into_iter()
    .flatten()
    .collect();
    let passed = list.iter().filter(|e| e.status == "pass").count();
    let index = json!({
        "generatedAt": now_iso8601(),
        "model": cfg.model.clone(),
        "endpoint": cfg.endpoint(),
        "provider": cfg.provider.map(Provider::as_str).unwrap_or("auto"),
        "guard": "输出中的每个数字必须出现在事实里；最多 3 个数字；不合格重写一次，仍不合格标记 rejected",
        "total": list.len(),
        "passed": passed,
        "elapsedSec": crate::util::round_to(t0.elapsed().as_secs_f64(), 1),
        "items": list,
    });
    fs::create_dir_all(opts.out_dir)?;
    fs::write(
        Path::new(opts.out_dir).join("explanations.json"),
        serde_json::to_string_pretty(&index)?,
    )?;
    Ok(ExplainOutcome {
        passed,
        total: index["items"].as_array().map(|a| a.len()).unwrap_or(0),
        elapsed_secs: t0.elapsed().as_secs_f64(),
        model: cfg.model,
    })
}

fn run_one(d: &Dataset, facts: &[(&'static str, String)], cfg: &LlmConfig) -> Explanation {
    run_one_with(d, facts, cfg, call_model)
}

/// 解释层能看到的事实字典：部门只取路径最后一段，滞后天数按 id 查表。
///
/// `explain`（生产）与 `eval`（评测台）都走这一处，保证评测用的尺子和生成时
/// 模型看到的是同一份。别在评测台里另写一遍部门截取——差一个 `/` 的切法，
/// 失败分布就和线上对不上。见 `docs/AI_EVAL_PROPOSAL.md` §3.1。
pub fn facts_for(d: &Dataset, lags: &HashMap<String, i64>) -> Vec<(&'static str, String)> {
    let dept = d
        .dept
        .as_deref()
        .unwrap_or("")
        .rsplit('/')
        .next()
        .unwrap_or("")
        .to_string();
    dataset_facts(d, lags.get(&d.id).copied(), &dept)
}

/// 一版文本算不算写完整了：有句读结尾，且不少于 15 字。
///
/// 从 `run_one` 里抽出来单测。跑批里出现过模型返回半截话，这个判定一退化，
/// 页面就会展示半句话，而现有测试一条都不会红。评测台也用这一处判截断，
/// 保持「同一把尺子」。
pub fn is_complete(text: &str) -> bool {
    text.trim_end().ends_with(['。', '！', '？', '”'])
        && text.trim().chars().count() >= MIN_EXPLANATION_CHARS
}

/// 护栏循环。模型调用通过 `call` 注入，测试用脚本替代网络。
///
/// 生产路径传的就是 `call_model`，所以「重写一次 / 传输失败也重试一次」
/// 的语义两侧完全一致；这里不用 trait 对象，是为 4 个测试引入 dyn 不值当。
fn run_one_with<F>(
    d: &Dataset,
    facts: &[(&'static str, String)],
    cfg: &LlmConfig,
    call: F,
) -> Explanation
where
    F: Fn(&LlmConfig, &[(&'static str, String)], &str) -> Result<String>,
{
    let mut last_text = String::new();
    let mut last_illegal: Vec<String> = Vec::new();
    for attempt in 1..=2 {
        let hint = if attempt == 1 {
            "请写 3 句解释。".to_string()
        } else {
            "上一版不合格（数字越界、引用过多或被截断），请重写：只写三句完整的中文，不超过 120 字，数字最多 3 个，结尾必须是句号。".to_string()
        };
        let text = match call(cfg, facts, &hint) {
            Ok(t) => t,
            // 传输层失败（超时、空响应、429）也重试一次。
            // 「重写一次」原本只覆盖护栏不合格，但调模型最常见的失败其实是网络和空返回，
            // 一次抖动就让这条永久标成 error，等于把可用数据丢掉。
            Err(e) if attempt < 2 => {
                eprintln!("  RETRY {}  {e}（第 {attempt} 次）", short(&d.name));
                last_illegal = vec![e.to_string()];
                continue;
            }
            Err(e) => {
                return Explanation {
                    id: d.id.clone(),
                    name: d.name.clone(),
                    status: "error".into(),
                    attempts: attempt,
                    illegal: vec![e.to_string()],
                    ..Default::default()
                };
            }
        };
        if !is_complete(&text) {
            eprintln!(
                "  CUT   {} 结尾不完整或过短（第 {attempt} 次）",
                short(&d.name)
            );
            last_text = text;
            continue;
        }
        let (ok, bad) = check(&text, facts, MAX_EXPLANATION_NUMBERS);
        if ok {
            println!("  PASS {}  {} 字", short(&d.name), text.chars().count());
            let numbers: Vec<String> = extract(&text).into_iter().collect();
            // 内容编号跟着**这一份正文**走：通过护栏的文本就是最终落盘的那份。
            // 只在 pass 分支编号——rejected 条目虽有残留文本，但页面上不展示，
            // 给它编号等于给一份没人看的内容发身份证。
            let content_id = crate::aigc::content_id_of(&text);
            return Explanation {
                id: d.id.clone(),
                name: d.name.clone(),
                text,
                status: "pass".into(),
                attempts: attempt,
                numbers,
                illegal: Vec::new(),
                content_id,
            };
        }
        eprintln!(
            "  FAIL {}  越界数字 {bad:?}（第 {attempt} 次）",
            short(&d.name)
        );
        last_illegal = bad;
        last_text = text;
    }
    Explanation {
        id: d.id.clone(),
        name: d.name.clone(),
        text: last_text,
        status: "rejected".into(),
        attempts: 2,
        numbers: Vec::new(),
        illegal: last_illegal,
        content_id: String::new(),
    }
}

/// 组请求体。两家只有三处差异：system 放哪、messages 的结构、max_tokens 的位置。
fn body_for(cfg: &LlmConfig, prompt: &str, max_tokens: u32) -> Value {
    match cfg.protocol() {
        Protocol::Anthropic => json!({
            "model": cfg.model,
            "max_tokens": max_tokens,
            "system": SYSTEM,
            "messages": [{"role": "user", "content": [{"type": "text", "text": prompt}]}],
        }),
        Protocol::OpenAi => json!({
            "model": cfg.model,
            "max_tokens": max_tokens,
            "messages": [
                {"role": "system", "content": SYSTEM},
                {"role": "user", "content": prompt},
            ],
        }),
    }
}

/// 从响应里取文本。两种格式的路径不同，都试一遍比按协议分支更耐改。
fn text_of(resp: &Value) -> String {
    // OpenAI: choices[0].message.content
    if let Some(s) = resp["choices"][0]["message"]["content"].as_str() {
        return s.trim().to_string();
    }
    // Anthropic: content: [{type: "text", text: "..."}]
    resp["content"]
        .as_array()
        .map(|blocks| {
            blocks
                .iter()
                .filter(|b| b["type"] == "text")
                .filter_map(|b| b["text"].as_str())
                .collect::<Vec<_>>()
                .join("")
        })
        .unwrap_or_default()
        .trim()
        .to_string()
}

fn call_model(cfg: &LlmConfig, facts: &[(&'static str, String)], hint: &str) -> Result<String> {
    let facts_json = crate::guard::facts_text(facts);
    let prompt = format!("事实：\n{facts_json}\n\n{hint}");
    let text = call_with(cfg, &prompt, 1500)?;
    if text.is_empty() {
        return Err(Error::Http("LLM 返回空文本".into()));
    }
    Ok(text)
}

/// 一次请求。`probe` 也走这里，保证自检路径和生产路径是同一条。
fn call_once(cfg: &LlmConfig, prompt: &str, max_tokens: u32) -> Result<String> {
    call_with(cfg, prompt, max_tokens)
}

fn call_with(cfg: &LlmConfig, prompt: &str, max_tokens: u32) -> Result<String> {
    let body = body_for(cfg, prompt, max_tokens);
    let mut req = client(cfg)?
        .post(&cfg.endpoint())
        .set("Content-Type", "application/json");
    req = match cfg.protocol() {
        Protocol::Anthropic => req
            .set("x-api-key", &cfg.api_key)
            .set("anthropic-version", "2023-06-01"),
        Protocol::OpenAi => req.set("Authorization", &format!("Bearer {}", cfg.api_key)),
    };
    let resp = req.send_json(body).map_err(|e| match e {
        ureq::Error::Status(code, r) => {
            // 上游的错误体前面往往带着真正的原因（模型不存在、余额不足、key 无效），
            // 只报 HTTP 状态码等于让人去猜。
            let detail = r.into_string().unwrap_or_default();
            let detail = detail.trim();
            if detail.is_empty() {
                Error::Http(format!("LLM 调用失败: HTTP {code}"))
            } else {
                Error::Http(format!(
                    "LLM 调用失败: HTTP {code} · {}",
                    truncate(detail, 300)
                ))
            }
        }
        other => Error::Http(format!("LLM 调用失败: {other}")),
    })?;
    let value: Value = resp
        .into_json()
        .map_err(|e| Error::Http(format!("LLM 返回不是 JSON: {e}")))?;
    Ok(text_of(&value))
}

fn truncate(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(n).collect::<String>())
    }
}

fn short(s: &str) -> String {
    s.chars().take(24).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{LlmConfig, Protocol, Source};
    use std::sync::Mutex;

    fn cfg(base: &str) -> LlmConfig {
        LlmConfig {
            api_key: "sk-test".into(),
            base_url: base.into(),
            model: "deepseek-v4.1-flash".into(),
            proxy: None,
            source: Source::Default,
            provider: None,
        }
    }

    /// 换渠道最容易踩的坑：把 OpenAI 兼容口也发成 anthropic 形状，
    /// 上游回 400 但说不清哪里错。这条钉住两种形状。
    #[test]
    fn openai_body_puts_system_in_messages() {
        let b = body_for(&cfg("https://platform.yeta.ai/v1"), "问一句", 16);
        assert_eq!(b["model"], "deepseek-v4.1-flash");
        assert_eq!(b["messages"][0]["role"], "system");
        assert_eq!(b["messages"][1]["role"], "user");
        assert_eq!(b["messages"][1]["content"], "问一句");
        assert!(b.get("system").is_none());
    }

    #[test]
    fn anthropic_body_keeps_system_top_level() {
        let c = cfg("https://api.deepseek.com/anthropic");
        assert_eq!(c.protocol(), Protocol::Anthropic);
        let b = body_for(&c, "问一句", 16);
        assert_eq!(b["system"], SYSTEM);
        assert_eq!(b["messages"][0]["content"][0]["type"], "text");
    }

    #[test]
    fn text_of_reads_both_shapes() {
        let openai = serde_json::json!({
            "choices": [{"message": {"role": "assistant", "content": "  可以  "}}]
        });
        assert_eq!(text_of(&openai), "可以");

        let anthropic = serde_json::json!({
            "content": [{"type": "text", "text": "可"}, {"type": "text", "text": "以"}]
        });
        assert_eq!(text_of(&anthropic), "可以");
    }

    /// 上游错误体要带出来，否则 401 和「模型不存在」在日志里长得一样。
    #[test]
    fn truncate_keeps_head() {
        assert_eq!(truncate("abc", 10), "abc");
        assert_eq!(truncate("abcdef", 3), "abc…");
        // 按字符数而不是字节数截，中文不能截出半个字
        assert_eq!(truncate("一二三四五", 3), "一二三…");
    }

    #[test]
    fn short_keeps_shape() {
        assert_eq!(
            short("一二三四五六七八九十一二三四"),
            "一二三四五六七八九十一二三四"
        );
        assert_eq!(short("abcdefghij"), "abcdefghij");
        assert_eq!(short("123456789012345678901"), "123456789012345678901");
        assert_eq!(
            short("1234567890123456789012345"),
            "123456789012345678901234"
        );
    }

    /// `elapsedSec` 走全项目统一的舍入，因此 `1.25` 得 `1.2` 而不是十进制直觉的 `1.3`
    /// （半值取偶）。这里曾自写一份 `(x * 10.0).round() / 10.0`，与其余三处语义不同。
    #[test]
    fn elapsed_sec_uses_the_shared_rounding() {
        let r = crate::util::round_to;
        assert_eq!(r(1.24, 1), 1.2);
        assert_eq!(r(1.25, 1), 1.2);
        assert_eq!(r(1.35, 1), 1.4);
        assert_eq!(r(0.0, 1), 0.0);
    }

    #[test]
    fn describe_source_names_all_three_origins() {
        let mut c = cfg("https://example.test/v1");
        assert_eq!(describe_source(&c), "兜底值");
        c.source = Source::Env;
        assert_eq!(describe_source(&c), "环境变量");
        c.source = Source::File("/tmp/hermes.yaml".into());
        assert_eq!(describe_source(&c), "配置文件 /tmp/hermes.yaml");
    }

    /// 半截返回和过短返回都得挡住。这是唯一一处「文本够不够格」的判定，
    /// 500 条跑批里出现过模型只吐半句，页面展示过一次截断文本。
    /// `facts_for` 是生产与评测台共用的一把尺子：部门取路径最后一段、滞后天数按 id 查表。
    /// 这两条一旦漂移，评测出的失败分布就和线上解读对不上。
    #[test]
    fn facts_for_uses_last_dept_segment_and_lag_lookup() {
        let mut d = sample();
        d.dept = Some("浙江省/宁波市/余姚市".into());
        let mut lags = HashMap::new();
        lags.insert("test-id".into(), 123);
        let m: HashMap<&str, String> = facts_for(&d, &lags).into_iter().collect();
        assert_eq!(m["部门"], "余姚市");
        assert_eq!(m["距上次更新天数"], "123");

        // 查不到滞后天数时整个键要缺席，不能填空串（否则护栏把「未知」当「值 0」）。
        let none: HashMap<&str, String> = facts_for(&d, &HashMap::new()).into_iter().collect();
        assert!(!none.contains_key("距上次更新天数"));
    }

    #[test]
    fn is_complete_requires_punctuation_and_minimum_length() {
        assert!(is_complete("这份数据的字段说明不完整，建议补齐后再使用。"));
        assert!(is_complete(
            "  这份数据的问题在于字段对不上，请核对后再用！  "
        ));
        assert!(is_complete("这份数据空值过多，建议先清洗再发布。”"));
        assert!(!is_complete("这句话太短。"));
        assert!(!is_complete("这份数据的字段说明不完整，建议补齐后再使用"));
        assert!(!is_complete(""));
    }

    /// 两种响应形状同时出现时按 OpenAI 优先；非 text 块要跳过。
    #[test]
    fn text_of_handles_empty_and_mixed_shapes() {
        assert_eq!(text_of(&json!({})), "");
        assert_eq!(text_of(&json!({"choices": []})), "");
        assert_eq!(
            text_of(&json!({"content": [{"type": "thinking", "text": "别看我"}]})),
            ""
        );
        let both = json!({
            "choices": [{"message": {"content": "开"}}],
            "content": [{"type": "text", "text": "安"}]
        });
        assert_eq!(text_of(&both), "开");
    }

    /// 用脚本替代模型，把护栏的五条路径都跑一遍——这些原本只有联网才能覆盖。
    fn scripted(
        replies: Vec<Result<String>>,
    ) -> impl Fn(&LlmConfig, &[(&'static str, String)], &str) -> Result<String> {
        let queue = Mutex::new(replies.into_iter());
        move |_, _, _| {
            queue
                .lock()
                .unwrap()
                .next()
                .unwrap_or_else(|| Err(Error::Http("脚本已用尽".into())))
        }
    }

    fn sample() -> Dataset {
        Dataset {
            id: "test-id".into(),
            name: "测试数据集".into(),
            ..Default::default()
        }
    }

    fn facts() -> Vec<(&'static str, String)> {
        vec![("样例空值率", "12.0%".into())]
    }

    const GOOD: &str = "这份数据的字段说明不够完整，建议补齐后再对外发布，避免使用者误判。";

    #[test]
    fn run_one_passes_first_attempt() {
        let c = cfg("https://example.test/v1");
        let e = run_one_with(&sample(), &facts(), &c, scripted(vec![Ok(GOOD.into())]));
        assert_eq!(e.status, "pass");
        assert_eq!(e.attempts, 1);
        assert!(e.illegal.is_empty());
    }

    #[test]
    fn run_one_retries_truncated_answer() {
        let c = cfg("https://example.test/v1");
        let e = run_one_with(
            &sample(),
            &facts(),
            &c,
            scripted(vec![Ok("只写了半句".into()), Ok(GOOD.into())]),
        );
        assert_eq!(e.status, "pass");
        assert_eq!(e.attempts, 2, "截断算一次失败，要重写");
    }

    #[test]
    fn run_one_retries_out_of_fact_number() {
        let c = cfg("https://example.test/v1");
        let bad = "这份数据有42处字段对不上，建议核对声明与实际样例，避免误用。";
        let e = run_one_with(
            &sample(),
            &facts(),
            &c,
            scripted(vec![Ok(bad.into()), Ok(GOOD.into())]),
        );
        assert_eq!(e.status, "pass");
        assert_eq!(e.attempts, 2);
    }

    #[test]
    fn run_one_retries_transport_error() {
        let c = cfg("https://example.test/v1");
        let e = run_one_with(
            &sample(),
            &facts(),
            &c,
            scripted(vec![Err(Error::Http("连接超时".into())), Ok(GOOD.into())]),
        );
        assert_eq!(e.status, "pass");
        assert_eq!(e.attempts, 2);
    }

    #[test]
    fn run_one_reports_error_vs_rejected_distinctly() {
        let c = cfg("https://example.test/v1");
        let err = run_one_with(
            &sample(),
            &facts(),
            &c,
            scripted(vec![
                Err(Error::Http("连接超时".into())),
                Err(Error::Http("连接超时".into())),
            ]),
        );
        assert_eq!(err.status, "error");
        assert!(err.illegal[0].contains("连接超时"));
        assert!(err.text.is_empty(), "传输失败没有可展示的文本");

        let bad = "这份数据有42处字段对不上，建议核对声明与实际样例，避免误用。";
        let rej = run_one_with(
            &sample(),
            &facts(),
            &c,
            scripted(vec![Ok(bad.into()), Ok(bad.into())]),
        );
        assert_eq!(rej.status, "rejected");
        assert_eq!(rej.attempts, 2);
        assert!(rej.illegal.iter().any(|x| x == "42"));
        assert_eq!(rej.text, bad, "被拒的文本仍要留档，方便回看护栏为什么拒绝");
    }
}
