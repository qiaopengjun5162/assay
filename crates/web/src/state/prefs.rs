//! 用户偏好：一份 schema，一处缺省，一处校验，一处清空。
//!
//! 偏好只有三件事会出错，所以三件事都收在一张表里（[`FIELDS`]）：**存了哪些字段**、
//! **没存过算什么**、**什么算合法**。分开放的时候，加一个字段忘了写缺省、或者校验
//! 函数只在一个读点里调，都不会报错——只会在某个浏览器上留下一条永远读不出来的键。
//!
//! 四条口径：
//!
//! - **键带版本段**（`v1.theme`，前缀 `assay.` 由 [`crate::platform::storage`] 拼）。
//!   值域或形状变了就抬 [`SCHEMA_VERSION`]：旧值留在存储里读不到，等于一次干净的
//!   迁移。没有版本段时，读到上一版的 `"dark"` 只能靠猜——猜错就是「读者选的暗色
//!   变成了别的档」。
//! - **读出来的值一律过 [`Field::accept`]**。认不得就当没写，回缺省，绝不 panic：
//!   存储是上一个版本的代码写的，也可能是人手在开发者工具里改的。
//! - **没存过 = 缺省，不把缺省值写进存储**。这样升级改缺省时，没有主动选过的人会
//!   跟着新缺省走，而不是被一个旧值钉死。
//! - **清空是一次可数的动作**（[`clear_all`]），并且连没有版本段的旧键一起清。
//!   清一半的偏好比不清更糟：读者会以为「恢复了默认」，实际上还留着一档暗色。
//!
//! 隐私说明（[`privacy_note`]）不写在注释里：它是给读者看的文案，出现在页脚，
//! 所以字段数是 [`FIELD_COUNT`] 数出来的，不是抄的。加了字段忘了改说明，
//! 会有一句数字对不上的话挂在每页底下。
//!
//! 落盘细节在 `platform::storage`，主题的 DOM 一侧在 `ui::theme`；本模块与
//! `ui::theme` 之间是模块级互相引用，但类型依赖只有 `prefs → theme::Mode` 一条。

use crate::platform::storage;
use crate::ui::theme::Mode;

/// 键里的版本段。改 schema 的形状（改值域 / 改含义）时加一版。
///
/// 抬版本是在「旧值读出来会把意思说错」时唯一安全的选择；单纯加一个字段不用抬，
/// 老键照旧有效，新字段没存过就是缺省。
pub const SCHEMA_VERSION: &str = "v1";

/// 主题的完整键（含版本段）。`ui::theme` 与 `index.html` 的首帧脚本都引它。
pub const THEME_KEY: &str = "v1.theme";

/// 行密度的完整键（含版本段）。落盘与读回都在本模块；界面由 `ui::density` 接。
pub const DENSITY_KEY: &str = "v1.density";

/// 行密度三档。顺序从紧到松，`standard` 是缺省：先给「不挤也不空」的那一档，
/// 需要极端的人自己去拨。
pub const DENSITIES: [&str; 3] = ["compact", "standard", "roomy"];

/// 密度缺省：标准。选它的理由是它不需要解释，另外两档都要。
pub const DENSITY_DEFAULT: &str = "standard";

/// 一个偏好字段。
pub struct Field {
    /// 裸名，版本段之外的部分；也是 schema 里认它的身份。
    pub name: &'static str,
    /// 缺省值。必须是 `accept` 认得到的规范写法，否则「回缺省」会回出一个坏值。
    pub default: &'static str,
    /// 隐私说明里怎么说这个字段。给读者看的，用日常说法，不写键名。
    pub label: &'static str,
    /// 认一个原始字符串：认下来给它**规范写法**（写回存储的就是这个），认不得给 `None`。
    /// 大小写敏感——写出去永远是规范写法，大写只可能来自人手改。
    pub accept: fn(&str) -> Option<&'static str>,
    /// 抬版本之前的键（不带版本段）。读的时候在版本键之后兜一次，清空时一起清：
    /// 过渡期内读者上一版存下的选择还认得，不用「升级等于全丢一次」。
    pub legacy: &'static [&'static str],
}

impl Field {
    /// 真正落盘的键：`<版本>.<裸名>`。前缀在 storage 里拼，这里只管版本段。
    pub fn key(&self) -> String {
        format!("{SCHEMA_VERSION}.{}", self.name)
    }

    /// 读一条：没有、存取不可用、值非法，都只有 `None`。绝不 panic。
    ///
    /// 版本键读不到（或读到坏值）才看旧键：反过来的话，旧键里一条过期值会永远
    /// 压住新键。
    pub fn read(&self) -> Option<&'static str> {
        self.read_one(&self.key())
            .or_else(|| self.legacy.iter().find_map(|legacy| self.read_one(legacy)))
    }

    /// 读某一个具体键并过校验。
    fn read_one(&self, key: &str) -> Option<&'static str> {
        parse(self, storage::get(key).as_deref())
    }

    /// 读出来一定合法：坏值回缺省。给不出 `Option` 的调用方用这一条，
    /// 「坏值怎么处理」就只在这里决定一次。
    pub fn coerce(&self) -> &'static str {
        self.read().unwrap_or(self.default)
    }

    /// 写一条规范值。给 `false` 表示这次没落盘（无痕窗口、配额满）。
    pub fn write(&self, canonical: &'static str) -> bool {
        storage::set(&self.key(), canonical)
    }
}

/// 纯函数：把原始字符串折成规范值，认不得给 `None`。
///
/// 与 [`Field::read`] 共用一份判定，区别只在于「没有值」是 `None` 还是缺省：
/// 「没存过」和「存了坏值」在页面上是同一帧，在读的路径上不是一回事。
pub fn parse(field: &Field, raw: Option<&str>) -> Option<&'static str> {
    raw.and_then(|v| (field.accept)(v))
}

/// 认主题：只认三档的规范写法，其余（空串、`DARK`、`1`、人手贴进来的整句）一律不认。
fn accept_theme(raw: &str) -> Option<&'static str> {
    Mode::from_key(raw).map(Mode::key)
}

/// 认密度：只认 [`DENSITIES`] 里的写法。
fn accept_density(raw: &str) -> Option<&'static str> {
    DENSITIES.into_iter().find(|d| *d == raw)
}

/// 主题字段。
pub const THEME_FIELD: Field = Field {
    name: "theme",
    default: "auto",
    label: "配色",
    accept: accept_theme,
    legacy: &["theme"],
};

/// 密度字段。
pub const DENSITY_FIELD: Field = Field {
    name: "density",
    default: DENSITY_DEFAULT,
    label: "行密度",
    accept: accept_density,
    legacy: &["density"],
};

/// **唯一**的 schema。加字段只在这里加一行：缺省、校验、隐私说明的措辞跟着走。
pub const FIELDS: [Field; 2] = [THEME_FIELD, DENSITY_FIELD];

/// 存了几个字段。隐私说明的数字取自它，不另写一个数。
pub const FIELD_COUNT: usize = FIELDS.len();

/// 当前主题偏好。没存过、存取不可用、值非法，一律回缺省（跟随系统）。
///
/// 缺省是 `Auto` 而不是 `Dark`：默认跟着读者的系统走，是「工具」与「网页」的分界；
/// 产品自己的深色仍然是那一档的落点（见 `ui::theme` 的文件头）。
pub fn theme() -> Mode {
    Mode::coerce(THEME_FIELD.coerce())
}

/// 存下主题偏好。给 `false` 表示这次没落盘，当次会话仍然生效——只是刷新后回到默认。
pub fn set_theme(mode: Mode) -> bool {
    THEME_FIELD.write(mode.key())
}

/// 当前行密度偏好（规范写法）。没选过给 [`DENSITY_DEFAULT`]。
pub fn density() -> &'static str {
    DENSITY_FIELD.coerce()
}

/// 存下行密度偏好。非规范写法当场折成缺省，调用方不必先校验。
pub fn set_density(value: &str) -> bool {
    DENSITY_FIELD.write((DENSITY_FIELD.accept)(value).unwrap_or(DENSITY_DEFAULT))
}

/// 清掉全部偏好，回到「一个都没选过」。连没有版本段的旧键一起清。
///
/// 返回「确实有东西被清掉」：清除按钮靠它决定要不要说「已清除」。键本来就不在
/// 不算失败，也不该让按钮沉默——读者点的是「恢复默认」，不是「删这两条键」。
pub fn clear_all() -> bool {
    let mut removed = false;
    for field in &FIELDS {
        removed |= storage::remove(&field.key());
        for legacy in field.legacy {
            removed |= storage::remove(legacy);
        }
    }
    removed
}

/// 页脚那句隐私说明：存在哪、存几个、字段叫什么。
///
/// 三样都写出来而不是一句「我们重视隐私」：读者能数的东西才叫说明。
/// 字段名取自 schema 的 `label`，加字段会自动出现在句子里。
pub fn privacy_note() -> String {
    let labels = FIELDS
        .iter()
        .map(|f| f.label)
        .collect::<Vec<_>>()
        .join("、");
    format!("偏好只存本机浏览器，共 {FIELD_COUNT} 个字段（{labels}），不上传。")
}

/// 只在测试里趟到的入口显式点名：改名字会在这里当场编译失败。
#[cfg(not(test))]
const _: () = {
    let _ = THEME_KEY;
    let _ = DENSITY_KEY;
    let _ = DENSITIES;
    let _ = Field::key;
    let _ = Field::read;
    let _ = Field::coerce;
    let _ = parse;
    let _ = set_density;
};

#[cfg(test)]
mod tests {
    use super::*;

    /// 坏值清单：每个都要回缺省，且不许 panic。
    ///
    /// 这份清单本身就是判据——上一版写下的值、人手改的（`DARK`）、空串与 `null`，
    /// 在真实浏览器里都会出现。
    const JUNK: [&str; 9] = [
        "",
        " ",
        "DARK",
        "Dark",
        "dark ",
        "1",
        "null",
        "undefined",
        "{}",
    ];

    /// 键必须带版本段：下一个版本改形状时，靠这一段把旧值隔开。
    ///
    /// 两个常量（`THEME_KEY` / `DENSITY_KEY`）在 schema 之外还被 `index.html` 的
    /// 首帧脚本引用，它们与 `Field::key()` 分叉时，页面会「存了但启动时不认」。
    #[test]
    fn keys_are_versioned_and_match_the_schema() {
        for (field, key) in [(&THEME_FIELD, THEME_KEY), (&DENSITY_FIELD, DENSITY_KEY)] {
            assert_eq!(field.key(), key, "schema 与常量分叉了：{}", field.name);
            assert!(
                key.starts_with(SCHEMA_VERSION) && key[SCHEMA_VERSION.len()..].starts_with('.'),
                "{key} 没有以版本段 {SCHEMA_VERSION}. 打头"
            );
        }
    }

    /// 没有两条字段共用一个键：共用时后写的那条永远读不到，而且不会报错。
    #[test]
    fn names_and_keys_are_unique() {
        for (i, a) in FIELDS.iter().enumerate() {
            for b in &FIELDS[i + 1..] {
                assert_ne!(a.name, b.name, "字段名重复了");
                assert_ne!(a.key(), b.key(), "键重复了");
                assert_ne!(a.label, b.label, "说明里的叫法重复了");
            }
        }
    }

    /// 缺省值必须是 `accept` 认得到的规范写法：认不得的缺省会让「回缺省」回出坏值。
    #[test]
    fn every_default_is_accepted_verbatim() {
        for field in &FIELDS {
            assert_eq!(
                (field.accept)(field.default),
                Some(field.default),
                "{} 的缺省 {} 自己都不认",
                field.name,
                field.default
            );
        }
    }

    /// 坏值回缺省、没有值也是缺省。
    #[test]
    fn junk_falls_back_to_the_default_without_panicking() {
        for field in &FIELDS {
            for raw in JUNK {
                assert_eq!(
                    parse(field, Some(raw)),
                    None,
                    "{} 认下了坏值 {raw:?}",
                    field.name
                );
                assert_eq!(
                    coerce_or(field, raw),
                    field.default,
                    "{} 对 {raw:?} 没有回缺省",
                    field.name
                );
            }
            assert_eq!(parse(field, None), None, "没有值不是「认下来了」");
            assert_eq!(coerce_or(field, field.default), field.default);
        }
    }

    /// 主题三档、密度三档都要能原样读回：只写不认的话，选过的档刷新就没了。
    #[test]
    fn every_valid_choice_survives_the_round_trip() {
        for mode in crate::ui::theme::MODES {
            assert_eq!(parse(&THEME_FIELD, Some(mode.key())), Some(mode.key()));
            assert_eq!(Mode::coerce(mode.key()), mode);
        }
        for d in DENSITIES {
            assert_eq!(parse(&DENSITY_FIELD, Some(d)), Some(d));
        }
    }

    /// 密度缺省是「标准」：另外两档都要解释，标准不用。缺省也必须在档位之内。
    #[test]
    fn density_defaults_to_standard() {
        assert_eq!(DENSITY_FIELD.default, "standard");
        assert_eq!(DENSITY_DEFAULT, DENSITY_FIELD.default);
        assert_eq!(DENSITY_FIELD.coerce(), "standard");
        assert!(DENSITIES.contains(&DENSITY_DEFAULT));
    }

    /// 主题缺省与 `Mode::coerce` 的空串分支必须同向：两处都写「默认」而其中一处
    /// 改成 `Dark` 时，空存储的行为会分叉。
    #[test]
    fn theme_default_matches_the_mode_fallback() {
        assert_eq!(THEME_FIELD.default, Mode::Auto.key());
        assert_eq!(Mode::coerce(""), theme());
        assert_eq!(theme(), Mode::Auto, "没有存储时默认必须是跟随系统");
    }

    /// native 上没有存储：读回缺省、写与清都安静地失败。
    #[test]
    fn falls_back_quietly_without_storage() {
        assert_eq!(theme(), Mode::Auto);
        assert_eq!(density(), DENSITY_DEFAULT);
        assert!(!set_theme(Mode::Dark));
        assert!(!set_density("compact"));
        assert!(!clear_all());
    }

    /// 清空要覆盖全部字段，也要覆盖旧键：只清一半等于留着一档暗色，
    /// 而读者已经被告知「恢复了默认」。
    ///
    /// 旧键按字段带，不另设一张全局清单：清单和 schema 分开时，加字段的人只会改
    /// schema，旧键那条就没人清。
    #[test]
    fn clear_all_covers_every_key_including_legacy_names() {
        let src = include_str!("prefs.rs");
        let code = src.split("#[cfg(test)]").next().unwrap_or_default();
        assert!(code.contains("for field in &FIELDS"), "清空没有遍历 schema");
        assert!(code.contains("for legacy in field.legacy"), "旧键没人清");
        for field in &FIELDS {
            assert!(
                field.legacy.contains(&field.name),
                "{} 抬版本前的旧键必须被清掉",
                field.name
            );
            for legacy in field.legacy {
                assert!(!legacy.contains('.'), "{legacy} 看着像新键，不该进旧键清单");
            }
        }
    }

    /// 隐私说明要能被数：字段数与句子里出现的字段名一致，且写明只在本机、不上传。
    #[test]
    fn privacy_note_is_countable_and_local_only() {
        let note = privacy_note();
        assert!(
            note.contains(&FIELD_COUNT.to_string()),
            "说明里没有字段数 {FIELD_COUNT}：{note}"
        );
        assert_eq!(FIELD_COUNT, FIELDS.len(), "字段数是抄的数，不是数出来的");
        for field in &FIELDS {
            assert!(note.contains(field.label), "说明里漏了 {}", field.label);
        }
        for needle in ["本机", "不上传"] {
            assert!(note.contains(needle), "说明里缺「{needle}」：{note}");
        }
        assert!(!note.contains("localStorage"), "读者不认识键名：{note}");
    }

    /// 偏好层不许自己摸浏览器存储：那样 storage 的降级就被绕过去了。
    ///
    /// 只看测试模块之前的代码：整份源码里这段断言的文案本身也写着这个词。
    #[test]
    fn prefs_go_through_the_storage_module() {
        let src = include_str!("prefs.rs");
        let code = src.split("#[cfg(test)]").next().unwrap_or_default();
        assert!(
            !code.contains("local_storage"),
            "prefs 里不该直接调 local_storage()，那会绕过 storage 的降级"
        );
        for needle in ["storage::get", "storage::set", "storage::remove"] {
            assert!(src.contains(needle), "缺调用 {needle}");
        }
    }

    /// 用户可见文案不许出现那四个词。
    #[test]
    fn note_avoids_the_banned_terms() {
        let note = privacy_note();
        for banned in ["榜单", "排名", "打分", "评分"] {
            assert!(!note.contains(banned), "说明里出现了「{banned}」：{note}");
        }
    }

    /// 把原始串按本模块的规矩折成值：认不得给缺省。测试专用，生产签名不必为测试放宽。
    fn coerce_or(field: &Field, raw: &str) -> &'static str {
        parse(field, Some(raw)).unwrap_or(field.default)
    }
}
