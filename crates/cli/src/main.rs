//! assay CLI：体检、聚合、解释、证据、证明、导出、本地服务。
//!
//! 所有子命令共享 `--out` 目录约定（默认 `out-full`），产物与旧版脚本一一对应。
//!
//! 本文件只做三件事：定义 clap 参数、构造数据源、把子命令交给 `commands`。
//! 门禁（`gates`）、终端渲染（`term`）、本地静态服务（`serve`）各自成模块——
//! 拆之前这里 1,298 行，一个文件里同时有 HTTP 服务器和表格对齐算法，
//! 改任何一处都要先滑过整屏无关代码。见 `docs/DECISIONS.md` D44。

mod commands;
mod gates;
mod serve;
mod term;

use assay_core::api::{CatalogSource, Client};
use assay_core::csv_source::{CsvMapping, CsvMode, CsvSource};
use assay_core::{
    fixture_source::FixtureSource, hzdata_source::HzdataSource, news_source::NewsSource,
};
use clap::{Args, Parser, Subcommand};
use std::path::Path;

/// 退出码语义表。`--help` 末尾原样打印，文档里说的是同一段。
///
/// 为什么要有这张表：0/1/2 的语义原先散在 drift 的 `Verdict`、六道门禁的返回值、
/// 以及各处的 IO 失败分支里。脚本化调用方看到 1 只能猜「是结论不通过，还是我参数
/// 写错了」——这两件事的处置完全相反：前者要去看数据，后者要去看命令行。
///
/// 三类分法：
/// - **0 通过**：门禁全绿、drift 判 Healthy、首跑落基线（首跑不报 Healthy，
///   因为「没比过」和「比过且正常」必须能区分）。
/// - **1 结论为不通过**：这是**正常产出**，不是程序出错——门禁红、漂移越界、
///   证据/报告/证明复核发现不一致，都属于这一类。
/// - **2 跑批不可信 / 读不出**：输入缺失、格式坏、drift 判 Suspect。
///   这一档**不给结论**，也**不写基线**——脏数据进对照系，之后所有漂移判断全废。
pub(crate) const EXIT_CODES_HELP: &str = "\
退出码：
  0  通过           门禁全绿 / drift 判 Healthy / 无基线首跑（只落基线，不判漂移）
  1  结论为不通过     门禁红 / drift 判 Drifted / verify-evidence·verify-reports·check-proofs
                    发现不一致 / Lean 内核拒绝。这是正常产出，不是程序出错。
  2  跑批不可信       输入文件缺失或格式坏 / drift 判 Suspect。这一档不给结论，
                    也不写基线——脏数据一进对照系，之后所有漂移判断全废。
";

#[derive(Parser, Debug)]
#[command(
    name = "assay",
    version,
    about = "给公共开放数据做体检，并让结论可被机器复核",
    after_help = EXIT_CODES_HELP
)]
pub(crate) struct Cli {
    /// 产物目录
    #[arg(long, global = true, default_value = "out-full")]
    out: String,

    /// 数据源：本地 JSON fixture 路径 / `news:`新闻源 / `hzdata:`赛事接口。
    /// 省略则用内置浙江平台客户端。前缀显式声明，不靠嗅探猜格式。
    #[arg(long, global = true)]
    source: Option<String>,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand, Debug)]
pub(crate) enum Command {
    /// 全量体检：目录 → 详情 → 样例，逐条落 items.jsonl
    Audit {
        #[arg(long, default_value_t = 8)]
        threads: usize,
        #[arg(long, default_value_t = 0)]
        limit: usize,
        /// 显式续跑：`done.txt` 里已有 N 条时从第 N 条接着跑。
        ///
        /// 不加就直接报错，不替人决定——静默续跑会让下游拿上一轮的 items
        /// 算出「新结论」（12-05 踩过：audited=0 却照样报 671 条定理）。
        #[arg(long)]
        resume: bool,
        /// 目录里 `updateTime` 覆盖率过低也照跑。
        ///
        /// 默认拒跑：在线平台降级会返回「条数都对、时间戳大面积空掉」的目录，本地文件源
        /// 则是条目本身没带时间字段——两种都让滞后指标算在被削薄的样本上（2026-12-08
        /// 那批 82% 没有时间戳）。来源本身就不带时间戳时才需要放行，加完记得在 PR 里
        /// 说清是哪一种。
        #[arg(long)]
        allow_thin_catalog: bool,
        #[command(flatten)]
        csv: CsvArgs,
    },
    /// 聚合测评结果，产出 summary.json / leaderboard.md
    Report,
    /// 解释层：模型写人话，数字必须过护栏
    Explain {
        #[arg(long, default_value_t = 100)]
        top: usize,
        #[arg(long, default_value_t = 4)]
        threads: usize,
        /// 只发一次请求自检端点 / 模型 / key / 代理，不跑批
        #[arg(long)]
        probe: bool,
        /// 选择模型提供商（anthropic / openai / deepseek / openrouter / ollama / custom）。
        ///
        /// 只填默认端点 + 协议；`ASSAY_LLM_*` 环境变量与 YAML 仍最高优先（可覆盖 base）。
        /// 不选则退回地址启发式，老配置不改坏。主管道（check/audit）不依赖 AI，
        /// 不跑本命令也能出报告、证据、证明与数据集目录。
        #[arg(long, value_name = "NAME")]
        provider: Option<String>,
    },
    /// 证据包：落盘接口原始响应并算 SHA-256
    Evidence {
        #[arg(long, default_value_t = 100)]
        top: usize,
        #[arg(long, default_value_t = 4)]
        threads: usize,
    },
    /// 生成 Lean 定理并跑内核校验
    Prove {
        #[arg(long, default_value_t = 100)]
        top: usize,
    },
    /// 导出静态站数据
    Export {
        #[arg(long, default_value_t = 500)]
        limit: usize,
        /// 输出文件（默认 web/data.json）
        #[arg(long, default_value = "web/data.json")]
        dest: String,
        /// 同时产出 index.json + shards/（全量，不受 --limit 影响）
        ///
        /// 单文件 data.json 是全量加载的，一周涨约 723KB。分层后列表只读索引，
        /// 详情按分片懒加载。两个产物并存，前端可分步迁移。
        #[arg(long)]
        split: bool,
        /// 分片数量（配合 --split）
        #[arg(long, default_value_t = 24)]
        shards: usize,
        /// 快照日期（YYYY-MM-DD）。默认从 `<out>/run.json` 推，没有就从证据时间推
        #[arg(long)]
        snapshot_date: Option<String>,
        /// 跑批历史日志。只读，嵌进 data.json 的 history。
        ///
        /// 默认是 `<out>/history/summary.json`（跟着产物目录走，不是跟着当前目录）。
        /// 原来默认 `history/summary.json` 是 CWD 相对的：从仓库根导出别家批次时，
        /// 它安静地把浙江那一轮巡检嵌进那批的 data.json，页面上就会出现
        /// 「本周已记下第一条：滞后 > 90 天 13,665 个」压在 2,781 条数据上方。
        #[arg(long)]
        history: Option<String>,
        /// **其它源**的跑批历史日志，一源一份，可重复给。
        ///
        /// 嵌进 `data.json` 的 `histories`，供多源对比页并排。本批自己的源仍走
        /// `--history`（同一批数字不存两处）；与本批同源、或读不到源名的日志会被跳过
        /// 并提示，不猜。
        #[arg(long)]
        other_history: Vec<String>,
        /// 确权卡与合规自查表（`provenance.json`），默认 `<out>/provenance.json`。
        ///
        /// 读到了就嵌进 `data.json` 的 `provenance`，前端在检查项页底部原样印出来。
        /// 文件不在写 `null`——`check` 没跑到那一步是正常顺序，不该让导出失败。
        #[arg(long)]
        provenance: Option<String>,
    },
    /// 批量生成单数据集报告（前 N 名，Markdown，写进站点目录）
    Reports {
        #[arg(long, default_value_t = 100)]
        top: usize,
        /// 输出目录（默认 web/reports）；export 从这里判断哪些条有报告
        #[arg(long, default_value = "web/reports")]
        dest: String,
        /// 证据根目录：必须与入库 web/evidence 同一批，否则报告里的哈希全部对不上
        #[arg(long)]
        evidence_dir: Option<String>,
        /// 不把 AI 解读写进报告：报告只放可核对的事实，解读留在网页
        #[arg(long)]
        no_explain: bool,
    },
    /// 单数据集报告：渲染成 Markdown（可直接贴进评审流程）
    ReportOne {
        /// 数据集 ID
        id: String,
        /// 输出文件；省略则打印到标准输出
        #[arg(long)]
        to: Option<String>,
        /// 证据根目录，同上
        #[arg(long)]
        evidence_dir: Option<String>,
    },

    /// 独立字段基准：拿外部目录 CSV 的字段清单当「声明」，与证据里的样例表头对照。
    /// 旁路增强——不改判定内核、不碰冻结产物；CSV 查不到的条目明确标 notFound，不猜。
    FieldBaseline {
        /// 字段基准 CSV（sourceCode + 字段1..字段N）
        #[arg(long)]
        csv: String,
        /// 产物目录（含 items.jsonl 与 evidence/<id>/preview.json）
        #[arg(long)]
        out: String,
        /// 输出 JSON 路径；省略则打到 stdout
        #[arg(long)]
        output: Option<String>,
    },

    /// 证明门禁：拒绝 sorry/admit/native_decide，只接受内核 PASS 且公理足迹干净
    ///
    /// 公理足迹只许 `propext` / `Classical.choice` / `Quot.sound`：退出码 0 只说明
    /// 内核认了，不说明信任基没被扩张（`native_decide` 与自定义 `axiom` 都拿得到 0）。
    ///
    /// 传单个 `.lean` 就查那一份；传产物目录（或 `proofs/` 目录）就按
    /// `proofs/index.json` 逐片校验并汇总，缺一片、多一片都算失败。
    CheckProofs {
        #[arg(required = true)]
        files: Vec<String>,
    },

    /// 证据复核：逐份重算 SHA-256，和索引里的值比对
    VerifyEvidence {
        /// 索引文件：data.json（datasets[].evidence）或 evidence.json（items[]）
        index: String,
        /// 证据根目录
        evidence_dir: String,
        /// 机器可读输出：一个 JSON 文档（汇总 + 逐条结果）；退出码与文本模式一致
        #[arg(long)]
        json: bool,
    },
    /// 报告复核：报告里印的 SHA-256 必须等于证据文件重算的结果
    ///
    /// 报告和证据必须来自同一次抓取。用错 `--out` 补报告，会生成一批哈希指向
    /// 别处的报告——每份都看着完整，读者逐份核对却全部失败。
    VerifyReports {
        /// 索引文件：data.json（按 datasets[].evidence 判断哪些该有报告）
        index: String,
        /// 报告目录（`<safe_id>.md`）
        reports_dir: String,
        /// 证据根目录
        evidence_dir: String,
        /// 只输出一个 JSON 文档（便于喂给 CI）；退出码与文本模式一致
        #[arg(long)]
        json: bool,
    },
    /// 生成产物清单：把站点目录里的产物列成一份可按哈希判定的快照
    ///
    /// 清单本身不参与自己。产物没变时重跑输出逐字节相同，所以它可以直接提交，
    /// diff 里只出现真正变过的条目。
    BundleManifest {
        /// 产物根目录
        #[arg(long, default_value = "web")]
        root: String,
        /// 清单输出路径；省略则写 `<root>/manifest.json`
        ///
        /// 刻意不叫 `--out`：上层 `Cli` 已有一个全局 `--out`（产物目录，
        /// 默认 `out-full`），clap 按参数 id 合并，同名会让这里的字段被全局
        /// 默认值覆盖——写清单时才发现路径变成 `out-full`（一个目录）。
        #[arg(long = "dest")]
        dest: Option<String>,
    },
    /// 产物清单校验：缺失 / 孤儿 / 被改，双向都查
    ///
    /// 与 `verify-evidence` 的区别：那个查「索引里写的哈希对不对」，只覆盖
    /// 「引用 → 文件」一个方向；这里查「目录里的文件集合 == 清单」，多出来的
    /// 孤儿文件也会被点名。
    VerifyBundle {
        /// 产物根目录
        #[arg(long, default_value = "web")]
        root: String,
    },
    /// 产物自检：拿到一批产物先看「缺什么、能不能复核」
    ///
    /// 只读，不改任何文件。缺必需件退出码 1；只有「提醒」（缺快照、证明来自实时抓取等）
    /// 时退出码 0——提醒是结论会变弱，不是产物坏了。
    Doctor,
    /// 导出当前判定政策（阈值 / 权重 / 规则表）为 `policy.json`
    ///
    /// 产物是 `checks.rs` 的派生物，不是第二份真相；随批次一起发布，
    /// 让「这批按什么标准判的」成为逐字的一行而不是一句版本号。
    PolicyDump {
        /// 写出路径；省略则打到 stdout
        #[arg(long)]
        out: Option<String>,
        /// 从已有 policy 文件重签（手改数值后用），路径给这里就不再取当前值
        #[arg(long)]
        from: Option<String>,
    },
    /// 按候选政策对一批 `data.json` 重放，打印命中翻面
    ///
    /// 只重算命中集合，不重新挑选、不重生成报告与证明。退 0：有翻面；
    /// 退 3：政策与登记表对不上（缺规则 / 格式不认识）。
    PolicyReplay {
        /// 要重放的一批数据
        #[arg(long, default_value = "web/data.json")]
        data: String,
        /// 候选政策文件
        #[arg(long)]
        policy: String,
        /// 每条规则最多留几条样例
        #[arg(long, default_value_t = 3)]
        sample: usize,
        /// 机器可读输出
        #[arg(long)]
        json: bool,
    },
    /// 篡改演示：把一条定理的计数 +1，确认内核会拒绝
    Tamper {
        /// 证明文件（默认读 --out 下的 TopProofs.lean）
        #[arg(long)]
        file: Option<String>,
    },
    /// 周度漂移对比：两次 summary.json 比指标，用退出码表达结论
    ///
    /// 退出码：0 正常 / 1 漂移（该开 PR）/ 2 跑批不可信（别更新基线）
    Drift {
        /// 基线文件（对照系）
        #[arg(long, default_value = "baseline/summary.json")]
        baseline: String,
        /// 本次的 summary.json；省略则用 --out 下的
        #[arg(long)]
        current: Option<String>,
        /// 判定为漂移时，把本轮指标写成新基线（随 PR 合并才生效）
        #[arg(long)]
        write_baseline: Option<String>,
        /// 同时写出 Markdown 报告（PR 正文用）
        #[arg(long)]
        md_out: Option<String>,
        /// 采集日期（YYYY-MM-DD），默认取当天
        #[arg(long)]
        captured_at: Option<String>,
        /// 采集时的提交号，写进基线供追溯
        #[arg(long)]
        commit: Option<String>,
        /// 比例类指标阈值（pp）
        #[arg(long)]
        ratio_pp: Option<f64>,
        /// 中位滞后天数阈值（天）
        #[arg(long)]
        lag_days: Option<i64>,
        /// 空值率中位数阈值（0~1）
        #[arg(long)]
        empty_rate: Option<f64>,
    },
    /// 生成 shell 补全脚本（bash / zsh / fish），输出到标准输出
    ///
    /// 补全项由本命令自身的定义生成，不是另抄的一份子命令表——新增子命令时
    /// 补全自动跟上；抄一份的话，缺的那一项没有任何人会察觉。
    Completions {
        /// bash / zsh / fish
        #[arg(long, default_value = "bash")]
        shell: String,
    },
    /// 两份产物逐字段对照：哪些 ID 只在一边、哪条记录的哪个字段变了、一致率多少
    ///
    /// 只说「变没变」，不说「谁对」——一致率 100% 不等于数据正确。
    /// 退出码：0 逐字段一致 / 1 有差异 / 2 比不了（缺 items.jsonl、空产物、ID 重复）。
    Diff {
        /// 第一份产物目录（含 items.jsonl）
        a: String,
        /// 第二份产物目录
        b: String,
    },
    /// 打审计包：把一次体检的产物压成可交付的单文件
    ///
    /// 包内自带 VERIFY.md 与标准 shasum 清单，解压后一条系统命令验完全部文件，
    /// 不需要安装本工具。
    Pack {
        /// 输出文件；省略则 dist/assay-audit-<captured-at>.tar.gz
        #[arg(long)]
        dest: Option<String>,
        /// 体检基准日 YYYY-MM-DD（写进包内目录名与清单）。
        ///
        /// 省略则取 `<out>/run.json` 的 `capturedAt`——**产物自己记着它是哪天抓的**。
        /// 让人手抄日期，抄错一次包内目录名就和内容对不上（12-05 实际踩到：
        /// run.json 写 12-05、包名写 12-04）。
        #[arg(long)]
        captured_at: Option<String>,
        /// 产出这批数据的 commit，写进清单供追溯
        #[arg(long)]
        commit: Option<String>,
        /// 用 GPG 对这个包做 detached 签名（值是密钥 ID / 邮箱）。
        ///
        /// 签名对象是打好的整包，产物是同目录的 `<包文件名>.asc`。
        /// **省略就不签名**——包内会明写「未签发」：哈希只能证明「没被改」，
        /// 证明不了「谁给的」，不写清楚，读的人会把两者当成一件事。
        #[arg(long)]
        sign: Option<String>,
    },
    /// 跑批历史：把这一轮的指标追加进日志，攒成曲线
    ///
    /// 同一天重跑会**替换**当天那一条，不会在图上画两个点。
    /// 日期默认取 `<--current>` 旁边的 `run.json`（跑批开跑时间），
    /// 补跑旧快照时用 `--date` 指定，别用「今天」——图的横轴会全错。
    History {
        /// 这一轮的 summary.json；省略则用 --out 下的
        #[arg(long)]
        current: Option<String>,
        /// 历史日志（不存在就新建）
        #[arg(long, default_value = "history/summary.json")]
        log: String,
        /// 采集日期 YYYY-MM-DD；省略则从 run.json 推
        #[arg(long)]
        date: Option<String>,
    },
    /// 生成第三方复算最小包：原始字节 + 清单 + 复算说明，不含二进制
    ///
    /// 对方只要系统自带的 `shasum`：先验包内每个字节，再用同一条命令复算合成封条。
    /// 装不了 Rust、也不想读我们的代码，也能把结论自己算一遍。
    Kit {
        /// 输出目录；省略则 dist/assay-kit-<captured-at>
        #[arg(long)]
        dest: Option<String>,
        /// 只挑这些 id（可重复）。省略则取证据索引里的全部条目
        #[arg(long = "id")]
        ids: Vec<String>,
        /// 从文件读 id（一行一个），与 --id 合并
        #[arg(long)]
        id_file: Option<String>,
        /// 产出这批数据的 commit，写进清单供追溯
        #[arg(long)]
        commit: Option<String>,
    },
    /// 本地静态服务（替代 python -m http.server）
    Serve {
        #[arg(long, default_value = "web")]
        dir: String,
        #[arg(long, default_value_t = 8080)]
        port: u16,
    },
    /// 列出全部检查项（人话 + 维度 + 阈值 + 权重），可附命中数
    ///
    /// 「你们凭什么说它有问题？」——答案就是这张表。不带 --items 只打定义；
    /// 带上跑批产物会多一列命中数，让「门槛多少、命中了多少」一起对得上。
    Checks {
        /// items.jsonl；省略则用 <--out>/items.jsonl（不存在则只打定义）
        #[arg(long)]
        items: Option<String>,
        /// 目录快照（逾期判定要用更新时间）；省略则用 <--out>/catalog_snapshot.json
        #[arg(long)]
        catalog: Option<String>,
        /// 只输出 JSON（便于喂给别的工具）
        #[arg(long)]
        json: bool,
        /// 预置规则集：default / hard-facts / completeness。默认 default（与线上默认同源）。
        /// 只选检查项子集，不改阈值、不开放自定义表达式（见 docs/RULESET_PRESETS_PROPOSAL.md）。
        #[arg(long, default_value = "default")]
        ruleset: String,
    },
    /// 确权预检卡与合规自查表：写 <--out>/provenance.json
    ///
    /// 与 `check` 里那一步同一份实现。`check` 会重抓数据，只想给已有的批补这张卡时用它：
    /// 事实取自 <--out>/items.jsonl，判不了的项留白。导出读到它就嵌进 `data.json`。
    Provenance {
        /// items.jsonl；省略则用 <--out>/items.jsonl
        #[arg(long)]
        items: Option<String>,
    },
    /// AI 解读评测台：拿已有解读文本，用生产的同一把尺子重判
    ///
    /// 不调模型、不触网、不读 key。默认读 <--out>/explanations.json，
    /// 从 items + catalog 重建事实字典，逐条判空/截断/数字越界/引用超量。
    /// 只输出分析，不设 CI 硬门禁（见 docs/AI_EVAL_PROPOSAL.md）。
    Eval {
        /// explanations.json；省略则用 <--out>/explanations.json
        #[arg(long)]
        file: Option<String>,
        /// items.jsonl；省略则用 <--out>/items.jsonl
        #[arg(long)]
        items: Option<String>,
        /// 目录快照（滞后天数要用）；省略则用 <--out>/catalog_snapshot.json
        #[arg(long)]
        catalog: Option<String>,
        /// 只输出 JSON（供脚本消费）
        #[arg(long)]
        json: bool,
    },
    /// 尺子：一条命令拿任意数据源跑完体检→聚合→检查项→封存→复核
    ///
    /// `--source` 指向本地 fixture（真实数据集或 AI mock 均可），省略则用内置浙江客户端。
    /// 全程只用 core 的既有判定，不另写一套；产物写 <--out>，不碰 web/ 冻结快照。
    Check {
        /// 预置规则集：default / hard-facts / completeness
        #[arg(long, default_value = "default")]
        ruleset: String,
        /// 只体检前 N 条详情（0 = 全量）。赛事接口 23,897 条全量拉详情不现实，
        /// 现场用 --limit 抽样；目录快照仍全量落盘。
        #[arg(long, default_value_t = 0)]
        limit: usize,
        /// 整条输出为一个 JSON 文档：每阶段一条事件，失败挂在对应阶段的 errors 上
        ///
        /// 不是「检查项那一坨是 JSON」——那样 stdout 是中文散文夹一段数组，
        /// 编排方得先剥人话再解析。加了它 stdout 只有这个文档，进度行按静默处理。
        #[arg(long)]
        json: bool,
        /// 跳过证据封存与复核（只想快速看结论时）
        #[arg(long)]
        no_evidence: bool,
        /// 开启准入模式（应用层判断，非尺子结论）。默认关闭。
        #[arg(long)]
        admission: bool,
        /// 准入阈值：id=N[,id=N...]，如 all-empty-column=1。不给则用演示阈值。
        /// 必须与 --admission 同用。
        #[arg(long)]
        thresholds: Option<String>,
        /// 外部字段清单 CSV（赛事目录导出，含 `sourceCode,字段1..字段N`）。
        ///
        /// 只对 `--source hzdata:` 生效：赛事详情接口没有 `columnList`，
        /// 不挂这份基准时「声明」取自样例表头，schema 三条规则恒为 0 命中。
        /// 挂上之后，声明来自外部目录、实际来自样例，对照才成立。
        #[arg(long)]
        field_baseline: Option<String>,
        /// 只体检这些 sourceCode（输入路径 C：按 ID 单取），可重复。
        ///
        /// 仍会先拉全量目录再过滤——目录快照是「距上次更新多少天」的唯一来源，
        /// 单取也不能缺。ID 不在目录里直接报错，不产出空结果。
        #[arg(long = "id", value_name = "sourceCode")]
        ids: Vec<String>,
        /// 从文件读 sourceCode（每行一个，空行与 `#` 开头的整行注释忽略），可与 `--id` 叠加。
        ///
        /// 为什么要有它：上百个 ID 走 `--id` 会先撞命令行长度上限
        /// （macOS 约 256 KB / Linux 约 2 MB），而溢出的报错是
        /// `Argument list too long`，和「ID 写错」完全不像——人会去查 ID，
        /// 其实只是参数太长。文件里读就没有这个上限。
        #[arg(long = "id-file", value_name = "PATH")]
        id_file: Option<String>,
        /// 封存后接着跑 Lean 证明（默认不跑：不是每台机器都有 Lean）。
        ///
        /// 加了它，同一个输出目录可以直接 `pack` 成审计包——`pack` 要求 proofs.json。
        #[arg(long)]
        prove: bool,
        /// 显式续跑（同 `audit --resume`）：默认拒绝在已有结果的目录上重跑。
        #[arg(long)]
        resume: bool,
        #[command(flatten)]
        csv: CsvArgs,
    },
}

/// `--csv` 一族参数，`audit` / `check` 共用（`#[command(flatten)]`）。
///
/// 为什么单拎一个 `--csv` 而不是只走 `--source csv:`：业务用户手上只有一份表格，
/// 让他记 `csv:` 前缀与列名映射的语法是多余的门槛。`--csv your.csv` 是
/// `--source csv:your.csv` 的简写，两者互斥；列映射（`--csv-*`）仅 catalog 生效。
#[derive(Args, Debug)]
pub(crate) struct CsvArgs {
    /// 用自己的 CSV 跑同一套体检（整份 = 一个数据集，除非 --csv-mode catalog）。
    #[arg(long, value_name = "PATH")]
    csv: Option<String>,
    /// CSV 语义：table（默认，整份一个数据集）/ catalog（每行一个数据集）。
    #[arg(long, default_value = "table")]
    csv_mode: String,
    /// catalog 模式：数据集标识列名。
    #[arg(long)]
    csv_id: Option<String>,
    /// catalog 模式：名称列名。
    #[arg(long)]
    csv_name: Option<String>,
    /// catalog 模式：部门列名。
    #[arg(long)]
    csv_dept: Option<String>,
    /// catalog 模式：最后更新时间列名（喂超期 / 停更检查）。
    #[arg(long)]
    csv_time: Option<String>,
    /// catalog 模式：更新周期列名（喂停更检查）。
    #[arg(long)]
    csv_cycle: Option<String>,
    /// 说明列名（两种模式都可指认 `description_len` 取哪一列）。
    #[arg(long)]
    csv_desc: Option<String>,
}

/// 解析 `--csv*` 后交给 `make_source_with_baseline` 的结构化选项。
#[derive(Debug, Clone)]
pub(crate) struct CsvOptions {
    pub(crate) mode: CsvMode,
    pub(crate) mapping: CsvMapping,
}

impl Default for CsvOptions {
    fn default() -> Self {
        Self {
            mode: CsvMode::Table,
            mapping: CsvMapping::default(),
        }
    }
}

/// 错误 → 退出码。**不再是「一律 1」**。
///
/// 码 1 是「结论为不通过」，意思是「我们看过这批数据，判它不合格」。
/// 输入跑空了、文件里混着坏行、快照版本认不得——这些是**没有结论**，
/// 拿 1 报出去，等于用错的方式说一件对的事：自动化会把它记成一次「判红」，
/// 而实际上我们连看都没看成。这一档按帮助里写的「2 跑批不可信」走。
fn exit_code_for(e: &assay_core::Error) -> i32 {
    match e {
        assay_core::Error::Unusable(_) => 2,
        _ => 1,
    }
}

fn main() {
    let cli = Cli::parse();
    if let Err(e) = run(cli) {
        eprintln!("错误: {e}");
        std::process::exit(exit_code_for(&e));
    }
}

/// 按 --source 构造数据源：给了路径走离线 fixture，否则用内置浙江客户端。
///
/// 内核（audit/evidence/prove）只认 `&dyn CatalogSource`，所以这里是我们唯一
/// 需要知道「有哪几种数据源」的地方——换平台时只动这一处。
pub(crate) fn make_source(source: Option<&str>) -> assay_core::Result<Box<dyn CatalogSource>> {
    make_source_with_baseline(source, None, CsvOptions::default())
}

/// 把 `--csv*` 翻成「最终 source 规格 + 结构化选项」。
///
/// `--csv path` 与 `--source` 互斥（前者是 `--source csv:path` 的简写）；列映射
/// / 模式只在 `--csv` 在场时有意义，单独给 `--csv-mode` / `--csv-*` 而无 `--csv`
/// 直接报错——不默默忽略，否则用户会以为参数生效了。
pub(crate) fn resolve_csv(
    source: Option<String>,
    csv: CsvArgs,
) -> assay_core::Result<(Option<String>, CsvOptions)> {
    let CsvArgs {
        csv: csv_path,
        csv_mode,
        csv_id,
        csv_name,
        csv_dept,
        csv_time,
        csv_cycle,
        csv_desc,
    } = csv;
    let mapping = CsvMapping {
        id: csv_id,
        name: csv_name,
        dept: csv_dept,
        time: csv_time,
        cycle: csv_cycle,
        desc: csv_desc,
    };
    let wants_csv = csv_path.is_some();
    if !wants_csv {
        let stray = csv_mode != "table"
            || mapping.id.is_some()
            || mapping.name.is_some()
            || mapping.dept.is_some()
            || mapping.time.is_some()
            || mapping.cycle.is_some()
            || mapping.desc.is_some();
        if stray {
            return Err(assay_core::Error::Other(
                "--csv-mode / --csv-* 需与 --csv 同用（它们是 --csv 的修饰）".into(),
            ));
        }
        return Ok((source, CsvOptions::default()));
    }
    if source.is_some() {
        return Err(assay_core::Error::Other(
            "--csv 与 --source 二选一：--csv 已是 --source csv:<path> 的简写".into(),
        ));
    }
    let mode = CsvMode::parse(&csv_mode).ok_or_else(|| {
        assay_core::Error::Other(format!(
            "未知 --csv-mode '{csv_mode}'，可选：table / catalog"
        ))
    })?;
    Ok((
        Some(format!("csv:{}", csv_path.unwrap())),
        CsvOptions { mode, mapping },
    ))
}

/// 同 `make_source`，额外可选挂一份**外部字段清单**（CSV）。
///
/// 只对 `hzdata:` 生效：赛事详情接口没有 `columnList`，不挂基准时 schema 三条规则
/// 恒为 0 命中（声明和实际同源），挂了才有真正的「声明 vs 实际」。
/// 其他源忽略该参数——它们的声明本来就来自平台自己的字段定义。
pub(crate) fn make_source_with_baseline(
    source: Option<&str>,
    field_baseline: Option<&str>,
    csv: CsvOptions,
) -> assay_core::Result<Box<dyn CatalogSource>> {
    match source {
        // `news:` 前缀读上游原样导出的条目数组（qunmind 的 PublicNewsItem 形状：
        // snake_case、无 id、Option 字段），id 由 assay 派生，上游不用改结构。
        // 用显式前缀而不是自动嗅探：裸数组与 fixture 对象形状不同，显式声明
        // 能给出更准确的报错，也不会改变现有 fixture 的行为。
        Some(s) => match s.strip_prefix("news:") {
            Some(path) => Ok(Box::new(NewsSource::open(Path::new(path))?)),
            None => match s.strip_prefix("hzdata:") {
                // `hzdata:` 后的串忽略（可写备注），走赛事受限数据接口适配器。
                // 与 `news:` 一样显式前缀，不和本地文件路径混淆。
                Some(_) => {
                    let src = HzdataSource::new();
                    match field_baseline {
                        Some(csv) => Ok(Box::new(
                            src.with_declared(assay_core::field_baseline::load(csv)?),
                        )),
                        None => Ok(Box::new(src)),
                    }
                }
                None => match s.strip_prefix("csv:") {
                    // `csv:` 前缀走本地 CSV 适配器（业务侧直连）：模式与列映射
                    // 由 `CsvOptions` 带入（`--csv` 简写会填好），裸 `--source csv:`
                    // 则退回默认 table 模式、无映射。
                    Some(path) => Ok(Box::new(CsvSource::open(
                        Path::new(path),
                        csv.mode,
                        None,
                        csv.mapping,
                    )?)),
                    None => Ok(Box::new(FixtureSource::open(Path::new(s))?)),
                },
            },
        },
        None => Ok(Box::new(Client::new())),
    }
}

/// 子命令分派。`run` 的实体在 `commands`，这里只保留入口与错误兜底。
fn run(cli: Cli) -> assay_core::Result<()> {
    commands::run(cli)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 补全与 `--help` 必须同源：补全里缺一个子命令，用户就永远敲不到它，
    /// 而这件事没有任何地方会报错。所以逐个对账，不只抽查一两个。
    #[test]
    fn completions_cover_every_subcommand_that_help_lists() {
        use clap::CommandFactory;
        let mut cmd = Cli::command();
        let mut out: Vec<u8> = Vec::new();
        clap_complete::generate(clap_complete::Shell::Bash, &mut cmd, "assay", &mut out);
        let script = String::from_utf8(out).expect("补全脚本要是 UTF-8");
        let names: Vec<String> = Cli::command()
            .get_subcommands()
            .map(|c| c.get_name().to_string())
            .collect();
        assert!(names.len() > 10, "子命令数看起来不对：{}", names.len());
        for n in names {
            assert!(
                script.contains(&n),
                "补全里没有子命令「{n}」——补全与 --help 已经不同源了"
            );
        }
    }

    #[test]
    fn completions_defaults_to_bash_and_parses() {
        let cli = Cli::try_parse_from(["assay", "completions"]).expect("completions 应能解析");
        match cli.command {
            Command::Completions { shell } => assert_eq!(shell, "bash"),
            _ => panic!("解析成了别的子命令"),
        }
    }

    fn temp_fixture(tag: &str, body: &str) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!(
            "assay-cli-source-{tag}-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::write(&p, body).unwrap();
        p
    }

    /// `check` 是「尺子」对外的单一入口：一条命令串起体检→聚合→检查项→封存→复核。
    /// 这条测试锁住它能被解析、且默认选项与显式选项都成立——漏接子命令的话
    /// 现场 demo 会直接失败，core 单测全绿也发现不了。
    #[test]
    fn check_subcommand_parses_with_defaults_and_flags() {
        let base = vec!["assay", "check"];
        let cli = Cli::try_parse_from(base.clone()).expect("check 应能解析");
        match cli.command {
            Command::Check {
                ruleset,
                limit,
                json,
                no_evidence,
                admission,
                thresholds,
                field_baseline,
                ids,
                id_file,
                prove,
                resume,
                csv,
            } => {
                assert!(id_file.is_none(), "默认不读 ID 文件");
                assert_eq!(ruleset, "default");
                assert!(!resume, "默认不在已有目录上续跑");
                assert_eq!(limit, 0, "默认全量");
                assert!(!json && !no_evidence, "默认都关闭");
                assert!(!admission && thresholds.is_none(), "准入默认关闭");
                assert!(field_baseline.is_none(), "默认不挂外部字段基准");
                assert!(ids.is_empty(), "默认不限定 sourceCode");
                assert!(!prove, "默认不跑 Lean");
                assert!(csv.csv.is_none() && csv.csv_mode == "table", "默认不走 CSV");
            }
            _ => panic!("解析成了别的子命令"),
        }
        let cli = Cli::try_parse_from([
            "assay",
            "check",
            "--ruleset",
            "hard-facts",
            "--limit",
            "30",
            "--json",
            "--no-evidence",
            "--admission",
            "--thresholds",
            "all-empty-column=1",
        ])
        .expect("带 flag 的 check 应能解析");
        match cli.command {
            Command::Check {
                ruleset,
                limit,
                json,
                no_evidence,
                admission,
                thresholds,
                field_baseline,
                ids,
                id_file,
                prove,
                resume,
                csv,
            } => {
                assert!(id_file.is_none(), "不传就不读文件");
                assert_eq!(ruleset, "hard-facts");
                assert!(!resume, "默认不续跑");
                assert_eq!(limit, 30, "赛事抽样 limit 应解析");
                assert!(json && no_evidence);
                assert!(admission);
                assert_eq!(thresholds.as_deref(), Some("all-empty-column=1"));
                assert_eq!(field_baseline, None, "不传基准时不挂基准");
                assert!(ids.is_empty());
                assert!(!prove, "证明要显式加 --prove，默认不跑");
                assert!(csv.csv.is_none(), "这一例没传 --csv");
            }
            _ => panic!("解析成了别的子命令"),
        }

        // 输入路径 C：按 ID 单取（可重复），解析成 ids 列表。
        let cli = Cli::try_parse_from([
            "assay",
            "check",
            "--source",
            "hzdata:",
            "--id",
            "S330000TAB0220210528000532",
            "--id",
            "S330000TAB0220210528000533",
        ])
        .expect("--id 应能解析");
        match cli.command {
            Command::Check { ids, .. } => assert_eq!(ids.len(), 2, "可重复传多个 sourceCode"),
            _ => panic!("解析成了别的子命令"),
        }
    }

    /// `--csv` 简写必须展开成 `csv:` source 规格 + 结构化选项；与 `--source` 互斥，
    /// 列映射/模式单独出现而无 `--csv` 直接报错（不默默忽略）。
    #[test]
    fn resolve_csv_expands_shorthand_and_enforces_exclusivity() {
        // 1) --csv + catalog 模式 + 列映射 → csv:<path> 与结构化选项。
        let cli = Cli::try_parse_from([
            "assay",
            "check",
            "--csv",
            "/tmp/x.csv",
            "--csv-mode",
            "catalog",
            "--csv-id",
            "code",
            "--csv-time",
            "updated",
        ])
        .expect("--csv 应能解析");
        let csv = match cli.command {
            Command::Check { csv, .. } => csv,
            _ => panic!("解析成了别的子命令"),
        };
        let (source, opts) = resolve_csv(None, csv).unwrap();
        assert_eq!(source.as_deref(), Some("csv:/tmp/x.csv"));
        assert_eq!(opts.mode, CsvMode::Catalog);
        assert_eq!(opts.mapping.id.as_deref(), Some("code"));
        assert_eq!(opts.mapping.time.as_deref(), Some("updated"));

        // 2) --csv 与 --source 同时给 → 报错，二选一。
        let cli = Cli::try_parse_from(["assay", "check", "--csv", "/tmp/x.csv"]).unwrap();
        let csv = match cli.command {
            Command::Check { csv, .. } => csv,
            _ => unreachable!(),
        };
        let err = resolve_csv(Some("fixtures/a.json".into()), csv)
            .unwrap_err()
            .to_string();
        assert!(err.contains("二选一"), "报错要说清互斥: {err}");

        // 3) 只给 --csv-mode 不给 --csv → 报错（修饰不能孤立）。
        let cli = Cli::try_parse_from(["assay", "check", "--csv-mode", "catalog"]).unwrap();
        let csv = match cli.command {
            Command::Check { csv, .. } => csv,
            _ => unreachable!(),
        };
        let err = resolve_csv(None, csv).unwrap_err().to_string();
        assert!(err.contains("--csv 同用"), "孤立修饰要报错: {err}");

        // 4) 未知 --csv-mode → 报错列出可选。
        let cli = Cli::try_parse_from([
            "assay",
            "check",
            "--csv",
            "/tmp/x.csv",
            "--csv-mode",
            "json",
        ])
        .unwrap();
        let csv = match cli.command {
            Command::Check { csv, .. } => csv,
            _ => unreachable!(),
        };
        let err = resolve_csv(None, csv).unwrap_err().to_string();
        assert!(err.contains("table / catalog"), "未知模式要列出可选: {err}");
    }

    /// `csv:` 前缀必须走 CsvSource（与 news:/hzdata: 同层的显式分派）。
    #[test]
    fn make_source_csv_prefix_returns_csv_source() {
        let p = temp_fixture("csvprefix", "a,b\n1,2\n3,4\n");
        let spec = format!("csv:{}", p.to_str().unwrap());
        let src = make_source(Some(&spec)).expect("csv: 前缀应走 CSV 适配器");
        assert!(
            src.platform().contains("csvprefix"),
            "平台名取文件名: {}",
            src.platform()
        );
        // 目录应恰有一条（Table 模式：整份 = 一个数据集）。
        assert_eq!(src.catalog_all(1).unwrap().len(), 1);
        let _ = std::fs::remove_file(&p);
    }

    /// --source 是赛后接真实业务的唯一入口，但 CLI 层此前零测试：
    /// core 单测全绿也发现不了这里漏接 fixture 分支（reuse-demo 不在 CI 里）。
    #[test]
    fn make_source_switches_between_builtin_and_fixture() {
        let builtin = make_source(None).expect("默认数据源应能构造");
        assert_eq!(builtin.platform(), "浙江省公共数据开放平台");

        let p = temp_fixture(
            "ok",
            r#"{"platform":"测试源","declaredColumns":["a"],"items":[{"id":"x","a":"v"}]}"#,
        );
        let fixture = make_source(Some(p.to_str().unwrap())).expect("合法 fixture 应能加载");
        assert_eq!(
            fixture.platform(),
            "测试源",
            "--source 必须切到 fixture 适配器"
        );
        std::fs::remove_file(&p).unwrap();
    }

    /// 坏 fixture 的错误要说清是哪一类问题，别让用户对着 "IO 失败" 猜。
    #[test]
    fn make_source_reports_bad_fixture_with_context() {
        // 用 err().expect() 而非 unwrap_err()：后者要求 Ok 类型（Box<dyn CatalogSource>）
        // 实现 Debug，而 trait 对象没有——这是测试里最常见的假编译错误。
        let missing = make_source(Some("/nonexistent/assay-fixture.json"))
            .err()
            .expect("不存在的文件必须报错");
        assert!(
            missing.to_string().contains("读取 fixture"),
            "缺文件应提示是读取 fixture 失败: {missing}"
        );

        let p = temp_fixture("bad", r#"{"platform": 不是合法 JSON"#);
        let broken = make_source(Some(p.to_str().unwrap()))
            .err()
            .expect("坏 JSON 必须报错");
        assert!(
            broken.to_string().contains("不是合法 JSON"),
            "坏 JSON 应提示解析失败: {broken}"
        );
        std::fs::remove_file(&p).unwrap();
    }

    /// `news:` 前缀必须切到新闻适配器，而不是被当成 fixture 路径。
    #[test]
    fn make_source_switches_to_news_prefix() {
        let p = temp_fixture(
            "news-ok",
            r#"[{"source":"36氪","title":"一条新闻","url":"https://news/1","published_at":"2026-11-25T08:00:00+00:00"}]"#,
        );
        let spec = format!("news:{}", p.to_str().unwrap());
        let src = make_source(Some(&spec)).expect("news: 前缀应走新闻适配器");
        // 断言「是本适配器的平台名」而不是绑死整串：后半句会随文案调整，
        // 「qunmind 条目」是这条适配器的稳定特征，浙江源不会出现。
        assert!(
            src.platform().contains("qunmind"),
            "应切到 NewsSource，实际 platform={}",
            src.platform()
        );
        std::fs::remove_file(&p).unwrap();
    }

    /// `hzdata:` 前缀必须切到赛事适配器，不触网（构造不发起请求）。
    #[test]
    fn make_source_switches_to_hzdata_prefix() {
        let src = make_source(Some("hzdata:")).expect("hzdata: 前缀应走赛事适配器");
        assert!(
            src.platform().contains("hzdata"),
            "应切到 HzdataSource，实际 platform={}",
            src.platform()
        );
    }

    /// 裸数组不带 `news:` 前缀仍走 fixture，并明确报错——两种格式不能混，
    /// 否则「路径写错」会被静默解释成另一种数据源。
    #[test]
    fn bare_array_without_news_prefix_is_rejected_as_fixture() {
        let p = temp_fixture("bare", r#"[{"title":"x","url":"https://x"}]"#);
        let err = make_source(Some(p.to_str().unwrap()))
            .err()
            .expect("裸数组走 fixture 应报错");
        assert!(err.to_string().contains("fixture"), "{err}");
        std::fs::remove_file(&p).unwrap();
    }

    // ---- T052：退出码语义 ----

    /// `--help` 末尾必须有退出码表。表是给人查的，缺了就等于没定义语义。
    #[test]
    fn help_documents_the_exit_codes() {
        let err = Cli::try_parse_from(["assay", "--help"]).unwrap_err();
        let text = err.to_string();
        for must in ["退出码", "0", "1", "2", "结论为不通过", "跑批不可信"] {
            assert!(text.contains(must), "--help 里缺「{must}」：\n{text}");
        }
    }

    /// 三类各有**真实触发路径**，不是把数字写死再断言等于自己。
    /// 每条都取自实际会被返回的那个函数。
    #[test]
    fn exit_codes_each_have_a_trigger() {
        use assay_core::drift::Verdict;

        // 0：判定正常
        assert_eq!(Verdict::Healthy.exit_code(), 0);
        // 1：结论不通过——门禁红也是这一档，不是 2
        assert_eq!(Verdict::Drifted.exit_code(), 1);
        assert_eq!(
            crate::gates::check_proofs(&["/nonexistent/assay-no-such.lean".to_string()]),
            1,
            "文件不存在属于「结论不通过」，脚本据此去查产物而不是查命令行"
        );
        assert_eq!(crate::gates::doctor("/nonexistent/assay-doctor"), 1);
        // 2：跑批不可信（这一档不给结论，也不写基线）
        assert_eq!(
            Verdict::Suspect {
                reason: "样例覆盖率骤降".into()
            }
            .exit_code(),
            2
        );
        // 2 还有第二条触发路径：输入本身不可用（T038）。空批次曾被聚合成
        // 一排 0，退出码 1——那等于「判了它」，而实际连看都没看成。
        assert_eq!(
            exit_code_for(&assay_core::Error::Unusable("跑空了".into())),
            2
        );
        assert_eq!(
            exit_code_for(&assay_core::Error::Other("别的问题".into())),
            1
        );
    }

    /// 表里的数字必须和真实取值一致：文档写 0/1/2、代码却返回 0/1/3 这种漂移，
    /// 只要有人对着表写脚本就会中招。
    #[test]
    fn the_help_table_matches_the_real_codes() {
        use assay_core::drift::Verdict;
        for (want, line) in [
            (Verdict::Healthy.exit_code(), "0  通过"),
            (Verdict::Drifted.exit_code(), "1  结论为不通过"),
            (
                Verdict::Suspect {
                    reason: String::new(),
                }
                .exit_code(),
                "2  跑批不可信",
            ),
        ] {
            // 行首数字与 want 一致（表是「数字 + 两空格 + 名称」的固定形状）。
            let expected = format!("{want}  ");
            assert!(
                EXIT_CODES_HELP.contains(&expected) && EXIT_CODES_HELP.contains(line),
                "表与代码漂开了：want={want} line={line}\n{EXIT_CODES_HELP}"
            );
        }
    }
}
