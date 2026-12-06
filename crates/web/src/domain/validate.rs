//! 载入校验：把错误定位到具体字段。
//!
//! 归 W082 所有。
//!
//! **为什么单独一层**：`serde_json` 的报错是「invalid type: string "abc", expected f64
//! at line 1 column 8421」——那是一份一兆字节文件里的字节偏移，用户拿着它没法改数据。
//! 这里先按路径走一遍，把话说成 `datasets[3].score`，并且**一次报全**：文件是人手改坏的，
//! 通常不止一处，改一处重载一次、每次只被告知下一个错，是四次往返。
//!
//! **只管「读不懂就没法展示」的那几项**。字段全集与类型仍由 `model::Data` 的
//! `#[serde(default)]` 与 `from_value` 兜底——这里多查一项，就多一份「两份口径」
//! （见 AGENTS.md 不变量 10）。所以清单是短的：`datasets` 的形状 + 每一行的地址与名字
//! + 驱动排序与图表的几个数字。

use serde_json::{Map, Value};

/// 一个字段级问题：路径 + 期望 + 实际。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldError {
    /// 从顶层算起的路径，数组下标写成 `[3]`，例如 `datasets[3].score`。
    pub path: String,
    pub kind: Kind,
    /// 这个字段应该是什么样，用一句人话写出来。
    pub want: &'static str,
    /// 实际是什么类型（`Kind::WrongType` 才填）。
    pub got: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// 该在的没在。
    Missing,
    /// 在，但不是能用的类型。
    WrongType,
    /// 字符串字段是空串或全是空白。
    Blank,
}

impl FieldError {
    /// 给用户看的一句话。三种失效各有专用文案：缺字段说「缺什么」，
    /// 错类型说「应该是什么、实际是什么」，空串说「必须写点什么」。
    pub fn message(&self) -> String {
        match self.kind {
            Kind::Missing => format!("缺字段 {}：{}", self.path, self.want),
            Kind::WrongType => format!(
                "{} 类型不对：应该是 {}，实际是 {}",
                self.path,
                self.want,
                self.got.as_deref().unwrap_or("?")
            ),
            Kind::Blank => format!("{} 是空字符串：{}", self.path, self.want),
        }
    }
}

/// 一条消息里最多列几个问题：再多就成一堵墙，用户只会关掉它。
const MAX_REPORTED: usize = 5;

/// 把错误清单拼成一句给用户看的话。空清单给空串，调用方不必先判空。
pub fn describe(errs: &[FieldError]) -> String {
    let shown: Vec<String> = errs
        .iter()
        .take(MAX_REPORTED)
        .map(FieldError::message)
        .collect();
    match errs.len() {
        0 => String::new(),
        1 => shown.join(""),
        n if n <= MAX_REPORTED => format!("这份 data.json 有 {n} 处对不上：{}", shown.join("；")),
        n => format!(
            "这份 data.json 有 {n} 处对不上：{}；另有 {} 处同样的问题未列出",
            shown.join("；"),
            n - MAX_REPORTED
        ),
    }
}

/// 只有 `Ok` 才写回 `slot`。
///
/// 这不是顺手写的便利函数：「半份数据进页面」比报错更糟——旧数据被清空、新的又没进来，
/// 用户看到的是骨架屏，会以为站点坏了。把这条约定做成函数，测试才钉得住
/// （`Err` 之后 `slot` 必须还是原来的值）。
pub fn apply<T>(slot: &mut Option<T>, result: Result<T, String>) -> Result<(), String> {
    match result {
        Ok(v) => {
            *slot = Some(v);
            Ok(())
        }
        Err(e) => Err(e),
    }
}

fn type_name(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "布尔值",
        Value::Number(_) => "数字",
        Value::String(_) => "字符串",
        Value::Array(_) => "数组",
        Value::Object(_) => "对象",
    }
}

fn wrong(path: &str, want: &'static str, v: &Value) -> FieldError {
    FieldError {
        path: path.to_string(),
        kind: Kind::WrongType,
        want,
        got: Some(type_name(v).to_string()),
    }
}

/// 必填的非空字符串。
fn req_text(
    obj: &Map<String, Value>,
    key: &str,
    path: &str,
    want: &'static str,
    errs: &mut Vec<FieldError>,
) {
    let at = format!("{path}.{key}");
    match obj.get(key) {
        None | Some(Value::Null) => errs.push(FieldError {
            path: at,
            kind: Kind::Missing,
            want,
            got: None,
        }),
        Some(Value::String(s)) if s.trim().is_empty() => errs.push(FieldError {
            path: at,
            kind: Kind::Blank,
            want,
            got: None,
        }),
        Some(Value::String(_)) => {}
        Some(other) => errs.push(wrong(&at, want, other)),
    }
}

/// 可选，但出现就必须是指定形状。
fn opt_num(
    obj: &Map<String, Value>,
    key: &str,
    path: &str,
    want: &'static str,
    integral: bool,
    errs: &mut Vec<FieldError>,
) {
    let Some(v) = obj.get(key) else { return };
    if v.is_null() {
        return;
    }
    let ok = match v {
        Value::Number(n) if integral => n.is_i64() || n.is_u64(),
        Value::Number(_) => true,
        _ => false,
    };
    if !ok {
        errs.push(wrong(&format!("{path}.{key}"), want, v));
    }
}

fn opt_object(obj: &Map<String, Value>, key: &str, path: &str, errs: &mut Vec<FieldError>) {
    match obj.get(key) {
        None | Some(Value::Null) | Some(Value::Object(_)) => {}
        Some(other) => errs.push(wrong(&format!("{path}.{key}"), "对象", other)),
    }
}

fn opt_text_array(obj: &Map<String, Value>, key: &str, path: &str, errs: &mut Vec<FieldError>) {
    match obj.get(key) {
        None | Some(Value::Null) => {}
        Some(Value::Array(items)) => {
            for (i, item) in items.iter().enumerate() {
                if !item.is_string() {
                    errs.push(wrong(&format!("{path}.{key}[{i}]"), "字符串", item));
                }
            }
        }
        Some(other) => errs.push(wrong(&format!("{path}.{key}"), "字符串数组", other)),
    }
}

/// 逐字段检查一份待载入的 data.json（已解析成 JSON 值）。
///
/// 返回**全部**问题，不在第一个错处停下。
///
/// 空数组不是错误：`datasets: []` 是一批「体检没跑出东西」的真实产物，页面为它
/// 单独写了一句话（`pager::empty_state_notice`）。校验再加一句就是第二份口径。
pub fn check(value: &Value) -> Result<(), Vec<FieldError>> {
    let mut errs = Vec::new();
    let Some(top) = value.as_object() else {
        // 顶层不是对象在调用方已经拦过（它要说的话不一样），这里仍给一条，
        // 免得这个函数被单独调用时静默通过。
        return Err(vec![wrong("$", "对象", value)]);
    };
    let rows = match top.get("datasets") {
        None | Some(Value::Null) => {
            errs.push(FieldError {
                path: "datasets".into(),
                kind: Kind::Missing,
                want: "assay export 出来的 data.json 一定有它",
                got: None,
            });
            return Err(errs);
        }
        Some(Value::Array(rows)) => rows,
        Some(other) => {
            return Err(vec![wrong("datasets", "数组", other)]);
        }
    };

    for (i, row) in rows.iter().enumerate() {
        let path = format!("datasets[{i}]");
        let Some(obj) = row.as_object() else {
            errs.push(wrong(&path, "对象", row));
            continue;
        };
        req_text(
            obj,
            "id",
            &path,
            "这条数据集的唯一地址，报告与证据按它命名",
            &mut errs,
        );
        req_text(obj, "name", &path, "目录要按名字指认数据集", &mut errs);

        // 驱动排序、筛选与图表的那几个数字：类型不对时页面不会报错，只会安静地
        // 排成一列 0 或画出一条平线，所以在这里挑出来。
        opt_num(obj, "score", &path, "数字", false, &mut errs);
        opt_num(obj, "lagDays", &path, "整数", true, &mut errs);
        opt_num(obj, "declaredCols", &path, "非负整数", true, &mut errs);
        opt_num(obj, "sampleCols", &path, "非负整数", true, &mut errs);
        opt_num(obj, "sampleRows", &path, "非负整数", true, &mut errs);
        opt_num(obj, "allEmptyCols", &path, "非负整数", true, &mut errs);
        opt_num(obj, "descLen", &path, "非负整数", true, &mut errs);
        opt_num(obj, "hasPreview", &path, "整数", true, &mut errs);
        opt_num(obj, "emptyRate", &path, "数字", false, &mut errs);

        opt_text_array(obj, "missingFields", &path, &mut errs);
        opt_text_array(obj, "extraFields", &path, &mut errs);
        opt_object(obj, "proof", &path, &mut errs);
        opt_object(obj, "evidence", &path, &mut errs);
        opt_object(obj, "explain", &path, &mut errs);
    }

    if errs.is_empty() {
        Ok(())
    } else {
        Err(errs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn errs(v: Value) -> Vec<FieldError> {
        check(&v).unwrap_err()
    }

    fn paths(v: Value) -> Vec<String> {
        errs(v).into_iter().map(|e| e.path).collect()
    }

    #[test]
    fn a_minimal_row_passes() {
        let ok = json!({"datasets": [{"id": "a", "name": "甲"}]});
        assert!(check(&ok).is_ok());
    }

    #[test]
    fn the_path_points_at_the_offending_field() {
        // 第三行（下标 2）的 score 写成字符串：报错必须指名道姓，
        // 「数据结构对不上」这种话帮不了任何人。
        let v = json!({"datasets": [
            {"id": "a", "name": "甲"},
            {"id": "b", "name": "乙"},
            {"id": "c", "name": "丙", "score": "42"}
        ]});
        let e = errs(v);
        assert_eq!(e.len(), 1, "{e:?}");
        assert_eq!(e[0].path, "datasets[2].score");
        assert_eq!(e[0].kind, Kind::WrongType);
        assert_eq!(e[0].got.as_deref(), Some("字符串"));
        let msg = e[0].message();
        assert!(
            msg.contains("datasets[2].score") && msg.contains("数字"),
            "{msg}"
        );
    }

    #[test]
    fn missing_wrong_type_and_blank_say_different_things() {
        let missing = errs(json!({"summary": {}}))[0].message();
        let wrong_type = errs(json!({"datasets": "500"}))[0].message();
        let blank = errs(json!({"datasets": [{"id": "a", "name": "  "}]}))[0].message();

        assert!(missing.contains("缺字段 datasets"), "{missing}");
        assert!(
            wrong_type.contains("应该是 数组") && wrong_type.contains("实际是 字符串"),
            "{wrong_type}"
        );
        assert!(blank.contains("空字符串"), "{blank}");
        // 三条文案彼此不同：用户按它们做的下一步动作不同。
        assert_ne!(missing, wrong_type);
        assert_ne!(wrong_type, blank);
        assert_ne!(missing, blank);
    }

    #[test]
    fn an_empty_dataset_list_is_not_an_error() {
        // 空目录是真实产物（这一批体检没跑出东西），不是坏文件。页面为它单独写了
        // 一句话（`pager::empty_state_notice`），校验要是再报一次，就是两份口径。
        assert!(check(&json!({"datasets": [], "total": 0})).is_ok());
    }

    #[test]
    fn blank_and_missing_ids_are_distinguished() {
        let blank = errs(json!({"datasets": [{"id": "  ", "name": "甲"}]}));
        assert_eq!(blank[0].path, "datasets[0].id");
        assert_eq!(blank[0].kind, Kind::Blank);

        let missing = errs(json!({"datasets": [{"name": "甲"}]}));
        assert_eq!(missing[0].path, "datasets[0].id");
        assert_eq!(missing[0].kind, Kind::Missing);
    }

    #[test]
    fn every_problem_is_reported_not_just_the_first() {
        let v = json!({"datasets": [
            {"id": "a"},
            {"id": 7, "name": ""},
            {"id": "c", "name": "丙", "score": 1.5, "lagDays": 2.5},
            "not-an-object"
        ]});
        let got = paths(v);
        assert!(got.contains(&"datasets[0].name".to_string()), "{got:?}");
        assert!(got.contains(&"datasets[1].id".to_string()), "{got:?}");
        assert!(got.contains(&"datasets[1].name".to_string()), "{got:?}");
        assert!(got.contains(&"datasets[2].lagDays".to_string()), "{got:?}");
        assert!(got.contains(&"datasets[3]".to_string()), "{got:?}");
        // score 是 1.5，f64 收得下，不该报。
        assert!(!got.contains(&"datasets[2].score".to_string()), "{got:?}");
    }

    #[test]
    fn described_errors_are_capped_and_counted() {
        // 七行全错：消息里只列前五条，剩下两条说「另有」。
        let rows: Vec<Value> = (0..7).map(|_| json!({})).collect();
        let e = errs(json!({"datasets": rows}));
        assert_eq!(e.len(), 14); // 每行缺 id 与 name
        let msg = describe(&e);
        assert!(msg.contains("有 14 处对不上"), "{msg}");
        assert!(msg.contains("另有 9 处"), "{msg}");
        assert_eq!(describe(&[]), "");
    }

    #[test]
    fn a_bad_file_never_replaces_what_is_already_loaded() {
        // 旧数据还在页面上，用户选了一个坏文件：报错，且旧数据一个字节都不许动。
        let mut slot = Some("本站展板数据".to_string());
        let err = apply(&mut slot, Err("缺字段 datasets".to_string())).unwrap_err();
        assert_eq!(err, "缺字段 datasets");
        assert_eq!(slot.as_deref(), Some("本站展板数据"));

        // 好文件才写进去。
        apply(&mut slot, Ok("你载入的 data.json".to_string())).unwrap();
        assert_eq!(slot.as_deref(), Some("你载入的 data.json"));
    }
}
