# 柯桥区项目全生命周期管理系统-指标信息

- 在线详情：https://qiaopengjun5162.github.io/assay/#/detail/iAguoVAUPNt0VWMTcSMV7Q%3D%3D
- 在线证明：https://qiaopengjun5162.github.io/assay/#/proof/iAguoVAUPNt0VWMTcSMV7Q%3D%3D
- 数据集 ID：`iAguoVAUPNt0VWMTcSMV7Q==`
- 提供部门：柯桥区发改局
- 开放类型：A
- 数据量：未标注

## 体检结论

- 字段一致性：一致
- 声明列数 11 / 样例列数 11 / 样例行数 5
- 样例空值率：10.91%
- 整列为空：1 列
- 字段说明长度：236 字
- 问题分：2.65（仅用于排序）

## 样例（原始快照）

| 主键ID | 指标配置 | 指标类型 | 图标 | 状态 | 备注 | 排序 | 创建日期 | 创建人ID | 更新时间 | 更新人ID |
| 86356668f1534d9881c438406e6cb1c7 | {"hidden":false,"name":"项目代码","options":{"pattern":"^\\w{4}-\\w{6}-\\w{2}-\\w{2}-\\w{6}$","defaultValue":"","dataType":"string","width":"100%","disabled":false,"placeholder":"xxxx-xxxxxx-xx-xx-xxxxxx","required":false},"model":"code","componentName":"project-code","type":"input"} | input | icon-input | 0 |  | 2 | 2022-03-28 10:47:10 | 1 | 2022-06-21 07:12:14 | 1 |
| 8595135e8bca4db1a1cfb4c7c035bdf5 | {"hidden":false,"name":"前期工作","options":{"defaultValue":[{"name":"建设项目用地预审","indicatorExtCode":"PREWORK.001","hidden":false,"replyStatusId":"","replyCompany":"","workPlanYear":"","replyPlanDate":"","replyDate":"","replyFileNo":"","attachmentList":[]},{"name":"政府投资项目可行性研究报告审批","indicatorExtCode":"PREWORK.002","hidden":false,"replyStatusId":"","replyCompany":"","workPlanYear":"","replyPlanDate":"","replyDate":"","replyFileNo":"","attachmentList":[]},{"name":"建设用地（含临时用地）规划许可证核发","indicatorExtCode": | table | icon-table | 0 |  | 1 | 2025-06-13 12:25:54 | 1 | 2025-06-13 12:25:54 | 1 |
| 7d8b07a0bffb4ec48d946dd6fc48c74a | {"hidden":false,"name":"截至上年度末累计到达资金（万元）","options":{"maxlength":-1,"defaultValue":null,"dataType":"number","width":"100%","pattern":"","disabled":true,"placeholder":"","required":false},"model":"endYearGetFund","componentName":"input","type":"input"} | input | icon-input | 0 |  | 2 | 2023-02-27 15:49:27 | 1 | 2023-03-13 15:12:25 | 1 |
| 7d8495dfe5954d678fe1f51580318e38 | {"hidden":false,"name":"计划完成时间","options":{"clearable":true,"defaultValue":"","editable":false,"format":"yyyy-MM-dd","type":"date","required":false,"readonly":false,"startPlaceholder":"","width":"100%","disabled":false,"placeholder":"选择计划完成时间","endPlaceholder":"","timestamp":false},"model":"planCompletedTime","componentName":"date","type":"date"} | date | icon-date | 0 |  | 1 | 2025-06-12 16:17:31 | 1 | 2025-06-12 16:17:31 | 1 |
| 7ca248e12a104ee2b57619492e975071 | {"hidden":false,"name":"实际开工时间","icon":"icon-date","options":{"clearable":true,"defaultValue":"","editable":false,"format":"yyyy-MM-dd","type":"date","required":true,"readonly":false,"startPlaceholder":"","width":"100%","disabled":false,"placeholder":"选择实际开工时间","endPlaceholder":"","timestamp":false},"model":"actualStartTime","componentName":"date","type":"date"} | date | icon-date | 0 |  | 52 | 2022-02-28 15:02:19 |  | 2022-06-28 06:07:05 | 1 |

## 证据

- detail.json SHA-256：`573092238f9c34126844a40a78fae9ae03834ab7ed4d1f7475912f81803945f8`
- preview.json SHA-256：`d9374d974cc999a125a69c7804832d1f63f6ee30f97bdf23478f9932184efaf7`

> 哈希对应抓取时点的原始响应字节，可重新计算核对。
