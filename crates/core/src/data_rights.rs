//! 数据三权必填校验（规格：`docs/sdd/data-rights/spec.md`）。
//!
//! 持有权 / 使用权 / 经营权逐项登记，缺一不给可信评级；证据只有登记证书级
//! 算齐全，自述与二手转述判权属未证。判定只收紧评级标签，不改分数、不抬评级。
//! 来源为二手梳理转述，未核验，只借三权字段形状，不引用其具体说法。

/// 三项权利。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RightKind {
    /// 数据持有权。
    Holding,
    /// 数据使用权。
    Use,
    /// 数据经营权。
    Operation,
}

impl RightKind {
    fn label(self) -> &'static str {
        match self {
            RightKind::Holding => "持有权",
            RightKind::Use => "使用权",
            RightKind::Operation => "经营权",
        }
    }
}

/// 证据等级。只有登记证书级算齐全。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EvidenceLevel {
    /// 登记证书：编号与发证机构齐全。
    Certificate,
    /// 权利人自述，无登记凭据。
    SelfDeclared,
    /// 二手转述，必须显式标注，不得洗成一手凭据。
    Secondhand,
}

/// 一项权利的登记。
#[derive(Debug, Clone)]
pub struct RightEntry {
    pub kind: RightKind,
    pub holder: String,
    pub scope: String,
    pub evidence_ref: String,
    pub evidence_level: EvidenceLevel,
    /// 到期日 YYYY-MM-DD。
    pub expires_on: String,
    /// 是否声明多权利人共有。
    pub co_holding: bool,
}

/// 评级标签。只收紧，不抬升。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RightsVerdict {
    /// 三权齐全（证书级、未过期、无冲突），可给可信评级。
    Trusted,
    /// 三权都有登记，但证据未证（自述/二手/过期/冲突），不得给可信评级。
    Unproven,
    /// 至少一项权利缺失或字段空白，不得给可信评级。
    Missing,
}

/// 判定结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RightsAudit {
    pub verdict: RightsVerdict,
    /// 能不能流通，与数据质量分开审：经营权齐全才可流通。
    pub circulable: bool,
    /// 逐条点名的问题。
    pub violations: Vec<String>,
    /// 是否含二手证据，报告必须显式标注。
    pub has_secondhand: bool,
}

fn is_date(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
}

/// 审计三权登记。`as_of` 为判定日 YYYY-MM-DD，纯函数不读时钟。
#[must_use]
pub fn audit_rights(entries: &[RightEntry], as_of: &str) -> RightsAudit {
    let mut violations = Vec::new();
    let mut missing = false;
    let mut unproven = false;
    let mut has_secondhand = false;
    let mut operation_ok = false;

    for kind in [RightKind::Holding, RightKind::Use, RightKind::Operation] {
        let label = kind.label();
        let mine: Vec<&RightEntry> = entries.iter().filter(|e| e.kind == kind).collect();
        if mine.is_empty() {
            missing = true;
            violations.push(format!("{label}缺失：三权必填，缺一不给可信评级"));
            continue;
        }
        // 冲突：多权利人未声明共有。
        let mut holders: Vec<&str> = mine.iter().map(|e| e.holder.trim()).collect();
        holders.sort_unstable();
        holders.dedup();
        if holders.len() > 1 && !mine.iter().all(|e| e.co_holding) {
            unproven = true;
            violations.push(format!("{label}冲突：多个权利人未声明共有"));
        }
        let mut kind_ok = true;
        for e in &mine {
            if e.holder.trim().is_empty()
                || e.scope.trim().is_empty()
                || e.evidence_ref.trim().is_empty()
            {
                missing = true;
                kind_ok = false;
                violations.push(format!("{label}字段空白：权利人/范围/证据引用必填"));
            }
            match e.evidence_level {
                EvidenceLevel::Certificate => {}
                EvidenceLevel::SelfDeclared => {
                    unproven = true;
                    kind_ok = false;
                    violations.push(format!("{label}证据为自述，未证"));
                }
                EvidenceLevel::Secondhand => {
                    unproven = true;
                    kind_ok = false;
                    has_secondhand = true;
                    violations.push(format!("{label}证据为二手转述，未证（二手来源）"));
                }
            }
            if !is_date(&e.expires_on) {
                unproven = true;
                kind_ok = false;
                violations.push(format!("{label}到期日格式不合法：{}", e.expires_on));
            } else if e.expires_on.as_str() < as_of {
                unproven = true;
                kind_ok = false;
                violations.push(format!("{label}已过期：{}", e.expires_on));
            }
        }
        if kind == RightKind::Operation {
            operation_ok = kind_ok && (holders.len() == 1 || mine.iter().all(|e| e.co_holding));
        }
    }

    let verdict = if missing {
        RightsVerdict::Missing
    } else if unproven {
        RightsVerdict::Unproven
    } else {
        RightsVerdict::Trusted
    };
    RightsAudit {
        verdict,
        circulable: verdict == RightsVerdict::Trusted && operation_ok,
        violations,
        has_secondhand,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(kind: RightKind) -> RightEntry {
        RightEntry {
            kind,
            holder: "某公司".into(),
            scope: "全量".into(),
            evidence_ref: "CERT-001 杭州数据交易所".into(),
            evidence_level: EvidenceLevel::Certificate,
            expires_on: "2030-01-01".into(),
            co_holding: false,
        }
    }

    fn full() -> Vec<RightEntry> {
        vec![
            entry(RightKind::Holding),
            entry(RightKind::Use),
            entry(RightKind::Operation),
        ]
    }

    #[test]
    fn full_certificate_rights_are_trusted_and_circulable() {
        let a = audit_rights(&full(), "2026-12-29");
        assert_eq!(a.verdict, RightsVerdict::Trusted);
        assert!(a.circulable);
        assert!(a.violations.is_empty());
    }

    #[test]
    fn missing_operation_blocks_trusted_and_circulation() {
        let a = audit_rights(&full()[..2], "2026-12-29");
        assert_eq!(a.verdict, RightsVerdict::Missing);
        assert!(!a.circulable);
        assert!(a.violations.iter().any(|v| v.contains("经营权缺失")));
    }

    #[test]
    fn blank_field_is_missing() {
        let mut v = full();
        v[0].holder = "  ".into();
        let a = audit_rights(&v, "2026-12-29");
        assert_eq!(a.verdict, RightsVerdict::Missing);
    }

    #[test]
    fn self_declared_is_unproven() {
        let mut v = full();
        v[1].evidence_level = EvidenceLevel::SelfDeclared;
        let a = audit_rights(&v, "2026-12-29");
        assert_eq!(a.verdict, RightsVerdict::Unproven);
        assert!(!a.circulable);
    }

    #[test]
    fn secondhand_is_unproven_and_flagged() {
        let mut v = full();
        v[2].evidence_level = EvidenceLevel::Secondhand;
        let a = audit_rights(&v, "2026-12-29");
        assert_eq!(a.verdict, RightsVerdict::Unproven);
        assert!(a.has_secondhand);
        assert!(a.violations.iter().any(|x| x.contains("二手来源")));
    }

    #[test]
    fn expired_right_is_unproven() {
        let mut v = full();
        v[0].expires_on = "2020-01-01".into();
        let a = audit_rights(&v, "2026-12-29");
        assert_eq!(a.verdict, RightsVerdict::Unproven);
    }

    #[test]
    fn bad_date_is_named_not_silent() {
        let mut v = full();
        v[0].expires_on = "长期".into();
        let a = audit_rights(&v, "2026-12-29");
        assert_eq!(a.verdict, RightsVerdict::Unproven);
        assert!(a.violations.iter().any(|x| x.contains("格式不合法")));
    }

    #[test]
    fn conflicting_holders_unproven_unless_co_holding() {
        let mut v = full();
        let mut other = entry(RightKind::Holding);
        other.holder = "另一家".into();
        v.push(other);
        assert_eq!(
            audit_rights(&v, "2026-12-29").verdict,
            RightsVerdict::Unproven
        );
        for e in v.iter_mut().filter(|e| e.kind == RightKind::Holding) {
            e.co_holding = true;
        }
        assert_eq!(
            audit_rights(&v, "2026-12-29").verdict,
            RightsVerdict::Trusted
        );
    }
}
