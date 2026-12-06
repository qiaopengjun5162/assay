//! 空值率分布直方图：形状比均值诚实。
//!
//! 归 W056 所有。均值与中位数说明不了「是不是两极分化」——一半数据集很干净、
//! 一半整表全空的批次，均值照样能算出一个看着体面的数。这里只算「落在每个桶里
//! 有几个」，不碰 DOM，也不决定桶的颜色。
//!
//! 三条口径，都是这张图最容易骗人的地方：
//! - **缺失单独成桶，且不进分母**。平台不给字段时算不出空值率，把它当 0% 混进去，
//!   图会向左塌，读起来像「这批数据很干净」；
//! - **桶边界左闭右开**（最后一桶右闭）。否则恰好 50% 这种值会被两个桶各算一次，
//!   相邻桶的计数加起来比样本还多；
//! - **桶数随样本量走，但有上限**。样本 8 个还画 20 个桶，一桶不到半个点；
//!   样本上千还画 5 个桶，又看不出形状。

/// 一张图最多几个桶。
///
/// 二十个桶在常见宽度上每桶还有十几像素，再多就只剩一条竖缝，
/// 读者数不出高度差。
pub const MAX_BUCKETS: usize = 20;

/// 一个桶：区间 `[from, to)` 与落进去的条数（最后一桶右端闭合）。
#[derive(Debug, Clone, PartialEq)]
pub struct Bin {
    /// 下界（含）。
    pub from: f64,
    /// 上界（不含；最后一桶含）。
    pub to: f64,
    /// 落在这个桶里的数据集个数。
    pub count: u64,
}

/// 一次分桶的结果。
#[derive(Debug, Clone, PartialEq)]
pub struct Distribution {
    /// 按区间升序的桶，桶数由样本量决定。
    pub bins: Vec<Bin>,
    /// 空值率算不出来的数据集个数——单独一桶，**不计入**任何比例的分母。
    pub missing: u64,
}

impl Distribution {
    /// 分母：能算出空值率的数据集个数。缺失不进这里。
    pub fn audited(&self) -> u64 {
        self.bins.iter().map(|b| b.count).sum()
    }

    /// 这张图有没有东西可画：干净但全是缺失时也是空图，不能画成一条 0% 的柱。
    pub fn is_empty(&self) -> bool {
        self.audited() == 0
    }

    /// 某个桶占「能算出来的那些」的百分比。分母为 0 时返回 0。
    pub fn share(&self, index: usize) -> f64 {
        let audited = self.audited();
        match (audited, self.bins.get(index)) {
            (0, _) | (_, None) => 0.0,
            (total, Some(bin)) => bin.count as f64 / total as f64 * 100.0,
        }
    }
}

/// 桶数：按样本量的平方根取，夹在 1 与 [`MAX_BUCKETS`] 之间。
///
/// 平方根不是统计学上的最优解，而是「桶宽不会随样本暴涨暴跌」：
/// 20 个样本给 4 个桶、2000 个给 20 个，中间是连续过渡，
/// 不会在 100 条附近突然从 3 个桶跳到 20 个桶。
pub fn bucket_count(samples: usize) -> usize {
    ((samples as f64).sqrt().ceil().max(1.0) as usize).min(MAX_BUCKETS)
}

/// 把空值率（0–100 的百分比）分桶。
///
/// 越界值不丢：负数落进第一桶，超过 100 落进最后一桶——两者都是上游算术出错
/// 的痕迹，丢掉的话图会安静地少几个点。
pub fn distribution(rates: &[Option<f64>], max_buckets: usize) -> Distribution {
    let present = rates.iter().filter(|v| v.is_some()).count();
    let missing = (rates.len() - present) as u64;
    if present == 0 {
        return Distribution {
            bins: Vec::new(),
            missing,
        };
    }

    let n = bucket_count(present)
        .min(max_buckets.max(1))
        .min(MAX_BUCKETS);
    let width = 100.0 / n as f64;
    let mut bins: Vec<Bin> = (0..n)
        .map(|i| Bin {
            from: i as f64 * width,
            to: (i + 1) as f64 * width,
            count: 0,
        })
        .collect();

    for rate in rates.iter().flatten() {
        let idx = if *rate <= 0.0 {
            0
        } else if *rate >= 100.0 {
            n - 1
        } else {
            (*rate / width).floor() as usize
        };
        bins[idx].count += 1;
    }

    Distribution { bins, missing }
}

/// 桶标签：`30–35%` 这种写法，最后一桶用 `≥95%`。
///
/// 不印小数：桶宽本来就大于 1 个百分点，印 `29.7–34.3` 只会让人以为分桶是精算过的。
pub fn bin_label(bin: &Bin, last: bool) -> String {
    if last {
        format!("≥{:.0}%", bin.from)
    } else {
        format!("{:.0}–{:.0}%", bin.from, bin.to)
    }
}

// W053–W059 才会把这些纯函数接进视图。编译期引用让 clippy 知道它们不是死代码，
// 又不新增需要登记的 lint 例外（同 charts/scale.rs 的写法）。
#[cfg(not(test))]
const _: () = {
    let _ = MAX_BUCKETS;
    let _ = std::mem::size_of::<Bin>();
    let _ = std::mem::size_of::<Distribution>();
    let _ = Distribution::audited;
    let _ = Distribution::is_empty;
    let _ = Distribution::share;
    let _ = bucket_count;
    let _ = distribution;
    let _ = bin_label;
};

#[cfg(test)]
mod tests {
    use super::*;

    /// 验收点：缺失单独成桶，且不进分母。
    ///
    /// 「算不出空值率」与「空值率是 0」在这个项目里是两件事：前者是平台没给字段，
    /// 后者是给了字段但一行都没空。混在一起，图会把脏数据画成干净。
    #[test]
    fn missing_is_its_own_bucket_and_off_the_denominator() {
        let rates = [Some(10.0), None, Some(20.0), None, Some(90.0)];
        let d = distribution(&rates, 5);
        assert_eq!(d.missing, 2);
        assert_eq!(d.audited(), 3, "分母只算能算出来的 3 个");
        let total_share: f64 = (0..d.bins.len()).map(|i| d.share(i)).sum();
        assert!((total_share - 100.0).abs() < 1e-9, "各桶占比合计 100%");
    }

    /// 验收点：桶边界左闭右开——恰好落在边界上的值只算一次。
    #[test]
    fn bins_are_left_closed_right_open() {
        // 2 个样本 → 2 个桶，宽度 50：`[0,50)` 与 `[50,100]`。
        let d = distribution(&[Some(0.0), Some(49.9), Some(50.0), Some(100.0)], 2);
        assert_eq!(d.bins.len(), 2);
        assert_eq!(d.bins[0].count, 2, "0 与 49.9 落在第一桶");
        assert_eq!(d.bins[1].count, 2, "50 与 100 落在第二桶，不重复计数");
        assert_eq!(d.audited(), 4, "总数等于样本数，没有重复");
    }

    /// 越界值不丢：负数进第一桶，超过 100 进最后一桶。
    #[test]
    fn out_of_range_values_are_kept() {
        let rates = [
            Some(-3.0),
            Some(20.0),
            Some(40.0),
            Some(50.0),
            Some(60.0),
            Some(70.0),
            Some(80.0),
            Some(140.0),
        ];
        let d = distribution(&rates, 3);
        assert_eq!(d.bins.len(), 3);
        assert_eq!(d.bins[0].count, 2, "负数并进第一桶，不丢");
        assert_eq!(
            d.bins.last().unwrap().count,
            3,
            "超过 100 并进最后一桶，不丢"
        );
        assert_eq!(d.audited(), 8, "越界值仍然计入分母");
    }

    /// 验收点：桶数随样本量走，但有上限。
    #[test]
    fn bucket_count_follows_sample_size_and_is_capped() {
        assert_eq!(bucket_count(1), 1);
        assert_eq!(bucket_count(100), 10);
        assert!(bucket_count(10_000) <= MAX_BUCKETS);
        let few: Vec<Option<f64>> = (0..4).map(|i| Some(i as f64)).collect();
        assert_eq!(
            distribution(&few, MAX_BUCKETS).bins.len(),
            2,
            "4 个样本给 √4=2 桶"
        );
    }

    /// 显式传入更小的上限也要认，但不能小到 0。
    #[test]
    fn max_buckets_argument_is_respected() {
        let many: Vec<Option<f64>> = (0..1000).map(|i| Some(i as f64 / 10.0)).collect();
        assert_eq!(distribution(&many, 3).bins.len(), 3);
        assert_eq!(distribution(&many, 0).bins.len(), 1);
    }

    /// 全是缺失：不画桶，也不假装成 0%。
    #[test]
    fn all_missing_has_no_bins() {
        let d = distribution(&[None, None], 5);
        assert!(d.bins.is_empty());
        assert_eq!(d.missing, 2);
        assert_eq!(d.audited(), 0);
        assert!(d.is_empty());
        assert_eq!(d.share(0), 0.0, "分母为 0 时不能出 NaN");
    }

    #[test]
    fn labels_are_rounded_and_last_bin_is_open_ended() {
        let d = distribution(&[Some(0.0), Some(100.0)], 2);
        assert_eq!(bin_label(&d.bins[0], false), "0–50%");
        assert_eq!(bin_label(&d.bins[1], true), "≥50%");
    }
}
