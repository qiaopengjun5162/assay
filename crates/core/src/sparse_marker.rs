//! 判定入口稀疏标记（规格 docs/sdd/sparse-marker/spec.md）。
//!
//! 借 VizTracer log_sparse 形状：标记常驻、默认零作用，只记
//! 判定入口一事件、不记调用链与参数值。开关关时零产出；
//! 开时事件字段白名单固定，假 token 哨兵搜得到整份不许外发。

use std::collections::BTreeSet;
use std::time::Instant;

/// 开关来源，必须显式二选一，不得默认开。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwitchSource {
    Undeclared,
    EnvVar,
    CliFlag,
}

/// 事件结果类别枚举，不记判定理由原文。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Success,
    Failure,
}

/// 事件种类：入口调用或长判定内部阶段打点。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventKind {
    Entry,
    Stage,
}

/// 一条稀疏事件：字段白名单固定，无参数/数据集内容/路径。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SparseEvent {
    pub entry: String,
    pub kind: EventKind,
    pub stage: String,
    pub duration_ms: u64,
    pub outcome: Outcome,
}

impl SparseEvent {
    /// 序列化形状：只有白名单字段，哨兵扫描对这份文本做。
    pub fn serialize(&self) -> String {
        let kind = match self.kind {
            EventKind::Entry => "entry",
            EventKind::Stage => "stage",
        };
        let outcome = match self.outcome {
            Outcome::Success => "success",
            Outcome::Failure => "failure",
        };
        format!(
            "{{\"entry\":\"{}\",\"kind\":\"{}\",\"stage\":\"{}\",\"duration_ms\":{},\"outcome\":\"{}\"}}",
            self.entry, kind, self.stage, self.duration_ms, outcome
        )
    }
}

/// 被标记入口的显式清单项：文件/函数/理由，新增走 PR 审查。
#[derive(Debug, Clone)]
pub struct Marker {
    pub entry: String,
    pub file: String,
    pub function: String,
    pub reason: String,
}

/// 稀疏记录器：关时 record 是无操作，开时一调用一事件。
#[derive(Debug, Clone)]
pub struct SparseRecorder {
    enabled: bool,
    max_events: usize,
    marked: BTreeSet<String>,
    events: Vec<SparseEvent>,
    dropped: usize,
}

impl SparseRecorder {
    pub fn new(enabled: bool, max_events: usize, markers: &[Marker]) -> Self {
        Self {
            enabled,
            max_events,
            marked: markers.iter().map(|m| m.entry.clone()).collect(),
            events: Vec::new(),
            dropped: 0,
        }
    }

    pub fn events(&self) -> &[SparseEvent] {
        &self.events
    }

    pub fn dropped(&self) -> usize {
        self.dropped
    }

    /// 记一条事件。关时零产出；清单外入口不产生事件；
    /// 超上限丢弃并计数。
    pub fn record(
        &mut self,
        entry: &str,
        kind: EventKind,
        stage: &str,
        duration_ms: u64,
        outcome: Outcome,
    ) -> bool {
        if !self.enabled || !self.marked.contains(entry) {
            return false;
        }
        if self.events.len() >= self.max_events {
            self.dropped += 1;
            return false;
        }
        self.events.push(SparseEvent {
            entry: entry.to_string(),
            kind,
            stage: stage.to_string(),
            duration_ms,
            outcome,
        });
        true
    }

    /// 包装判定入口：恰一条事件，异常/提前返回也恰一条且标失败类。
    pub fn run<T, E>(&mut self, entry: &str, f: impl FnOnce() -> Result<T, E>) -> Result<T, E> {
        let started = Instant::now();
        let result = f();
        let outcome = if result.is_ok() {
            Outcome::Success
        } else {
            Outcome::Failure
        };
        let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        self.record(entry, EventKind::Entry, "", duration_ms, outcome);
        result
    }
}

/// 整批宣称。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SparseClaim {
    None,
    /// 宣称完整记录：有丢弃时拒绝。
    CompleteRecord,
    /// 宣称 trace 可外发：哨兵搜得到时拒绝。
    ShareTrace,
}

#[derive(Debug, Clone)]
pub struct SparseInput {
    pub enabled: bool,
    pub switch_source: SwitchSource,
    pub max_events: usize,
    pub markers: Vec<Marker>,
    pub events: Vec<SparseEvent>,
    /// 每条事件实际带出的字段名，须在白名单内。
    pub event_fields: Vec<Vec<String>>,
    /// 每次判定入口调用实际产生的事件数。
    pub call_event_counts: Vec<usize>,
    pub dropped: usize,
    pub trace_files_produced: usize,
    /// 假 token 哨兵，序列化事件里搜得到即整份不许外发。
    pub sentinel_token: String,
    pub claim: SparseClaim,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Passed,
    Failed,
    Rejected,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SparseReport {
    pub verdict: Verdict,
    pub event_count: usize,
    pub dropped: usize,
    pub failure_reasons: Vec<String>,
    pub rejection_reasons: Vec<String>,
}

/// 事件字段白名单，新增字段须改规格并过哨兵验收。
pub const FIELD_WHITELIST: [&str; 5] = ["entry", "kind", "stage", "duration_ms", "outcome"];

/// 稀疏标记校验：默认关、一调用一事件、不记敏感值、有界、清单可审。
pub fn validate_sparse_marker(input: &SparseInput) -> SparseReport {
    let mut failure_reasons = Vec::new();
    let mut rejection_reasons = Vec::new();

    // AC-1 默认关：开关显式，关时零 trace 产出。
    if input.enabled && input.switch_source == SwitchSource::Undeclared {
        rejection_reasons.push("稀疏标记已开启但开关来源未声明，不得默认开".to_string());
    }
    if !input.enabled && (!input.events.is_empty() || input.trace_files_produced > 0) {
        failure_reasons.push("开关关时仍有事件/trace 文件产出，须零产出".to_string());
    }

    // AC-6 标记清单可审：文件/函数/理由齐全，不重复。
    let mut marked = BTreeSet::new();
    for marker in &input.markers {
        if marker.entry.trim().is_empty()
            || marker.file.trim().is_empty()
            || marker.function.trim().is_empty()
            || marker.reason.trim().is_empty()
        {
            failure_reasons.push(format!("标记清单项不完整：{}", marker.entry));
        }
        if !marked.insert(marker.entry.clone()) {
            failure_reasons.push(format!("标记入口重复：{}", marker.entry));
        }
    }

    // AC-2 一调用一事件（含异常路径，由 call_event_counts 给出）。
    let expected = usize::from(input.enabled);
    for (idx, count) in input.call_event_counts.iter().enumerate() {
        if *count != expected {
            failure_reasons.push(format!(
                "第 {} 次判定入口调用产生 {count} 条事件，须恰 {expected} 条",
                idx + 1
            ));
        }
    }

    // AC-3 不记敏感值：清单外入口无事件，字段白名单，哨兵扫描。
    let mut sentinel_found = false;
    for (idx, event) in input.events.iter().enumerate() {
        if !marked.contains(&event.entry) {
            failure_reasons.push(format!("清单外入口产生事件：{}", event.entry));
        }
        if event.kind == EventKind::Stage && event.stage.trim().is_empty() {
            failure_reasons.push(format!("{} 阶段打点缺阶段名", event.entry));
        }
        if let Some(fields) = input.event_fields.get(idx) {
            for field in fields {
                if !FIELD_WHITELIST.contains(&field.as_str()) {
                    rejection_reasons.push(format!("{} 事件带白名单外字段：{field}", event.entry));
                }
            }
        }
        if !input.sentinel_token.is_empty() && event.serialize().contains(&input.sentinel_token) {
            sentinel_found = true;
            rejection_reasons.push(format!(
                "{} 事件序列化含哨兵 token，整份 trace 不得外发",
                event.entry
            ));
        }
    }

    // AC-4 有界：超限须丢弃计数，有丢弃不得宣称完整记录。
    if input.events.len() > input.max_events {
        failure_reasons.push(format!(
            "事件数 {} 超上限 {}",
            input.events.len(),
            input.max_events
        ));
    }
    match input.claim {
        SparseClaim::None => {}
        SparseClaim::CompleteRecord => {
            if input.dropped > 0 {
                rejection_reasons.push("有事件被丢弃，不得宣称完整记录".to_string());
            }
        }
        SparseClaim::ShareTrace => {
            if sentinel_found {
                rejection_reasons.push("哨兵 token 出现在 trace 中，不得外发".to_string());
            }
        }
    }

    let verdict = if !rejection_reasons.is_empty() {
        Verdict::Rejected
    } else if failure_reasons.is_empty() {
        Verdict::Passed
    } else {
        Verdict::Failed
    };
    SparseReport {
        verdict,
        event_count: input.events.len(),
        dropped: input.dropped,
        failure_reasons,
        rejection_reasons,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn markers() -> Vec<Marker> {
        vec![Marker {
            entry: "judge_dataset".to_string(),
            file: "crates/core/src/eval.rs".to_string(),
            function: "judge_dataset".to_string(),
            reason: "判定入口排查计数".to_string(),
        }]
    }

    fn input() -> SparseInput {
        SparseInput {
            enabled: true,
            switch_source: SwitchSource::EnvVar,
            max_events: 100,
            markers: markers(),
            events: vec![SparseEvent {
                entry: "judge_dataset".to_string(),
                kind: EventKind::Entry,
                stage: String::new(),
                duration_ms: 3,
                outcome: Outcome::Success,
            }],
            event_fields: vec![FIELD_WHITELIST.iter().map(|f| f.to_string()).collect()],
            call_event_counts: vec![1],
            dropped: 0,
            trace_files_produced: 1,
            sentinel_token: "fake-token-sentinel".to_string(),
            claim: SparseClaim::ShareTrace,
        }
    }

    #[test]
    fn enabled_clean_trace_passes_and_shares() {
        assert_eq!(validate_sparse_marker(&input()).verdict, Verdict::Passed);
    }

    #[test]
    fn disabled_recorder_zero_output() {
        let mut recorder = SparseRecorder::new(false, 100, &markers());
        let out: Result<i32, String> = recorder.run("judge_dataset", || Ok(1));
        assert_eq!(out, Ok(1));
        assert!(recorder.events().is_empty());
        let mut case = input();
        case.enabled = false;
        case.events.clear();
        case.event_fields.clear();
        case.call_event_counts = vec![0];
        case.trace_files_produced = 0;
        case.claim = SparseClaim::None;
        assert_eq!(validate_sparse_marker(&case).verdict, Verdict::Passed);
    }

    #[test]
    fn one_call_one_event_including_failure() {
        let mut recorder = SparseRecorder::new(true, 100, &markers());
        let ok: Result<i32, String> = recorder.run("judge_dataset", || Ok(1));
        let err: Result<i32, String> = recorder.run("judge_dataset", || Err("boom".to_string()));
        assert!(ok.is_ok() && err.is_err());
        assert_eq!(recorder.events().len(), 2);
        assert_eq!(recorder.events()[1].outcome, Outcome::Failure);
    }

    #[test]
    fn unmarked_entry_produces_no_event() {
        let mut recorder = SparseRecorder::new(true, 100, &markers());
        assert!(!recorder.record("other_entry", EventKind::Entry, "", 1, Outcome::Success));
        assert!(recorder.events().is_empty());
        let mut case = input();
        case.events[0].entry = "other_entry".to_string();
        assert_ne!(validate_sparse_marker(&case).verdict, Verdict::Passed);
    }

    #[test]
    fn cap_drops_and_complete_claim_rejected() {
        let mut recorder = SparseRecorder::new(true, 1, &markers());
        assert!(recorder.record("judge_dataset", EventKind::Entry, "", 1, Outcome::Success));
        assert!(!recorder.record("judge_dataset", EventKind::Entry, "", 1, Outcome::Success));
        assert_eq!(recorder.dropped(), 1);
        let mut case = input();
        case.dropped = 1;
        case.claim = SparseClaim::CompleteRecord;
        assert_eq!(validate_sparse_marker(&case).verdict, Verdict::Rejected);
    }

    #[test]
    fn sentinel_token_blocks_sharing() {
        // AC-5 核心验收：假 token 塞进事件，搜得到整份不许外发。
        let mut case = input();
        case.events[0].stage = "fake-token-sentinel".to_string();
        let report = validate_sparse_marker(&case);
        assert_eq!(report.verdict, Verdict::Rejected);
        assert!(report.rejection_reasons.iter().any(|r| r.contains("哨兵")));
    }

    #[test]
    fn field_outside_whitelist_rejected() {
        let mut case = input();
        case.event_fields[0].push("params".to_string());
        assert_eq!(validate_sparse_marker(&case).verdict, Verdict::Rejected);
    }

    #[test]
    fn enabled_without_declared_switch_rejected() {
        let mut case = input();
        case.switch_source = SwitchSource::Undeclared;
        assert_eq!(validate_sparse_marker(&case).verdict, Verdict::Rejected);
    }

    #[test]
    fn marker_without_reason_fails() {
        let mut case = input();
        case.markers[0].reason = String::new();
        assert_ne!(validate_sparse_marker(&case).verdict, Verdict::Passed);
    }

    #[test]
    fn stage_event_records_name_and_duration_only() {
        let mut recorder = SparseRecorder::new(true, 100, &markers());
        assert!(recorder.record(
            "judge_dataset",
            EventKind::Stage,
            "scoring",
            5,
            Outcome::Success
        ));
        let text = recorder.events()[0].serialize();
        assert!(text.contains("scoring") && text.contains("\"duration_ms\":5"));
        assert!(!text.contains("fake-token-sentinel"));
    }
}
