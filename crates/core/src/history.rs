//! 跑批历史：把每次体检的几个标量指标记成一条，攒成曲线。
//!
//! **为什么单独存一份日志**：`summary.json` 每次跑批被覆盖，`data.json` 也一样。
//! 「指标是变好了还是变坏了」需要跨跑批比较，而跨跑批的信息一旦只活在人脑里，
//! 下一次就没人说得清——这正是 `drift` 存在的原因，但 `drift` 只比「这一轮 vs 基线」，
//! 曲线要的是「每一轮」。
//!
//! **为什么不进数据库**：站点是静态的，站点数据进 git 就能被任何人 checkout 出来
//! 复核。一条记录几十字节，五年周报也就 260 条、十几 KB。
//!
//! **为什么不记问题分**：分数是本项目的尺子，权重一改，历史分数就不可比。
//! 只记**不随权重变**的原始计数（命中数 / 总量），曲线才经得起「你们是不是调了权重」这一问。

use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// 保留多少条。五年周报（260 周）足够，超出丢最旧的。
pub const MAX_POINTS: usize = 260;

/// 一次跑批的指标快照。字段都是原始计数，不含派生分。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Point {
    /// `YYYY-MM-DD`，来自跑批的 `run.json`，不是「今天」——补跑旧快照时两者不同
    pub date: String,
    /// 这条点是**哪个源**的数据。
    ///
    /// 曲线的横轴是时间，纵轴是计数——两批不同平台的数据混在同一条线上，
    /// 画出来的「涨跌」是两种东西相减。日志原来没有这个字段，唯一的防线是
    /// 「大概看一眼条数差得多不多」（相差 2 倍就拒），那是启发式：两个平台都
    /// 是几千条时它什么都拦不住。
    ///
    /// 老日志没有这个字段（`None`）：旧的浙江那一轮。读的时候按「身份未知」处理，
    /// 不猜成这一批，也不猜成别的源。
    #[serde(default)]
    pub platform: Option<String>,
    pub audited: u64,
    pub with_preview: u64,
    /// 超过 90 天未更新
    pub lag_over90: u64,
    /// 声明列数与样例列数不符
    pub mismatch: u64,
    /// 存在整列全空
    pub all_empty: u64,
    /// 平台自标停更
    pub stopped: u64,
    /// 样例空值率 > 30%
    pub empty_over30: u64,
}

impl Point {
    /// 从 `summary.json` 取一条。
    ///
    /// 任何必需字段缺失就返回 `None`：**宁可不记，也不记 0**。
    /// 缺字段时补 0 会在曲线上画出一个「问题降到 0」的假好消息，
    /// 而它实际含义是「这个数我们不知道」。
    pub fn from_summary(date: &str, summary: &Value, platform: Option<&str>) -> Option<Self> {
        if !is_iso_date(date) {
            return None;
        }
        Some(Self {
            date: date.to_string(),
            platform: platform
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string),
            audited: num(summary, "audited")?,
            with_preview: num(summary, "withPreview")?,
            lag_over90: num(summary, "lagOver90Days")?,
            mismatch: num(summary, "schemaMismatch")?,
            all_empty: num(summary, "allEmptyColumnDatasets")?,
            stopped: num(summary, "stoppedUpdate")?,
            empty_over30: num(summary, "emptyRateOver30")?,
        })
    }

    /// 这一点的「滞后占比」，给曲线用。分母为 0 时返回 `None`（不是 0）。
    pub fn lag_ratio(&self) -> Option<f64> {
        (self.audited > 0).then(|| self.lag_over90 as f64 / self.audited as f64)
    }

    /// 与上一点相比的变化量（`self - prev`）。同一日期返回 `None`。
    pub fn delta(&self, prev: &Point) -> Option<i64> {
        (self.date != prev.date).then(|| self.lag_over90 as i64 - prev.lag_over90 as i64)
    }
}

/// 合并一条新记录：同日期**替换**（不是追加），按日期升序，只留最近 `MAX_POINTS` 条。
///
/// 同日期替换是因为周报可能手动重跑：重跑应当修正当天的数，而不是在图上画两个点。
/// 排序按字符串比较即可——`YYYY-MM-DD` 的字典序等于时间序。
pub fn merge(mut existing: Vec<Point>, new: Point) -> Vec<Point> {
    existing.retain(|p| p.date != new.date);
    existing.push(new);
    existing.sort_by(|a, b| a.date.cmp(&b.date));
    if existing.len() > MAX_POINTS {
        let drop = existing.len() - MAX_POINTS;
        existing.drain(..drop);
    }
    existing
}

/// 读日志。文件不存在当作「还没开始攒」，返回空；文件坏了**报错**——
/// 坏文件静默变空等于把历史删了，而且下一次写回会真的把它删掉。
pub fn read_log(path: &str) -> Result<Vec<Point>> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(Error::Io(e)),
    };
    if text.trim().is_empty() {
        return Ok(Vec::new());
    }
    let points: Vec<Point> = serde_json::from_str(&text)
        .map_err(|e| Error::Other(format!("历史日志 {path} 解析失败：{e}")))?;
    Ok(points)
}

/// 写日志：排序后的定长数组，缩进 2。格式固定，diff 才读得懂。
pub fn write_log(path: &str, points: &[Point]) -> Result<()> {
    if let Some(dir) = std::path::Path::new(path).parent() {
        if !dir.as_os_str().is_empty() {
            std::fs::create_dir_all(dir)?;
        }
    }
    std::fs::write(path, serde_json::to_string_pretty(points)? + "\n")?;
    Ok(())
}

/// 追加一条并写回，返回合并后的全量（方便调用方打印「共 N 点」）。
///
/// **拒绝把两个源的数据写进同一份日志**：日志的身份取自已有的第一条带源标注的记录。
/// 来源不同时直接报错，不回退到「差不多就这样」——曲线把两批数据的计数连成一条线，
/// 画出来的是两种东西的差，而读图的人无从知道。
pub fn append(path: &str, point: Point) -> Result<Vec<Point>> {
    let existing = read_log(path)?;
    if let Some(log_platform) = log_platform(&existing) {
        let incoming = point.platform.as_deref();
        if incoming != Some(log_platform) {
            return Err(Error::Unusable(format!(
                "历史日志 {path} 记的是「{log_platform}」，这一轮是「{}」：两个源的数据画在同一条曲线上，涨跌没有意义。\
                 每个源用一份 --log，或确认这一轮确实属于同一源再写。",
                incoming.unwrap_or("未标注（--out 旁边没有 run.json）")
            )));
        }
    }
    let merged = merge(existing, point);
    write_log(path, &merged)?;
    Ok(merged)
}

/// 日志的身份：第一条带源标注的记录的 `platform`。
///
/// 老日志（这一份字段还不存在时写的）没有标注——返回 `None`，此时不拦：
/// 拿不到身份就没法证明它属于谁，硬拦会把「补一条旧快照」这种正常操作也挡掉。
/// 真正防线在 `export`：它按批次身份过滤，不放身份不符的点进 `data.json`。
pub fn log_platform(points: &[Point]) -> Option<&str> {
    points
        .iter()
        .find_map(|p| p.platform.as_deref())
        .filter(|s| !s.trim().is_empty())
}

fn num(v: &Value, key: &str) -> Option<u64> {
    v.get(key).and_then(Value::as_u64)
}

/// `YYYY-MM-DD` 且月日在范围内。只做形状校验：历史日志里的日期是人读的，
/// 但错的日期（`2026-13-40`）会让曲线排序错乱，所以在入口挡住。
pub fn is_iso_date(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 10 {
        return false;
    }
    let shaped = b.iter().enumerate().all(|(i, c)| match i {
        4 | 7 => *c == b'-',
        _ => c.is_ascii_digit(),
    });
    if !shaped {
        return false;
    }
    let month: u32 = s[5..7].parse().unwrap_or(0);
    let day: u32 = s[8..10].parse().unwrap_or(0);
    (1..=12).contains(&month) && (1..=31).contains(&day)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// 测试里的源身份：浙江那一批的真实平台名。
    const SOME_ZJ: Option<&str> = Some("浙江省公共数据开放平台");

    fn summary() -> Value {
        json!({
            "audited": 24322,
            "withPreview": 19830,
            "lagOver90Days": 13665,
            "schemaMismatch": 1284,
            "allEmptyColumnDatasets": 3976,
            "stoppedUpdate": 8843,
            "emptyRateOver30": 1097,
        })
    }

    fn point(date: &str, lag: u64) -> Point {
        Point {
            date: date.into(),
            platform: Some("浙江省公共数据开放平台".into()),
            audited: 100,
            with_preview: 90,
            lag_over90: lag,
            mismatch: 1,
            all_empty: 2,
            stopped: 3,
            empty_over30: 4,
        }
    }

    #[test]
    fn reads_all_seven_metrics() {
        let p = Point::from_summary("2026-11-14", &summary(), SOME_ZJ).expect("应当能读");
        assert_eq!(p.audited, 24322);
        assert_eq!(p.with_preview, 19830);
        assert_eq!(p.lag_over90, 13665);
        assert_eq!(p.mismatch, 1284);
        assert_eq!(p.all_empty, 3976);
        assert_eq!(p.stopped, 8843);
        assert_eq!(p.empty_over30, 1097);
    }

    #[test]
    fn missing_metric_is_none_not_zero() {
        // 少一个字段就整条不记：补 0 会在曲线上画出假的「降到 0」
        let mut s = summary();
        s.as_object_mut().unwrap().remove("schemaMismatch");
        assert!(Point::from_summary("2026-11-14", &s, SOME_ZJ).is_none());
    }

    /// 空白标注等于没有标注：把它当成一个「源名」会让两批数据判成同源，
    /// 也会让「本批没有源标注」这条警告永远不触发。
    #[test]
    fn a_blank_platform_is_no_platform() {
        for blank in ["", "   ", "\t"] {
            let p = Point::from_summary("2026-11-14", &summary(), Some(blank)).expect("能读");
            assert_eq!(p.platform, None, "{blank:?} 不该被当成源名");
        }
        let p = Point::from_summary("2026-11-14", &summary(), Some(" 浙江 ")).expect("能读");
        assert_eq!(
            p.platform.as_deref(),
            Some("浙江"),
            "真名字要 trim 后原样留着"
        );
    }

    #[test]
    fn blank_platform_is_unknown_not_its_own_source() {
        // 全空白的 platform 与 `None` 同义：它证明不了「这条是哪个源的」。
        // 留着 `Some("")` 会让两个空串互相认出对方，来自两个不同批次。
        let p =
            Point::from_summary("2026-11-14", &summary(), Some("   ")).expect("指标齐全就该读出点");
        assert_eq!(p.platform, None, "空白身份必须回落成未知");

        let p = Point::from_summary("2026-11-14", &summary(), Some(" 浙江省公共数据开放平台 "))
            .expect("指标齐全就该读出点");
        assert_eq!(
            p.platform.as_deref(),
            Some("浙江省公共数据开放平台"),
            "两侧空白要剪掉"
        );
    }

    #[test]
    fn bad_date_is_rejected() {
        assert!(Point::from_summary("2026-11", &summary(), SOME_ZJ).is_none());
        assert!(Point::from_summary("2026-13-01", &summary(), SOME_ZJ).is_none());
        assert!(Point::from_summary("2026-11-32", &summary(), SOME_ZJ).is_none());
        assert!(Point::from_summary("14/11/2026", &summary(), SOME_ZJ).is_none());
    }

    #[test]
    fn valid_dates_pass() {
        for d in ["2026-11-14", "2026-01-31", "2025-12-01"] {
            assert!(is_iso_date(d), "{d} 应当通过");
        }
    }

    #[test]
    fn merge_sorts_and_dedupes_same_date() {
        let points = merge(vec![point("2026-11-28", 3)], point("2026-11-14", 1));
        assert_eq!(points.len(), 2);
        assert_eq!(points[0].date, "2026-11-14", "应当按日期升序");

        // 同一天重跑：替换，不是追加
        let points = merge(points, point("2026-11-28", 9));
        assert_eq!(points.len(), 2, "同日期必须替换");
        assert_eq!(points[1].lag_over90, 9, "取新值");
    }

    #[test]
    fn merge_caps_at_max_points_keeping_newest() {
        let mut all: Vec<Point> = (0..MAX_POINTS + 5)
            .map(|i| point(&format!("2025-01-{:02}", i % 28 + 1), i as u64))
            .collect();
        all.sort_by(|a, b| a.date.cmp(&b.date));
        let merged = merge(all, point("2026-12-07", 42));
        assert_eq!(merged.len(), MAX_POINTS);
        assert_eq!(merged.last().unwrap().date, "2026-12-07", "最新的必须在");
    }

    #[test]
    fn ratio_is_none_when_nothing_audited() {
        let mut p = point("2026-11-14", 10);
        assert_eq!(p.lag_ratio(), Some(0.1));
        p.audited = 0;
        assert_eq!(p.lag_ratio(), None, "分母为 0 是「不知道」，不是 0");
    }

    #[test]
    fn delta_compares_two_dates() {
        let a = point("2026-11-14", 10);
        let b = point("2026-11-21", 7);
        assert_eq!(b.delta(&a), Some(-3));
        assert_eq!(a.delta(&a), None, "同一天不比");
    }

    #[test]
    fn read_missing_file_is_empty_not_error() {
        let dir = crate::testtmp::TmpDir::new("history");
        let path = dir.join("nope.json");
        assert!(read_log(path.to_str().unwrap()).unwrap().is_empty());
    }

    #[test]
    fn corrupt_log_is_an_error() {
        let dir = crate::testtmp::TmpDir::new("history-bad");
        let path = dir.join("summary.json");
        std::fs::write(&path, "{ not json").unwrap();
        let err = read_log(path.to_str().unwrap()).unwrap_err().to_string();
        assert!(err.contains("解析失败"), "错误要说清是哪个文件坏了：{err}");
    }

    /// 「读不了」和「还没有历史」是两件事：前者报错，后者返回空。
    ///
    /// 如果把 `NotFound` 的判断改成恒真，权限错误、目录路径、坏盘全都会被当成
    /// 「还没开始攒」——而 `append` 拿到空列表就会覆盖写回，历史真的没了。
    /// 这里用目录路径构造一个非 `NotFound` 的 IO 错误。
    #[test]
    fn unreadable_path_is_an_error_not_empty() {
        let dir = crate::testtmp::TmpDir::new("history-dir");

        match read_log(dir.to_str().unwrap()) {
            Err(_) => {}
            Ok(v) => panic!("目录路径读不成日志，应当报错，却返回了 {v:?}"),
        }
    }

    #[test]
    fn cap_keeps_exactly_max_points() {
        // 长度正好等于 MAX_POINTS 时不该丢点。这是 `>` 与 `>=` 的唯一分界：
        // 用 `>=` 会把「刚好攒满」的那一天也删掉，曲线永远少一个点。
        let existing: Vec<Point> = (0..MAX_POINTS - 1)
            .map(|i| point(&format!("{:04}-01-01", 2000 + i), i as u64))
            .collect();
        let merged = merge(existing, point("3000-01-01", 0));
        assert_eq!(merged.len(), MAX_POINTS);
        assert_eq!(merged.first().unwrap().date, "2000-01-01");

        // 再多一条才开始丢最旧的。
        let over = merge(merged, point("3001-01-01", 0));
        assert_eq!(over.len(), MAX_POINTS);
        assert_eq!(over.first().unwrap().date, "2001-01-01");
        assert_eq!(over.last().unwrap().date, "3001-01-01");
    }

    #[test]
    fn append_round_trips_and_is_idempotent_per_date() {
        let dir = crate::testtmp::TmpDir::new("history-rt");
        let path = dir.join("summary.json");
        let p = path.to_str().unwrap();

        let one = append(p, point("2026-11-14", 5)).unwrap();
        assert_eq!(one.len(), 1);

        let two = append(p, point("2026-11-21", 6)).unwrap();
        assert_eq!(two.len(), 2);

        // 同一天再跑：条数不变，值更新
        let again = append(p, point("2026-11-21", 7)).unwrap();
        assert_eq!(again.len(), 2);
        assert_eq!(read_log(p).unwrap()[1].lag_over90, 7);
    }

    /// 父目录不存在时必须自己建出来。
    ///
    /// 删掉 `if !dir.as_os_str().is_empty()` 里的 `!`，空父目录分支会去
    /// `create_dir_all("")`（空转），而真正的子目录不再被创建，写盘直接失败。
    /// 表现是「第一次攒历史就报 IO 错误」——曲线永远停在空图。
    #[test]
    fn write_creates_missing_parent_dirs() {
        let dir = crate::testtmp::TmpDir::new("history-mkdir");
        let path = dir.join("nested/deep/summary.json");
        let p = path.to_str().unwrap();
        assert!(!dir.join("nested").exists(), "起点必须是没有子目录的");
        write_log(p, &[point("2026-11-21", 3)]).unwrap();
        assert_eq!(read_log(p).unwrap().len(), 1);
    }

    /// 两个源不许写进同一份日志。
    ///
    /// 根因是日志点原来没有身份：唯一的防线是「条数差 2 倍就当不是一批」，
    /// 而深圳（2,781）与浙江（24,322）差得够多能拦住，换成两个几千条的源就失效。
    /// 现在身份跟着点走，写之前就能判。
    #[test]
    fn appending_a_different_source_is_refused() {
        let dir = crate::testtmp::TmpDir::new("history-cross-source");
        let path = dir.join("summary.json");
        let p = path.to_str().unwrap();

        // 先记一条浙江的。
        append(p, point("2026-11-14", 5)).unwrap();

        // 深圳的点写进来必须失败，且日志保持原样（不能写一半）。
        let mut sz = point("2026-11-21", 6);
        sz.platform = Some("深圳市政府数据开放平台（opendata.sz.gov.cn）".into());
        let err = append(p, sz).expect_err("不同源必须拒绝");
        let msg = err.to_string();
        assert!(
            msg.contains("浙江省公共数据开放平台"),
            "要点名日志里的源：{msg}"
        );
        assert!(msg.contains("深圳"), "要点名这一轮的源：{msg}");
        assert!(msg.contains("--log"), "要给出下一步：{msg}");

        let after = read_log(p).unwrap();
        assert_eq!(after.len(), 1, "拒绝之后日志不许被改动：{after:?}");
        assert_eq!(after[0].date, "2026-11-14");
    }

    /// 同一源继续写：照常合并。别把「不拦」和「拦」写反。
    #[test]
    fn appending_the_same_source_still_works() {
        let dir = crate::testtmp::TmpDir::new("history-same-source");
        let path = dir.join("summary.json");
        let p = path.to_str().unwrap();
        append(p, point("2026-11-14", 5)).unwrap();
        let two = append(p, point("2026-11-21", 6)).unwrap();
        assert_eq!(two.len(), 2);
        assert!(two.iter().all(|x| x.platform.is_some()));
    }

    /// 老日志（没有 `platform`）能读出来，但身份是「未知」——`log_platform` 返回 `None`，
    /// 读的一方据此决定「不证明它属于任何一批」。
    #[test]
    fn legacy_log_without_platform_reads_as_unknown_identity() {
        let dir = crate::testtmp::TmpDir::new("history-legacy");
        let path = dir.join("summary.json");
        let p = path.to_str().unwrap();
        std::fs::write(
            p,
            r#"[{"date":"2026-11-14","audited":24322,"withPreview":19830,
                 "lagOver90":13665,"mismatch":1284,"allEmpty":3976,
                 "stopped":8843,"emptyOver30":1097}]"#,
        )
        .unwrap();
        let points = read_log(p).unwrap();
        assert_eq!(points.len(), 1, "缺 platform 不该让整条读不出来");
        assert!(points[0].platform.is_none());
        assert!(log_platform(&points).is_none(), "没有标注就是身份未知");
    }
}
