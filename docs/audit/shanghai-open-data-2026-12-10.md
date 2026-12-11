# 上海市公共数据开放平台：目录可直连，样例级可取但不可存证（2026-12-10 收）

> 来源：<https://data.sh.gov.cn/view/developer-center/index.html>（开发者中心）、
> <https://data.sh.gov.cn/view/data-resource/index.html>（数据资源）、
> <https://data.sh.gov.cn/view/detail/index.html>（详情页，实测 13 条：接口 9 条、产品 4 条；2026-12-11 另复核 2 条产品）。主办单位：上海市数据局。
>
> 指南原文：<https://data.sh.gov.cn/assets/data/%E4%B8%8A%E6%B5%B7%E5%B8%82%E5%85%AC%E5%85%B1%E6%95%B0%E6%8D%AE%E5%BC%80%E6%94%BE%E5%B9%B3%E5%8F%B0%E6%93%8D%E4%BD%9C%E6%8C%87%E5%8D%9720250527V3.0.0.pdf>
> （《上海市公共数据开放平台操作指南》V3.0.0：66 页、A4、PDF 1.7、CreationDate 2025-05-27、
> 作者「朱颖」、Creator「WPS 文字」；10,762,022 字节，
> sha256 `2edb1bd38c19f73e6f8e3db1958db7c99ebc33d0314514361103891013ef342f`，
> 快照 `sources/snapshots/c93f8927e71a1372.pdf`）。**这一份不在瑞数范围内**：`/assets/data/` 下
> curl 裸请求 200、带 `Content-Length`，脚本 UA 与浏览器 UA 拿到的字节逐字节相同——
> 页面被挡、指南不挡，所以「平台到底要什么」有了一手凭据（第十一节）。
>
> 接口调用指南：<https://data.sh.gov.cn/assets/data/%E6%8E%A5%E5%8F%A3%E8%B0%83%E7%94%A8%E6%8C%87%E5%8D%97V2025.pdf>
> （《数据接口调用指南》V2025：9 页、A4、CreationDate 2025-08-28、作者「Admin」、
> Creator「WPS 文字」；871,833 字节，
> sha256 `21096c94e83ba0861440e1f0abd20e8d7a5d695fb6d217a61174eb97df700e85`，
> 快照 `sources/snapshots/8dd832c830517852.pdf`）。它讲的是**数据接口**怎么调，
> 而我们能免登录 curl 的是**目录接口**——两者不是同一类（第十二节）。
>
> **这一页纠正了 [`ifopendata-2026-12-10.md`](ifopendata-2026-12-10.md) 第七节与 `docs/DECISIONS.md`
> D25 表格里上海那一行**：那里写的是「整站挡，连接口路径都进不去」，实测证明挡的只是页面 HTML
> 与 `/zq/` 下的接口，目录接口 curl 裸请求即可。
>
> 抓取方式：页面有瑞数动态防护（HTTP 412 + `$_ts` 混淆脚本），`curl` 拿不到；加
> `--disable-blink-features=AutomationControlled` 的 headless Chrome 能过挑战，拿到渲染后的
> DOM 与它发出的全部 XHR（用 CDP 抓，请求体与响应体都是原始的）。
>
> **数字的时点**：本篇的数字分两批，别混着加总。目录层（第二到第四节、第八节）是
> 2026-12-10 20:59 扫完 10,768 条时的值；详情层（第五节、第七节）是 21:10 到 21:40 之间
> 逐条打开详情页取的值。平台数据在涨：同一批口径下 10,765 → 10,768、无条件开放
> 5,669 → 5,672、数据接口 6,488 → 6,491、教育科技 794 → 796、文化休闲 547 → 548。
> **引用数字必须带时点。**
>
> 2026-12-11 复核（第四节、第五节末的小节）：目录层用两种 `sort` 扫了五遍，`totalCount` 恒
> **10,764**；详情层另取 2 条产品。复核**改掉了第四节「`datasetId` 42.9% 为空」那句**（别再引
> 6,147），并发现**逐页扫可能重复、可能漏条**——单次全量扫**不保证**是全集（判据见第四节）。

## 一、一句话

目录接口（`es-search`）**免登录、无瑞数、curl 裸请求即可**，字段名在目录层就有；**字段类型 /
长度 / 说明与样例行都在 `/zq/` 下，curl 拿不到**（瑞数签名一次性，带参数重放是 400）。
但**浏览器路径三件套都拿得到**：接口资源的样例在详情接口的 `sample_data`，产品资源的样例在
`data_set_senior_preview`，字段类型与长度在 `open_list_fields`（第五节实测 13 条）。
所以准确说法是：**目录层 curl 可体检，样例级必须过浏览器、且拿到的字节不可复现**——
assay 的「表头 + 5 行样例」在数据上成立，在存证上不成立。

操作指南把边界说清楚了（第十一节）：**实名认证是平台账号体系的硬要求**（自然人实名认证、
法人一证通），但它挡的是**文件下载与有条件开放接口的调用**——`res_url` 写「通过实名认证并登录
状态下才可查看」，指南第 54 页写 token 只用于有条件开放接口。**字段定义与样例行不需要登录**：
浏览器过瑞数挑战后就拿到了（第五节实测）。所以「平台不给」不成立，准确说法是**匿名脚本路径
不给**；而走浏览器拿到的那份字节不可复现（瑞数挑战每次都不同），才是真正的硬约束。

接口调用指南把两类接口分开了（第十二节）：**数据接口**要实名认证 + token 写在 http header
（个人 token 3 个月手动续期），分页是 `limit` / `offset`；**目录接口**（我们实测的 `es-search`）
免登录、无 token，分页是 `pageNum` / `pageSize`。所以「平台要实名」与「目录接口免登录」不矛盾。

## 二、规模（接口真值，不是页面渲染）

`GET /interface/idmp-api/gateway/portal/statis/side_bar?datatype=0&status=3`，
curl 实测 200；2026-12-10 实测 6,755 字节（字节数随平台数据变化，上一轮是 7,561）。
7 个顶层键：

| 顶层键 | 数值 |
|---|---|
| `dataarea`（17 项） | 民生服务 2,178、经济建设 1,932、城市建设 1,718、教育科技 796、资源环境 727、卫生健康 555、文化休闲 548、公共安全 537、机构团体 494、社会发展 340、道路交通 333、信用服务 214、工业制造 117、社保就业 98、农业农村 79、气象服务 68、绿色低碳 34；**合计 10,768** |
| `opentype` | 无条件开放 5,672 / 有条件开放 5,096；**合计 10,768** |
| `datatype` | 数据产品 6,504 / 数据接口 6,491；**合计 12,995**（比总数多 2,227，见第三节） |
| `sourceorg` | 70 项，每项带 `org_id`（雪花 ID）与 `category`；**合计 10,617**（少 151） |
| `evaluation` | 评分 0 到 5 六档：0 → 10,252、1 → 20、2 → 14、3 → 11、4 → 51、5 → 420；**合计 10,768** |
| `otherdata` | 慧源共享 83、上图共享 788（站外，计数是字符串） |
| `high_quality_count` | 0 |

`es-search` 无筛选全量扫 1,077 页得 **10,768 条**，扫描期间 `totalCount` 恒为 10,768。

**领域 17 项加总 = 10,768**，与全量一致。但**逐项对不上**：`side_bar` 的经济建设 1,932 /
社会发展 340，全量行字段是 1,931 / 341——两处各差 1、互相抵消，加总才相等。
`sourceorg` 少 151 条说明它不是同一份底表：它用简称，全量 `orgName` 用全称
（库帕思 13 = 12 + 1 条联名）。

## 三、四处口径分叉（接口原样如此）

**一、`side_bar.datatype` 比总数多 2,227。** 6,504 + 6,491 = 12,995，比 10,768 多 2,227。
机制已测清：ES 侧 `openResType` 是**多值字段**，一条资源可以同时是「数据接口」和「数据产品」。

- 全量 10,768 条的**行字段** `openResType` 只有两个值：数据接口 6,491 + 数据产品 4,277
  （相加 = 10,768）。行只序列化一个值，双标的那批显示为「数据接口」。
- 筛选按多值匹配：`openResType=数据接口` → 6,491，`openResType=数据产品` → 6,499。
- 双标 = 6,499 + 6,491 − 10,768 = **2,222**；6,499 − 2,222 = 4,277，与行字段计数逐字对上。
- 数据产品筛选集 6,499 行里，行字段是数据产品 4,277 + 数据接口 **2,222**。
- 两集非空 `datasetCode` 交集 1,430；同一 code 除 `openResType` 外逐字相同，只有 4 条
  `previewCount` 不同（它会漂，见第五节）。
- 双标 doc 的 `dataResources` 有 2 到 3 项：1 项无参 + `接口调用说明_json_<code>.docx` +
  `接口调用说明xml_<code>.docx`（JSON 与 XML 两套接口）。
- `side_bar` 隐含的双标是 2,227，比 ES 的 2,222 **多 5，未解释**。

**二、`filter-box` 与 `es-search` 不同口径。** `filter-box` 按**行字段**收窄，`es-search` 按
**多值**匹配：

| `filter-box` 入参 | `dataarea` 合计 | `opentype` | `datatype` |
|---|---|---|---|
| 无 `openResType` | 10,768 | 5,672 + 5,096 | 数据产品 6,504 + 数据接口 6,491 |
| `openResType=数据接口` | 6,491 | 2,636 + 3,855 | 数据产品 2,227 + 数据接口 6,491 |
| `openResType=数据产品` | **4,277** | 3,036 + 1,241 = 4,277 | **只有**数据产品 6,504（未随筛选收窄） |

于是「数据产品」有三个数：**6,504**（`side_bar` 与 `filter-box.datatype`）、**6,499**
（`es-search` 筛选）、**4,277**（行字段与 `filter-box.dataarea`）。数据接口四处一致 6,491。

**三、`sourceorg` 只合计 10,617**，比总数少 151；它用简称，全量 `orgName` 用全称。

**四、两个数字代码空间方向相反。** 详情接口的 `open_res_type` 是 `0` = 数据产品、
`2` = 数据接口（13 条样本与 `dataset-recommand` 的 6 条一致）；页面 query 参数 `datatypequery`
却是 `0` → 数据接口、非 0 → 数据产品。**同一个「0」在两处指相反的东西**，照着其中一处
推另一处必错。

对外写数字时只能引总数或开放属性那一组，别把资源类型两组相加当总数——这正是不变量 10 那句
「同一个概念有两种算法时，错的那一处不会报错，只会安静地给出另一个答案」的形状。

## 四、目录接口 `es-search`：curl 直连，请求体已试对

`POST /interface/idmp-api/gateway/portal/resource/es-search`

```json
{"appScenarios":"","dataDomain":"","datasetKeyword":"","fieldListKeyword":"",
 "openResType":"","openType":"","orgId":"","pageNum":1,"pageSize":10,
 "generalScore":"","resourceKeyword":"","sort":"openDate:desc","isHighQuality":""}
```

**上一次报 `{"status":-1,"msg":"系统内部出现错误"}` 的原因是 `Content-Type`，不是请求体。**
实测四组对照（body 完全相同）：

| Content-Type | 结果 |
|---|---|
| `application/x-www-form-urlencoded` | 200，33,798 字节，`code=200`，10 条 |
| `application/json` | 200，**127 字节**，`{"status":-1,"msg":"系统内部出现错误","data":{},"timestamp":…}` |

body 是 JSON 字符串、却要用 form 的 Content-Type——页面自己的 `util.ajax` 就是这么发的
（默认 `application/x-www-form-urlencoded`，另有一份 `urls` 白名单对特定接口改 JSON）。
`sort` 留空也能过（只是排序不同），所以上次那份 body 本身没有错。

实测到的其它约束：

- **`pageSize` 被硬限为 10**：50 / 100 / 200 / 500 / 1000 / 5000 全部返回 10 条、字节数与
  `pageSize=10` 完全相同。**全量 10,768 条要 1,077 次请求。**
- **翻页正常，但并列值上顺序不稳定**：`pageNum=1077` 返回 8 条（最后一页），`1078` 越界返回
  `content: []` 且 `code=200`。**同一条会出现在相邻两页，另一条会被跳过**——机制是 `openDate`
  大量并列（同一 epoch 几十条），并列内顺序每次请求都可能不同。2026-12-11 五次全量扫，**行数
  每次都是 10,764、始终等于 `totalCount`**，去重后分别是 **10,762**（`openDate:asc`，
  `AC5002015039` 在第 14/15 页、`AC5002015025` 在第 16/17 页各出现两次，两行除页号外逐字段
  相同）、**10,764**（同 `sort` 复跑，无重复）、**10,763**（再复跑，1 条重复）、**10,759**
  （`updateDate:asc`，5 条重复）、**10,762**（第十四节那段脚本原样再跑一次，又是 2 条重复）。
  `openDate:asc` 那遍与 `updateDate:asc` 那遍逐条比过：**有重复就有漏条**——前者漏的正是
  后者独有的那 2 条，反过来后者漏的是前者独有的 5 条，两次**并集才等于 10,764**。
  **它是偶发的、重复条数不定（0 / 1 / 2 / 5）**，所以判据不是「必须扫两遍」，而是
  **扫完必须校验「行数 == `totalCount` 且去重数 == 行数」**：行数对得上证明不了集合完整
  （五次行数全对），去重数小于行数就说明有重复、也就有漏条，得重扫或取并集。
- **`sort` 只认 `<字段>:<asc|desc>`**：`openDate:desc` / `openDate:asc` / `updateDate:desc` /
  `updateDate:asc` 都可用；写不存在的字段或不带冒号（`openDate:descending`）→
  **`{"code":200,"data":null}`（24 字节），不报错、静默返回空**。
- **筛选与 `side_bar` 逐项吻合**：`openType=无条件开放` → 5,672；`dataDomain=民生服务` → 2,178；
  `dataDomain=城市建设` → 1,718；`dataDomain=资源环境` → 727；`openResType=数据接口` → 6,491。
  统计与筛选是同一份口径。
- **没有限流**：连续 40 次请求 8.5 秒（0.21 秒/次），全部 200、全部合法 JSON。全量约 4 分钟。
- **响应会被随机截断**（见第六节），重试即恢复。
- **「空」有四种形状**，接源要分别认：
  - `sort` 写错或 `pageNum=9999` → `{"code":200,"data":null}`；
  - 越界一页（`pageNum=1078`）→ `data.content: []`，`totalCount` 仍是 10,768；
  - 关键词 0 命中（含关键词与 `openResType` 组合）→ `data.content: null` + `totalCount=0`；
  - `isHighQuality=1` → `{"code":200,"data":null}`。
- **`datasetCode` 有 42.9% 是空串，`datasetId` 恒非空**（2026-12-11 全量 10,764 行，程序判定）：
  `datasetCode` 空 4,621 / 非空 6,143；`datasetId` 空 **0** / 非空 10,764；两者都非空的 6,143 行
  **逐条相等**（不等 0 行），`datasetId` 非空而 `datasetCode` 空 4,621 行。
  **详情层覆盖率是 100%**：`AA4002016032` 正是 `datasetCode` 为空的那批，
  `/zq/api/data_set/AA4002016032/` 照样 200（2,695 字节）。
  （2026-12-10 那版写的是「`datasetCode` / `datasetId` 有 42.9% 是空串……详情层最多只能覆盖
  非空那 6,147 条」——空的那批 4,621 一字不差，错的是「哪个字段空」与由此推出的覆盖率。）
  空的那批全是旧数据（2026-12-10 实测：空批 `updateDate` 最早 2021-12-24，非空最早 2025-04-29）。
- **`previewCount` 会漂**：两集交集 1,430 条里有 4 条不同。它是浏览量（第五节），不是稳定字段。
- **未知键被静默忽略**：请求体里加 `companyFlag=1` / `companyFlag=0`，`totalCount` 都是 10,768；
  `openResUseType=无条件开放` 同样不筛。**不能靠「传了没报错」判某个键有效。**
- **`companyFlag` 同时是行字段**（请求体里传它不筛，见上一条）：全量 10,764 行里 `0` → 10,707 行、
  `1` → **57 行**（`0` 的 `orgName` 前八全是区政府）。`1` 也**不等于「企业资源」**——57 行里含
  **上海图书馆 5 行**（事业单位）、上海随申行智慧交通科技 20、上海库帕思科技 12、
  中国电信上海分公司 9、上海数据集团 6、中国移动上海 1、中国联合网络通信上海 1、
  智元创新(上海)科技 1，以及两条联名（库帕思 + 松应、飞来飞去 + 上海戏剧学院）。
  这 57 行里无条件开放 53 / 有条件开放 4，数据产品 53 / 数据接口 4。
- **`openResType` 只认两个值**：数据接口 / 数据产品；`数据应用` / `应用` / `数据资源` 都是
  `totalCount=0` + `content: null`。
- **`filter-box`（POST）按当前筛选返回 `dataarea` / `datatype` / `opentype` 三个 facet**，
  口径与 `es-search` 不同（第三节）。它由页面驱动，`sort` 传空串。

每条资源带 **35 个键**：名称、类型、领域、开放属性、描述（`openListAbstract`）、
**数据来源部门**、浏览 / 下载 / 调用次数、格式（`resFileTypes`）、更新时间（`updateDate`，
秒级 epoch）、**`fieldList`（字段名 + `fieldId`）**、`dataResources`（资源文件清单）；此外还有
`appScenarios`、`companyFlag`、`couThemeCls`、`createDate`、`dataLabel`、`dataSourceOrgId`、
`datasetCode`、`datasetId`、`datasetOrderName`、`deptThemeCls`、`generalScore`、`hasMap`、
`isHighQuality`、`keyword`、`openDate`、`openRate`、`openResUseType`、`orgId`、`orgPriority`、
`status`、`tableToFileStatus`。
`datasetId` 的形态（2026-12-11 全量）：`O+数字` 6,145、纯数字 3,747、`AA+数字` 108、
32 位十六进制 60、其余 704 行是 `AC5002…` / `AH1002…` / `AQ2002…` 这类短前缀（702 种取值）。

## 五、详情与样例行：curl 进不去，浏览器三件套都拿得到

| 用途 | 地址 | 方法 | curl 实测 |
|---|---|---|---|
| 详情 | `/zq/api/data_set/{datasetId}/` | GET | **412**（瑞数挑战） |
| 样例行（产品） | `/zq/api/data_set_senior_preview/` | GET | **412** |
| 评价 | `/zq/api/data_set/{datasetId}/evaluate/` | GET | **412** |
| 样例行（接口） | 详情接口的 `sample_data` 字段 | — | 同详情，412 |

**带瑞数参数与 Cookie 重放也不行**：把 CDP 抓到的完整 URL（含 `?eWocP5eA=…`）连同请求头一起
用 curl 重发，返回 **HTTP 400、6 字节**。原因在抓到的请求头里看得到——`eWocP5eA` 同时出现在
query 与 header 里，**而且每个请求的值都不同**（同一次页面加载里，详情与两次 evaluate 的
三个值互不相同）。签名是一次性的、绑定当次请求，无法离线复现。

浏览器路径实测 **13 条**（接口 9 条、产品 4 条），三件套都拿得到。13 条的 `datasetId`
与打开方式如下，复核时按同样的 `type` 参数打开（它决定发不发 `senior_preview`）：

- **接口 9 条**：`12390`、`O1928138382025620`、`10322`（用 `type=cp` 打开）；
  `O2813839692026023`、`O1928138392025313`、`5723`、`8915`、`O2813839692025074`、
  `O9351157992025001`（用 `type=jk` 打开）。
- **产品 4 条**：`O1518420672026011`（`senior_preview='0'`，返 400）、`8591`、
  `O1928138412025016`、`5682`（都是 `type=cp`）。

前 3 条接口是**特意用 `type=cp` 打开的**——为的是验证下面那条「发不发 `senior_preview` 由
`type` 决定，不由资源决定」；同样的接口资源用 `type=jk` 打开就不发那个请求。

### 样例行有三条路，条件各不相同

| 资源 | 样例在哪 | 实测 |
|---|---|---|
| 数据接口（`open_res_type=2`） | 详情接口的 `sample_data`（JSON 字符串） | 9 条里 8 条有，**行数 10 / 12 / 16 / 20 不固定**；1 条（`8915`）`total_rows=0`、`total_size='-'`、无样例 |
| 数据产品且 `senior_preview='1'` | `data_set_senior_preview` | 200，`{columns, index, data, count}`；行数不固定（实测 11 行，以及 4 行含表头即 3 行数据） |
| `senior_preview='0'`（文件型产品、接口） | 无 | 该接口返 **400「该资源不存在!」**；`res_url` 写「通过实名认证并登录状态下才可查看」 |

`senior_preview` 请求**发不发由 URL 的 `type` 参数决定，不由资源决定**：`type=cp` 发
（7 个请求），`type=jk` 不发（6 个）。所以「数据接口详情页不发这个请求」是 `type=jk` 的
副作用——用 `type=cp` 打开接口资源也会发，返 400。它靠什么定位数据集仍未确认
（URL 里没有业务参数，可能是会话或 Referer），但确实按当前详情页返回对应数据。

### `senior_preview.columns` 不能当表头

| 资源 | `columns` | 与 `open_list_fields` | 真表头在哪 |
|---|---|---|---|
| `8591` 虹口区医院信息 | 序号 / 名称 / 类别 / 医疗机构 / 地址 | 集合一致（5/5） | `columns` |
| `O1928138412025016` 徐汇区历史积水表 | 5 列，含 `1-30年一遇2-50年一遇3-100年一遇` | 集合一致（5/5） | `columns` |
| `5682` 义务教育招生咨询 | `2021年上海市义务教育阶段入学报名服务信息` + `Unnamed: 1` 到 `Unnamed: 5` | **交集 0/6** | **`data[0]`**（与 `open_list_fields` 集合完全一致） |
| `AA4002016032` 上海第二工业大学图书资源信息 | `上海第二工业大学图书资源信息` + `Unnamed: 1` / `Unnamed: 2` | **交集 0/5** | **`data[0]`**（`序号` / `数据项` / `" 值（2020）"`，**表头单元格带前导空格**） |

第三条是 pandas 未指定 header 的产物：标题行被当成列名，其余列叫 `Unnamed: N`，真表头在
`data[0]`，**实际数据只有 10 行**。**表头一致性判定必须用 `data[0]` 与 `open_list_fields`
交叉，不能信 `columns`。**

第四条是**转置表**：`data[0]` 的三列是「序号 / 数据项 / 值」，`open_list_fields` 的 5 个字段名
（`报刊数量` / `电子文献资源数量` / `图书册数` / `生均图书册数` / `去年图书流通率`）出现在**数据
单元格里**而不是表头里，**只有 3 行数据**（`count=4` 含表头行），5 个字段里只出现 3 个。
**这条按列名比必然判「不一致」，而它其实是一致的**——表头一致性判定在这里失效。

徐汇区那条的 55 个样例单元格里 **34 个是纯星号**（脱敏），对空值率与一致性判定没有信息量。

### 字段定义两套，真实长度只在其中一套

- **`open_list_fields[]`** = `{id, field_id, field_name, field_type, field_length, field_desc}`。
  `field_type` 实测三种：`字符型C` / `整型I` / `长文本text`；`field_length` 是**真实值**
  （255 / 256 / 64 / 11 / 2000 / 8 / 4 / 10 / 0，或 null）。
  `field_desc` 与 `field_name` 在政府资源上**全是复制**（5/5、14/14、21/21、2/2）；
  只有企业资源是英文 `field_name`（remark / title / category / url）配中文 `field_desc`
  （评论 / 标题 / 发布时间 / 网址）。
  2026-12-11 另见**第三种形状：整列 `null`**（`AA4002016032` 5/5，`field_length` 也全 `null`），
  而 `companyFlag=1` 的 `O6411220982026004`（上海图书馆）仍是 6/6 复制——**「企业资源才不是复制」
  这条推论不成立**，`companyFlag` 与字段说明的写法没有对应关系。
- **`api[].output_param`** = `{中文名称, 英文名称, 定义说明, 数据类型, 数据长度}`。
  数据类型 100% 是「字符型」、长度 100% 是 `100`——**模板占位**，与 `open_list_fields` 的
  真实长度互相矛盾。接口资源 `api` 恒有 2 项（`url_type` = XML 与 JSON）。
- **对齐口径**：`open_list_fields.field_name` 是中文显示名（「街道园区名称」），样例列名是
  英文（`street_name`），两者对不上；能对齐的是 `output_param` 的 `英文名称`（`STREET_NAME`）
  与样例列名，需大小写归一。

### 两个语义现在确认了

- **`previewCount` = 详情页 `visit_count`（浏览量）**，不是样例行数、不是记录数。
  13 条样本里 12 条 `previewCount` 比 `visit_count` 少 1（**我这次访问本身加 1**），
  1 条少 3（我访问过两次）；`download_count` 13/13 逐条相同、`interface_called_count` 7/7 相同。
  **它更不能当样例覆盖率代理。**
- **记录数是详情层的 `total_rows`**（实测 155,150 / 3,199 / 355 / 220 / 104 / 40 / 18 / 12 / 0），
  `total_size` 与之配套（`16 MB` / `436 KB` / `56 KB` / `4 KB` / `1 KB` / `-`）。

`dataset-recommand`（GET、无业务参数）返回 6 条，条目同时带 `open_res_type` 与 `openResType`，
是第三节第四处那个代码空间的一手证据；它靠什么定位当前数据集未确认。

`res_url` / `desc_file_url` 写的是「通过实名认证并登录状态下才可查看」或「申请通过后在登录
状态下才可查看」，下载与接口调用要实名登录。指南第 14 页的搜索范围里同时列着
「文件名(产品文件、接口样本文档、接口说明文档)」与「数据项(字段名称、字段描述）」——
字段描述与接口样本文档是平台自己的检索维度，也就是说它们存在、且被索引；我们拿不到是因为
`/zq/` 在瑞数后面（过挑战靠浏览器，**不需要登录**）。

### 2026-12-11 复核的两条（产品）

用 `type=cp` 打开，两条都发出 7 个请求、详情接口都是 200（curl 仍是 412）：

| | `AA4002016032` | `O6411220982026004` |
|---|---|---|
| 标题 | 上海第二工业大学图书资源信息（上海市教育委员会） | 上海图书馆用户与借阅数据（上海图书馆） |
| `dataset_code` | **`''`（空）** | `= dataset_id` |
| 开放属性 | 无条件开放，`level=A0+B0+C0` | **有条件开放**，`level=A1+B1+C1` |
| 样例行 | `senior_preview='1'` → 200 / 232 字节，**只有 3 行数据** | `senior_preview='0'` → **400「该资源不存在!」** |
| 规模 | `total_rows=10` / `total_size='10 KB'` | **`total_rows=0` 但 `total_size='133 MB'`** |
| 文件 | `docType` 2 项，`file_type` 是 `csv,json,rdf,xlsx,xml` 数组，`file_row=5` | 单项 **`rar`**，`file_row=0` |
| 字段定义 | 5 项，`field_desc` / `field_length` 全 `null` | 6 项，`field_desc` = `field_name` 复制 |
| `sample_data` | `''`（空串） | `None` |
| `res_url` | 通过实名认证并登录状态下才可查看 | 申请通过后在登录状态下才可查看 |
| 其它 | `reason='数据为B类单位高校数据，后续数据不再更新。'`、`open_list=701`、`is_typical=True` | `reason='静态数据'`、`open_list=23875`、`is_typical=True`、`open_condition` 是一长串使用条件（含「不得用于挖掘个人敏感信息」） |

三条新证据：

- **`total_rows=0` 不等于「没有数据」**：`O6411220982026004` 写 0 行却有 133 MB，且只有 `rar`
  一种格式、没有标准化附件（第十一节说标准化附件会自动生成 csv / xls / json / xml / rdf）。
  第五节那条 `8915`（`total_rows=0`、`total_size='-'`）是另一种形状，**两种都得认**。
- **目录层与详情层的 `dataLabel` 会分叉**：目录层 `dataLabel=''`，详情层 `data_label='其他'`；
  而 `AA4002016032` 两侧一致（`SODA2022,教育,SODA2023`）。
- **第九节那两行 `datasetName` 计数本轮复算逐字对上**（前导 8 / 尾随 26 / 中间含空格 38），
  只是「汉字夹空格」这个说法偏宽：38 条里两侧都是汉字的只有 1 条，其余是汉字与数字 / 括号
  之间的空格。`dataDomain` / `openResType` / `openType` / `orgName` / `resFileTypes` 仍是
  0 条带空白（程序判定，用 `ascii()` 转义后判，不看终端渲染）。

复核方式与 2026-12-10 那批相同（第十四节的 CDP 三步）。两条的打开参数：
`AA4002016032`（`type=cp`、`companyFlag=0`）、`O6411220982026004`（`type=cp`、`companyFlag=1`）。

## 六、响应会被随机截断（接源时的硬约束）

`es-search` 用 `Transfer-Encoding: chunked`、**没有 `Content-Length`**，大响应会随机断在中途：

同一页（`sort=updateDate:asc&pageNum=3`，正常 195,822 字节）连打 6 次：5 次完整且 sha256
完全相同，1 次只到 **97,297 字节**（正好一半），JSON 解析失败。另一轮里第 3 页连续两次失败
（一次「Unterminated string」、一次 utf-8 解码到末尾），第三次成功。

**所以**：抓取必须重试 + 校验完整性（解析成功或尾部结构），否则会把半截字节当原始字节算
哈希——那直接踩不变量 3「哈希只算原始字节」。没有 `Content-Length` 可以对，**只能用解析成功
或尾部闭合来判**。这是接这个源时第一个要写对的工程细节。

## 七、目录层能判什么、不能判什么

「目录层」是匿名 `curl` 能拿到的；「详情层」要过瑞数——**拿得到但存不住**（挑战每次字节都
不同，不变量 4「同一批重跑结论逐字相同」不成立）。

| assay 的判定 | 目录层（curl） | 详情层（浏览器） | 备注 |
|---|---|---|---|
| 描述长度 `desc_len < 10` | **够**（`openListAbstract`） | — | |
| 滞后天数（> 90 / 365） | **够**（`updateDate` 秒级 epoch） | — | 107 条 `updateDate` 晚于抓取时刻（偏移 +7.4 到 +13.4 小时，106 条来自青浦区），会算出负滞后 |
| 声称周期已逾期 | **够**（`openRate` + `updateDate`） | — | |
| 无列清单 | **够**（`fieldList` 给字段名） | **够**（`open_list_fields` 给类型 / 长度 / 说明） | `fieldList` 空只有 19 条 |
| 停更词表 | **够**（`status` / `openRate`） | — | `status` 全为「已发布」 |
| 字段一致性（表头 vs 样例） | **不够** | **够，但表头要用 `data[0]`** | `senior_preview.columns` 可能是 pandas 假表头（`Unnamed: N`）；接口侧对齐要走 `output_param` 的 `英文名称`；**转置表（字段名在数据单元格里）按列名比不出来**，见第五节末 |
| 空值率 | **不够** | **够，但占位值要算空** | 样例里有字符串 `"null"`（7 处 / 16 处）与 `"-"`，只认空串会低估 |
| 样例覆盖率 | **不够** | **不够** | `previewCount` 已确认是浏览量，`total_rows` 才是记录数；覆盖率仍无代理 |
| 类型一致性 | **不够** | **不够** | `open_list_fields.field_type` 侧有三种类型，`output_param` 侧 100% 是模板「字符型」；两侧不能互证 |

## 八、目录层三批样本实测（各 100 条）

| 样本 | 滞后 最小 / 中位 / 最大（天） | > 90 天 | > 365 天 | 字段清单缺失 | 描述 < 10 | `previewCount=0` |
|---|---|---|---|---|---|---|
| `openDate:desc`（最新 100） | 0 / 5 / 21 | 0 | 0 | 0 | 0 | 25 |
| `openDate:asc`（最旧 100） | 0 / 443 / 1,812 | 69 | 56 | 1 | 2 | 0 |
| `updateDate:asc`（最久未更新 100） | 1,511 / 1,536 / 1,812 | 100 | 100 | 0 | 1 | 0 |

`openRate` 分布：最新那批「每年 63 / 不定期更新 35 / 每天 2」；最旧那批「静态数据 55 /
每年 33 / 不定期更新 7 / 每天 3 / 即时 1 / 每月 1」；最久未更新那批「静态数据 68 / 每天 30 /
不定期更新 2」。

**最久未更新那批里有 30 条声称「每天」更新、实际滞后 1,511 天以上**——「声称周期已逾期」
这条判定在这里有现成样本。

三批都是**有偏样本**（按排序取两端），不是随机抽样，不能用来推断全量占比。

这三批是 10,765 条时点取的，**平台涨到 10,768 后未重跑**；结论形状（最久未更新那批
100% 超 365 天）不受影响，但引用具体条数要带时点。

## 九、平台脏数据（真实存在，不是渲染假象）

**上一轮那几条样本里，本轮核过的三组全部查不到了**（全量 10,768 条里逐条搜，0 命中）。
`openListAbstract` 那条（`……推荐企 业名单信息……`）**本轮未复核**——全量只留了 14 个字段，
没留摘要，别把它算进「已消失」：

- `resName` 的两条（`闵行区2023学年第二学期中小学学籍分布数 据`、
  `长宁区信息技术服务 业的存续与非存续企业数量历史趋势`）→ 0 条，现值无空格。
- `orgName` 的三条 → `orgName` 82 种取值里**零条**带空白：`上海市教育委员 会` 0 条、
  `上海市商务委员会` 191 条（无前导空格）、`上海市城乡建 设管理委员会` 这个值根本不存在
  （实际是 `上海市住房和城乡建设管理委员会` 166 条）。
- 样例行单元格那两条同样 0 命中。

**现在可复现的是这些**（全部程序判定，`ascii()` 转义后判，不看终端渲染）：

| 位置 | 形状 | 实测 |
|---|---|---|
| 目录层 `datasetName` | 前后空白 | 34 条（前导 8 / 尾随 26，全部 `datasetCode` 为空） |
| 目录层 `datasetName` | 汉字夹空格 | 38 条 |
| 目录层 `orgName` / `openType` / `openResType` / `resFileTypes` | 前后空白 | 0 条 |
| 目录层 `dataDomain` | 17 个取值带空白 | **0 条**（从 300 条样本升级为全量依据） |
| 目录层 `outputParam` | 汉字夹空格 | 41 行 / 388 个值（`新增企业户数 当月`、`类型 个人、企业`、`公厕状态 在线离线`、`字典 已经集合A3未集合A1集合中A2`、`总时间 秒`） |
| 目录层 `outputParam` | 说明拼进字段名 | `写入时间由于数据不同步以及计算时间写入时间往往迟于预测时间`、`时间片序号每次刷新4个时间片15一个时间片共1h如预测时间为10点时间片序号为0123分别表示预测10:00` |
| 目录层 `updateDate` | 晚于抓取时刻 | **107 条**（偏移 +7.4 到 +13.4 小时，106 条来自上海市青浦区人民政府，102 条 `datasetCode` 非空） |
| 目录层 `openDate` | `0` | 14 条（全部 `datasetCode` 为空） |
| 详情层 `sample_data` | 字符串 `"null"` 当空值 | 7 处 / 16 处（两条接口资源），另有 `"-"` 1 处 |
| 详情层 `sample_data` | 同列混编码 | `unit_nature` 同时是 `"03"` 与 `"民营企业"` |
| 详情层 `sample_data` | 字段名拼写错误 | `institution_adderss`、`office_adderss`（address 拼错） |
| 详情层 `senior_preview` | 假表头 | `Unnamed: 1` 到 `Unnamed: 5`，标题行当列名（`5682`） |
| 详情层 `senior_preview` | 表头单元格带前导空格 | `data[0][2]` 是 `" 值（2020）"`（`AA4002016032`） |
| 详情层 `senior_preview` | 全脱敏 | 55 个单元格里 34 个纯星号（`O1928138412025016`） |

**`dataDomain` 是干净的**（程序判定：全量 10,768 条里带前后空白或中间空格的为 0），筛选口径
与 `side_bar` 一致。脏的是文本字段与样例单元格，不是分类字段。

**PII**：接口样例里 `legal_representative` 是真实姓名未脱敏，`contacts`（`**芝`）与
`contact_phone`（`1*********3`）部分脱敏，`uscc` / `credit_code` 是统一社会信用代码。

## 十、平台自己的三处问题（只记录，不动）

1. **生产环境跑的是测试配置**：`/assets/js/config.js` 里 `window.CURRENT_ENV = "test"`，
   于是生产页面引用内网的 `192.168.0.86:3100/wax/track.js`（外部不可达）；同一文件的 dev
   段还留着 `10.83.68.225:85/wax/track.js` 与三个 `websiteId`。
2. 页面里留着内网地址与旧供应商注释：`192.168.0.26:8002/api/`、「晶赞」、测试域名
   `test.data.sh.gov.cn`。旧接口地址（`zqurl + 'v1/dataset/search'`、`/api/data_set_export/`）
   已被注释掉——**照着注释里的旧地址去试会全部 404**，那正是上次「连接口都进不去」的成因。
3. **列表页拼详情链接时把 DOM 元素当字符串**：`gotoDetail` 里原本写的是
   `$(this).context.innerHTML`，被注释掉后改成 `var dataset_name = this;`，于是
   `encodeURIComponent(dataset_name)` 变成 `%5Bobject%20HTMLHeadingElement%5D`
   （标题是 `<h?>` 元素）。同一条链路还留着 `console.log(id, companyFlag, "--------------------------companyFlag")`
   调试语句。影响面：详情页把 `dataset_name` 当搜索关键词回填
   （`datasetKeyword: decodeURIComponent(href.split("dataset_name=")[1])`），埋点
   `log_target` 的 `target_name` 变成同一个脏值，微博 / QQ / QQ 空间的分享链接把它原样带出去。
   2026-12-11 抓到的 `log_target` 请求体里 `target_name=%5Bobject+HTMLHeadingElement%5D`
   逐字出现——这条脏值不止停在页面上，已经进了埋点。
   **但详情页照常渲染**——取数只靠 `id`，`type` / `companyFlag` / `dataset_name` 都只是展示参数：
   `type` 三值是 `cp` 数据产品 / `jk` 数据接口 / `yy` 数据应用，`companyFlag` 来自列表项的
   `data-company`（企业资源为 1），而 `es-search` 不认 `companyFlag`（传 1 或 0 都是 10,768）。
   2026-12-11 补测：`companyFlag` 同时是**目录行字段**（`0` → 10,707 行、`1` → 57 行），而 `1`
   **不等于「企业资源」**——57 行里有上海图书馆 5 行（事业单位），见第四节。

这四个地址故意不写 scheme：它们是平台泄露的内网与测试地址，不是我们的来源，不该被
`check-audit-sources` 当成待登记的 URL。

数据是别人的，我们只记不动。

## 十一、平台自己的操作指南怎么说（V3.0.0，2025-05-27）

这份指南在 `/assets/data/` 下，**不在瑞数范围内**，curl 裸请求即可（10,762,022 字节，有
`Content-Length`）。它把上一轮靠猜的归因换成了原文。

以下引文取自 PDF 文本层（`pdftotext`，只合并了断行；文本层在全角标点后带空格，是 WPS
生成的，引文照录），页码是 PDF 页序。

| 页 | 原文 | 与我们实测的关系 |
|---|---|---|
| 2 | 「数据开放门户为数据利用主体（自然人、法人）提供可机器读取、可利用、具有原始性的公共数据」 | 「可机器读取」是平台自己的承诺；目录层兑现了一半（字段名、描述、更新时间、格式），另一半（字段类型、样例行）在瑞数后面，匿名脚本拿不到 |
| 2 | 「自然人用户应在开放平台实现个人用户的实名认证」；「法人用户通过法人一证通登录，平台默认用户已通过实名认证」 | 登录是账号体系的硬要求；但它挡的是**下载与有条件接口调用**，字段定义与样例行不需要登录（第五节浏览器实测拿到） |
| 14 | 「标题， 摘要， 文件名(产品文件、接口样本文档、接口说明文档) ，数据项(字段名称、字段描述）， 接口入参和出参（字段名称、字段描述） ， 应用场景， 数据标签， 关键字」 | 字段描述与接口样本文档**被索引**，所以它们确实存在——我们在 `/zq/` 下拿不到是瑞数挡匿名脚本，不是平台没给 |
| 19 | 「对列入无条件开放类的公共数据，自然人、法人可以通过开放平台以数据下载或者接口调用的方式直接获取」；「对于 excel 格式（xls， xlsx）的部分文件（文件大小<5MB）」；「对于经过数据标准化的附件， 平台已经可以自动生成多种可机读文件格式，例如 csv、xls、json、xml、rdf 等格式」 | 无条件开放是**直接获取**、不需申请；但下载要实名登录（`res_url` 文案），且 excel 有 5MB 上限 |
| 21 | 「数据开放主体应当与符合条件的自然人、法人和非法人组织签订数据利用协议，明确数据利用的条件和具体要求，并按照协议约定通过数据下载、接口访问、数据沙箱等方式开放公共数据」 | 有条件开放要先签协议——5,096 条走的是这条路 |
| 50 | 「开放平台提供沙箱（菜鸟区）给已经过实名用户的用户免费使用菜鸟区进行数据调研和使用， 使用时间暂时定为 3 天」 | 沙箱也只给实名用户，且只有 3 天 |
| 54 | 「其中用户 token 是用来调用有条件开放接口使用的」 | token 只用于有条件开放接口的**调用**，不用于目录检索——与「目录接口免登录」不矛盾 |

三处值得记下的口径：

1. **「可机器读取」写在第一章**，是平台对数据利用主体的承诺。我们实测到的目录接口确实兑现了
   它的一半；另一半（字段定义、样例行）存在且被索引，只是匿名脚本进不去。
2. **「文件大小<5MB」是 excel 的上限**。接这个源时大文件只能走标准化附件自动生成的
   csv / json / xml / rdf，不能指望 excel。
3. **token 的用途被明确限定**为「调用有条件开放接口」。目录接口覆盖两类开放属性
   （`openType` 可筛，无条件 5,672 + 有条件 5,096 = 10,768），检索本身不需要 token，
   这与第五节「curl 裸请求即可」一致。

## 十二、平台自己的接口调用指南怎么说（V2025）

这份是**数据接口**的调用指南（9 页、CreationDate 2025-08-28、作者「Admin」、Creator「WPS 文字」、
871,833 字节，sha256 `21096c94e83ba0861440e1f0abd20e8d7a5d695fb6d217a61174eb97df700e85`，
快照 `sources/snapshots/8dd832c830517852.pdf`），同样在 `/assets/data/` 下、不在瑞数范围内。

它讲的是「怎么调数据接口」，而我们实测能免登录 curl 的是**目录接口**——两者不是同一类接口，
这正是「平台要实名」与「目录接口免登录」不矛盾的原因。

以下引文取自 PDF 文本层（`pdftotext`，只合并了断行）。页面有竖排水印「上海市大数据中心」，
提取结果里会多出它被拆开的单字，不是正文；引文里保留的空格是文本层自带的，照录。页码是 PDF 页序。

| 页 | 原文 | 与我们实测的关系 |
|---|---|---|
| 1 | 「调用上海市公共数据开放平台数据接口需完成用户实名认证」 | 实名是**数据接口**的前置；目录接口 `es-search` 免登录、无 token（第四节） |
| 1 | 接口分「有条件开放」「无条件开放」；有条件「需在数据接口申请通过后进行调用」；无条件「用户实名认证后参照本数据接口调用指南进行数据接口调用」 | 与 `side_bar` 的 5,672 / 5,096 同一口径；有条件那批要申请 + 签协议 |
| 2 | 「实名认证后可获取用户 token，前往“个人中心-基本信息-个人资料”页面，点击获取用户 token 值。token 值需写在 http 请求头中」；「个人用户 token 有效期为 3 个月，您可手动更新用户 token」 | token 走 **header**、**3 个月手动续期**：接数据接口等于把个人实名凭据放进抓取链路，还带一个季度运维负担 |
| 3 | 「数据接口服务类型包括了：XML 接口和 JSON 接口」；「可选择 XML 或 JSON 格式的接口，并查看对应的接口服务地址及下载接口说明文档」 | 同一资源可能有两个服务地址，接源要按类型分别处理 |
| 4 | 「请求方式 http post」；「请求地址 请查看数据资源页面上接口服务地址」 | 与实测一致 |
| 4–5 | 「limit 参数指查询数量，如不填，默认值为 20」；「offset 参数指查询起始位置，如不填，默认值为 0」 | 数据接口分页是 `limit` / `offset`；目录接口是 `pageNum` / `pageSize`（且 `pageSize` 硬限 10）——**两套分页参数，不能互相套用** |
| 5 | 参数表：`lx` / `bs` / `jbzqk` / `xxmc` / `limit` / `offset`，前四个 `string`、后两个 `int32`，只有 `xxmc` 必填 | 字段类型与必填性在**接口说明文档**里，不在目录层——目录层的 `fieldList` 只给字段名 |
| 6–8 | 失败示例 1：缺必填参数 →「接口返回获取资源异常」；失败示例 2：必填参数值填错 →「接口返回“成功”，但不返回接口内容」；失败示例 3：附带其他查询条件 →「返回调用成功，但无结果数据」 | **静默成功是文档写明的失败模式**：三种失败里两种返回「成功」。我们实测的 `sort` 写错 → `{"code":200,"data":null}`（24 字节）正是这个形状 |
| 8–9 | Java 示例：`String loginUrl = "https://data.sh.gov.cn/interface/XXXXXX/XXXXX"`；`post.setHeader("token", …)`；`post.setHeader("content-type","application/json")` | **`/interface/` 前缀得到官方印证**：我们实测的 `/interface/idmp-api/gateway/portal/resource/es-search` 属同一前缀族，上次猜的 `/api/` 确实是错的 |

三条口径：

1. **「数据接口」≠「目录接口」**。这份指南全程讲前者（实名 + token 写 header），我们能免登录 curl
   的是后者。所以 D25 那句「欠的不是数据权限」要限定在**目录与样例**上——真要接数据接口，
   欠的就是一个实名账号。
2. **静默成功不是偶发，是文档写明的失败模式**。接源**不能**用 HTTP 200 或 `code=200` 判成功，
   必须校验 `data` 非空 / 条数 > 0——否则空结果会被当成「0 行样例」「0 条目录」写进判定链，
   而产物门禁只看结果集合，不会报错。
3. **两份指南对 token 的适用范围说法不一致**：操作指南 2.13.1 写「其中用户 token 是用来调用
   有条件开放接口使用的」，这份写「调用数据接口需完成用户实名认证」并要求 token 写进 header
   （未区分有无条件）。对外只能引「调用数据接口需实名 + token」，别把「token 只用于有条件开放」
   当硬口径——同一个概念两种说法时，错的那一处不会报错，只会安静地给出另一个答案。

文档示例里那个 token 值是公开占位串（32 位十六进制），不抄原值。

## 十三、对 assay 意味着什么

| D25 判据 | 现状 |
|---|---|
| 可机器读取的目录 | **有**：`es-search` 分页（pageSize 硬限 10）+ 目录 xlsx 一次下载；全量 10,768 条 / 1,077 页 |
| 数据接口（`openResType=数据接口` 6,491 条） | **有但要凭据**：实名认证 + token 写 http header、个人 token 3 个月手动续期；分页是 `limit` / `offset`（默认 20 / 0），不是目录那套 `pageNum` / `pageSize` |
| 字段定义 | **有**：字段名在目录层（`fieldList`），类型 / 长度 / 说明在详情层 `open_list_fields`（三种类型、真实长度），过浏览器即可、不需登录；但 `api[].output_param` 的类型与长度是模板占位（100% 字符型 / 100），两侧不能互证 |
| 样例行 | **有**：接口资源在详情接口的 `sample_data`（行数 10 / 12 / 16 / 20 不固定，9 条里 1 条没有），产品资源在 `senior_preview`（行数不固定：实测 11 行与 3 行数据，`senior_preview='0'` 的返 400）；过浏览器即可 |
| 原始字节可取（不变量 3） | **目录层成立**，详情与样例**不成立**（瑞数签名一次性，无法重放）；且平台接口的失败模式是**静默成功 + 空数据**（指南写明），抓取必须校验 `data` 非空 |
| 样例级可行性 | **数据上成立、存证上不成立**——三件套都拿得到，但拿到的字节不可复现 |
| 同一批重跑逐字相同 | **不成立**：响应随机截断、瑞数挑战每次字节都不同、`previewCount` 会漂 |

与 `ifopendata` 那篇的关系：那条「指数高 ≠ 拿得到数据」的**结论仍然成立**（指数不能当
选型依据），但**理由要换**——不是「平台不给」，而是「目录给、样例也给，但样例那份字节
不可复现」。真实瓶颈从「进不去」变成「样例行与字段定义只能过一次性的瑞数挑战，拿到的
字节存不住、复不了核」。

## 十四、复核命令

```bash
# 目录：curl 裸请求即可，免登录。注意 Content-Type 必须是 form（body 是 JSON 字符串）
curl -sS -X POST 'https://data.sh.gov.cn/interface/idmp-api/gateway/portal/resource/es-search' \
  -H 'Content-Type: application/x-www-form-urlencoded' \
  -H 'Referer: https://data.sh.gov.cn/view/data-resource/index.html' \
  --data '{"appScenarios":"","dataDomain":"","datasetKeyword":"","fieldListKeyword":"","openResType":"","openType":"","orgId":"","pageNum":1,"pageSize":10,"generalScore":"","resourceKeyword":"","sort":"openDate:desc","isHighQuality":""}'

# 侧栏统计：GET，裸请求即可
curl -sS 'https://data.sh.gov.cn/interface/idmp-api/gateway/portal/statis/side_bar?datatype=0&status=3'

# 详情 / 样例行：curl 会拿到 412 瑞数挑战（带参数重放是 400）
curl -sS -o /dev/null -w '%{http_code}\n' 'https://data.sh.gov.cn/zq/api/data_set/O2813841502026205/'

# 三种「空」形状（body 与上面那份相同，只改 sort / pageNum / 关键词）：
#   sort=openDate:descending  → {"code":200,"data":null}
#   pageNum=1078              → data.content: []，totalCount 仍是 10,768
#   datasetKeyword=不存在的词  → data.content: null，totalCount=0

# 操作指南 PDF：不在瑞数范围内，裸请求即可（10,762,022 字节，有 Content-Length）
curl -sS -o /dev/null -w '%{http_code} %{size_download} %{content_type}\n' \
  'https://data.sh.gov.cn/assets/data/%E4%B8%8A%E6%B5%B7%E5%B8%82%E5%85%AC%E5%85%B1%E6%95%B0%E6%8D%AE%E5%BC%80%E6%94%BE%E5%B9%B3%E5%8F%B0%E6%93%8D%E4%BD%9C%E6%8C%87%E5%8D%9720250527V3.0.0.pdf'

# 接口调用指南 PDF：同样不在瑞数范围内（871,833 字节，有 Content-Length）
curl -sS -o /dev/null -w '%{http_code} %{size_download} %{content_type}\n' \
  'https://data.sh.gov.cn/assets/data/%E6%8E%A5%E5%8F%A3%E8%B0%83%E7%94%A8%E6%8C%87%E5%8D%97V2025.pdf'

# 页面与它的 XHR：下面这条 headless 参数能过挑战；抓 XHR 用 CDP（Network 域）
"/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
  --headless=new --disable-gpu --disable-blink-features=AutomationControlled \
  --virtual-time-budget=40000 --dump-dom \
  'https://data.sh.gov.cn/view/data-resource/index.html'

# 复核第五节的三件套要抓 XHR 响应体，`--dump-dom` 给不了（它只有渲染后的 DOM）。步骤：
#   1) 起一个带 `--remote-debugging-port=9333` 的 headless Chrome（同样要
#      `--disable-blink-features=AutomationControlled`），读本机 9333 端口的 `/json`
#      拿页面的 WebSocket 地址（Node 24 自带全局 WebSocket，不需要装依赖）；
#   2) 发 `Network.enable` + `Page.enable`，再 `Page.navigate` 到详情页 URL
#      （`type` 与 `datasetId` 用第五节那 13 条）；
#   3) 监听 `Network.responseReceived` 记下 requestId，**在 `Network.loadingFinished`
#      到达时立刻发 `Network.getResponseBody`**——晚一步 body 会被驱逐，取不到。
#   要看的三个地址：`/zq/api/data_set/{id}/`（`sample_data` 与 `open_list_fields` 都在
#   这份响应里）、`/zq/api/data_set_senior_preview/`、`/zq/api/data_set/{id}/evaluate/`。
```

全量扫 + 完整性校验（第四节那批计数就是这么来的）。两条硬约束：**响应会随机截断**（第六节）
→ 每页重试并校验「JSON 能解析 + `content` 是 list + 非末页条数 10」；**并列排序键顺序不稳定**
（第四节）→ 同一条可能出现在相邻两页、另一条被跳过，而**行数仍然等于 `totalCount`**，
所以判据是**去重数必须等于行数**，不等就重扫或换 `sort` 取并集。

```bash
python3 - <<'PY'
import json, time, urllib.request

URL = "https://data.sh.gov.cn/interface/idmp-api/gateway/portal/resource/es-search"
H = {
    "Content-Type": "application/x-www-form-urlencoded",
    "Referer": "https://data.sh.gov.cn/view/data-resource/index.html",
    "User-Agent": "Mozilla/5.0",
}
BODY = (
    '{"appScenarios":"","dataDomain":"","datasetKeyword":"","fieldListKeyword":"",'
    '"openResType":"","openType":"","orgId":"","pageNum":%d,"pageSize":10,'
    '"generalScore":"","resourceKeyword":"","sort":"%s","isHighQuality":""}'
)


def page(n, sort):
    for i in range(6):
        try:
            req = urllib.request.Request(
                URL, data=(BODY % (n, sort)).encode(), method="POST", headers=H
            )
            d = json.loads(urllib.request.urlopen(req, timeout=40).read())["data"]
            if not isinstance(d.get("content"), list):
                raise ValueError("content 不是 list")
            return d
        except Exception:
            time.sleep(0.4 * (i + 1))
    raise SystemExit(f"第 {n} 页重试 6 次仍失败")


sort = "openDate:asc"  # 换成 updateDate:asc 再跑一遍，比两次去重后的集合
first = page(1, sort)
total, pages = first["totalCount"], (first["totalCount"] + 9) // 10
ids = []
for n in range(1, pages + 1):
    rows = first["content"] if n == 1 else page(n, sort)["content"]
    if n < pages and len(rows) != 10:
        rows = page(n, sort)["content"]
    ids += [r["datasetId"] for r in rows]
print(f"sort={sort} totalCount={total} 行={len(ids)} 去重={len(set(ids))}")
print("完整" if len(set(ids)) == len(ids) == total else "有重复或漏条：重扫，或换 sort 取并集")
PY
```
