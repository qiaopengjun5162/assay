# Gallery 提交清单（表单，不是交文件）

> AdventureX 用 Gallery 表单收作品：填**项目介绍**、加**演示材料**、按活动页要求提交。
> 链接北京时间 **2026-12-15 00:00** 前可重复打开，作品截止以活动页为准——内部仍按 **12/7 22:00** 定线，
> 多出来的几天当返工与故障余量。**链接可重复打开意味着交了还能改**：别为怕填错而拖到最后一小时。
> 要粘的文字**不在这里另写一份**：唯一源是 `docs/archive/REGISTRATION.md`（数字已对 `web/data.json` 的 `summary` 核过）。
> 本文件只管三件事：交什么、按什么顺序、交完查什么。

## 一、填表前 10 分钟，先跑这 3 条

```bash
curl -s -o /dev/null -w "站点 %{http_code}  %{time_total}s\n" -L https://qiaopengjun5162.github.io/assay/
gh api repos/qiaopengjun5162/assay --jq '"默认分支 " + .default_branch + " / " + .visibility'
git log --oneline -1
```

期望：站点 `200`（2026-12-06 实测首字节 4.9 秒，海外 CDN 不快，别到现场才第一次打开）；
默认分支 `refactor/raw-table`；仓库 `public`。三条有一条不对，先修再填表。

## 二、字段对照表

| 表单字段 | 粘自 `docs/archive/REGISTRATION.md` 的哪一段 | 注意 |
|---|---|---|
| 项目名称 | 「项目名称」 | 带「数验 Assay」，别只写 Assay |
| 一句话介绍 | 「一句话介绍（按字数选一条）」 | 按表单字数上限挑最短那条 |
| 项目简介 | 「项目简介（100~200 字…）」 | 原样粘，**别现场改数** |
| 赛道 | 「赛道」 | 三：AI 基础设施与可信数据 |
| 团队 | 队长填 | 邮件里的链接是队长专属 |
| 项目链接 | 「链接」 | 站点与仓库两条都给 |
| 关键数字 | 「关键数字」 | 首页六个；赛事那句写「23,897 条目录全查 + 30 条深检」 |
| 局限 | 「边界」 | 不评准确性 / 样例级 / 脱敏按表头 |

> 表单的字段名在登录前看不到：Gallery 前半段是反爬挑战页（取回的 HTML 是被混淆的脚本）。
> 所以上表按「一张项目表通常要什么」列。真遇到表里没有的字段，答案仍去 `REGISTRATION.md` 找，**不要即兴发挥**。

## 三、演示材料（能传就传，不能传就贴链接）

按性价比排序：

1. **在线站点** <https://qiaopengjun5162.github.io/assay/> —— 评委点开即用，不装任何东西
2. **仓库** <https://github.com/qiaopengjun5162/assay> —— 默认分支已是这五天的主干
3. **10 页骨架** 已并入 [`../PITCH.md`](../PITCH.md) 的「附六：10 页骨架（历史版）」（要 PDF/PPT 见第六节）
4. **截图 3 张**：首页六格数字 / 某数据集的证据页（哈希 + 重算按钮）/ 证明页（定理清单）
5. **可选 60 秒录屏**：本机 `just serve` 后录，现场断网也能放

## 四、交完回看 3 项

- 链接能点开、图片显示出来（不是裂图）、长文本没被截断
- 用**无痕窗口**（未登录）打开站点与仓库——评委没有你的 cookie
- 把提交时间与回看结果记到 `docs/archive/DELIVERY_2026-12-04.md` 末尾，别只存在脑子里

## 五、断网降级

`just serve` 起本机静态站（`web/` 是构建产物，已入库）；再退一步用第四节那三张截图；
再退一步只拿 [`../PITCH.md`](../PITCH.md) 附六那十页的页面文字讲——十页纸也能讲完 5 分钟。

## 六、导出 PDF / PPT

```bash
npx --yes @marp-team/marp-cli docs/PITCH_DECK_ZH.md --pptx --allow-local-files
npx --yes @marp-team/marp-cli docs/PITCH_DECK_ZH.md --pdf  --allow-local-files
```

> 归档注：`docs/PITCH_DECK_ZH.md` 已并入 [`../PITCH.md`](../PITCH.md) 附六并删除，
> 重跑上面两条命令前先把那十段抽回一个单独文件。现行导出方式是 `just pitch-export`。

本机当前没有 pandoc / marp / Chrome，第一次跑会下载工具链。
**提前在能联网的地方跑通一次**，别在截止前 10 分钟才第一次试。

---

一句话总结：**评委真正会点开的是站点和仓库，表单只是门。** 门要正经打开，但别把时间全花在门上。
