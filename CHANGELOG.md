# Changelog

本项目所有值得记录的变更。格式参考 [Keep a Changelog](https://keepachangelog.com/)，
版本号遵循 [SemVer](https://semver.org/)。

## [0.2.21](https://github.com/qiaopengjun5162/assay/compare/v0.2.20...v0.2.21) (2026-12-07)


### Features

* **a11y:** 无障碍扫描加负向自测，折线图标记为装饰（T045） ([1240412](https://github.com/qiaopengjun5162/assay/commit/1240412a6ac388412ec3b90909dd7b66f8cce5d0))
* AI 解读评测台，复用生产同一把尺子离线重判 ([#161](https://github.com/qiaopengjun5162/assay/issues/161)) ([5efd5fe](https://github.com/qiaopengjun5162/assay/commit/5efd5fe9faf8eb731c57256e90cefa50e74119af))
* **aigc:** 生成合成内容的隐式标识 ([26bd31c](https://github.com/qiaopengjun5162/assay/commit/26bd31c81d6b6c74f5e5a4e9001a2653c16ee7e2))
* **audit:** run.json 记全「怎么跑出来的」——版本、commit、规则指纹、参数 ([fb705b8](https://github.com/qiaopengjun5162/assay/commit/fb705b8989c73b86d387441e0358bb8019648208))
* **audit:** 声明优先级写死一处——目录 &gt; 详情 &gt; 样例表头 ([ec5a607](https://github.com/qiaopengjun5162/assay/commit/ec5a607746f9cdd6ca90d813be6baabbca12292f))
* **audit:** 失败分三类计数（网络 / 形状 / 空），任一 &gt;0 退出码非 0 ([da5a01c](https://github.com/qiaopengjun5162/assay/commit/da5a01c4c78aa2fea919a78c49776ee77d4bec2b))
* **audit:** 目录快照带 schema，读不出的形状不再当空表（D69） ([3949033](https://github.com/qiaopengjun5162/assay/commit/3949033bd6b68560b1541aa313a60e573f268b71))
* **audit:** 续跑按 ID 跳过，且只许续同一批 ([c400020](https://github.com/qiaopengjun5162/assay/commit/c4000207ea57b0443e2ccce9ee584dc181638a80))
* **bench:** 加本地可选性能基准，不进 CI 门禁 ([#157](https://github.com/qiaopengjun5162/assay/issues/157)) ([a1e2900](https://github.com/qiaopengjun5162/assay/commit/a1e29008405d4726d98a1876c36079a493fc6cd7))
* **charts:** 历史曲线的三条指标线抽出并钉住两点/单点/空数据（T076） ([6f4da93](https://github.com/qiaopengjun5162/assay/commit/6f4da935b6f677dde68a182c92b31f8aaf2e6348))
* check 增 --prove，一条命令直出可打包审计包 ([7e7a3a6](https://github.com/qiaopengjun5162/assay/commit/7e7a3a6b142d88c3c372bc417d7d29985b39230e))
* **cli:** --id-file 批量单取——空文件不许当「没限定」 ([537f6f1](https://github.com/qiaopengjun5162/assay/commit/537f6f1e3ceea8868e66f4112da76c86c18c20b6))
* **cli:** `--source sz:` 接上深圳目录，appKey 只走环境变量 ([6235efd](https://github.com/qiaopengjun5162/assay/commit/6235efdd794cee2baa9439ac8a4ceba28ec8f1f3))
* **cli:** assay doctor —— 拿到一批产物，先回答「缺什么、能不能复核」 ([c9be7c2](https://github.com/qiaopengjun5162/assay/commit/c9be7c20b8dc5e2a2063c459f192b2e0c3d11689))
* **cli:** assay kit——第三方复算最小包（T091） ([63a3914](https://github.com/qiaopengjun5162/assay/commit/63a3914b4fb980453932fda0cd2c0c463be26a77))
* **cli:** check --json 输出单个文档，每阶段一条事件 ([43708a1](https://github.com/qiaopengjun5162/assay/commit/43708a1f73907e10ef4e8f773ef77f366d7a8b19))
* **cli:** shell 补全从命令定义生成，不另抄一份子命令表 ([4a15d57](https://github.com/qiaopengjun5162/assay/commit/4a15d57eb7a371ef32b9c5e2754e238ebf426fce))
* **cli:** verify-evidence --json —— 一个文档交代生死，退出码与文本模式同义 ([e45bd6c](https://github.com/qiaopengjun5162/assay/commit/e45bd6cd3bae941b1881f2e9f9513c0b8f859693))
* **cli:** 退出码语义表进 --help 与用户指南，三类各有真实触发用例 ([b609809](https://github.com/qiaopengjun5162/assay/commit/b609809249363a960a67cf09060961998dc5926b))
* **core:** 加预置规则集，用 checks --ruleset 选择 ([#159](https://github.com/qiaopengjun5162/assay/issues/159)) ([a88a799](https://github.com/qiaopengjun5162/assay/commit/a88a79954ef0013eb52bf93f70953f68958ebcf8))
* **core:** 规则集变更影响面 compare_rulesets，带 7 项单测（T098） ([9fbb0b7](https://github.com/qiaopengjun5162/assay/commit/9fbb0b7a76813a45329c88cb81f4c46897da3fa9))
* **core:** 规则集变更影响面 compare_rulesets，带 7 项单测（T098） ([60b845e](https://github.com/qiaopengjun5162/assay/commit/60b845e42c79ab2d881506676eee0299c95afcdd))
* **core:** 逾期判定改三态，并让周期阈值挂在语义上（T003） ([5dc1865](https://github.com/qiaopengjun5162/assay/commit/5dc1865d1bb9a3493faa276d45d71b8f774afc96))
* **delivery:** 审计包自验三层——对方手里那个包第一次真的被验过 ([d1c25b6](https://github.com/qiaopengjun5162/assay/commit/d1c25b6973edd5a2be25bfc19b541697e2e8c8a8))
* **diff:** 两份产物逐字段对照，只说「变没变」不说「谁对」 ([f388282](https://github.com/qiaopengjun5162/assay/commit/f38828208f4ffe9ad322379bacec9af90f2864d6))
* **docs:** 决策索引由正文生成，跳号只能保留并解释 ([eb79f4d](https://github.com/qiaopengjun5162/assay/commit/eb79f4d91caef011f7d1a89f54dd5c9d114d50b0))
* **docs:** 文档里的产物计数接上审计包，手抄数字从此会红 ([40c895d](https://github.com/qiaopengjun5162/assay/commit/40c895d655d9aa529056304020e79c42e0a6f536))
* **evidence:** 同响应只存一份——两个名字共用一个 inode，索引记 sameBytes ([c172100](https://github.com/qiaopengjun5162/assay/commit/c1721009057a1b4f12d0411bf05423d15f79be67))
* **evidence:** 封条带算法版本，认不出的版本报错而不是退回 v1（D67） ([7ba40a8](https://github.com/qiaopengjun5162/assay/commit/7ba40a89709aaa2692fd1e0ed62f138c77108838))
* **evidence:** 每条证据交代三样——从哪来、什么时候、取了哪一段 ([74e1156](https://github.com/qiaopengjun5162/assay/commit/74e1156dea15cf9a28ce4f832f1d7c2624f50258))
* **facts:** 深圳目录适配器——匿名枚举 2,781 条，逐条体检显式拒绝 ([a1f24a3](https://github.com/qiaopengjun5162/assay/commit/a1f24a35ee9d53ef410343e6aa2a1768a80f2bc4))
* **facts:** 适配器契约测试套件 + 存证字节同源验证 + README 命令实跑门禁 ([dbac412](https://github.com/qiaopengjun5162/assay/commit/dbac4125a0dfbe67c480a3069acf139c7257e52d))
* **gates:** check-proofs 传目录时按 proofs/index.json 逐片校验并汇总 ([6e77a3b](https://github.com/qiaopengjun5162/assay/commit/6e77a3b37ffc42b1657a3fb3935296edc2add930))
* **gates:** doctest 门禁数条数，0 条示例的「通过」比没有更坏 ([dc38416](https://github.com/qiaopengjun5162/assay/commit/dc384163949130fa0d036b4b354db57e32ef05e1))
* **gates:** just check 逐项计时与时长预算（T065） ([bfb8a01](https://github.com/qiaopengjun5162/assay/commit/bfb8a014d71227ab8d71e82ea077b1e7f08fd14f))
* **gates:** 新增 check-pr-target —— PR 的 base 必须是开发主干 ([25d55c0](https://github.com/qiaopengjun5162/assay/commit/25d55c04c7a93e8dee9e7e06455f184a010ae35f))
* **gates:** 本地跨平台子集 check-local（T067） ([cac373b](https://github.com/qiaopengjun5162/assay/commit/cac373bcb3a34a6010fd56cc7846984206657122))
* **gates:** 篡改演示不再绑死定理名 + 覆盖率按 crate 分档 + 390px 窄屏回归 ([c04ea8f](https://github.com/qiaopengjun5162/assay/commit/c04ea8fcaaa8f82f55f26c65264d1020ea31d2a3))
* **gate:** W083 前端纯函数目录覆盖率地板 ([b111068](https://github.com/qiaopengjun5162/assay/commit/b111068c1777cf31c90790e287e09009542c80cc))
* **gate:** 合并前置门禁，CI 没全绿不许合 ([0c2a472](https://github.com/qiaopengjun5162/assay/commit/0c2a472f1586acd1e4a5e3a822143ec5d9770102))
* **gate:** 提交材料的每个数字都自带出处，能机核的当场机核 ([b5c4a16](https://github.com/qiaopengjun5162/assay/commit/b5c4a1677c672e7ff505522f28868b8af54ab25d))
* **model:** items.jsonl 字段顺序钉死，只能追加到末尾 ([25d6793](https://github.com/qiaopengjun5162/assay/commit/25d67931bc0622682fc8faa50552ae517adeaaf8))
* **ops:** wasm 断网构建——把代理指到死端口，让「不联网」变成可证的事 ([79ed18d](https://github.com/qiaopengjun5162/assay/commit/79ed18d49b9773dd6aa583c4b0ba65a408a154ef))
* **ops:** 断网全链演练，先证明「断网」真的是断的 ([68764ee](https://github.com/qiaopengjun5162/assay/commit/68764ee4e152981324e7b8c7670c891bd369c622))
* **pack:** 审计包可选 detached 签名；不签就在包内明写「未签发」 ([248fa01](https://github.com/qiaopengjun5162/assay/commit/248fa01ffd770dc00559de4b3b3cea7d70bb96a0))
* **pack:** 审计包能被重算，不只是被验哈希；顺手拦下混源 ([df04b18](https://github.com/qiaopengjun5162/assay/commit/df04b18b6c7a053ab73c6d951ee721de4894d271))
* **proof:** 按数据集分片输出，合并入口仍是 TopProofs.lean ([7587c1b](https://github.com/qiaopengjun5162/assay/commit/7587c1b1862c24214a59de4f7d6e6b48cb9ca542))
* **proof:** 没进证明的条目也记账，四格之和必须等于全量 ([c32ecba](https://github.com/qiaopengjun5162/assay/commit/c32ecba494a681abd0abd3ddaf98ff57c0a10867))
* **report:** 整批声明全来自样例表头时，产物自己说「没得比」 ([c58f2c7](https://github.com/qiaopengjun5162/assay/commit/c58f2c768e73c1d254490c9b806b794e0b031f7b))
* **rules:** 规则的 Lean 规格与实现逐组合对账，并进 CI ([eb14929](https://github.com/qiaopengjun5162/assay/commit/eb149292c8726f313d63e8395ef2344be2cded2b))
* **rules:** 规则的 Lean 规格与逐组合对账（T016 T017 T018） ([fa7a156](https://github.com/qiaopengjun5162/assay/commit/fa7a156e0ec8f01719de91dcd15eb723461cdaa4))
* **rules:** 部门前缀抽纯函数（十万组新旧对比）+ summary 结构版本化 + unsafe 登记表 ([20ce3b4](https://github.com/qiaopengjun5162/assay/commit/20ce3b47f43f06e501db27908d0044cce253643f))
* **scripts:** 周报 history 追加脚本，幂等与失败退出码带自测（T075） ([14b09b8](https://github.com/qiaopengjun5162/assay/commit/14b09b849f14c515d9712e97143fa9faec1bafce))
* **scripts:** 周报 history 追加脚本，幂等与失败退出码带自测（T075） ([b951053](https://github.com/qiaopengjun5162/assay/commit/b95105388c7f6fc538d263a6733590622b5c8ba6))
* **scripts:** 提交前判重，拦住「主干已经有了」的重复提交 ([690b5ae](https://github.com/qiaopengjun5162/assay/commit/690b5aedeaf3126731099e24020c59c14b401ee6))
* **scripts:** 提交前判重，拦住「主干已经有了」的重复提交 ([f986066](https://github.com/qiaopengjun5162/assay/commit/f9860664dd4e73a3070b7fdc681a35523398b183))
* **site:** 七视图路由逐条断言 + 空/失败/越界三态不说假话 ([e833bcb](https://github.com/qiaopengjun5162/assay/commit/e833bcb3b2189f86eccb60f4ddfaf197aa20d550))
* **style:** 门禁加 R4「汉字之间不留空格」，并修掉 10 处字间空格 ([bed29a9](https://github.com/qiaopengjun5162/assay/commit/bed29a94ff1af34fefc64946f395fd1ee296fe9d))
* **style:** 门禁加 R4「汉字之间不留空格」，并修掉 10 处字间空格 ([f8ae09a](https://github.com/qiaopengjun5162/assay/commit/f8ae09ab07d48f9b91f71c2b2ee4220abdbc984d))
* **sz:** 深圳全量目录跑通，沿途四类假绿逐个收口（D92 D93 D94） ([06e4904](https://github.com/qiaopengjun5162/assay/commit/06e490443dc9263fd5fdf2d692533f5094b9fc63))
* **sz:** 深圳目录适配器与两条口径决策（D90 D91） ([b5d7ea6](https://github.com/qiaopengjun5162/assay/commit/b5d7ea6dc7d1b006740a6edae5249943350dc5ff))
* **sz:** 深圳目录适配器接线，斜杠与 HTML 两个坑写进测试（T001 T002） ([1859c48](https://github.com/qiaopengjun5162/assay/commit/1859c486280326f03a39701d481263420d8e40cd))
* **tasks:** 「此刻就能开工」——波次是拓扑分层，不等于现在就能做 ([0d3f756](https://github.com/qiaopengjun5162/assay/commit/0d3f756ac3fbaff9e853d1b9ad79d8b51f5a3dc3))
* **tasks:** 剩余工作量单独成表；--wave 只派未完成的 ([2013b44](https://github.com/qiaopengjun5162/assay/commit/2013b44aad88dd335c2eb2cdca44a08e93fd76d9))
* **verify-reports:** --json 出单文档，两种模式的结论必须一致 ([8056e31](https://github.com/qiaopengjun5162/assay/commit/8056e3105be32c5df7f9bbd40a9a989aa82b93cb))
* **web:** W007 前端分层门禁（views/web_sys、纯函数层/Leptos、ui/views） ([#254](https://github.com/qiaopengjun5162/assay/issues/254)) ([ce98439](https://github.com/qiaopengjun5162/assay/commit/ce98439b63946566505a868e58c72533eeab554f))
* **web:** W008 色彩令牌单一来源门禁 ([#252](https://github.com/qiaopengjun5162/assay/issues/252)) ([918b3d5](https://github.com/qiaopengjun5162/assay/commit/918b3d52b4d8cee7104ad9ee7a5c6999f1580cd9))
* **web:** W009 排版尺度与中文行高门禁 ([#255](https://github.com/qiaopengjun5162/assay/issues/255)) ([1fcb7ec](https://github.com/qiaopengjun5162/assay/commit/1fcb7ec564bf569510271dbe1c1834cc2450321c))
* **web:** W010 间距与栅格门禁 ([#257](https://github.com/qiaopengjun5162/assay/issues/257)) ([e5c6451](https://github.com/qiaopengjun5162/assay/commit/e5c6451536b989d2f72b069719f9958798fc4b08))
* **web:** W011 动效令牌单一来源门禁 ([#256](https://github.com/qiaopengjun5162/assay/issues/256)) ([c03612f](https://github.com/qiaopengjun5162/assay/commit/c03612fa9f8404b3692170e49156d3621b982344))
* **web:** W012 层级与阴影四级门禁 ([#258](https://github.com/qiaopengjun5162/assay/issues/258)) ([8bb2d17](https://github.com/qiaopengjun5162/assay/commit/8bb2d17acd2d348170b64b496098a3e9a7ff01da))
* **web:** W013 配色三态（跟随系统 / 亮 / 暗），暗色令牌实测过 AA ([f65406f](https://github.com/qiaopengjun5162/assay/commit/f65406f72a4f60e7c09943dd117a5edd729fc0ad))
* **web:** W014 字体回退链与零外链门禁 ([#261](https://github.com/qiaopengjun5162/assay/issues/261)) ([80fe98a](https://github.com/qiaopengjun5162/assay/commit/80fe98a04e71303405725076e6f1526db94b5ee7))
* **web:** W020 阅读节奏与栏宽门禁 ([#259](https://github.com/qiaopengjun5162/assay/issues/259)) ([7e03f81](https://github.com/qiaopengjun5162/assay/commit/7e03f81bed9a222ebbeea96428b78b7e984af7d8))
* **web:** W021 容器查询替代视口断点 ([#270](https://github.com/qiaopengjun5162/assay/issues/270)) ([33c11b2](https://github.com/qiaopengjun5162/assay/commit/33c11b2b5415328b6b6e058f4df18d7a04a75388))
* **web:** W023 未知路由与 404 视图 ([4b56080](https://github.com/qiaopengjun5162/assay/commit/4b560807d82671cc76edd464f03c1316eb69e210))
* **web:** W024 骨架屏按真实行高列宽占位 ([0867a35](https://github.com/qiaopengjun5162/assay/commit/0867a35e0dddfcfab3d0d87248d08cd4ba29a7f9))
* **web:** W025 载入失败分四类——先说是谁的问题，再给能照做的下一步 ([2c195c3](https://github.com/qiaopengjun5162/assay/commit/2c195c327836af682b20db2ff354dd0177f20570))
* **web:** W026 分页入口搬到表格，视图不再直接引 pager ([c563301](https://github.com/qiaopengjun5162/assay/commit/c563301bde191772a515645576ee06529abe1612))
* **web:** W026 数据表组件与分页器合一 ([1892570](https://github.com/qiaopengjun5162/assay/commit/1892570efde7c281165f7fdb561452dafd2f865f))
* **web:** W032 筛选状态 URL 往返与超长值安全截断 ([#276](https://github.com/qiaopengjun5162/assay/issues/276)) ([a7b8b38](https://github.com/qiaopengjun5162/assay/commit/a7b8b383ad30af6f1cd233529036e8353e810ba0))
* **web:** W033 分段排序控件 ([065aa9b](https://github.com/qiaopengjun5162/assay/commit/065aa9b036c17a284212e9328f2d81c3dfa3cc1c))
* **web:** W034 虚拟滚动只铺视窗内加缓冲的行 ([b7a82e0](https://github.com/qiaopengjun5162/assay/commit/b7a82e0a298343ec7920c9568cd01eda44e185e3))
* **web:** W035 目录行三个读数定宽右对齐 ([5aa87f1](https://github.com/qiaopengjun5162/assay/commit/5aa87f1552a23125e898f106fe30657383abbdab))
* **web:** W037 KPI 条指标条组件化 ([7378060](https://github.com/qiaopengjun5162/assay/commit/737806000bc2f6d4bafae25248c2e8786b8d770b))
* **web:** W038 导出当前筛选为 CSV 与 JSON ([12c044d](https://github.com/qiaopengjun5162/assay/commit/12c044d4a6e07b7b70c0ce9d903e82d8a39c521e))
* **web:** W039 详情页按结论→凭据→原始材料重排并给每段稳定锚点 ([c554172](https://github.com/qiaopengjun5162/assay/commit/c5541727986299b169502eb91c83f3ecb07afd7b))
* **web:** W040 结论卡只下两种判断 ([#273](https://github.com/qiaopengjun5162/assay/issues/273)) ([fc9bee9](https://github.com/qiaopengjun5162/assay/commit/fc9bee94f42a6d2918d10641a829a07a56cb60cd))
* **web:** W041 声明字段与实际列逐列对照 ([57aa900](https://github.com/qiaopengjun5162/assay/commit/57aa90099e96a1de0490839c7cb7465c6a9634e2))
* **web:** W042 样例表渲染器 ([86de969](https://github.com/qiaopengjun5162/assay/commit/86de9699e7bb11304ed46827c6d6e03e8800d37e))
* **web:** W043 证据时间线 ([3320464](https://github.com/qiaopengjun5162/assay/commit/332046491e4b7085f812b86e132d77d9f60942f5))
* **web:** W044 重算失败按四类定位，各带步骤、文件与下一步 ([fb55588](https://github.com/qiaopengjun5162/assay/commit/fb55588181b2941d782652b484111a83eca6e336))
* **web:** W046 证明与数据互跳 ([#281](https://github.com/qiaopengjun5162/assay/issues/281)) ([ec5f8f1](https://github.com/qiaopengjun5162/assay/commit/ec5f8f1c0934f72ee4f1a5dba0bb7594e8e618bf))
* **web:** W047 AI 解读边界标注常量化 ([#263](https://github.com/qiaopengjun5162/assay/issues/263)) ([6c58bcc](https://github.com/qiaopengjun5162/assay/commit/6c58bcc23c767df9ba43c57fdda1ca01ec4f1ef2))
* **web:** W048 部门页给出分布与最差的几条 ([98b6937](https://github.com/qiaopengjun5162/assay/commit/98b69376382fe84f623a50e72e1d3df500be7ebe))
* **web:** W049 部门索引页给出条数与问题数，空部门留说明 ([be318a4](https://github.com/qiaopengjun5162/assay/commit/be318a433850229d235e6032b37622f60127b367))
* **web:** W050 规则页阈值与命中数并排 ([17b6b75](https://github.com/qiaopengjun5162/assay/commit/17b6b755532e41c5eecb48a8df4f5ab9a8172b5e))
* **web:** W051 批次对比页并排两批，方向与结论分成两个信号 ([8dcd244](https://github.com/qiaopengjun5162/assay/commit/8dcd244bff3ea9d11099bd2e3b6403c8e23bb0ea))
* **web:** W052 刻度与坐标轴基础 ([#283](https://github.com/qiaopengjun5162/assay/issues/283)) ([ae74917](https://github.com/qiaopengjun5162/assay/commit/ae749173949b7fb37667854f68fde21c53807941))
* **web:** W053 历史折线图重构 ([74755b5](https://github.com/qiaopengjun5162/assay/commit/74755b5ce575b8d7086578f526a3bfb35164c545))
* **web:** W054 问题构成环形图 ([81b5e73](https://github.com/qiaopengjun5162/assay/commit/81b5e73e7b6f9675ae5d4d6dae12a80540b97ea0))
* **web:** W055 部门横向条形图 ([bd62de4](https://github.com/qiaopengjun5162/assay/commit/bd62de42c2227523fab5a921908e075e1842a170))
* **web:** W056 空值率分布直方图 ([fb8721d](https://github.com/qiaopengjun5162/assay/commit/fb8721d8e18297b26698e7b309424721ad7cc4af))
* **web:** W057 部门与问题类型热力矩阵 ([8366c12](https://github.com/qiaopengjun5162/assay/commit/8366c1212bd747d96624ebd7c68be68bab0bf640))
* **web:** W058 问题构成瀑布图 ([#286](https://github.com/qiaopengjun5162/assay/issues/286)) ([3f0b6c6](https://github.com/qiaopengjun5162/assay/commit/3f0b6c62caba1e0485f7fdec73b544bc82c4524b))
* **web:** W059 空值率与滞后散点图（纯几何 + 缺失轨道） ([351f196](https://github.com/qiaopengjun5162/assay/commit/351f196b8c96e0014320988ffe83e149c98ca29e))
* **web:** W060 每张图都有等价表格 ([de16fc8](https://github.com/qiaopengjun5162/assay/commit/de16fc8facb2e5347803650557bb77124c156fe1))
* **web:** W061 图表提示框 ([bb5ba2f](https://github.com/qiaopengjun5162/assay/commit/bb5ba2f5869ff2a912023408aa201cc4a3f5764c))
* **web:** W062 色盲安全色板门禁 ([#267](https://github.com/qiaopengjun5162/assay/issues/267)) ([b8c4bf1](https://github.com/qiaopengjun5162/assay/commit/b8c4bf10fba1f82d4b7ce83d463cb475863cffbe))
* **web:** W064 快捷键系统——登记表、输入框豁免与说明面板 ([795dbb5](https://github.com/qiaopengjun5162/assay/commit/795dbb578e482f41eeec93f496cae674d683f58d))
* **web:** W065 Toast 通知 ([4311639](https://github.com/qiaopengjun5162/assay/commit/4311639c35ed04a271a2a7f74f1b5f8b6efbf40a))
* **web:** W066 移动端筛选抽屉——底部升展、拖拽落点与焦点圈 ([0559c6f](https://github.com/qiaopengjun5162/assay/commit/0559c6f3887fb9a4fa5b2eb8a3064baefeb8e745))
* **web:** W067 模态对话框——焦点陷阱、Esc 归还焦点、原生 dialog ([e6ce3fa](https://github.com/qiaopengjun5162/assay/commit/e6ce3fa86f978dc238abf7b199aff0039604ccd4))
* **web:** W070 章节滚动导航 ([#275](https://github.com/qiaopengjun5162/assay/issues/275)) ([292cd5f](https://github.com/qiaopengjun5162/assay/commit/292cd5f9b0a27024cb0e7bfad0f4446c1d17a268))
* **web:** W071 挂上 ToastHost，复制回执才有地方上屏 ([7436273](https://github.com/qiaopengjun5162/assay/commit/7436273dafde4a6c4d09052e24055059f3dd9755))
* **web:** W071 统一复制反馈组件，时间线哈希复制收口 ([5aeb7e8](https://github.com/qiaopengjun5162/assay/commit/5aeb7e8b6960f9768601164498006c784313ddf2))
* **web:** W073 platform 边界门禁 ([a09ea60](https://github.com/qiaopengjun5162/assay/commit/a09ea601e38678a2a5b4b76fcac29aaf6919bfc2))
* **web:** W076 数字与日期格式化收口 ([#260](https://github.com/qiaopengjun5162/assay/issues/260)) ([7a31d5d](https://github.com/qiaopengjun5162/assay/commit/7a31d5d5bac4ec82283fc5431bfec286b35103ca))
* **web:** W077 文本截断按字素簇 ([#269](https://github.com/qiaopengjun5162/assay/issues/269)) ([3dd01e6](https://github.com/qiaopengjun5162/assay/commit/3dd01e6a5c51197cc368719ab47f509df8e807ed))
* **web:** W079 媒体查询收口——断点常量与可注销订阅 ([3188c86](https://github.com/qiaopengjun5162/assay/commit/3188c863cf28ed648cd3039610167a88a23f6183))
* **web:** W080 请求层——超时、取消与错误归类 ([0addbaa](https://github.com/qiaopengjun5162/assay/commit/0addbaa9ac580e36f196ed6acfc61d7f1f4e2859))
* **web:** W084 阈值口径保持单点 ([#277](https://github.com/qiaopengjun5162/assay/issues/277)) ([21feab0](https://github.com/qiaopengjun5162/assay/commit/21feab06b35709aedeabc02e503038b70000fd10))
* **web:** W085 首屏体积预算门禁 ([#266](https://github.com/qiaopengjun5162/assay/issues/266)) ([f09fed0](https://github.com/qiaopengjun5162/assay/commit/f09fed0ec0295a2e2297eb8437a295633dfd0c54))
* **web:** W088 分享卡片随当批数据重生成 ([1f04079](https://github.com/qiaopengjun5162/assay/commit/1f04079d25410c2ef69d07b7b51b5e5659de33de))
* **web:** W091 几何基线覆盖三档断点，各档独立容差与自测 ([bdd0809](https://github.com/qiaopengjun5162/assay/commit/bdd08091de0aed0459332dc47fa84eb2d5d601f6))
* **web:** W093 断网仍可打开（预缓存壳与离线降级） ([6b4e3a4](https://github.com/qiaopengjun5162/assay/commit/6b4e3a43e806648201dd452f1e51661d91eff8dd))
* **web:** W096 文字放大 200% 不重叠，门禁自带负向自测 ([f56b972](https://github.com/qiaopengjun5162/assay/commit/f56b97289b3d0465d4c478e4e80ffe08a655cb81))
* **web:** 仪表层视觉 + 次要文字对比度按最坏背景算余量 ([397f9ce](https://github.com/qiaopengjun5162/assay/commit/397f9cec3182de92ed00f39f17bd8e0cedde7a06))
* **web:** 分面筛选（W031） ([541dd7e](https://github.com/qiaopengjun5162/assay/commit/541dd7ef0564235f1854601a40a26a02a8cbb951))
* **web:** 分面筛选（W031） ([8928c3a](https://github.com/qiaopengjun5162/assay/commit/8928c3a65de6f1f35458bfda9cfbcb88e79ba60f))
* **web:** 判定规则页加边界声明，网页可见不声称的四条 ([#151](https://github.com/qiaopengjun5162/assay/issues/151)) ([c443bdb](https://github.com/qiaopengjun5162/assay/commit/c443bdb7e1ce9e83f0aa91fc04d85ceb1fb7c1f0))
* **web:** 前端换成近黑仪器台 + DESIGN.md ([19222fc](https://github.com/qiaopengjun5162/assay/commit/19222fc9b5f3afb2e2db917bd65556197c89df3d))
* **web:** 前端换成近黑仪器台，并落一份 DESIGN.md 作唯一依据 ([3227966](https://github.com/qiaopengjun5162/assay/commit/32279667b6df7f578e0b344a63ff88030ba745c9))
* **web:** 加一层「仪表」视觉——状态行、扫描线、雷达环、取景框、流动的数字 ([6115b44](https://github.com/qiaopengjun5162/assay/commit/6115b44bea45dc51b245a84c52e8a2aa184a8dc0))
* **web:** 加强深色主题的数据感，并校准三项外部依赖的口径 ([ab8b4ae](https://github.com/qiaopengjun5162/assay/commit/ab8b4aefd415517f1ab0064f1fdfd10d1634d228))
* **web:** 搜索命中高亮（W030） ([#274](https://github.com/qiaopengjun5162/assay/issues/274)) ([5b177ba](https://github.com/qiaopengjun5162/assay/commit/5b177bae7cf864074f79aac6bf0534224bb240ed))
* **web:** 搜索按命中字段排序（W029） ([#253](https://github.com/qiaopengjun5162/assay/issues/253)) ([776b55d](https://github.com/qiaopengjun5162/assay/commit/776b55d51d5b0798eabc40dba3f9da7d374e8937))
* **web:** 搜索换成倒排索引（W028） ([4288857](https://github.com/qiaopengjun5162/assay/commit/42888577b3bda677096f55b6bddfebd6b1d372e2))
* **web:** 搜索换成倒排索引（W028） ([2ed1238](https://github.com/qiaopengjun5162/assay/commit/2ed1238d6d5d695ee92508044250f2b015b80aa2))
* **web:** 桌面布局几何基线门禁——改坏一处 padding 当场判红（W006） ([bde4290](https://github.com/qiaopengjun5162/assay/commit/bde4290e1f1f08003436e1814423873a597bd1ab))
* **web:** 榜单标签跳到对应规则条目（T049） ([e18345f](https://github.com/qiaopengjun5162/assay/commit/e18345f2fffb24fcff6574aedce51d20ee1bf1e4))
* **web:** 深色主题与数据动效，补上 W011/W013 的视觉层 ([4d16890](https://github.com/qiaopengjun5162/assay/commit/4d168901746a262b854e4f870395bae3ebfde77f))
* **web:** 深色主题与数据动效，补上 W011/W013 的视觉层 ([db84306](https://github.com/qiaopengjun5162/assay/commit/db843063f85e96ce0073bf50709ae80ca0e239ac))
* **web:** 视觉重做：令牌层、深色首屏带与横向条形图 ([4d74102](https://github.com/qiaopengjun5162/assay/commit/4d7410217434e72305005fbd2df521a50c9cf84c))
* **web:** 视觉重做：令牌层、深色首屏带与横向条形图 ([fde35ea](https://github.com/qiaopengjun5162/assay/commit/fde35ea8cf4ed8a8d524dda2505b3e0a55bebb61))
* **web:** 组件层地基——内联图标、面包屑与文案字典（W015/W019/W074） ([0c49b92](https://github.com/qiaopengjun5162/assay/commit/0c49b92095ffd953cb3e70dbecc15a1f6e06009c))
* **web:** 组件层地基——内联图标、面包屑与文案字典（W015/W019/W074） ([d0127a9](https://github.com/qiaopengjun5162/assay/commit/d0127a914c96c2e630546b375dfefc4c80681430))
* **web:** 证明页显示 TopProofs.lean 里的真实定理（W045） ([36f6013](https://github.com/qiaopengjun5162/assay/commit/36f6013edd3c3236a62e12fd053205fe5c56d59f))
* **web:** 详情页说清「声明从哪来」；data.json 加了传输体积预算 ([1252d13](https://github.com/qiaopengjun5162/assay/commit/1252d135c43d2aba3c5517acbc95b9a777d82b4e))
* **web:** 详情页章节直链——把「证据包那一段」单独发出去（W022） ([9f7e3e6](https://github.com/qiaopengjun5162/assay/commit/9f7e3e63905f91ff8ab17ce4b41a7845c98c0823))
* **web:** 详情页章节直链、顶栏抽组件、页脚补复现命令、桌面几何基线门禁（W045/W017/W018/W022/W006） ([6ce6c31](https://github.com/qiaopengjun5162/assay/commit/6ce6c31fac078fa5bd1b470dace9e3f9b60a07fa))
* **web:** 载入校验把错误定位到字段（W082） ([#237](https://github.com/qiaopengjun5162/assay/issues/237)) ([ab40192](https://github.com/qiaopengjun5162/assay/commit/ab401924e11785234746507f33b10162c9ce8c5c))
* **web:** 零结果空状态（W036） ([dd83654](https://github.com/qiaopengjun5162/assay/commit/dd83654c2bc62e641289b89ed8020ebd93c4370b))
* **web:** 零结果空状态（W036） ([9bac0f1](https://github.com/qiaopengjun5162/assay/commit/9bac0f16eb95410e4b482dd69050a199ee1b3e6f))
* **web:** 顶栏抽成组件、页脚补口径与复现命令（W017/W018） ([22fc03c](https://github.com/qiaopengjun5162/assay/commit/22fc03c89779c984f25b4ab2103065fe843697d6))
* **web:** 首屏把「逾期」的分母摆出来，判不了不再读成没问题 ([131a45f](https://github.com/qiaopengjun5162/assay/commit/131a45f323b7de84455910281d5be66e83aa5b7f))
* **web:** 首屏显示「字段对照有效 N/总数」，缺计数就不渲染 ([626eefa](https://github.com/qiaopengjun5162/assay/commit/626eefaafdaef6b52028b16dbdd42d5e758b856b))
* 把「做完」拆成 100 项可并行的任务图，并让图自己能被判死 ([cb0ad94](https://github.com/qiaopengjun5162/assay/commit/cb0ad94f767a4013fabe6abe70a58c2bc9a7e665))
* 接入赛事受限数据接口，CLI check 支持在线抽样 ([b8964c2](https://github.com/qiaopengjun5162/assay/commit/b8964c29e07f8ad0de9f5b8ff56ad5cdaf860b94))
* 新增 check 一键体检、规则判定抽纯与真实数据 fixture ([a597eb7](https://github.com/qiaopengjun5162/assay/commit/a597eb7ac3db0a0588882a5cb85b43b69e383293))
* 新增准入模式（应用层判断，默认关，进封条） ([1d90bab](https://github.com/qiaopengjun5162/assay/commit/1d90bab8e45dc130aa9d9ab8798666065ced8a72))
* 新增确权预检卡与合规自查表，逐项事实+留白并进封条 ([f1ba278](https://github.com/qiaopengjun5162/assay/commit/f1ba2781f44481de48ca34a3ff772333b3a97c7d))
* 第 1 波落地 8 项——显式续跑、声明来源枚举、参数矩阵、四条新门禁 ([58c9814](https://github.com/qiaopengjun5162/assay/commit/58c98142c8623433c21f1e147227ab25c2924839))
* 网页榜单改造为数据集目录，去排名/打分语义 ([0f26e50](https://github.com/qiaopengjun5162/assay/commit/0f26e506b326516d9ec9c708082fa48b0d9cdcb2))
* 补齐输入路径 C（按 ID 单取） ([a022e42](https://github.com/qiaopengjun5162/assay/commit/a022e42b59150df666c4a9c4bdc1f2ae53d0b6b5))
* 规则边界补正反用例、history 验幂等、pack 基准日只认产物 ([6b9d03e](https://github.com/qiaopengjun5162/assay/commit/6b9d03e164da569d8a5531ee30144d096f40ee72))
* 证据落盘前 PII 脱敏，哈希算脱敏后字节 ([8bf2c02](https://github.com/qiaopengjun5162/assay/commit/8bf2c02c62c92dff49f743575394c60d645ab1b8))
* 赛事字段基准接入判定链，schema 对照不再恒真 ([3c9fe22](https://github.com/qiaopengjun5162/assay/commit/3c9fe22eb2984c04952a3f536c3111e2569ae7ee))


### Bug Fixes

* --prove 与 --no-evidence 同用时直接报错，不静默跳过证明 ([76d1835](https://github.com/qiaopengjun5162/assay/commit/76d183538e145ff507c98931e15ae7555f94bb49))
* **audit:** 产物原子写——中断只会留下整批，不会留下重复行 ([07a6d31](https://github.com/qiaopengjun5162/assay/commit/07a6d31f9c26ce2c8f821cb86700fd1138707101))
* **base-date:** 改口径——基准日属于批次，不属于仓库 ([1c9736f](https://github.com/qiaopengjun5162/assay/commit/1c9736fa14fef07f8783237851c29cfdb8882181))
* **base-date:** 改口径——基准日属于批次，不属于仓库 ([6a3bd7a](https://github.com/qiaopengjun5162/assay/commit/6a3bd7a707ebed2d23eef4509fce6861a75e728b))
* **ci:** 修 fmt 红与 checks.rs 两条未登记存活变异 ([aaf2a7c](https://github.com/qiaopengjun5162/assay/commit/aaf2a7c88209a6fbd1ccdddf3283803405a39787))
* **ci:** 修 ui-shots 窄屏门禁的第二处选择器漂移 ([ca4d976](https://github.com/qiaopengjun5162/assay/commit/ca4d9763d69ab6fc92a1eb57bf33cfd98b68473b))
* **ci:** 修 verify-ui 选择器漂移造成的假红 ([47cc809](https://github.com/qiaopengjun5162/assay/commit/47cc809f7bfca6f7207dcfa5d3da33eae48b6164))
* **ci:** 变异门禁按整个 PR 的差异判，不按最后一条提交判 ([d72e720](https://github.com/qiaopengjun5162/assay/commit/d72e720d9937de6a38a9ffff7282e5643b7721db))
* **ci:** 拼写检查跳过生成的 CHANGELOG.md ([d0cc983](https://github.com/qiaopengjun5162/assay/commit/d0cc98392a44efda839592e69996aaf570e7f210))
* **ci:** 拼写检查跳过生成的 CHANGELOG.md ([cf4633c](https://github.com/qiaopengjun5162/assay/commit/cf4633c2644acb7438b6c9f0251d2ec07f63286a))
* **ci:** 拼写检查跳过生成的 CHANGELOG.md ([#249](https://github.com/qiaopengjun5162/assay/issues/249)) ([d0cc983](https://github.com/qiaopengjun5162/assay/commit/d0cc98392a44efda839592e69996aaf570e7f210))
* **ci:** 登记三个纯函数模块的 lint-allow 例外 ([#279](https://github.com/qiaopengjun5162/assay/issues/279)) ([644049d](https://github.com/qiaopengjun5162/assay/commit/644049d453e0a336446dabde6c8c7ae450f5fe14))
* **claims:** 素材数字的机核来源改为随仓库走，不再依赖 out-*/ 产物 ([7a36295](https://github.com/qiaopengjun5162/assay/commit/7a362958d5c5037caa775efccf8aacaabc0ef3d6))
* clippy 零容忍收口，AdmissionConfig 改 derive Default ([7487993](https://github.com/qiaopengjun5162/assay/commit/74879934590f6f2602010a2466660f91709a7f3f))
* **core:** 空批次一律拒，退出码 2；items 坏行点名而不静默跳过 ([3572f0f](https://github.com/qiaopengjun5162/assay/commit/3572f0f0e312d53663795ddfc3cbe6da91e88a77))
* **docs:** OPS_HANDOFF 末尾补回单个换行（MD047） ([d2af7d2](https://github.com/qiaopengjun5162/assay/commit/d2af7d2a1d6d1bb631533f3aeb325e8547993c5d))
* **docs:** 任务图生成块按 json 源重新同步——md 手改把 D96 的口径说反了 ([f6af958](https://github.com/qiaopengjun5162/assay/commit/f6af9582d3eb75675dc1fefd966d4132b2aa40d4))
* **docs:** 递归忽略 out-* 产物目录里的 Markdown ([#265](https://github.com/qiaopengjun5162/assay/issues/265)) ([a2e3acc](https://github.com/qiaopengjun5162/assay/commit/a2e3acccbb42e967e390bf778e5aa0c7a1f2fdc4))
* **gate-timing:** 失败的门禁不再在日志里显示 ok ([2631a24](https://github.com/qiaopengjun5162/assay/commit/2631a246e55b45c985b97de6c90335bbd5d7d7ab))
* **gate-timing:** 失败的门禁不再在日志里显示 ok ([b2018f2](https://github.com/qiaopengjun5162/assay/commit/b2018f2329730024df90fa1638bbd83564bc7e8a))
* **gate:** gate-negative 加互斥锁，治并发互踩的假失败 ([8fb239b](https://github.com/qiaopengjun5162/assay/commit/8fb239b3b2c07f6452f8bb356eaf5510b86af945))
* **gate:** mutants.toml 数组缩进改回 2 空格，主干 just check 恢复 ([b199cc4](https://github.com/qiaopengjun5162/assay/commit/b199cc417334336279a0391791ac8b4e2cb0501b))
* **gate:** mutants.toml 缩进改回 2 空格，主干 just check 恢复 ([59c0a9f](https://github.com/qiaopengjun5162/assay/commit/59c0a9fb375b71120f93a34d33208187b905aa2b))
* **gates:** gate-negative 的互斥锁在链接工作树里永远等不到 ([8a91e37](https://github.com/qiaopengjun5162/assay/commit/8a91e377e404889e413aaf2669115e13d54d309c))
* **gates:** gate-negative 的互斥锁在链接工作树里永远等不到 ([5c2c1b9](https://github.com/qiaopengjun5162/assay/commit/5c2c1b9eb6b3eb9d5249ac2bc8fb1273acbbdb2d))
* **gates:** Justfile 两种拼写都试，别让 Linux CI 上配方集合变空 ([f913dee](https://github.com/qiaopengjun5162/assay/commit/f913dee7a63a70cfc9ca9c467ddfb9176d4f023c))
* **gates:** 三条门禁的预算从 10s 抬到 150s，按实测而不是手感 ([487906b](https://github.com/qiaopengjun5162/assay/commit/487906bdf0ca0d886c63d2ec13570d588fe1b912))
* **gates:** 三条门禁的预算按实测校准（10s → 150s）+ 一条环境排障经验 ([a4c6884](https://github.com/qiaopengjun5162/assay/commit/a4c6884fbe4ef6a9cd4dfc5739c33218f2088b0f))
* **gates:** 负向用例的标注样本跟着改，样本造不出来时立刻停 ([d536a42](https://github.com/qiaopengjun5162/assay/commit/d536a422e8b0c80d6d23e61059a02123d3b6935d))
* **gate:** 主干 push 不再跳过 CI，并清掉 6 条过期白名单与 1 条假超时 ([337c716](https://github.com/qiaopengjun5162/assay/commit/337c716d1a2e3a18cc86fc7ecc3267031fd555d2))
* **gate:** 修回 mutants.toml 的数组缩进与注释漂移 ([9fb2afa](https://github.com/qiaopengjun5162/assay/commit/9fb2afa9f89d1601506b257370c836162bcf267b))
* **gate:** 取 PR 状态遇到 GraphQL EOF 时重试三次 ([19bc3cf](https://github.com/qiaopengjun5162/assay/commit/19bc3cfb0e1647205b9bf399d2187b3164233750))
* **gate:** 文档计数分两段验，CI 不再因为「没有 dist」整条红着 ([ffb8db0](https://github.com/qiaopengjun5162/assay/commit/ffb8db088075cc9fbf34147cfc50133929141855))
* **gate:** 架构门禁忽略嵌套 worktree 的独立 checkout ([#271](https://github.com/qiaopengjun5162/assay/issues/271)) ([5aa3ad8](https://github.com/qiaopengjun5162/assay/commit/5aa3ad8ac6581cfaf10aef4a121189d9195d3f5b))
* **gate:** 让主干门禁恢复——drift 白名单条目 + 任务图生成块 ([0fa55ff](https://github.com/qiaopengjun5162/assay/commit/0fa55ff641eec954692c5fe0f8cf7cabe5770fbb))
* **just:** smoke 报告改用本批证据并加哈希闭环 ([#264](https://github.com/qiaopengjun5162/assay/issues/264)) ([5aad4fa](https://github.com/qiaopengjun5162/assay/commit/5aad4fa0a599e1c1ac0e233adea98511dddb043c))
* **mutants:** aigc 判定模块登记变异门禁并补漏洞反例 ([07e63f2](https://github.com/qiaopengjun5162/assay/commit/07e63f287eb2c01db0192b27ca4d1d7f16893144))
* **mutants:** drift 的「白名单已过期」是误判，恢复条目并补实测证据 ([8a80b78](https://github.com/qiaopengjun5162/assay/commit/8a80b7861e48313d8e4026da62fd23b8e1c6431f))
* **mutants:** 分片命令不再重复传 --jobs ([85b050d](https://github.com/qiaopengjun5162/assay/commit/85b050d5c03d99bb5a61b8c91c9a0f00df140061))
* **mutants:** 删掉 6 条过期白名单——[#195](https://github.com/qiaopengjun5162/assay/issues/195) 之后判定从没跑完过 ([670a20e](https://github.com/qiaopengjun5162/assay/commit/670a20eb127753099efc59913661897707c98728))
* **mutants:** 测试超时下限提到 90s，并删掉 drift 最后一条过期白名单 ([ce2fe4a](https://github.com/qiaopengjun5162/assay/commit/ce2fe4a8d5ffe727f15de9fe08dd0e35e176ec9d))
* **mutants:** 超时下限只留一处定义——删掉被覆盖的 minimum_test_timeout ([8dbd7b5](https://github.com/qiaopengjun5162/assay/commit/8dbd7b5b110a725abadcd1b9d4806622ca47be3e))
* **mutants:** 超时下限只留一处定义——删掉被覆盖的 minimum_test_timeout ([108eb80](https://github.com/qiaopengjun5162/assay/commit/108eb809abc1126ad53da48be6ff6f8acf240058))
* **mutants:** 超时下限收成一个常量，两个入口共用（补 D103） ([f743d3a](https://github.com/qiaopengjun5162/assay/commit/f743d3ad3df39004f2b67d735fb40ccea059625c))
* **mutants:** 超时下限收成一个常量，两个入口共用（补 D103） ([4ffba57](https://github.com/qiaopengjun5162/assay/commit/4ffba573f65569c455c4c40c9f3ba8a8b3dca876))
* **mutants:** 超时乘数 5 提到 10，止住同一份代码判定翻面 ([dac449c](https://github.com/qiaopengjun5162/assay/commit/dac449cf754fdddeed569b63373cd56906d1792c))
* **mutants:** 超时乘数 5 提到 10，止住同一份代码判定翻面 ([222b6e6](https://github.com/qiaopengjun5162/assay/commit/222b6e60f31a106c473f2c173a3f792309a13f24))
* **ops:** 给 weekly-history 自测 fixture 补 platform ([#183](https://github.com/qiaopengjun5162/assay/issues/183)) ([b3f885a](https://github.com/qiaopengjun5162/assay/commit/b3f885a9aa595fef931d2c4231161b495ace04cc))
* prove 不许静默产出 0 条定理还报 PASS ([00080df](https://github.com/qiaopengjun5162/assay/commit/00080df09f91833913195a804fd7d514c790188c))
* **redact:** 英文表头漏脱敏，规则升 pii-v2 ([b516fb7](https://github.com/qiaopengjun5162/assay/commit/b516fb7ba59f071cfd150cb60bba069c7d3d0495))
* **report:** 隐式标识块与下一节之间留空行 ([a4bc7e6](https://github.com/qiaopengjun5162/assay/commit/a4bc7e6a8ca567ce700858e1087668fbf5024cdf))
* **tasks:** 任务图生成块的源文件补上「口径已定」，主干 task-graph 恢复 ([c7d4aba](https://github.com/qiaopengjun5162/assay/commit/c7d4aba39af5be6cf206c83dfec0381724286645))
* **tasks:** 任务图生成块的源文件补上「口径已定」，主干 task-graph 恢复 ([c889ff2](https://github.com/qiaopengjun5162/assay/commit/c889ff236df4f4d252b64de8249f8b4fcae60f3f))
* **tasks:** 无可派单任务时不再生成空的 --packet 命令（修 MD038） ([888469e](https://github.com/qiaopengjun5162/assay/commit/888469e86292d929bfdea8f3c381487463ff879b))
* **tasks:** 补回 T075/T093 的结案理由，T003 的外部原因同步口径 ([e0a883b](https://github.com/qiaopengjun5162/assay/commit/e0a883b5575db549f840b51042042dac20f37455))
* **tasks:** 补回 T075/T093 的结案理由，T003 的外部原因同步口径 ([51107f6](https://github.com/qiaopengjun5162/assay/commit/51107f69b39f1944878f883dad4735664e6cab17))
* **test:** 变量名 `thm` 会被 typos 判成 `them` 的拼写错误 ([4afea82](https://github.com/qiaopengjun5162/assay/commit/4afea825378a23f645abc55f6c4761f3606ef538))
* **verify-live:** 取不到与缺失分开算——网络抖一下不再判成「站点不可信」 ([#247](https://github.com/qiaopengjun5162/assay/issues/247)) ([148ea8d](https://github.com/qiaopengjun5162/assay/commit/148ea8d99e66183ff1abe79e9b59db9c796e83e2))
* **web:** 0 不再标红，a11y 扫描等动画结束并忽略浏览器退出码 ([294a8b3](https://github.com/qiaopengjun5162/assay/commit/294a8b327f0e241e64be6d6a3215d68a13ee313a))
* **web:** W056 编译期引用补上三个方法，过 clippy 的 dead_code ([66ec1b1](https://github.com/qiaopengjun5162/assay/commit/66ec1b152123f3363eec0192664bc53e0bbdb881))
* **web:** 把 web-sys 的 features 数组缩进改回 2 空格 ([96bdcc4](https://github.com/qiaopengjun5162/assay/commit/96bdcc4c42a2052e3e9078b892b69dbeb94f5127))
* **web:** 无证明说明里的「榜单」改成「数据集目录」 ([2a13891](https://github.com/qiaopengjun5162/assay/commit/2a1389194995efafea3980ef64edc44d2a65d8eb))
* **web:** 次要文字对比度留足余量，让深色卡片在 CI 渲染下也过 AA ([a26e75a](https://github.com/qiaopengjun5162/assay/commit/a26e75a6c9181a5a9c219b41e04d17758bb22999))
* **web:** 深色次要文字对比度 4.42 提到 5.6，过 a11y ([bd75446](https://github.com/qiaopengjun5162/assay/commit/bd75446cb1452fb374a5e764bbc289383fcdd9f3))
* **web:** 行换成表格行后，把走查与就绪标记改回按类名 ([383d50d](https://github.com/qiaopengjun5162/assay/commit/383d50dcd06d9e90d77586fc7488200576b14701))
* **web:** 通栏出血不再用 100vw，改用墨迹溢出 ([91fcfaf](https://github.com/qiaopengjun5162/assay/commit/91fcfaf6bf753b9dc167d44442ff5482892a651e))
* **web:** 重算徽标只说「哈希一致」，文案收成一份常量（T043） ([e53ed13](https://github.com/qiaopengjun5162/assay/commit/e53ed133c23d36161e6c87ac1c6aceb3b5973c7b))
* 历史串批改用「源身份」判定，不再拿条数猜（D95） ([0ffdd62](https://github.com/qiaopengjun5162/assay/commit/0ffdd6267630b8ec3bad6f7fcdf7a901f461b38f))
* 历史日志不再串批——默认路径跟着批次目录，嵌入前再比一次量级（D94 续） ([393cb2d](https://github.com/qiaopengjun5162/assay/commit/393cb2d113ba92f2750e67d01701fe21c7d8b593))
* 对外口径统一、产物来源纠错与依据链校准 ([cecfd9e](https://github.com/qiaopengjun5162/assay/commit/cecfd9eee3f3654855d8cb4f73170b4b5572c76d))
* 缺数据不许印成 0；门禁标记回到与 DOM 同源（D92 D93） ([5189e3b](https://github.com/qiaopengjun5162/assay/commit/5189e3b1c2ff67f2629096f7f7b990ee4266766c))
* 详情页不再给「没测」打满分；产物不再替数据认平台（D93 第二批 / D94） ([8d522d6](https://github.com/qiaopengjun5162/assay/commit/8d522d69888b64be955104024931ea3e25826b62))
* 负数滞后不再印成「-13 天」，并把基准日偏差记成已知风险（D93 续） ([88ed57e](https://github.com/qiaopengjun5162/assay/commit/88ed57ed9836a81a19fa533e5710128c4fa1aa3b))


### Performance

* **web:** wasm 体积降两成，单开一档 opt-level = "z"（W086） ([0189a69](https://github.com/qiaopengjun5162/assay/commit/0189a696157f247ea32049c790237c2ca5b1abcb))
* **web:** wasm 体积降两成，单开一档 opt-level = "z"（W086） ([08c2e7e](https://github.com/qiaopengjun5162/assay/commit/08c2e7e4153fa9731c2540dac1692201447ab97e))


### Refactoring

* **aggregate:** 榜单头三行由一处生成；下载日期改取 run.json 的 capturedAt ([10a180f](https://github.com/qiaopengjun5162/assay/commit/10a180f73185547d23f34950617093544a6edbd1))
* **api:** 对外错误收敛成 5 个固定码，提取器原文不再外泄 ([67b40ce](https://github.com/qiaopengjun5162/assay/commit/67b40ce0cf945d150fafa70b92b369e268c9cb89))
* **core:** 历史取舍走返回值，警告文案可以被断言 ([7bfddb3](https://github.com/qiaopengjun5162/assay/commit/7bfddb3385df95d10eeb052599490d969e3ff88e))
* **export:** 历史过滤拆成「判定 + 打印」，让丢了几条能被断言 ([fe0022f](https://github.com/qiaopengjun5162/assay/commit/fe0022f89e1636aee6e89c617e0567b0d254e013))
* **rules:** 停更只在 core 判一次，前端读布尔值（D66） ([dc45f88](https://github.com/qiaopengjun5162/assay/commit/dc45f889eb54de341c5d01c426e46000d0f2e16e))
* **source:** 移除深圳适配器，第二平台统一走赛事接口 hzdata ([d4b415e](https://github.com/qiaopengjun5162/assay/commit/d4b415e5c29dfc9e5bf07113be49145a171519f5))
* **source:** 移除深圳适配器，第二平台统一走赛事接口 hzdata ([3ddf6dd](https://github.com/qiaopengjun5162/assay/commit/3ddf6dd527885d07f5e35cf620efe68d89253a94))
* **web:** URL 编解码与千分位搬出 shell.rs（W004） ([c3eb378](https://github.com/qiaopengjun5162/assay/commit/c3eb37836de7b5856d9d462b9e302224cc2b79bf))
* **web:** URL 编解码与千分位搬出 shell.rs（W004） ([0d75058](https://github.com/qiaopengjun5162/assay/commit/0d75058bf1a3d74f30531ca722a67833ca172939))
* **web:** W005 业务层不再直接摸 web_sys，全走 platform 的具名函数 ([482a25b](https://github.com/qiaopengjun5162/assay/commit/482a25be2995607ed4708323cb745583af3a0122))
* **web:** W016 骨架组件化——页头/状态行/页脚拆成命名组件 ([c9a9567](https://github.com/qiaopengjun5162/assay/commit/c9a956703bd5b73394a85564e7059e1f71d069bf))
* **web:** W068 交互四态收进一层，形状先于颜色 ([739b1e8](https://github.com/qiaopengjun5162/assay/commit/739b1e823199393556020cc1bebcdba2d2548f77))
* **web:** W075 AI 解读与证据区块文案搬进 copy::detail ([a9d111c](https://github.com/qiaopengjun5162/assay/commit/a9d111cd9f1afef5d6a9a1448096634bcd37d37e))
* **web:** W075 回执、骨架、分段控件文案搬进 copy ([36ea6dc](https://github.com/qiaopengjun5162/assay/commit/36ea6dc9be0283b4b472cba9894ddff20d65a880))
* **web:** W075 字段对照文案搬进 copy::detail_schema ([c6c354c](https://github.com/qiaopengjun5162/assay/commit/c6c354c370c5021e7de351af7c5737b92b46dda9))
* **web:** W075 数据表与分页条文案搬进 copy::table ([ebee82b](https://github.com/qiaopengjun5162/assay/commit/ebee82beffe3add8510aa7cc8a109b27bc105eed))
* **web:** W075 样例表文案搬进 copy::preview_table ([9b9b1cb](https://github.com/qiaopengjun5162/assay/commit/9b9b1cb54eb2c577074e773c3268f04d927d492b))
* **web:** W075 概览/规则/部门页文案搬进 copy::dashboard ([7625aed](https://github.com/qiaopengjun5162/assay/commit/7625aed0890f24f6a794575d5563e39e3b72358e))
* **web:** W075 目录首页文案搬进 copy::board ([e0dff6a](https://github.com/qiaopengjun5162/assay/commit/e0dff6a844f4904f6d363f61b22b379627d32356))
* **web:** W075 结论卡与空状态文案搬进 copy ([aeaf03f](https://github.com/qiaopengjun5162/assay/commit/aeaf03fa7ec9a69c00f2b827c4245f77e098aacc))
* **web:** W075 规则页文案搬进 copy::checks ([ce9991e](https://github.com/qiaopengjun5162/assay/commit/ce9991e71756093e69254e7531650bc6bc2a1220))
* **web:** W075 证据时间线文案搬进 copy::timeline ([6737d5e](https://github.com/qiaopengjun5162/assay/commit/6737d5ecb696f2d05d44dacf7e0cb5a130fa63b7))
* **web:** W075 证明互跳文案搬进 copy::proof_links ([4351f26](https://github.com/qiaopengjun5162/assay/commit/4351f26a524a5b432278c4524409f2ec4d972bae))
* **web:** W075 证明页文案搬进 copy::proof ([d771ed0](https://github.com/qiaopengjun5162/assay/commit/d771ed04642c8913338ef76f2aa7764ea5fc6a26))
* **web:** W075 详情页与证明索引文案搬进 copy::detail ([696d58c](https://github.com/qiaopengjun5162/assay/commit/696d58cf87208f7c58960abe9deae09fe1f70df3))
* **web:** W075 页脚文案搬进 copy::footer ([4c13fa4](https://github.com/qiaopengjun5162/assay/commit/4c13fa4760cee8a3ed22ef34b6cf815930dbacdf))
* **web:** W075 顶栏文案搬进 copy::topbar ([f906eb8](https://github.com/qiaopengjun5162/assay/commit/f906eb8ee531ce442376bd31238934a55a8bf9ef))
* **web:** 判定规则与部门页的面包屑接到组件，收口最后一处文本分隔符 ([f26b016](https://github.com/qiaopengjun5162/assay/commit/f26b016b51ce16e77c4162b49e823f63beba23e7))
* **web:** 前端拆分第一波——样式 64 文件 + 分层骨架 + 视图归位 ([e1f0597](https://github.com/qiaopengjun5162/assay/commit/e1f05976a010376cca85f6e125afbf1e533c84d4))
* **web:** 建出分层模块骨架，三个视图搬进 views ([f796314](https://github.com/qiaopengjun5162/assay/commit/f796314c1d6ca1aca2905618ab1e14c6b9d2e8e5))
* **web:** 样式表拆成 64 个所有权文件，入口只留 [@import](https://github.com/import) ([20bc6af](https://github.com/qiaopengjun5162/assay/commit/20bc6afacdd6a7bd036e3d357a0035d23e89a44c))
* 抽 parallel_fill 统一四处并行收集骨架 ([#162](https://github.com/qiaopengjun5162/assay/issues/162)) ([ce86eb4](https://github.com/qiaopengjun5162/assay/commit/ce86eb48bcf4ebcf708f2f03377f3a1bea64c58f))
* 抽 raw_table 统一两源的存证快照编解码 ([47db99c](https://github.com/qiaopengjun5162/assay/commit/47db99c6e3181961077f9a37a2d7789ec79a9a7c))
* 抽 raw_table 统一两源的存证快照编解码 ([2dc0313](https://github.com/qiaopengjun5162/assay/commit/2dc03133cf216c08d22f0ba301296588157ab3ca))


### Reverts

* **typos:** 撤销 thm 白名单——同一行已由 [#246](https://github.com/qiaopengjun5162/assay/issues/246) / [#248](https://github.com/qiaopengjun5162/assay/issues/248) / [#249](https://github.com/qiaopengjun5162/assay/issues/249) 处理，避免重复补丁 ([22c29f0](https://github.com/qiaopengjun5162/assay/commit/22c29f0bde958663836cab3df758103085079dab))

## [0.2.20](https://github.com/qiaopengjun5162/assay/compare/v0.2.19...v0.2.20) (2026-12-06)


### Features

* **a11y:** 无障碍扫描加负向自测，折线图标记为装饰（T045） ([1240412](https://github.com/qiaopengjun5162/assay/commit/1240412a6ac388412ec3b90909dd7b66f8cce5d0))
* AI 解读评测台，复用生产同一把尺子离线重判 ([#161](https://github.com/qiaopengjun5162/assay/issues/161)) ([5efd5fe](https://github.com/qiaopengjun5162/assay/commit/5efd5fe9faf8eb731c57256e90cefa50e74119af))
* **aigc:** 生成合成内容的隐式标识 ([26bd31c](https://github.com/qiaopengjun5162/assay/commit/26bd31c81d6b6c74f5e5a4e9001a2653c16ee7e2))
* **audit:** run.json 记全「怎么跑出来的」——版本、commit、规则指纹、参数 ([fb705b8](https://github.com/qiaopengjun5162/assay/commit/fb705b8989c73b86d387441e0358bb8019648208))
* **audit:** 声明优先级写死一处——目录 &gt; 详情 &gt; 样例表头 ([ec5a607](https://github.com/qiaopengjun5162/assay/commit/ec5a607746f9cdd6ca90d813be6baabbca12292f))
* **audit:** 失败分三类计数（网络 / 形状 / 空），任一 &gt;0 退出码非 0 ([da5a01c](https://github.com/qiaopengjun5162/assay/commit/da5a01c4c78aa2fea919a78c49776ee77d4bec2b))
* **audit:** 目录快照带 schema，读不出的形状不再当空表（D69） ([3949033](https://github.com/qiaopengjun5162/assay/commit/3949033bd6b68560b1541aa313a60e573f268b71))
* **audit:** 续跑按 ID 跳过，且只许续同一批 ([c400020](https://github.com/qiaopengjun5162/assay/commit/c4000207ea57b0443e2ccce9ee584dc181638a80))
* **bench:** 加本地可选性能基准，不进 CI 门禁 ([#157](https://github.com/qiaopengjun5162/assay/issues/157)) ([a1e2900](https://github.com/qiaopengjun5162/assay/commit/a1e29008405d4726d98a1876c36079a493fc6cd7))
* **bundle:** 发布产物加内容清单，门禁从单向变双向闭包 ([#116](https://github.com/qiaopengjun5162/assay/issues/116)) ([1f79d4c](https://github.com/qiaopengjun5162/assay/commit/1f79d4c377079fc0dd358f2b6f997aa6a6c76aee))
* **charts:** 历史曲线的三条指标线抽出并钉住两点/单点/空数据（T076） ([6f4da93](https://github.com/qiaopengjun5162/assay/commit/6f4da935b6f677dde68a182c92b31f8aaf2e6348))
* check 增 --prove，一条命令直出可打包审计包 ([7e7a3a6](https://github.com/qiaopengjun5162/assay/commit/7e7a3a6b142d88c3c372bc417d7d29985b39230e))
* **cli:** --id-file 批量单取——空文件不许当「没限定」 ([537f6f1](https://github.com/qiaopengjun5162/assay/commit/537f6f1e3ceea8868e66f4112da76c86c18c20b6))
* **cli:** `--source sz:` 接上深圳目录，appKey 只走环境变量 ([6235efd](https://github.com/qiaopengjun5162/assay/commit/6235efdd794cee2baa9439ac8a4ceba28ec8f1f3))
* **cli:** assay doctor —— 拿到一批产物，先回答「缺什么、能不能复核」 ([c9be7c2](https://github.com/qiaopengjun5162/assay/commit/c9be7c20b8dc5e2a2063c459f192b2e0c3d11689))
* **cli:** assay kit——第三方复算最小包（T091） ([63a3914](https://github.com/qiaopengjun5162/assay/commit/63a3914b4fb980453932fda0cd2c0c463be26a77))
* **cli:** check --json 输出单个文档，每阶段一条事件 ([43708a1](https://github.com/qiaopengjun5162/assay/commit/43708a1f73907e10ef4e8f773ef77f366d7a8b19))
* **cli:** shell 补全从命令定义生成，不另抄一份子命令表 ([4a15d57](https://github.com/qiaopengjun5162/assay/commit/4a15d57eb7a371ef32b9c5e2754e238ebf426fce))
* **cli:** verify-evidence --json —— 一个文档交代生死，退出码与文本模式同义 ([e45bd6c](https://github.com/qiaopengjun5162/assay/commit/e45bd6cd3bae941b1881f2e9f9513c0b8f859693))
* **cli:** 退出码语义表进 --help 与用户指南，三类各有真实触发用例 ([b609809](https://github.com/qiaopengjun5162/assay/commit/b609809249363a960a67cf09060961998dc5926b))
* **core:** 加预置规则集，用 checks --ruleset 选择 ([#159](https://github.com/qiaopengjun5162/assay/issues/159)) ([a88a799](https://github.com/qiaopengjun5162/assay/commit/a88a79954ef0013eb52bf93f70953f68958ebcf8))
* **core:** 支持 --source news: 直接读 qunmind 新闻条目 ([#75](https://github.com/qiaopengjun5162/assay/issues/75)) ([d9a22c1](https://github.com/qiaopengjun5162/assay/commit/d9a22c11420b95a5a5e88b56ab6b20795d9f7d96))
* **core:** 规则集变更影响面 compare_rulesets，带 7 项单测（T098） ([9fbb0b7](https://github.com/qiaopengjun5162/assay/commit/9fbb0b7a76813a45329c88cb81f4c46897da3fa9))
* **core:** 规则集变更影响面 compare_rulesets，带 7 项单测（T098） ([60b845e](https://github.com/qiaopengjun5162/assay/commit/60b845e42c79ab2d881506676eee0299c95afcdd))
* **core:** 通用数据源适配器与复用演示 ([#62](https://github.com/qiaopengjun5162/assay/issues/62)) ([c222e8c](https://github.com/qiaopengjun5162/assay/commit/c222e8c528c78ae2bf48290bbd1d1724518d3d84))
* **core:** 逾期判定改三态，并让周期阈值挂在语义上（T003） ([5dc1865](https://github.com/qiaopengjun5162/assay/commit/5dc1865d1bb9a3493faa276d45d71b8f774afc96))
* **delivery:** 审计包自验三层——对方手里那个包第一次真的被验过 ([d1c25b6](https://github.com/qiaopengjun5162/assay/commit/d1c25b6973edd5a2be25bfc19b541697e2e8c8a8))
* **demo:** 新增路演当场体检脚本并接入动线 ([#96](https://github.com/qiaopengjun5162/assay/issues/96)) ([04268f4](https://github.com/qiaopengjun5162/assay/commit/04268f4d4dd3599dc3ff3741f3edd99969c2590a))
* **diff:** 两份产物逐字段对照，只说「变没变」不说「谁对」 ([f388282](https://github.com/qiaopengjun5162/assay/commit/f38828208f4ffe9ad322379bacec9af90f2864d6))
* **docs:** 决策索引由正文生成，跳号只能保留并解释 ([eb79f4d](https://github.com/qiaopengjun5162/assay/commit/eb79f4d91caef011f7d1a89f54dd5c9d114d50b0))
* **docs:** 文档里的产物计数接上审计包，手抄数字从此会红 ([40c895d](https://github.com/qiaopengjun5162/assay/commit/40c895d655d9aa529056304020e79c42e0a6f536))
* **evidence:** 同响应只存一份——两个名字共用一个 inode，索引记 sameBytes ([c172100](https://github.com/qiaopengjun5162/assay/commit/c1721009057a1b4f12d0411bf05423d15f79be67))
* **evidence:** 封条带算法版本，认不出的版本报错而不是退回 v1（D67） ([7ba40a8](https://github.com/qiaopengjun5162/assay/commit/7ba40a89709aaa2692fd1e0ed62f138c77108838))
* **evidence:** 每条证据交代三样——从哪来、什么时候、取了哪一段 ([74e1156](https://github.com/qiaopengjun5162/assay/commit/74e1156dea15cf9a28ce4f832f1d7c2624f50258))
* **facts:** 深圳目录适配器——匿名枚举 2,781 条，逐条体检显式拒绝 ([a1f24a3](https://github.com/qiaopengjun5162/assay/commit/a1f24a35ee9d53ef410343e6aa2a1768a80f2bc4))
* **facts:** 适配器契约测试套件 + 存证字节同源验证 + README 命令实跑门禁 ([dbac412](https://github.com/qiaopengjun5162/assay/commit/dbac4125a0dfbe67c480a3069acf139c7257e52d))
* **gates:** check-proofs 传目录时按 proofs/index.json 逐片校验并汇总 ([6e77a3b](https://github.com/qiaopengjun5162/assay/commit/6e77a3b37ffc42b1657a3fb3935296edc2add930))
* **gates:** doctest 门禁数条数，0 条示例的「通过」比没有更坏 ([dc38416](https://github.com/qiaopengjun5162/assay/commit/dc384163949130fa0d036b4b354db57e32ef05e1))
* **gates:** just check 逐项计时与时长预算（T065） ([bfb8a01](https://github.com/qiaopengjun5162/assay/commit/bfb8a014d71227ab8d71e82ea077b1e7f08fd14f))
* **gates:** 不变量逐条挂到门禁上，补 proof ⊆ 证据与指纹断言 ([#111](https://github.com/qiaopengjun5162/assay/issues/111)) ([b2d209c](https://github.com/qiaopengjun5162/assay/commit/b2d209caec62ac2a912ed673a2ab13cc0cc83799))
* **gates:** 交付前逐条点真实入口，自动化全绿不再等于按钮有用 ([#118](https://github.com/qiaopengjun5162/assay/issues/118)) ([432e3da](https://github.com/qiaopengjun5162/assay/commit/432e3da9c14529bcd5c88e3513d078e4c9b60b48))
* **gates:** 变异测试 + 架构边界 ([#113](https://github.com/qiaopengjun5162/assay/issues/113)) ([e17a4b9](https://github.com/qiaopengjun5162/assay/commit/e17a4b9189162aaa0c9e8de2ea867c1c46235ccd))
* **gates:** 新增 check-pr-target —— PR 的 base 必须是开发主干 ([25d55c0](https://github.com/qiaopengjun5162/assay/commit/25d55c04c7a93e8dee9e7e06455f184a010ae35f))
* **gates:** 本地跨平台子集 check-local（T067） ([cac373b](https://github.com/qiaopengjun5162/assay/commit/cac373bcb3a34a6010fd56cc7846984206657122))
* **gates:** 篡改演示不再绑死定理名 + 覆盖率按 crate 分档 + 390px 窄屏回归 ([c04ea8f](https://github.com/qiaopengjun5162/assay/commit/c04ea8fcaaa8f82f55f26c65264d1020ea31d2a3))
* **gate:** 提交材料的每个数字都自带出处，能机核的当场机核 ([b5c4a16](https://github.com/qiaopengjun5162/assay/commit/b5c4a1677c672e7ff505522f28868b8af54ab25d))
* **model:** items.jsonl 字段顺序钉死，只能追加到末尾 ([25d6793](https://github.com/qiaopengjun5162/assay/commit/25d67931bc0622682fc8faa50552ae517adeaaf8))
* **ops:** wasm 断网构建——把代理指到死端口，让「不联网」变成可证的事 ([79ed18d](https://github.com/qiaopengjun5162/assay/commit/79ed18d49b9773dd6aa583c4b0ba65a408a154ef))
* **ops:** 断网全链演练，先证明「断网」真的是断的 ([68764ee](https://github.com/qiaopengjun5162/assay/commit/68764ee4e152981324e7b8c7670c891bd369c622))
* **pack:** 审计包可选 detached 签名；不签就在包内明写「未签发」 ([248fa01](https://github.com/qiaopengjun5162/assay/commit/248fa01ffd770dc00559de4b3b3cea7d70bb96a0))
* **pack:** 审计包能被重算，不只是被验哈希；顺手拦下混源 ([df04b18](https://github.com/qiaopengjun5162/assay/commit/df04b18b6c7a053ab73c6d951ee721de4894d271))
* **proof:** 按数据集分片输出，合并入口仍是 TopProofs.lean ([7587c1b](https://github.com/qiaopengjun5162/assay/commit/7587c1b1862c24214a59de4f7d6e6b48cb9ca542))
* **proof:** 没进证明的条目也记账，四格之和必须等于全量 ([c32ecba](https://github.com/qiaopengjun5162/assay/commit/c32ecba494a681abd0abd3ddaf98ff57c0a10867))
* **report:** 整批声明全来自样例表头时，产物自己说「没得比」 ([c58f2c7](https://github.com/qiaopengjun5162/assay/commit/c58f2c768e73c1d254490c9b806b794e0b031f7b))
* **rules:** 规则的 Lean 规格与实现逐组合对账，并进 CI ([eb14929](https://github.com/qiaopengjun5162/assay/commit/eb149292c8726f313d63e8395ef2344be2cded2b))
* **rules:** 规则的 Lean 规格与逐组合对账（T016 T017 T018） ([fa7a156](https://github.com/qiaopengjun5162/assay/commit/fa7a156e0ec8f01719de91dcd15eb723461cdaa4))
* **rules:** 部门前缀抽纯函数（十万组新旧对比）+ summary 结构版本化 + unsafe 登记表 ([20ce3b4](https://github.com/qiaopengjun5162/assay/commit/20ce3b47f43f06e501db27908d0044cce253643f))
* **scripts:** news-check.sh，一条命令跑完公众号日报体检 ([#80](https://github.com/qiaopengjun5162/assay/issues/80)) ([783b7c8](https://github.com/qiaopengjun5162/assay/commit/783b7c8e4abff5d7316eb54e4f96e9c31bb33b0e))
* **scripts:** 加发报门禁三档，体检脚本支持 --export --gate 一条龙 ([#82](https://github.com/qiaopengjun5162/assay/issues/82)) ([9fb2f19](https://github.com/qiaopengjun5162/assay/commit/9fb2f1940b9ef1085b08fdebce13716b5edb575c))
* **scripts:** 周报 history 追加脚本，幂等与失败退出码带自测（T075） ([14b09b8](https://github.com/qiaopengjun5162/assay/commit/14b09b849f14c515d9712e97143fa9faec1bafce))
* **scripts:** 周报 history 追加脚本，幂等与失败退出码带自测（T075） ([b951053](https://github.com/qiaopengjun5162/assay/commit/b95105388c7f6fc538d263a6733590622b5c8ba6))
* **scripts:** 提交前判重，拦住「主干已经有了」的重复提交 ([690b5ae](https://github.com/qiaopengjun5162/assay/commit/690b5aedeaf3126731099e24020c59c14b401ee6))
* **scripts:** 提交前判重，拦住「主干已经有了」的重复提交 ([f986066](https://github.com/qiaopengjun5162/assay/commit/f9860664dd4e73a3070b7fdc681a35523398b183))
* **site:** 七视图路由逐条断言 + 空/失败/越界三态不说假话 ([e833bcb](https://github.com/qiaopengjun5162/assay/commit/e833bcb3b2189f86eccb60f4ddfaf197aa20d550))
* **sz:** 深圳全量目录跑通，沿途四类假绿逐个收口（D92 D93 D94） ([06e4904](https://github.com/qiaopengjun5162/assay/commit/06e490443dc9263fd5fdf2d692533f5094b9fc63))
* **sz:** 深圳目录适配器与两条口径决策（D90 D91） ([b5d7ea6](https://github.com/qiaopengjun5162/assay/commit/b5d7ea6dc7d1b006740a6edae5249943350dc5ff))
* **sz:** 深圳目录适配器接线，斜杠与 HTML 两个坑写进测试（T001 T002） ([1859c48](https://github.com/qiaopengjun5162/assay/commit/1859c486280326f03a39701d481263420d8e40cd))
* **tasks:** 「此刻就能开工」——波次是拓扑分层，不等于现在就能做 ([0d3f756](https://github.com/qiaopengjun5162/assay/commit/0d3f756ac3fbaff9e853d1b9ad79d8b51f5a3dc3))
* **tasks:** 剩余工作量单独成表；--wave 只派未完成的 ([2013b44](https://github.com/qiaopengjun5162/assay/commit/2013b44aad88dd335c2eb2cdca44a08e93fd76d9))
* **verify-reports:** --json 出单文档，两种模式的结论必须一致 ([8056e31](https://github.com/qiaopengjun5162/assay/commit/8056e3105be32c5df7f9bbd40a9a989aa82b93cb))
* **web:** W007 前端分层门禁（views/web_sys、纯函数层/Leptos、ui/views） ([#254](https://github.com/qiaopengjun5162/assay/issues/254)) ([ce98439](https://github.com/qiaopengjun5162/assay/commit/ce98439b63946566505a868e58c72533eeab554f))
* **web:** W008 色彩令牌单一来源门禁 ([#252](https://github.com/qiaopengjun5162/assay/issues/252)) ([918b3d5](https://github.com/qiaopengjun5162/assay/commit/918b3d52b4d8cee7104ad9ee7a5c6999f1580cd9))
* **web:** W009 排版尺度与中文行高门禁 ([#255](https://github.com/qiaopengjun5162/assay/issues/255)) ([1fcb7ec](https://github.com/qiaopengjun5162/assay/commit/1fcb7ec564bf569510271dbe1c1834cc2450321c))
* **web:** W010 间距与栅格门禁 ([#257](https://github.com/qiaopengjun5162/assay/issues/257)) ([e5c6451](https://github.com/qiaopengjun5162/assay/commit/e5c6451536b989d2f72b069719f9958798fc4b08))
* **web:** W011 动效令牌单一来源门禁 ([#256](https://github.com/qiaopengjun5162/assay/issues/256)) ([c03612f](https://github.com/qiaopengjun5162/assay/commit/c03612fa9f8404b3692170e49156d3621b982344))
* **web:** W012 层级与阴影四级门禁 ([#258](https://github.com/qiaopengjun5162/assay/issues/258)) ([8bb2d17](https://github.com/qiaopengjun5162/assay/commit/8bb2d17acd2d348170b64b496098a3e9a7ff01da))
* **web:** W014 字体回退链与零外链门禁 ([#261](https://github.com/qiaopengjun5162/assay/issues/261)) ([80fe98a](https://github.com/qiaopengjun5162/assay/commit/80fe98a04e71303405725076e6f1526db94b5ee7))
* **web:** W020 阅读节奏与栏宽门禁 ([#259](https://github.com/qiaopengjun5162/assay/issues/259)) ([7e03f81](https://github.com/qiaopengjun5162/assay/commit/7e03f81bed9a222ebbeea96428b78b7e984af7d8))
* **web:** W040 结论卡只下两种判断 ([#273](https://github.com/qiaopengjun5162/assay/issues/273)) ([fc9bee9](https://github.com/qiaopengjun5162/assay/commit/fc9bee94f42a6d2918d10641a829a07a56cb60cd))
* **web:** W046 证明与数据互跳 ([#281](https://github.com/qiaopengjun5162/assay/issues/281)) ([ec5f8f1](https://github.com/qiaopengjun5162/assay/commit/ec5f8f1c0934f72ee4f1a5dba0bb7594e8e618bf))
* **web:** W047 AI 解读边界标注常量化 ([#263](https://github.com/qiaopengjun5162/assay/issues/263)) ([6c58bcc](https://github.com/qiaopengjun5162/assay/commit/6c58bcc23c767df9ba43c57fdda1ca01ec4f1ef2))
* **web:** W062 色盲安全色板门禁 ([#267](https://github.com/qiaopengjun5162/assay/issues/267)) ([b8c4bf1](https://github.com/qiaopengjun5162/assay/commit/b8c4bf10fba1f82d4b7ce83d463cb475863cffbe))
* **web:** W070 章节滚动导航 ([#275](https://github.com/qiaopengjun5162/assay/issues/275)) ([292cd5f](https://github.com/qiaopengjun5162/assay/commit/292cd5f9b0a27024cb0e7bfad0f4446c1d17a268))
* **web:** W076 数字与日期格式化收口 ([#260](https://github.com/qiaopengjun5162/assay/issues/260)) ([7a31d5d](https://github.com/qiaopengjun5162/assay/commit/7a31d5d5bac4ec82283fc5431bfec286b35103ca))
* **web:** W077 文本截断按字素簇 ([#269](https://github.com/qiaopengjun5162/assay/issues/269)) ([3dd01e6](https://github.com/qiaopengjun5162/assay/commit/3dd01e6a5c51197cc368719ab47f509df8e807ed))
* **web:** W084 阈值口径保持单点 ([#277](https://github.com/qiaopengjun5162/assay/issues/277)) ([21feab0](https://github.com/qiaopengjun5162/assay/commit/21feab06b35709aedeabc02e503038b70000fd10))
* **web:** 仪表层视觉 + 次要文字对比度按最坏背景算余量 ([397f9ce](https://github.com/qiaopengjun5162/assay/commit/397f9cec3182de92ed00f39f17bd8e0cedde7a06))
* **web:** 判定规则页加边界声明，网页可见不声称的四条 ([#151](https://github.com/qiaopengjun5162/assay/issues/151)) ([c443bdb](https://github.com/qiaopengjun5162/assay/commit/c443bdb7e1ce9e83f0aa91fc04d85ceb1fb7c1f0))
* **web:** 前端换成近黑仪器台 + DESIGN.md ([19222fc](https://github.com/qiaopengjun5162/assay/commit/19222fc9b5f3afb2e2db917bd65556197c89df3d))
* **web:** 前端换成近黑仪器台，并落一份 DESIGN.md 作唯一依据 ([3227966](https://github.com/qiaopengjun5162/assay/commit/32279667b6df7f578e0b344a63ff88030ba745c9))
* **web:** 加一层「仪表」视觉——状态行、扫描线、雷达环、取景框、流动的数字 ([6115b44](https://github.com/qiaopengjun5162/assay/commit/6115b44bea45dc51b245a84c52e8a2aa184a8dc0))
* **web:** 加四张概览图并补用户使用指南 ([#94](https://github.com/qiaopengjun5162/assay/issues/94)) ([7f01091](https://github.com/qiaopengjun5162/assay/commit/7f010910c828302fc20675b922193f6b34d14f06))
* **web:** 加强深色主题的数据感，并校准三项外部依赖的口径 ([ab8b4ae](https://github.com/qiaopengjun5162/assay/commit/ab8b4aefd415517f1ab0064f1fdfd10d1634d228))
* **web:** 搜索命中高亮（W030） ([#274](https://github.com/qiaopengjun5162/assay/issues/274)) ([5b177ba](https://github.com/qiaopengjun5162/assay/commit/5b177bae7cf864074f79aac6bf0534224bb240ed))
* **web:** 搜索按命中字段排序（W029） ([#253](https://github.com/qiaopengjun5162/assay/issues/253)) ([776b55d](https://github.com/qiaopengjun5162/assay/commit/776b55d51d5b0798eabc40dba3f9da7d374e8937))
* **web:** 搜索换成倒排索引（W028） ([4288857](https://github.com/qiaopengjun5162/assay/commit/42888577b3bda677096f55b6bddfebd6b1d372e2))
* **web:** 搜索换成倒排索引（W028） ([2ed1238](https://github.com/qiaopengjun5162/assay/commit/2ed1238d6d5d695ee92508044250f2b015b80aa2))
* **web:** 桌面布局几何基线门禁——改坏一处 padding 当场判红（W006） ([bde4290](https://github.com/qiaopengjun5162/assay/commit/bde4290e1f1f08003436e1814423873a597bd1ab))
* **web:** 榜单分页，一页 25 条且页码能带过详情页 ([#114](https://github.com/qiaopengjun5162/assay/issues/114)) ([0e5314e](https://github.com/qiaopengjun5162/assay/commit/0e5314e91707cd2fa04e844c2117a6bfec0353e9))
* **web:** 榜单标签跳到对应规则条目（T049） ([e18345f](https://github.com/qiaopengjun5162/assay/commit/e18345f2fffb24fcff6574aedce51d20ee1bf1e4))
* **web:** 深色主题与数据动效，补上 W011/W013 的视觉层 ([4d16890](https://github.com/qiaopengjun5162/assay/commit/4d168901746a262b854e4f870395bae3ebfde77f))
* **web:** 深色主题与数据动效，补上 W011/W013 的视觉层 ([db84306](https://github.com/qiaopengjun5162/assay/commit/db843063f85e96ce0073bf50709ae80ca0e239ac))
* **web:** 视觉重做：令牌层、深色首屏带与横向条形图 ([4d74102](https://github.com/qiaopengjun5162/assay/commit/4d7410217434e72305005fbd2df521a50c9cf84c))
* **web:** 视觉重做：令牌层、深色首屏带与横向条形图 ([fde35ea](https://github.com/qiaopengjun5162/assay/commit/fde35ea8cf4ed8a8d524dda2505b3e0a55bebb61))
* **web:** 筛选与排序也进地址栏，返回时不再丢 ([#128](https://github.com/qiaopengjun5162/assay/issues/128)) ([b933622](https://github.com/qiaopengjun5162/assay/commit/b9336223c5112eaa42ea70cf57523a021cee6cde))
* **web:** 组件层地基——内联图标、面包屑与文案字典（W015/W019/W074） ([0c49b92](https://github.com/qiaopengjun5162/assay/commit/0c49b92095ffd953cb3e70dbecc15a1f6e06009c))
* **web:** 组件层地基——内联图标、面包屑与文案字典（W015/W019/W074） ([d0127a9](https://github.com/qiaopengjun5162/assay/commit/d0127a914c96c2e630546b375dfefc4c80681430))
* **web:** 网页支持载入自己的 data.json 看榜单 ([#108](https://github.com/qiaopengjun5162/assay/issues/108)) ([49d40cc](https://github.com/qiaopengjun5162/assay/commit/49d40ccb7a2d133a33ec9b130d2e952a34429b5a))
* **web:** 补全导航入口与首屏验证 CTA，降低术语负荷 ([#70](https://github.com/qiaopengjun5162/assay/issues/70)) ([bf622dc](https://github.com/qiaopengjun5162/assay/commit/bf622dcdc618c9d964e0887a3eabded417469214))
* **web:** 证明页显示 TopProofs.lean 里的真实定理（W045） ([36f6013](https://github.com/qiaopengjun5162/assay/commit/36f6013edd3c3236a62e12fd053205fe5c56d59f))
* **web:** 详情页说清「声明从哪来」；data.json 加了传输体积预算 ([1252d13](https://github.com/qiaopengjun5162/assay/commit/1252d135c43d2aba3c5517acbc95b9a777d82b4e))
* **web:** 详情页章节直链——把「证据包那一段」单独发出去（W022） ([9f7e3e6](https://github.com/qiaopengjun5162/assay/commit/9f7e3e63905f91ff8ab17ce4b41a7845c98c0823))
* **web:** 详情页章节直链、顶栏抽组件、页脚补复现命令、桌面几何基线门禁（W045/W017/W018/W022/W006） ([6ce6c31](https://github.com/qiaopengjun5162/assay/commit/6ce6c31fac078fa5bd1b470dace9e3f9b60a07fa))
* **web:** 载入校验把错误定位到字段（W082） ([#237](https://github.com/qiaopengjun5162/assay/issues/237)) ([ab40192](https://github.com/qiaopengjun5162/assay/commit/ab401924e11785234746507f33b10162c9ce8c5c))
* **web:** 部门索引与证明索引接分页，三处列表共用一套 pager ([#117](https://github.com/qiaopengjun5162/assay/issues/117)) ([ecf851e](https://github.com/qiaopengjun5162/assay/commit/ecf851efc64985455885be7b310d835f20459744))
* **web:** 页码写进地址栏，刷新和分享不再回到第 1 页 ([#127](https://github.com/qiaopengjun5162/assay/issues/127)) ([e52fa9d](https://github.com/qiaopengjun5162/assay/commit/e52fa9de128943e5bf4995cb90dde8678034e170))
* **web:** 顶栏抽成组件、页脚补口径与复现命令（W017/W018） ([22fc03c](https://github.com/qiaopengjun5162/assay/commit/22fc03c89779c984f25b4ab2103065fe843697d6))
* **web:** 首屏把「逾期」的分母摆出来，判不了不再读成没问题 ([131a45f](https://github.com/qiaopengjun5162/assay/commit/131a45f323b7de84455910281d5be66e83aa5b7f))
* **web:** 首屏显示「字段对照有效 N/总数」，缺计数就不渲染 ([626eefa](https://github.com/qiaopengjun5162/assay/commit/626eefaafdaef6b52028b16dbdd42d5e758b856b))
* **web:** 首页加新用户引导，说清网站是快照、工具才是体检仪 ([#145](https://github.com/qiaopengjun5162/assay/issues/145)) ([5debb03](https://github.com/qiaopengjun5162/assay/commit/5debb03c21653938cc853ac5e3bdcb2e7cfa4bd8))
* 把「做完」拆成 100 项可并行的任务图，并让图自己能被判死 ([cb0ad94](https://github.com/qiaopengjun5162/assay/commit/cb0ad94f767a4013fabe6abe70a58c2bc9a7e665))
* 接入赛事受限数据接口，CLI check 支持在线抽样 ([b8964c2](https://github.com/qiaopengjun5162/assay/commit/b8964c29e07f8ad0de9f5b8ff56ad5cdaf860b94))
* 新增 check 一键体检、规则判定抽纯与真实数据 fixture ([a597eb7](https://github.com/qiaopengjun5162/assay/commit/a597eb7ac3db0a0588882a5cb85b43b69e383293))
* 新增准入模式（应用层判断，默认关，进封条） ([1d90bab](https://github.com/qiaopengjun5162/assay/commit/1d90bab8e45dc130aa9d9ab8798666065ced8a72))
* 新增确权预检卡与合规自查表，逐项事实+留白并进封条 ([f1ba278](https://github.com/qiaopengjun5162/assay/commit/f1ba2781f44481de48ca34a3ff772333b3a97c7d))
* 第 1 波落地 8 项——显式续跑、声明来源枚举、参数矩阵、四条新门禁 ([58c9814](https://github.com/qiaopengjun5162/assay/commit/58c98142c8623433c21f1e147227ab25c2924839))
* 网页榜单改造为数据集目录，去排名/打分语义 ([0f26e50](https://github.com/qiaopengjun5162/assay/commit/0f26e506b326516d9ec9c708082fa48b0d9cdcb2))
* 补齐输入路径 C（按 ID 单取） ([a022e42](https://github.com/qiaopengjun5162/assay/commit/a022e42b59150df666c4a9c4bdc1f2ae53d0b6b5))
* 规则边界补正反用例、history 验幂等、pack 基准日只认产物 ([6b9d03e](https://github.com/qiaopengjun5162/assay/commit/6b9d03e164da569d8a5531ee30144d096f40ee72))
* 证据落盘前 PII 脱敏，哈希算脱敏后字节 ([8bf2c02](https://github.com/qiaopengjun5162/assay/commit/8bf2c02c62c92dff49f743575394c60d645ab1b8))
* 赛事字段基准接入判定链，schema 对照不再恒真 ([3c9fe22](https://github.com/qiaopengjun5162/assay/commit/3c9fe22eb2984c04952a3f536c3111e2569ae7ee))


### Bug Fixes

* --prove 与 --no-evidence 同用时直接报错，不静默跳过证明 ([76d1835](https://github.com/qiaopengjun5162/assay/commit/76d183538e145ff507c98931e15ae7555f94bb49))
* **audit:** 产物原子写——中断只会留下整批，不会留下重复行 ([07a6d31](https://github.com/qiaopengjun5162/assay/commit/07a6d31f9c26ce2c8f821cb86700fd1138707101))
* **audit:** 深圳探针补匿名统计并更正最久滞后天数 ([#53](https://github.com/qiaopengjun5162/assay/issues/53)) ([4e19e13](https://github.com/qiaopengjun5162/assay/commit/4e19e13cfd950e13cc44c47ad9cb2e32b189586a))
* **base-date:** 改口径——基准日属于批次，不属于仓库 ([1c9736f](https://github.com/qiaopengjun5162/assay/commit/1c9736fa14fef07f8783237851c29cfdb8882181))
* **base-date:** 改口径——基准日属于批次，不属于仓库 ([6a3bd7a](https://github.com/qiaopengjun5162/assay/commit/6a3bd7a707ebed2d23eef4509fce6861a75e728b))
* **ci:** 修 fmt 红与 checks.rs 两条未登记存活变异 ([aaf2a7c](https://github.com/qiaopengjun5162/assay/commit/aaf2a7c88209a6fbd1ccdddf3283803405a39787))
* **ci:** 修 ui-shots 窄屏门禁的第二处选择器漂移 ([ca4d976](https://github.com/qiaopengjun5162/assay/commit/ca4d9763d69ab6fc92a1eb57bf33cfd98b68473b))
* **ci:** 修 verify-ui 选择器漂移造成的假红 ([47cc809](https://github.com/qiaopengjun5162/assay/commit/47cc809f7bfca6f7207dcfa5d3da33eae48b6164))
* **ci:** 变异门禁按整个 PR 的差异判，不按最后一条提交判 ([d72e720](https://github.com/qiaopengjun5162/assay/commit/d72e720d9937de6a38a9ffff7282e5643b7721db))
* **ci:** 拼写检查跳过生成的 CHANGELOG.md ([d0cc983](https://github.com/qiaopengjun5162/assay/commit/d0cc98392a44efda839592e69996aaf570e7f210))
* **ci:** 拼写检查跳过生成的 CHANGELOG.md ([cf4633c](https://github.com/qiaopengjun5162/assay/commit/cf4633c2644acb7438b6c9f0251d2ec07f63286a))
* **ci:** 拼写检查跳过生成的 CHANGELOG.md ([#249](https://github.com/qiaopengjun5162/assay/issues/249)) ([d0cc983](https://github.com/qiaopengjun5162/assay/commit/d0cc98392a44efda839592e69996aaf570e7f210))
* **ci:** 登记三个纯函数模块的 lint-allow 例外 ([#279](https://github.com/qiaopengjun5162/assay/issues/279)) ([644049d](https://github.com/qiaopengjun5162/assay/commit/644049d453e0a336446dabde6c8c7ae450f5fe14))
* **claims:** 素材数字的机核来源改为随仓库走，不再依赖 out-*/ 产物 ([7a36295](https://github.com/qiaopengjun5162/assay/commit/7a362958d5c5037caa775efccf8aacaabc0ef3d6))
* clippy 零容忍收口，AdmissionConfig 改 derive Default ([7487993](https://github.com/qiaopengjun5162/assay/commit/74879934590f6f2602010a2466660f91709a7f3f))
* **core:** 新闻源声明列改为实际列，榜单标题不再写死浙江 ([#77](https://github.com/qiaopengjun5162/assay/issues/77)) ([b76bf16](https://github.com/qiaopengjun5162/assay/commit/b76bf16e4df709a77bbdf483ca4ec51930f2c6db))
* **core:** 目录缺页必须报错，不再静默返回残缺目录 ([#87](https://github.com/qiaopengjun5162/assay/issues/87)) ([c4f6a2d](https://github.com/qiaopengjun5162/assay/commit/c4f6a2dd4efd6e3155e765df442feefc4ce711d9))
* **core:** 空批次一律拒，退出码 2；items 坏行点名而不静默跳过 ([3572f0f](https://github.com/qiaopengjun5162/assay/commit/3572f0f0e312d53663795ddfc3cbe6da91e88a77))
* **deps:** 升级 url 至 2.5.9 修复 RUSTSEC-2026-0592 ([#59](https://github.com/qiaopengjun5162/assay/issues/59)) ([76f5396](https://github.com/qiaopengjun5162/assay/commit/76f5396585159c2b29b9fb772cb38d3d8921ef93))
* **docs:** OPS_HANDOFF 末尾补回单个换行（MD047） ([d2af7d2](https://github.com/qiaopengjun5162/assay/commit/d2af7d2a1d6d1bb631533f3aeb325e8547993c5d))
* **docs:** 任务图生成块按 json 源重新同步——md 手改把 D96 的口径说反了 ([f6af958](https://github.com/qiaopengjun5162/assay/commit/f6af9582d3eb75675dc1fefd966d4132b2aa40d4))
* **docs:** 页头拿复核日冒充体检日，日期口径回归 D26 并由门禁守住 ([#143](https://github.com/qiaopengjun5162/assay/issues/143)) ([d5f9504](https://github.com/qiaopengjun5162/assay/commit/d5f95043e6be5c44c4880793d53c758129868aee))
* **gate-timing:** 失败的门禁不再在日志里显示 ok ([2631a24](https://github.com/qiaopengjun5162/assay/commit/2631a246e55b45c985b97de6c90335bbd5d7d7ab))
* **gate-timing:** 失败的门禁不再在日志里显示 ok ([b2018f2](https://github.com/qiaopengjun5162/assay/commit/b2018f2329730024df90fa1638bbd83564bc7e8a))
* **gate:** mutants.toml 数组缩进改回 2 空格，主干 just check 恢复 ([b199cc4](https://github.com/qiaopengjun5162/assay/commit/b199cc417334336279a0391791ac8b4e2cb0501b))
* **gate:** mutants.toml 缩进改回 2 空格，主干 just check 恢复 ([59c0a9f](https://github.com/qiaopengjun5162/assay/commit/59c0a9fb375b71120f93a34d33208187b905aa2b))
* **gates:** Justfile 两种拼写都试，别让 Linux CI 上配方集合变空 ([f913dee](https://github.com/qiaopengjun5162/assay/commit/f913dee7a63a70cfc9ca9c467ddfb9176d4f023c))
* **gates:** 三条门禁的预算从 10s 抬到 150s，按实测而不是手感 ([487906b](https://github.com/qiaopengjun5162/assay/commit/487906bdf0ca0d886c63d2ec13570d588fe1b912))
* **gates:** 三条门禁的预算按实测校准（10s → 150s）+ 一条环境排障经验 ([a4c6884](https://github.com/qiaopengjun5162/assay/commit/a4c6884fbe4ef6a9cd4dfc5739c33218f2088b0f))
* **gates:** 负向用例的标注样本跟着改，样本造不出来时立刻停 ([d536a42](https://github.com/qiaopengjun5162/assay/commit/d536a422e8b0c80d6d23e61059a02123d3b6935d))
* **gate:** 主干 push 不再跳过 CI，并清掉 6 条过期白名单与 1 条假超时 ([337c716](https://github.com/qiaopengjun5162/assay/commit/337c716d1a2e3a18cc86fc7ecc3267031fd555d2))
* **gate:** 修回 mutants.toml 的数组缩进与注释漂移 ([9fb2afa](https://github.com/qiaopengjun5162/assay/commit/9fb2afa9f89d1601506b257370c836162bcf267b))
* **gate:** 文档计数分两段验，CI 不再因为「没有 dist」整条红着 ([ffb8db0](https://github.com/qiaopengjun5162/assay/commit/ffb8db088075cc9fbf34147cfc50133929141855))
* **gate:** 让主干门禁恢复——drift 白名单条目 + 任务图生成块 ([0fa55ff](https://github.com/qiaopengjun5162/assay/commit/0fa55ff641eec954692c5fe0f8cf7cabe5770fbb))
* **lean:** CLI 自动锁定项目验证过的 Lean 版本 ([#103](https://github.com/qiaopengjun5162/assay/issues/103)) ([09c05ec](https://github.com/qiaopengjun5162/assay/commit/09c05ec5b72c89f900f1433737e5540d2ba8d8a3))
* **mutants:** aigc 判定模块登记变异门禁并补漏洞反例 ([07e63f2](https://github.com/qiaopengjun5162/assay/commit/07e63f287eb2c01db0192b27ca4d1d7f16893144))
* **mutants:** drift 的「白名单已过期」是误判，恢复条目并补实测证据 ([8a80b78](https://github.com/qiaopengjun5162/assay/commit/8a80b7861e48313d8e4026da62fd23b8e1c6431f))
* **mutants:** 分片命令不再重复传 --jobs ([85b050d](https://github.com/qiaopengjun5162/assay/commit/85b050d5c03d99bb5a61b8c91c9a0f00df140061))
* **mutants:** 删掉 6 条过期白名单——[#195](https://github.com/qiaopengjun5162/assay/issues/195) 之后判定从没跑完过 ([670a20e](https://github.com/qiaopengjun5162/assay/commit/670a20eb127753099efc59913661897707c98728))
* **mutants:** 测试超时下限提到 90s，并删掉 drift 最后一条过期白名单 ([ce2fe4a](https://github.com/qiaopengjun5162/assay/commit/ce2fe4a8d5ffe727f15de9fe08dd0e35e176ec9d))
* **mutants:** 超时下限只留一处定义——删掉被覆盖的 minimum_test_timeout ([8dbd7b5](https://github.com/qiaopengjun5162/assay/commit/8dbd7b5b110a725abadcd1b9d4806622ca47be3e))
* **mutants:** 超时下限只留一处定义——删掉被覆盖的 minimum_test_timeout ([108eb80](https://github.com/qiaopengjun5162/assay/commit/108eb809abc1126ad53da48be6ff6f8acf240058))
* **mutants:** 超时下限收成一个常量，两个入口共用（补 D103） ([f743d3a](https://github.com/qiaopengjun5162/assay/commit/f743d3ad3df39004f2b67d735fb40ccea059625c))
* **mutants:** 超时下限收成一个常量，两个入口共用（补 D103） ([4ffba57](https://github.com/qiaopengjun5162/assay/commit/4ffba573f65569c455c4c40c9f3ba8a8b3dca876))
* **mutants:** 超时乘数 5 提到 10，止住同一份代码判定翻面 ([dac449c](https://github.com/qiaopengjun5162/assay/commit/dac449cf754fdddeed569b63373cd56906d1792c))
* **mutants:** 超时乘数 5 提到 10，止住同一份代码判定翻面 ([222b6e6](https://github.com/qiaopengjun5162/assay/commit/222b6e60f31a106c473f2c173a3f792309a13f24))
* **ops:** 给 weekly-history 自测 fixture 补 platform ([#183](https://github.com/qiaopengjun5162/assay/issues/183)) ([b3f885a](https://github.com/qiaopengjun5162/assay/commit/b3f885a9aa595fef931d2c4231161b495ace04cc))
* prove 不许静默产出 0 条定理还报 PASS ([00080df](https://github.com/qiaopengjun5162/assay/commit/00080df09f91833913195a804fd7d514c790188c))
* **redact:** 英文表头漏脱敏，规则升 pii-v2 ([b516fb7](https://github.com/qiaopengjun5162/assay/commit/b516fb7ba59f071cfd150cb60bba069c7d3d0495))
* **release:** 终检下载防静默截断 + 路演补可复用问答 ([#64](https://github.com/qiaopengjun5162/assay/issues/64)) ([4a796db](https://github.com/qiaopengjun5162/assay/commit/4a796db484959145e0efd5469d760d1227b36aab))
* **release:** 终检脚本扛住网络抖动并同步 v0.2.3 口径 ([#56](https://github.com/qiaopengjun5162/assay/issues/56)) ([9a39c8c](https://github.com/qiaopengjun5162/assay/commit/9a39c8c86a0548d8ff333144f9bec66daba04f88))
* **report:** 隐式标识块与下一节之间留空行 ([a4bc7e6](https://github.com/qiaopengjun5162/assay/commit/a4bc7e6a8ca567ce700858e1087668fbf5024cdf))
* **scripts:** 导出失败先提示二进制版本，操作单补前置检查 ([#85](https://github.com/qiaopengjun5162/assay/issues/85)) ([2edf9af](https://github.com/qiaopengjun5162/assay/commit/2edf9afde1e7edc9825cb89873bb55a2db7fa3c2))
* **scripts:** 门禁除零不再崩成 BLOCK，补通知拼接命令 ([#84](https://github.com/qiaopengjun5162/assay/issues/84)) ([ae13da3](https://github.com/qiaopengjun5162/assay/commit/ae13da32a2e7a32fd69454f58d13ece5d0c0e28c))
* **tasks:** 任务图生成块的源文件补上「口径已定」，主干 task-graph 恢复 ([c7d4aba](https://github.com/qiaopengjun5162/assay/commit/c7d4aba39af5be6cf206c83dfec0381724286645))
* **tasks:** 任务图生成块的源文件补上「口径已定」，主干 task-graph 恢复 ([c889ff2](https://github.com/qiaopengjun5162/assay/commit/c889ff236df4f4d252b64de8249f8b4fcae60f3f))
* **tasks:** 无可派单任务时不再生成空的 --packet 命令（修 MD038） ([888469e](https://github.com/qiaopengjun5162/assay/commit/888469e86292d929bfdea8f3c381487463ff879b))
* **tasks:** 补回 T075/T093 的结案理由，T003 的外部原因同步口径 ([e0a883b](https://github.com/qiaopengjun5162/assay/commit/e0a883b5575db549f840b51042042dac20f37455))
* **tasks:** 补回 T075/T093 的结案理由，T003 的外部原因同步口径 ([51107f6](https://github.com/qiaopengjun5162/assay/commit/51107f69b39f1944878f883dad4735664e6cab17))
* **test:** 变量名 `thm` 会被 typos 判成 `them` 的拼写错误 ([4afea82](https://github.com/qiaopengjun5162/assay/commit/4afea825378a23f645abc55f6c4761f3606ef538))
* **verify-live:** 取不到与缺失分开算——网络抖一下不再判成「站点不可信」 ([#247](https://github.com/qiaopengjun5162/assay/issues/247)) ([148ea8d](https://github.com/qiaopengjun5162/assay/commit/148ea8d99e66183ff1abe79e9b59db9c796e83e2))
* **web:** 0 不再标红，a11y 扫描等动画结束并忽略浏览器退出码 ([294a8b3](https://github.com/qiaopengjun5162/assay/commit/294a8b327f0e241e64be6d6a3215d68a13ee313a))
* **web:** 前端阈值集中到 constants.rs，加 CI 门禁防跨语言漂移 ([#90](https://github.com/qiaopengjun5162/assay/issues/90)) ([1a46eb5](https://github.com/qiaopengjun5162/assay/commit/1a46eb5bd272c0de0ce0a588ba89c366145a304b))
* **web:** 取不到 data.json 时报错，别让人对着骨架屏一直等 ([#129](https://github.com/qiaopengjun5162/assay/issues/129)) ([a5f19ad](https://github.com/qiaopengjun5162/assay/commit/a5f19ad706d01f727be0dd5cb724111cb9a13dc0))
* **web:** 把 web-sys 的 features 数组缩进改回 2 空格 ([96bdcc4](https://github.com/qiaopengjun5162/assay/commit/96bdcc4c42a2052e3e9078b892b69dbeb94f5127))
* **web:** 次要文字对比度留足余量，让深色卡片在 CI 渲染下也过 AA ([a26e75a](https://github.com/qiaopengjun5162/assay/commit/a26e75a6c9181a5a9c219b41e04d17758bb22999))
* **web:** 深色次要文字对比度 4.42 提到 5.6，过 a11y ([bd75446](https://github.com/qiaopengjun5162/assay/commit/bd75446cb1452fb374a5e764bbc289383fcdd9f3))
* **web:** 环形图中心数字压在扇区上，对比度只有 2.71 ([#135](https://github.com/qiaopengjun5162/assay/issues/135)) ([01332ad](https://github.com/qiaopengjun5162/assay/commit/01332ada41d6f2e9152bdfb08e5e1e21acf23021))
* **web:** 空值率被判成「只标注」，而它按斜率最多加 3 分 ([#124](https://github.com/qiaopengjun5162/assay/issues/124)) ([6ee3416](https://github.com/qiaopengjun5162/assay/commit/6ee341646b1c7df1daa9ddccc5168c5584710d3a))
* **web:** 筛选命中数与分页计数改成 live region ([#130](https://github.com/qiaopengjun5162/assay/issues/130)) ([c8368cb](https://github.com/qiaopengjun5162/assay/commit/c8368cb1f8d87e572532b7445e1757fd40ca3bab))
* **web:** 通栏出血不再用 100vw，改用墨迹溢出 ([91fcfaf](https://github.com/qiaopengjun5162/assay/commit/91fcfaf6bf753b9dc167d44442ff5482892a651e))
* **web:** 重算徽标只说「哈希一致」，文案收成一份常量（T043） ([e53ed13](https://github.com/qiaopengjun5162/assay/commit/e53ed133c23d36161e6c87ac1c6aceb3b5973c7b))
* **web:** 首屏导语改为从 exhibit 真实字段渲染 ([#99](https://github.com/qiaopengjun5162/assay/issues/99)) ([6caa45c](https://github.com/qiaopengjun5162/assay/commit/6caa45ce5234297a89913b7e5a91320ca8e9507d))
* 历史串批改用「源身份」判定，不再拿条数猜（D95） ([0ffdd62](https://github.com/qiaopengjun5162/assay/commit/0ffdd6267630b8ec3bad6f7fcdf7a901f461b38f))
* 历史日志不再串批——默认路径跟着批次目录，嵌入前再比一次量级（D94 续） ([393cb2d](https://github.com/qiaopengjun5162/assay/commit/393cb2d113ba92f2750e67d01701fe21c7d8b593))
* 对外口径统一、产物来源纠错与依据链校准 ([cecfd9e](https://github.com/qiaopengjun5162/assay/commit/cecfd9eee3f3654855d8cb4f73170b4b5572c76d))
* 缺数据不许印成 0；门禁标记回到与 DOM 同源（D92 D93） ([5189e3b](https://github.com/qiaopengjun5162/assay/commit/5189e3b1c2ff67f2629096f7f7b990ee4266766c))
* 详情页不再给「没测」打满分；产物不再替数据认平台（D93 第二批 / D94） ([8d522d6](https://github.com/qiaopengjun5162/assay/commit/8d522d69888b64be955104024931ea3e25826b62))
* 负数滞后不再印成「-13 天」，并把基准日偏差记成已知风险（D93 续） ([88ed57e](https://github.com/qiaopengjun5162/assay/commit/88ed57ed9836a81a19fa533e5710128c4fa1aa3b))


### Performance

* **web:** wasm 体积降两成，单开一档 opt-level = "z"（W086） ([0189a69](https://github.com/qiaopengjun5162/assay/commit/0189a696157f247ea32049c790237c2ca5b1abcb))
* **web:** wasm 体积降两成，单开一档 opt-level = "z"（W086） ([08c2e7e](https://github.com/qiaopengjun5162/assay/commit/08c2e7e4153fa9731c2540dac1692201447ab97e))


### Refactoring

* **aggregate:** 中位数与 P90 的定义写成函数并加测试 ([#123](https://github.com/qiaopengjun5162/assay/issues/123)) ([d99ecba](https://github.com/qiaopengjun5162/assay/commit/d99ecba344ad8b681eba399b7ff7a4b283b48dc5))
* **aggregate:** 榜单头三行由一处生成；下载日期改取 run.json 的 capturedAt ([10a180f](https://github.com/qiaopengjun5162/assay/commit/10a180f73185547d23f34950617093544a6edbd1))
* **api:** 对外错误收敛成 5 个固定码，提取器原文不再外泄 ([67b40ce](https://github.com/qiaopengjun5162/assay/commit/67b40ce0cf945d150fafa70b92b369e268c9cb89))
* **cli:** main.rs 按职责拆成 5 个模块，退出码语义集中到 gates ([#122](https://github.com/qiaopengjun5162/assay/issues/122)) ([7830d51](https://github.com/qiaopengjun5162/assay/commit/7830d513a1add1c31d8afe3e70208f736e7ef5d2))
* **core:** 「抓取成功率」改叫样例覆盖率，它从来没算过抓取 ([#138](https://github.com/qiaopengjun5162/assay/issues/138)) ([9e94f99](https://github.com/qiaopengjun5162/assay/commit/9e94f990f7f7c8f0745d4e2d4d76019eac84ddff))
* **core:** platform() 改为借用 &self，消除运行时适配器 leak ([#68](https://github.com/qiaopengjun5162/assay/issues/68)) ([9a18d6b](https://github.com/qiaopengjun5162/assay/commit/9a18d6be467ea64964531d5abae20ea0c2f911c7))
* **core:** 公历日期算法收敛到一处，golden 值钉住行为 ([#142](https://github.com/qiaopengjun5162/assay/issues/142)) ([b946ed9](https://github.com/qiaopengjun5162/assay/commit/b946ed98034fb44a51b4c91be226e5ae685b3158))
* **core:** 历史取舍走返回值，警告文案可以被断言 ([7bfddb3](https://github.com/qiaopengjun5162/assay/commit/7bfddb3385df95d10eeb052599490d969e3ff88e))
* **core:** 哈希字节序收敛到一处，跨端副本由门禁守住 ([#139](https://github.com/qiaopengjun5162/assay/issues/139)) ([2a55bfa](https://github.com/qiaopengjun5162/assay/commit/2a55bfa6f7b8360fdbc113b62662db755f34f085))
* **core:** 舍入收敛到一处，别再让同一个数有两个答案 ([#137](https://github.com/qiaopengjun5162/assay/issues/137)) ([eaae64c](https://github.com/qiaopengjun5162/assay/commit/eaae64cfe510db293b99f6be19d316d623da5565))
* **core:** 选择口径收敛到一处，四处调用由不变量守着 ([#141](https://github.com/qiaopengjun5162/assay/issues/141)) ([7f8d911](https://github.com/qiaopengjun5162/assay/commit/7f8d9119f2957c7d9499b88be2ca1df30782f67f))
* **export:** 三张旁路表收成一个结构，排序与目录加载各留一份 ([#125](https://github.com/qiaopengjun5162/assay/issues/125)) ([3dc01e2](https://github.com/qiaopengjun5162/assay/commit/3dc01e26aacec05007125ecc54548cbdad44cf57))
* **export:** 历史过滤拆成「判定 + 打印」，让丢了几条能被断言 ([fe0022f](https://github.com/qiaopengjun5162/assay/commit/fe0022f89e1636aee6e89c617e0567b0d254e013))
* **rules:** 停更只在 core 判一次，前端读布尔值（D66） ([dc45f88](https://github.com/qiaopengjun5162/assay/commit/dc45f889eb54de341c5d01c426e46000d0f2e16e))
* **source:** 移除深圳适配器，第二平台统一走赛事接口 hzdata ([d4b415e](https://github.com/qiaopengjun5162/assay/commit/d4b415e5c29dfc9e5bf07113be49145a171519f5))
* **source:** 移除深圳适配器，第二平台统一走赛事接口 hzdata ([3ddf6dd](https://github.com/qiaopengjun5162/assay/commit/3ddf6dd527885d07f5e35cf620efe68d89253a94))
* **web:** app.rs 按依赖方向拆成 5 个模块，组合根与视图分离 ([#121](https://github.com/qiaopengjun5162/assay/issues/121)) ([563b927](https://github.com/qiaopengjun5162/assay/commit/563b927def9298df7ed1d7a289c490e3e8a40544))
* **web:** URL 编解码与千分位搬出 shell.rs（W004） ([c3eb378](https://github.com/qiaopengjun5162/assay/commit/c3eb37836de7b5856d9d462b9e302224cc2b79bf))
* **web:** URL 编解码与千分位搬出 shell.rs（W004） ([0d75058](https://github.com/qiaopengjun5162/assay/commit/0d75058bf1a3d74f30531ca722a67833ca172939))
* **web:** 判定规则与部门页的面包屑接到组件，收口最后一处文本分隔符 ([f26b016](https://github.com/qiaopengjun5162/assay/commit/f26b016b51ce16e77c4162b49e823f63beba23e7))
* **web:** 前端拆分第一波——样式 64 文件 + 分层骨架 + 视图归位 ([e1f0597](https://github.com/qiaopengjun5162/assay/commit/e1f05976a010376cca85f6e125afbf1e533c84d4))
* **web:** 建出分层模块骨架，三个视图搬进 views ([f796314](https://github.com/qiaopengjun5162/assay/commit/f796314c1d6ca1aca2905618ab1e14c6b9d2e8e5))
* **web:** 样式表拆成 64 个所有权文件，入口只留 [@import](https://github.com/import) ([20bc6af](https://github.com/qiaopengjun5162/assay/commit/20bc6afacdd6a7bd036e3d357a0035d23e89a44c))
* 抽 parallel_fill 统一四处并行收集骨架 ([#162](https://github.com/qiaopengjun5162/assay/issues/162)) ([ce86eb4](https://github.com/qiaopengjun5162/assay/commit/ce86eb48bcf4ebcf708f2f03377f3a1bea64c58f))
* 抽 raw_table 统一两源的存证快照编解码 ([47db99c](https://github.com/qiaopengjun5162/assay/commit/47db99c6e3181961077f9a37a2d7789ec79a9a7c))
* 抽 raw_table 统一两源的存证快照编解码 ([2dc0313](https://github.com/qiaopengjun5162/assay/commit/2dc03133cf216c08d22f0ba301296588157ab3ca))


### Reverts

* **typos:** 撤销 thm 白名单——同一行已由 [#246](https://github.com/qiaopengjun5162/assay/issues/246) / [#248](https://github.com/qiaopengjun5162/assay/issues/248) / [#249](https://github.com/qiaopengjun5162/assay/issues/249) 处理，避免重复补丁 ([22c29f0](https://github.com/qiaopengjun5162/assay/commit/22c29f0bde958663836cab3df758103085079dab))

## [0.2.19](https://github.com/qiaopengjun5162/assay/compare/v0.2.18...v0.2.19) (2026-12-06)


### Features

* **web:** W007 前端分层门禁（views/web_sys、纯函数层/Leptos、ui/views） ([#254](https://github.com/qiaopengjun5162/assay/issues/254)) ([ce98439](https://github.com/qiaopengjun5162/assay/commit/ce98439b63946566505a868e58c72533eeab554f))
* **web:** W008 色彩令牌单一来源门禁 ([#252](https://github.com/qiaopengjun5162/assay/issues/252)) ([918b3d5](https://github.com/qiaopengjun5162/assay/commit/918b3d52b4d8cee7104ad9ee7a5c6999f1580cd9))
* **web:** W010 间距与栅格门禁 ([#257](https://github.com/qiaopengjun5162/assay/issues/257)) ([e5c6451](https://github.com/qiaopengjun5162/assay/commit/e5c6451536b989d2f72b069719f9958798fc4b08))
* **web:** W012 层级与阴影四级门禁 ([#258](https://github.com/qiaopengjun5162/assay/issues/258)) ([8bb2d17](https://github.com/qiaopengjun5162/assay/commit/8bb2d17acd2d348170b64b496098a3e9a7ff01da))
* **web:** W020 阅读节奏与栏宽门禁 ([#259](https://github.com/qiaopengjun5162/assay/issues/259)) ([7e03f81](https://github.com/qiaopengjun5162/assay/commit/7e03f81bed9a222ebbeea96428b78b7e984af7d8))
* **web:** 搜索按命中字段排序（W029） ([#253](https://github.com/qiaopengjun5162/assay/issues/253)) ([776b55d](https://github.com/qiaopengjun5162/assay/commit/776b55d51d5b0798eabc40dba3f9da7d374e8937))
* **web:** 搜索换成倒排索引（W028） ([4288857](https://github.com/qiaopengjun5162/assay/commit/42888577b3bda677096f55b6bddfebd6b1d372e2))
* **web:** 搜索换成倒排索引（W028） ([2ed1238](https://github.com/qiaopengjun5162/assay/commit/2ed1238d6d5d695ee92508044250f2b015b80aa2))


### Bug Fixes

* **ci:** 拼写检查跳过生成的 CHANGELOG.md ([d0cc983](https://github.com/qiaopengjun5162/assay/commit/d0cc98392a44efda839592e69996aaf570e7f210))
* **ci:** 拼写检查跳过生成的 CHANGELOG.md ([cf4633c](https://github.com/qiaopengjun5162/assay/commit/cf4633c2644acb7438b6c9f0251d2ec07f63286a))
* **ci:** 拼写检查跳过生成的 CHANGELOG.md ([#249](https://github.com/qiaopengjun5162/assay/issues/249)) ([d0cc983](https://github.com/qiaopengjun5162/assay/commit/d0cc98392a44efda839592e69996aaf570e7f210))
* **verify-live:** 取不到与缺失分开算——网络抖一下不再判成「站点不可信」 ([#247](https://github.com/qiaopengjun5162/assay/issues/247)) ([148ea8d](https://github.com/qiaopengjun5162/assay/commit/148ea8d99e66183ff1abe79e9b59db9c796e83e2))


### Refactoring

* **source:** 移除深圳适配器，第二平台统一走赛事接口 hzdata ([d4b415e](https://github.com/qiaopengjun5162/assay/commit/d4b415e5c29dfc9e5bf07113be49145a171519f5))
* **source:** 移除深圳适配器，第二平台统一走赛事接口 hzdata ([3ddf6dd](https://github.com/qiaopengjun5162/assay/commit/3ddf6dd527885d07f5e35cf620efe68d89253a94))


### Reverts

* **typos:** 撤销 thm 白名单——同一行已由 [#246](https://github.com/qiaopengjun5162/assay/issues/246) / [#248](https://github.com/qiaopengjun5162/assay/issues/248) / [#249](https://github.com/qiaopengjun5162/assay/issues/249) 处理，避免重复补丁 ([22c29f0](https://github.com/qiaopengjun5162/assay/commit/22c29f0bde958663836cab3df758103085079dab))

## [0.2.18](https://github.com/qiaopengjun5162/assay/compare/v0.2.17...v0.2.18) (2026-12-06)


### Features

* **gates:** 新增 check-pr-target —— PR 的 base 必须是开发主干 ([25d55c0](https://github.com/qiaopengjun5162/assay/commit/25d55c04c7a93e8dee9e7e06455f184a010ae35f))
* **web:** 仪表层视觉 + 次要文字对比度按最坏背景算余量 ([397f9ce](https://github.com/qiaopengjun5162/assay/commit/397f9cec3182de92ed00f39f17bd8e0cedde7a06))
* **web:** 前端换成近黑仪器台 + DESIGN.md ([19222fc](https://github.com/qiaopengjun5162/assay/commit/19222fc9b5f3afb2e2db917bd65556197c89df3d))
* **web:** 前端换成近黑仪器台，并落一份 DESIGN.md 作唯一依据 ([3227966](https://github.com/qiaopengjun5162/assay/commit/32279667b6df7f578e0b344a63ff88030ba745c9))
* **web:** 加一层「仪表」视觉——状态行、扫描线、雷达环、取景框、流动的数字 ([6115b44](https://github.com/qiaopengjun5162/assay/commit/6115b44bea45dc51b245a84c52e8a2aa184a8dc0))
* **web:** 加强深色主题的数据感，并校准三项外部依赖的口径 ([ab8b4ae](https://github.com/qiaopengjun5162/assay/commit/ab8b4aefd415517f1ab0064f1fdfd10d1634d228))
* **web:** 桌面布局几何基线门禁——改坏一处 padding 当场判红（W006） ([bde4290](https://github.com/qiaopengjun5162/assay/commit/bde4290e1f1f08003436e1814423873a597bd1ab))
* **web:** 深色主题与数据动效，补上 W011/W013 的视觉层 ([4d16890](https://github.com/qiaopengjun5162/assay/commit/4d168901746a262b854e4f870395bae3ebfde77f))
* **web:** 深色主题与数据动效，补上 W011/W013 的视觉层 ([db84306](https://github.com/qiaopengjun5162/assay/commit/db843063f85e96ce0073bf50709ae80ca0e239ac))
* **web:** 视觉重做：令牌层、深色首屏带与横向条形图 ([4d74102](https://github.com/qiaopengjun5162/assay/commit/4d7410217434e72305005fbd2df521a50c9cf84c))
* **web:** 组件层地基——内联图标、面包屑与文案字典（W015/W019/W074） ([0c49b92](https://github.com/qiaopengjun5162/assay/commit/0c49b92095ffd953cb3e70dbecc15a1f6e06009c))
* **web:** 组件层地基——内联图标、面包屑与文案字典（W015/W019/W074） ([d0127a9](https://github.com/qiaopengjun5162/assay/commit/d0127a914c96c2e630546b375dfefc4c80681430))
* **web:** 证明页显示 TopProofs.lean 里的真实定理（W045） ([36f6013](https://github.com/qiaopengjun5162/assay/commit/36f6013edd3c3236a62e12fd053205fe5c56d59f))
* **web:** 详情页章节直链——把「证据包那一段」单独发出去（W022） ([9f7e3e6](https://github.com/qiaopengjun5162/assay/commit/9f7e3e63905f91ff8ab17ce4b41a7845c98c0823))
* **web:** 详情页章节直链、顶栏抽组件、页脚补复现命令、桌面几何基线门禁（W045/W017/W018/W022/W006） ([6ce6c31](https://github.com/qiaopengjun5162/assay/commit/6ce6c31fac078fa5bd1b470dace9e3f9b60a07fa))
* **web:** 载入校验把错误定位到字段（W082） ([#237](https://github.com/qiaopengjun5162/assay/issues/237)) ([ab40192](https://github.com/qiaopengjun5162/assay/commit/ab401924e11785234746507f33b10162c9ce8c5c))
* **web:** 顶栏抽成组件、页脚补口径与复现命令（W017/W018） ([22fc03c](https://github.com/qiaopengjun5162/assay/commit/22fc03c89779c984f25b4ab2103065fe843697d6))


### Bug Fixes

* **docs:** 任务图生成块按 json 源重新同步——md 手改把 D96 的口径说反了 ([f6af958](https://github.com/qiaopengjun5162/assay/commit/f6af9582d3eb75675dc1fefd966d4132b2aa40d4))
* **gate:** mutants.toml 数组缩进改回 2 空格，主干 just check 恢复 ([b199cc4](https://github.com/qiaopengjun5162/assay/commit/b199cc417334336279a0391791ac8b4e2cb0501b))
* **gate:** mutants.toml 缩进改回 2 空格，主干 just check 恢复 ([59c0a9f](https://github.com/qiaopengjun5162/assay/commit/59c0a9fb375b71120f93a34d33208187b905aa2b))
* **gate:** 主干 push 不再跳过 CI，并清掉 6 条过期白名单与 1 条假超时 ([337c716](https://github.com/qiaopengjun5162/assay/commit/337c716d1a2e3a18cc86fc7ecc3267031fd555d2))
* **gate:** 修回 mutants.toml 的数组缩进与注释漂移 ([9fb2afa](https://github.com/qiaopengjun5162/assay/commit/9fb2afa9f89d1601506b257370c836162bcf267b))
* **gate:** 让主干门禁恢复——drift 白名单条目 + 任务图生成块 ([0fa55ff](https://github.com/qiaopengjun5162/assay/commit/0fa55ff641eec954692c5fe0f8cf7cabe5770fbb))
* **mutants:** drift 的「白名单已过期」是误判，恢复条目并补实测证据 ([8a80b78](https://github.com/qiaopengjun5162/assay/commit/8a80b7861e48313d8e4026da62fd23b8e1c6431f))
* **mutants:** 分片命令不再重复传 --jobs ([85b050d](https://github.com/qiaopengjun5162/assay/commit/85b050d5c03d99bb5a61b8c91c9a0f00df140061))
* **mutants:** 删掉 6 条过期白名单——[#195](https://github.com/qiaopengjun5162/assay/issues/195) 之后判定从没跑完过 ([670a20e](https://github.com/qiaopengjun5162/assay/commit/670a20eb127753099efc59913661897707c98728))
* **mutants:** 测试超时下限提到 90s，并删掉 drift 最后一条过期白名单 ([ce2fe4a](https://github.com/qiaopengjun5162/assay/commit/ce2fe4a8d5ffe727f15de9fe08dd0e35e176ec9d))
* **mutants:** 超时下限只留一处定义——删掉被覆盖的 minimum_test_timeout ([8dbd7b5](https://github.com/qiaopengjun5162/assay/commit/8dbd7b5b110a725abadcd1b9d4806622ca47be3e))
* **mutants:** 超时下限只留一处定义——删掉被覆盖的 minimum_test_timeout ([108eb80](https://github.com/qiaopengjun5162/assay/commit/108eb809abc1126ad53da48be6ff6f8acf240058))
* **mutants:** 超时下限收成一个常量，两个入口共用（补 D103） ([f743d3a](https://github.com/qiaopengjun5162/assay/commit/f743d3ad3df39004f2b67d735fb40ccea059625c))
* **mutants:** 超时下限收成一个常量，两个入口共用（补 D103） ([4ffba57](https://github.com/qiaopengjun5162/assay/commit/4ffba573f65569c455c4c40c9f3ba8a8b3dca876))
* **mutants:** 超时乘数 5 提到 10，止住同一份代码判定翻面 ([dac449c](https://github.com/qiaopengjun5162/assay/commit/dac449cf754fdddeed569b63373cd56906d1792c))
* **mutants:** 超时乘数 5 提到 10，止住同一份代码判定翻面 ([222b6e6](https://github.com/qiaopengjun5162/assay/commit/222b6e60f31a106c473f2c173a3f792309a13f24))
* **tasks:** 任务图生成块的源文件补上「口径已定」，主干 task-graph 恢复 ([c7d4aba](https://github.com/qiaopengjun5162/assay/commit/c7d4aba39af5be6cf206c83dfec0381724286645))
* **tasks:** 任务图生成块的源文件补上「口径已定」，主干 task-graph 恢复 ([c889ff2](https://github.com/qiaopengjun5162/assay/commit/c889ff236df4f4d252b64de8249f8b4fcae60f3f))
* **tasks:** 补回 T075/T093 的结案理由，T003 的外部原因同步口径 ([e0a883b](https://github.com/qiaopengjun5162/assay/commit/e0a883b5575db549f840b51042042dac20f37455))
* **tasks:** 补回 T075/T093 的结案理由，T003 的外部原因同步口径 ([51107f6](https://github.com/qiaopengjun5162/assay/commit/51107f69b39f1944878f883dad4735664e6cab17))
* **test:** 变量名 `thm` 会被 typos 判成 `them` 的拼写错误 ([4afea82](https://github.com/qiaopengjun5162/assay/commit/4afea825378a23f645abc55f6c4761f3606ef538))
* **web:** 0 不再标红，a11y 扫描等动画结束并忽略浏览器退出码 ([294a8b3](https://github.com/qiaopengjun5162/assay/commit/294a8b327f0e241e64be6d6a3215d68a13ee313a))
* **web:** 把 web-sys 的 features 数组缩进改回 2 空格 ([96bdcc4](https://github.com/qiaopengjun5162/assay/commit/96bdcc4c42a2052e3e9078b892b69dbeb94f5127))
* **web:** 次要文字对比度留足余量，让深色卡片在 CI 渲染下也过 AA ([a26e75a](https://github.com/qiaopengjun5162/assay/commit/a26e75a6c9181a5a9c219b41e04d17758bb22999))
* **web:** 深色次要文字对比度 4.42 提到 5.6，过 a11y ([bd75446](https://github.com/qiaopengjun5162/assay/commit/bd75446cb1452fb374a5e764bbc289383fcdd9f3))


### Performance

* **web:** wasm 体积降两成，单开一档 opt-level = "z"（W086） ([0189a69](https://github.com/qiaopengjun5162/assay/commit/0189a696157f247ea32049c790237c2ca5b1abcb))
* **web:** wasm 体积降两成，单开一档 opt-level = "z"（W086） ([08c2e7e](https://github.com/qiaopengjun5162/assay/commit/08c2e7e4153fa9731c2540dac1692201447ab97e))


### Refactoring

* **web:** URL 编解码与千分位搬出 shell.rs（W004） ([c3eb378](https://github.com/qiaopengjun5162/assay/commit/c3eb37836de7b5856d9d462b9e302224cc2b79bf))
* **web:** URL 编解码与千分位搬出 shell.rs（W004） ([0d75058](https://github.com/qiaopengjun5162/assay/commit/0d75058bf1a3d74f30531ca722a67833ca172939))
* **web:** 判定规则与部门页的面包屑接到组件，收口最后一处文本分隔符 ([f26b016](https://github.com/qiaopengjun5162/assay/commit/f26b016b51ce16e77c4162b49e823f63beba23e7))

## [0.2.17](https://github.com/qiaopengjun5162/assay/compare/v0.2.16...v0.2.17) (2026-12-04)


### Features

* AI 解读评测台，复用生产同一把尺子离线重判 ([#161](https://github.com/qiaopengjun5162/assay/issues/161)) ([5efd5fe](https://github.com/qiaopengjun5162/assay/commit/5efd5fe9faf8eb731c57256e90cefa50e74119af))
* **bench:** 加本地可选性能基准，不进 CI 门禁 ([#157](https://github.com/qiaopengjun5162/assay/issues/157)) ([a1e2900](https://github.com/qiaopengjun5162/assay/commit/a1e29008405d4726d98a1876c36079a493fc6cd7))
* **core:** 加预置规则集，用 checks --ruleset 选择 ([#159](https://github.com/qiaopengjun5162/assay/issues/159)) ([a88a799](https://github.com/qiaopengjun5162/assay/commit/a88a79954ef0013eb52bf93f70953f68958ebcf8))
* **web:** 判定规则页加边界声明，网页可见不声称的四条 ([#151](https://github.com/qiaopengjun5162/assay/issues/151)) ([c443bdb](https://github.com/qiaopengjun5162/assay/commit/c443bdb7e1ce9e83f0aa91fc04d85ceb1fb7c1f0))


### Refactoring

* 抽 parallel_fill 统一四处并行收集骨架 ([#162](https://github.com/qiaopengjun5162/assay/issues/162)) ([ce86eb4](https://github.com/qiaopengjun5162/assay/commit/ce86eb48bcf4ebcf708f2f03377f3a1bea64c58f))

## [0.2.16](https://github.com/qiaopengjun5162/assay/compare/v0.2.15...v0.2.16) (2026-12-02)


### Features

* **web:** 首页加新用户引导，说清网站是快照、工具才是体检仪 ([#145](https://github.com/qiaopengjun5162/assay/issues/145)) ([5debb03](https://github.com/qiaopengjun5162/assay/commit/5debb03c21653938cc853ac5e3bdcb2e7cfa4bd8))

## [0.2.15](https://github.com/qiaopengjun5162/assay/compare/v0.2.14...v0.2.15) (2026-12-02)


### Features

* **web:** 筛选与排序也进地址栏，返回时不再丢 ([#128](https://github.com/qiaopengjun5162/assay/issues/128)) ([b933622](https://github.com/qiaopengjun5162/assay/commit/b9336223c5112eaa42ea70cf57523a021cee6cde))
* **web:** 页码写进地址栏，刷新和分享不再回到第 1 页 ([#127](https://github.com/qiaopengjun5162/assay/issues/127)) ([e52fa9d](https://github.com/qiaopengjun5162/assay/commit/e52fa9de128943e5bf4995cb90dde8678034e170))


### Bug Fixes

* **docs:** 页头拿复核日冒充体检日，日期口径回归 D26 并由门禁守住 ([#143](https://github.com/qiaopengjun5162/assay/issues/143)) ([d5f9504](https://github.com/qiaopengjun5162/assay/commit/d5f95043e6be5c44c4880793d53c758129868aee))
* **web:** 取不到 data.json 时报错，别让人对着骨架屏一直等 ([#129](https://github.com/qiaopengjun5162/assay/issues/129)) ([a5f19ad](https://github.com/qiaopengjun5162/assay/commit/a5f19ad706d01f727be0dd5cb724111cb9a13dc0))
* **web:** 环形图中心数字压在扇区上，对比度只有 2.71 ([#135](https://github.com/qiaopengjun5162/assay/issues/135)) ([01332ad](https://github.com/qiaopengjun5162/assay/commit/01332ada41d6f2e9152bdfb08e5e1e21acf23021))
* **web:** 空值率被判成「只标注」，而它按斜率最多加 3 分 ([#124](https://github.com/qiaopengjun5162/assay/issues/124)) ([6ee3416](https://github.com/qiaopengjun5162/assay/commit/6ee341646b1c7df1daa9ddccc5168c5584710d3a))
* **web:** 筛选命中数与分页计数改成 live region ([#130](https://github.com/qiaopengjun5162/assay/issues/130)) ([c8368cb](https://github.com/qiaopengjun5162/assay/commit/c8368cb1f8d87e572532b7445e1757fd40ca3bab))


### Refactoring

* **aggregate:** 中位数与 P90 的定义写成函数并加测试 ([#123](https://github.com/qiaopengjun5162/assay/issues/123)) ([d99ecba](https://github.com/qiaopengjun5162/assay/commit/d99ecba344ad8b681eba399b7ff7a4b283b48dc5))
* **cli:** main.rs 按职责拆成 5 个模块，退出码语义集中到 gates ([#122](https://github.com/qiaopengjun5162/assay/issues/122)) ([7830d51](https://github.com/qiaopengjun5162/assay/commit/7830d513a1add1c31d8afe3e70208f736e7ef5d2))
* **core:** 「抓取成功率」改叫样例覆盖率，它从来没算过抓取 ([#138](https://github.com/qiaopengjun5162/assay/issues/138)) ([9e94f99](https://github.com/qiaopengjun5162/assay/commit/9e94f990f7f7c8f0745d4e2d4d76019eac84ddff))
* **core:** 公历日期算法收敛到一处，golden 值钉住行为 ([#142](https://github.com/qiaopengjun5162/assay/issues/142)) ([b946ed9](https://github.com/qiaopengjun5162/assay/commit/b946ed98034fb44a51b4c91be226e5ae685b3158))
* **core:** 哈希字节序收敛到一处，跨端副本由门禁守住 ([#139](https://github.com/qiaopengjun5162/assay/issues/139)) ([2a55bfa](https://github.com/qiaopengjun5162/assay/commit/2a55bfa6f7b8360fdbc113b62662db755f34f085))
* **core:** 舍入收敛到一处，别再让同一个数有两个答案 ([#137](https://github.com/qiaopengjun5162/assay/issues/137)) ([eaae64c](https://github.com/qiaopengjun5162/assay/commit/eaae64cfe510db293b99f6be19d316d623da5565))
* **core:** 选择口径收敛到一处，四处调用由不变量守着 ([#141](https://github.com/qiaopengjun5162/assay/issues/141)) ([7f8d911](https://github.com/qiaopengjun5162/assay/commit/7f8d9119f2957c7d9499b88be2ca1df30782f67f))
* **export:** 三张旁路表收成一个结构，排序与目录加载各留一份 ([#125](https://github.com/qiaopengjun5162/assay/issues/125)) ([3dc01e2](https://github.com/qiaopengjun5162/assay/commit/3dc01e26aacec05007125ecc54548cbdad44cf57))
* **web:** app.rs 按依赖方向拆成 5 个模块，组合根与视图分离 ([#121](https://github.com/qiaopengjun5162/assay/issues/121)) ([563b927](https://github.com/qiaopengjun5162/assay/commit/563b927def9298df7ed1d7a289c490e3e8a40544))

## [0.2.14](https://github.com/qiaopengjun5162/assay/compare/v0.2.13...v0.2.14) (2026-11-30)


### Features

* **bundle:** 发布产物加内容清单，门禁从单向变双向闭包 ([#116](https://github.com/qiaopengjun5162/assay/issues/116)) ([1f79d4c](https://github.com/qiaopengjun5162/assay/commit/1f79d4c377079fc0dd358f2b6f997aa6a6c76aee))
* **gates:** 交付前逐条点真实入口，自动化全绿不再等于按钮有用 ([#118](https://github.com/qiaopengjun5162/assay/issues/118)) ([432e3da](https://github.com/qiaopengjun5162/assay/commit/432e3da9c14529bcd5c88e3513d078e4c9b60b48))
* **web:** 部门索引与证明索引接分页，三处列表共用一套 pager ([#117](https://github.com/qiaopengjun5162/assay/issues/117)) ([ecf851e](https://github.com/qiaopengjun5162/assay/commit/ecf851efc64985455885be7b310d835f20459744))

## [0.2.13](https://github.com/qiaopengjun5162/assay/compare/v0.2.12...v0.2.13) (2026-11-30)


### Features

* **gates:** 不变量逐条挂到门禁上，补 proof ⊆ 证据与指纹断言 ([#111](https://github.com/qiaopengjun5162/assay/issues/111)) ([b2d209c](https://github.com/qiaopengjun5162/assay/commit/b2d209caec62ac2a912ed673a2ab13cc0cc83799))
* **gates:** 变异测试 + 架构边界 ([#113](https://github.com/qiaopengjun5162/assay/issues/113)) ([e17a4b9](https://github.com/qiaopengjun5162/assay/commit/e17a4b9189162aaa0c9e8de2ea867c1c46235ccd))
* **web:** 榜单分页，一页 25 条且页码能带过详情页 ([#114](https://github.com/qiaopengjun5162/assay/issues/114)) ([0e5314e](https://github.com/qiaopengjun5162/assay/commit/0e5314e91707cd2fa04e844c2117a6bfec0353e9))

## [0.2.12](https://github.com/qiaopengjun5162/assay/compare/v0.2.11...v0.2.12) (2026-11-29)


### Features

* **web:** 网页支持载入自己的 data.json 看榜单 ([#108](https://github.com/qiaopengjun5162/assay/issues/108)) ([49d40cc](https://github.com/qiaopengjun5162/assay/commit/49d40ccb7a2d133a33ec9b130d2e952a34429b5a))

## [0.2.11](https://github.com/qiaopengjun5162/assay/compare/v0.2.10...v0.2.11) (2026-11-28)


### Bug Fixes

* **lean:** CLI 自动锁定项目验证过的 Lean 版本 ([#103](https://github.com/qiaopengjun5162/assay/issues/103)) ([09c05ec](https://github.com/qiaopengjun5162/assay/commit/09c05ec5b72c89f900f1433737e5540d2ba8d8a3))

## [0.2.10](https://github.com/qiaopengjun5162/assay/compare/v0.2.9...v0.2.10) (2026-11-28)


### Bug Fixes

* **web:** 首屏导语改为从 exhibit 真实字段渲染 ([#99](https://github.com/qiaopengjun5162/assay/issues/99)) ([6caa45c](https://github.com/qiaopengjun5162/assay/commit/6caa45ce5234297a89913b7e5a91320ca8e9507d))

## [0.2.9](https://github.com/qiaopengjun5162/assay/compare/v0.2.8...v0.2.9) (2026-11-28)


### Features

* **demo:** 新增路演当场体检脚本并接入动线 ([#96](https://github.com/qiaopengjun5162/assay/issues/96)) ([04268f4](https://github.com/qiaopengjun5162/assay/commit/04268f4d4dd3599dc3ff3741f3edd99969c2590a))
* **web:** 加四张概览图并补用户使用指南 ([#94](https://github.com/qiaopengjun5162/assay/issues/94)) ([7f01091](https://github.com/qiaopengjun5162/assay/commit/7f010910c828302fc20675b922193f6b34d14f06))

## [0.2.8](https://github.com/qiaopengjun5162/assay/compare/v0.2.7...v0.2.8) (2026-11-27)


### Bug Fixes

* **web:** 前端阈值集中到 constants.rs，加 CI 门禁防跨语言漂移 ([#90](https://github.com/qiaopengjun5162/assay/issues/90)) ([1a46eb5](https://github.com/qiaopengjun5162/assay/commit/1a46eb5bd272c0de0ce0a588ba89c366145a304b))

## [0.2.7](https://github.com/qiaopengjun5162/assay/compare/v0.2.6...v0.2.7) (2026-11-27)


### Features

* **scripts:** news-check.sh，一条命令跑完公众号日报体检 ([#80](https://github.com/qiaopengjun5162/assay/issues/80)) ([783b7c8](https://github.com/qiaopengjun5162/assay/commit/783b7c8e4abff5d7316eb54e4f96e9c31bb33b0e))
* **scripts:** 加发报门禁三档，体检脚本支持 --export --gate 一条龙 ([#82](https://github.com/qiaopengjun5162/assay/issues/82)) ([9fb2f19](https://github.com/qiaopengjun5162/assay/commit/9fb2f1940b9ef1085b08fdebce13716b5edb575c))


### Bug Fixes

* **core:** 目录缺页必须报错，不再静默返回残缺目录 ([#87](https://github.com/qiaopengjun5162/assay/issues/87)) ([c4f6a2d](https://github.com/qiaopengjun5162/assay/commit/c4f6a2dd4efd6e3155e765df442feefc4ce711d9))
* **scripts:** 导出失败先提示二进制版本，操作单补前置检查 ([#85](https://github.com/qiaopengjun5162/assay/issues/85)) ([2edf9af](https://github.com/qiaopengjun5162/assay/commit/2edf9afde1e7edc9825cb89873bb55a2db7fa3c2))
* **scripts:** 门禁除零不再崩成 BLOCK，补通知拼接命令 ([#84](https://github.com/qiaopengjun5162/assay/issues/84)) ([ae13da3](https://github.com/qiaopengjun5162/assay/commit/ae13da32a2e7a32fd69454f58d13ece5d0c0e28c))

## [0.2.6](https://github.com/qiaopengjun5162/assay/compare/v0.2.5...v0.2.6) (2026-11-26)


### Features

* **core:** 支持 --source news: 直接读 qunmind 新闻条目 ([#75](https://github.com/qiaopengjun5162/assay/issues/75)) ([d9a22c1](https://github.com/qiaopengjun5162/assay/commit/d9a22c11420b95a5a5e88b56ab6b20795d9f7d96))


### Bug Fixes

* **core:** 新闻源声明列改为实际列，榜单标题不再写死浙江 ([#77](https://github.com/qiaopengjun5162/assay/issues/77)) ([b76bf16](https://github.com/qiaopengjun5162/assay/commit/b76bf16e4df709a77bbdf483ca4ec51930f2c6db))

## [0.2.5](https://github.com/qiaopengjun5162/assay/compare/v0.2.4...v0.2.5) (2026-11-25)


### Features

* **web:** 补全导航入口与首屏验证 CTA，降低术语负荷 ([#70](https://github.com/qiaopengjun5162/assay/issues/70)) ([bf622dc](https://github.com/qiaopengjun5162/assay/commit/bf622dcdc618c9d964e0887a3eabded417469214))


### Bug Fixes

* **release:** 终检下载防静默截断 + 路演补可复用问答 ([#64](https://github.com/qiaopengjun5162/assay/issues/64)) ([4a796db](https://github.com/qiaopengjun5162/assay/commit/4a796db484959145e0efd5469d760d1227b36aab))


### Refactoring

* **core:** platform() 改为借用 &self，消除运行时适配器 leak ([#68](https://github.com/qiaopengjun5162/assay/issues/68)) ([9a18d6b](https://github.com/qiaopengjun5162/assay/commit/9a18d6be467ea64964531d5abae20ea0c2f911c7))

## [0.2.4](https://github.com/qiaopengjun5162/assay/compare/v0.2.3...v0.2.4) (2026-11-23)


### Features

* **core:** 通用数据源适配器与复用演示 ([#62](https://github.com/qiaopengjun5162/assay/issues/62)) ([c222e8c](https://github.com/qiaopengjun5162/assay/commit/c222e8c528c78ae2bf48290bbd1d1724518d3d84))


### Bug Fixes

* **deps:** 升级 url 至 2.5.9 修复 RUSTSEC-2026-0592 ([#59](https://github.com/qiaopengjun5162/assay/issues/59)) ([76f5396](https://github.com/qiaopengjun5162/assay/commit/76f5396585159c2b29b9fb772cb38d3d8921ef93))
* **release:** 终检脚本扛住网络抖动并同步 v0.2.3 口径 ([#56](https://github.com/qiaopengjun5162/assay/issues/56)) ([9a39c8c](https://github.com/qiaopengjun5162/assay/commit/9a39c8c86a0548d8ff333144f9bec66daba04f88))

## [0.2.3](https://github.com/qiaopengjun5162/assay/compare/v0.2.2...v0.2.3) (2026-11-21)


### Bug Fixes

* **audit:** 深圳探针补匿名统计并更正最久滞后天数 ([#53](https://github.com/qiaopengjun5162/assay/issues/53)) ([4e19e13](https://github.com/qiaopengjun5162/assay/commit/4e19e13cfd950e13cc44c47ad9cb2e32b189586a))

## [0.2.2](https://github.com/qiaopengjun5162/assay/compare/v0.2.1...v0.2.2) (2026-11-20)


### Bug Fixes

* **release:** Windows sha256 用 LF，修发版资产自检 ([#41](https://github.com/qiaopengjun5162/assay/issues/41)) ([0a64b7c](https://github.com/qiaopengjun5162/assay/commit/0a64b7cf5ce20261a03d9da3a64edf0e5aeef2de))

## [0.2.1](https://github.com/qiaopengjun5162/assay/compare/v0.2.0...v0.2.1) (2026-11-20)


### Features

* **api:** ingest 子命令，把跑批产物灌进查询库 ([96e64a2](https://github.com/qiaopengjun5162/assay/commit/96e64a22b1458be95f668406e85bf42d7bb218cf))
* **api:** ingest 灌库闭环 + 修两个只在真实数据量下暴露的缺陷 ([7a235c2](https://github.com/qiaopengjun5162/assay/commit/7a235c25dfd66ae02827eed6049afd69746042ee))
* **api:** 只读查询后端骨架，证据仍留静态 ([7da07c8](https://github.com/qiaopengjun5162/assay/commit/7da07c828fc0ac5df5490569b80ab7ccc6822374))
* **api:** 只读查询后端骨架，证据仍留静态 ([f22032d](https://github.com/qiaopengjun5162/assay/commit/f22032d3c3d69714671252adbc66a276bd59136f))
* **audit:** 周度漂移巡检 + 补三道工程门禁 ([15d0628](https://github.com/qiaopengjun5162/assay/commit/15d0628eaf0896bdd073e053b9c678f759f5c7c5))
* **audit:** 周度漂移巡检，指标漂移自动开 PR ([2a69ef0](https://github.com/qiaopengjun5162/assay/commit/2a69ef04820a9f1b6713c3463523243c398943ef))
* **cli:** report-one 单数据集 Markdown 报告 ([54399fe](https://github.com/qiaopengjun5162/assay/commit/54399fe8301f2b6fe2a813cf26a238ce65b16bb4))
* **explain:** 模型端点/模型名/代理可配，并加一条命令验配置 ([bae8648](https://github.com/qiaopengjun5162/assay/commit/bae8648051193af9cdefc351462d89e3aa70f485))
* **explain:** 模型端点可配，加一条命令验配置，解读扩到 500 条 ([cf0b300](https://github.com/qiaopengjun5162/assay/commit/cf0b300de926808d00655f871fde21f30f511901))
* **export:** --split 产出全量索引与详情分片 ([014bd63](https://github.com/qiaopengjun5162/assay/commit/014bd632b5c947fd1fc1352fac1f05dc5c15b4c5))
* **export:** --split 产出全量索引与详情分片 ([ab69c62](https://github.com/qiaopengjun5162/assay/commit/ab69c623660510ba29b982aad7fbf9bf4abdd1fb))
* **gate:** 报告里的哈希必须对上证据，防跨批次拼产物 ([ad073a2](https://github.com/qiaopengjun5162/assay/commit/ad073a22f40dd8ef71ebf33c31d214fb9466e1ec))
* **gate:** 报告里的哈希必须对上证据，防跨批次拼产物 ([a4c2d15](https://github.com/qiaopengjun5162/assay/commit/a4c2d159f5f8b8c39d122e69c028c9f6835b4084))
* **gate:** 报告里的哈希必须对上证据，防跨批次拼产物 ([#28](https://github.com/qiaopengjun5162/assay/issues/28)) ([ad073a2](https://github.com/qiaopengjun5162/assay/commit/ad073a22f40dd8ef71ebf33c31d214fb9466e1ec))
* **history:** 跑批历史日志与站点曲线 ([e82f2c1](https://github.com/qiaopengjun5162/assay/commit/e82f2c15235c457f5352275ec10d3e96d5edcfb9))
* **history:** 跑批历史日志与站点曲线 ([#22](https://github.com/qiaopengjun5162/assay/issues/22)) ([929dc23](https://github.com/qiaopengjun5162/assay/commit/929dc23fdc0011028d52101e24e4275b1bdd4951))
* **history:** 跑批历史日志与站点曲线（并修正过期的定理数） ([929dc23](https://github.com/qiaopengjun5162/assay/commit/929dc23fdc0011028d52101e24e4275b1bdd4951))
* **pack:** 审计包单文件交付，解压一条 shasum 命令即可验 ([61808ad](https://github.com/qiaopengjun5162/assay/commit/61808adafa324ce48a49a6b0939412986e46d36b))
* **pack:** 审计包单文件交付，解压一条 shasum 命令即可验 ([ee76959](https://github.com/qiaopengjun5162/assay/commit/ee769595c9d2d2bc28f61b0c72441f421753f2be))
* **release:** 配置 release-please 与五平台二进制发布 ([#35](https://github.com/qiaopengjun5162/assay/issues/35)) ([76a9132](https://github.com/qiaopengjun5162/assay/commit/76a91326a7305db9c753f77d7bd53b308266962d))
* **reports:** reports 子命令 + 详情页下载入口 ([9f5306b](https://github.com/qiaopengjun5162/assay/commit/9f5306b35a94acb72e679a658f62d75f54b8a8b9))
* **reports:** 生成前 100 名单数据集报告并随站点发布 ([21fca47](https://github.com/qiaopengjun5162/assay/commit/21fca479df69fb5cdc6bfbe4d70b3c8c9cca7fe8))
* **web:** 一句话讲清这站在干什么，首屏换成一个真实案例 ([448d115](https://github.com/qiaopengjun5162/assay/commit/448d115b3cad13a1d1093dd371e81eeb8ae1330f))
* **web:** 可验覆盖从 100 扩到 500，并修好「完整性」把最差说成最好 ([7371e6c](https://github.com/qiaopengjun5162/assay/commit/7371e6c9cc5550d22cf0351ca6f17d0d9c439a49))
* **web:** 可验覆盖扩到 500 条，并修好「完整性」把最差说成最好 ([33b68a1](https://github.com/qiaopengjun5162/assay/commit/33b68a1549a1af4d3e232eb3c566dd0acde3d340))
* **web:** 按访客路径走查后补齐导航、分享与窄屏可用性 ([#29](https://github.com/qiaopengjun5162/assay/issues/29)) ([bc9e425](https://github.com/qiaopengjun5162/assay/commit/bc9e425f6054047f52f97d367b9406fe9b4cf753))
* **web:** 无障碍按 axe 判据过一遍，加 just a11y 门禁 ([#31](https://github.com/qiaopengjun5162/assay/issues/31)) ([1e517b6](https://github.com/qiaopengjun5162/assay/commit/1e517b67f816bf55a8cec67164ae7435a3de0291))
* **web:** 部门页（#/dept/&lt;部门名&gt;），同屏写清全量 N 与榜上 M ([#32](https://github.com/qiaopengjun5162/assay/issues/32)) ([b696260](https://github.com/qiaopengjun5162/assay/commit/b696260496f71c1794c99017fca1b2282f15bc37))
* **web:** 首屏改成一个具体案例，一句话讲清这站在干什么 ([6600948](https://github.com/qiaopengjun5162/assay/commit/66009481605ceee3abaf2d21790ac1b8526bcbba))
* **web:** 首页加部门榜（停更数 Top12） ([41dd8cd](https://github.com/qiaopengjun5162/assay/commit/41dd8cdbf57025b0ad46d552c945d503d1a0625f))
* 报告与证明的站内交叉引用闭环 ([#34](https://github.com/qiaopengjun5162/assay/issues/34)) ([95debb2](https://github.com/qiaopengjun5162/assay/commit/95debb28083e4a1b2bc31f893e22b36e6cbfdc89))
* 证据复核 verify-evidence 落库（逐份重算 SHA-256） ([0c125f2](https://github.com/qiaopengjun5162/assay/commit/0c125f286fea7fee9eeddadfe727f59fcb381c6c))


### Bug Fixes

* **api:** 最近一次 run 按日期取，空库返回 404 而非 500 ([6397e2c](https://github.com/qiaopengjun5162/assay/commit/6397e2c5fa2d8779150ca6d854e4b7d3369b98d4))
* **data:** 入库 data.json 与代码字段名不一致，并加检查防复发 ([025f620](https://github.com/qiaopengjun5162/assay/commit/025f62065ca56420224e002d8dbc285c84aa8d0b))
* **data:** 入库 data.json 与代码字段名不一致，并加检查防复发 ([#25](https://github.com/qiaopengjun5162/assay/issues/25)) ([025f620](https://github.com/qiaopengjun5162/assay/commit/025f62065ca56420224e002d8dbc285c84aa8d0b))
* **data:** 入库的 data.json 与代码字段名不一致，并加检查防复发 ([7559a5e](https://github.com/qiaopengjun5162/assay/commit/7559a5e61e71d20294505eadd522d0f4e21fd6b1))
* **just:** proofs recipe 改调 check-proofs 子命令 ([3669459](https://github.com/qiaopengjun5162/assay/commit/3669459caddc86fbaa38efc1123b6a12dfe645ca))
* **release:** 版本源改为独立文件，避免清空 Cargo.toml ([#38](https://github.com/qiaopengjun5162/assay/issues/38)) ([7d5df30](https://github.com/qiaopengjun5162/assay/commit/7d5df30c3b89bb9047a65b6b8fa634ddd5b4ee76))
* **release:** 虚拟 workspace 改用 simple 发版策略 ([#36](https://github.com/qiaopengjun5162/assay/issues/36)) ([db7d2db](https://github.com/qiaopengjun5162/assay/commit/db7d2dbd4a09e3de18ac5b601787b0523452e91f))
* **web:** 复核命令改成绝对 URL + 一键复制，评委真能验了 ([560e4c5](https://github.com/qiaopengjun5162/assay/commit/560e4c5e843d92369338ddd2c9fe1f1d7e920a1e))
* **web:** 复核命令改成绝对 URL + 一键复制，评委真能验了 ([3086627](https://github.com/qiaopengjun5162/assay/commit/3086627c37723dcc454b7fd9e82a53d321c261bb))
* **web:** 子路径部署 —— trunk public_url 改为相对路径 ([49d9c31](https://github.com/qiaopengjun5162/assay/commit/49d9c31168e7a3a6a3011055aa53bdeb20ee5294))
* **web:** 排序不再走 partial_cmp().unwrap()，NaN 不该白屏 ([eba768c](https://github.com/qiaopengjun5162/assay/commit/eba768c259e7994d2e0653c2149f20ec1c486b7c))
* **web:** 日期不从中间断行 ([#30](https://github.com/qiaopengjun5162/assay/issues/30)) ([ed58a9d](https://github.com/qiaopengjun5162/assay/commit/ed58a9dc29209cd08489a862911f226ab87b9228))
* **web:** 部门榜字段接进 UI，修 wasm clippy 的 dead_code ([ac25741](https://github.com/qiaopengjun5162/assay/commit/ac25741bf165aaf5a320451afec27ff20800f79b))
* 演示路径上两处过期文案 ([79922d5](https://github.com/qiaopengjun5162/assay/commit/79922d5bbe80f994c1a6c4563cf9d940aa315374))
* 页头日期不再写死，拼写门禁进 CI ([ea6d91f](https://github.com/qiaopengjun5162/assay/commit/ea6d91f241e7cae840ad41f8506809212d107885))
* 页头日期不再写死，拼写门禁进 CI ([aeaee4b](https://github.com/qiaopengjun5162/assay/commit/aeaee4bd73186593b7ec424232d26971ceea955a))


### Refactoring

* **api:** 把平台响应形状从 CatalogSource 边界上清掉 ([de23d5f](https://github.com/qiaopengjun5162/assay/commit/de23d5fa6718cc81f23d8470d4194cd962529904))
* **api:** 换平台只需新增一个 impl，并记下第二平台为什么接不上 ([19efeac](https://github.com/qiaopengjun5162/assay/commit/19efeacde757262f030faeecb749717f668b9f34))
* **checks:** 导出的键由结构体派生，不再手写 json! ([1f5bd2f](https://github.com/qiaopengjun5162/assay/commit/1f5bd2fbf75e478903b51c6a93951b5e1a2bfcfd))
* **checks:** 导出的键由结构体派生，不再手写 json! ([e6e46dc](https://github.com/qiaopengjun5162/assay/commit/e6e46dcddf4a45ca55fb4d2549b67a6faefdd5ba))
* **checks:** 导出的键由结构体派生，不再手写 json! ([#27](https://github.com/qiaopengjun5162/assay/issues/27)) ([1f5bd2f](https://github.com/qiaopengjun5162/assay/commit/1f5bd2fbf75e478903b51c6a93951b5e1a2bfcfd))
* **core:** 把阈值与判定收成一张表，并把这张表发布出去 ([1e6355d](https://github.com/qiaopengjun5162/assay/commit/1e6355d78fd530faacb3516a0bb7ef4886b92a1d))
* **core:** 把阈值与判定收成一张表，并把这张表发布出去 ([4d9d58e](https://github.com/qiaopengjun5162/assay/commit/4d9d58ebe51a8614d3fec9068539e355fbdd6ae6))
* **core:** 抽出 CatalogSource trait，加离线端到端测试 ([15a42c0](https://github.com/qiaopengjun5162/assay/commit/15a42c023996708f9908668574f508fee297e5da))
* 标识符改名 dataproof → assay ([0cd5e57](https://github.com/qiaopengjun5162/assay/commit/0cd5e5723363134dd5f0a8582ad46a7ea286bcca))
* 标识符改名 dataproof → assay ([bc19607](https://github.com/qiaopengjun5162/assay/commit/bc196078e653bbed5db742bb19438631b61213a0))
* 清理改名残留并给环境变量加双读过渡 ([6cb5f44](https://github.com/qiaopengjun5162/assay/commit/6cb5f44b700a892ec62e7f300eec3db29381bcdb))
* 证明门禁搬进 Rust CLI（dataproof check-proofs） ([4c11e5a](https://github.com/qiaopengjun5162/assay/commit/4c11e5a3c3b10d1745045cc39a74fe8279c03fbc))

## [未发布]

### 修复

- **web**：子路径部署 —— trunk public_url 改为相对路径
- **web**：部门榜字段接进 UI，修 wasm clippy 的 dead_code
- **just**：Proofs recipe 改调 check-proofs 子命令

### 文档

- **pitch**：6 分钟路演脚本 + 篡改演示脚本
- **readme**：CI 徽章与仓库链接
- 指向仓库与路演脚本
- **readme**：加在线演示地址
- 一页版项目说明 + 架构图
- **data**：入库聚合结果快照（summary + 两张榜单）
- 交接状态更新（main = 全 Rust，已上线）
- 补证明扩展性实测（500 条 63.9s / 5,923 定理）
- 离线构建预案实测（vendor 200MB，--offline 30s 通过）
- PLAN 与决策记录同步到全 Rust 现状
- 第二个平台的接口探查步骤
- 补齐 Agent 协作、经验库与工程模板

### 新增

- 数验 Assay 工程骨架
- **web**：榜单 / 详情 / 证明三页静态站
- **evidence**：证据包（确定性抓取 + SHA-256）+ 详情页展示
- **proof**：证明扩到前 100 名 / 2,355 条定理，改跑存证快照
- **pipeline**：一条命令跑通全流程，修掉目录快照缺口
- **explain**：AI 解释层 + 数字护栏
- **web**：首页加部门榜（停更数 Top12）
- **cli**：Report-one 单数据集 Markdown 报告
- **reports**：生成前 100 名单数据集报告并随站点发布
- **reports**：Reports 子命令 + 详情页下载入口

### 杂务

- **just**：Prove 与 evidence 默认 100 条，prove 直接读存证快照
- **secret-scan**：改用 gitleaks CLI
- **web**：加 .nojekyll，准备 GitHub Pages
- **pages**：用 Actions 发布 web/ 静态站

### 重构

- 全 Rust 工作区 + Leptos WASM 前端 (#1)
- **core**：抽出 CatalogSource trait，加离线端到端测试
- 证明门禁搬进 Rust CLI（assay check-proofs）

<!-- 由 git-cliff 生成，请勿手改 -->
