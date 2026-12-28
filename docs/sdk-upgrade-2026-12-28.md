# v0.7.0 同步宿主 v3.70.0（RPC v9）/ UI v0.20.0 与 ModelTrace / Dubias 指纹库更新

2026-12-28（北京时间）通过 GitHub Releases API 确认最新正式版为 [宿主 v3.70.0](https://github.com/zyycn/codex-proxy-rs/releases/tag/v3.70.0)（2026-12-27 16:40 UTC 发布，提交 `e110812fe1b6726459ce709ec11e7cb4f59c9643`）和 [UI v0.20.0](https://github.com/zyycn/codex-proxy-ui/releases/tag/v0.20.0)（2026-12-27 15:53 UTC 发布）。本次同时核对三个内置模型指纹上游：[Meow](https://github.com/chen-006/meow-llm-detector) 默认分支仍为 `dc608d5` 无新增提交；[ModelTrace](https://github.com/xqy2006/ModelTrace) 默认分支推进至 `9dfc8ae`（新增 `gpt-6.3-astra`、`decision_checks` 与拒判诊断优化）；[Dubias](https://github.com/Ikaleio/dubias) 默认分支推进至 `faad7e4`（新增多款模型至 90 模型 / 17 家族，并引入基于序列转移特征的 shortlist 重排算法）。

本次按正式标签与固定提交对比 [宿主 v3.65.0 → v3.70.0](https://github.com/zyycn/codex-proxy-rs/compare/v3.65.0...v3.70.0)、[UI v0.15.0 → v0.20.0](https://github.com/zyycn/codex-proxy-ui/compare/v0.15.0...v0.20.0)、[ModelTrace 09a0ae5 → 9dfc8ae](https://github.com/xqy2006/ModelTrace/compare/09a0ae5009d943aa6cb5dd3c914b83b7e70826ac...9dfc8ae9e6a162b5a7f27e088bf7db7e2ecca6ab) 与 [Dubias 6140828 → faad7e4](https://github.com/Ikaleio/dubias/compare/6140828b5d2831af20851305f1dbd5758d2b041a...faad7e4c3a79715b81864e075ca0a0aa17c3681a)，不跟随浮动 `main`。

## 版本与兼容范围

| 对象 | 升级前 | 本次目标 |
| --- | --- | --- |
| SDK / 打包 CLI | v3.65.0，`11fe2359ebc75bc03c1ff7227e5ef9c3146d6a29` | v3.70.0，`e110812fe1b6726459ce709ec11e7cb4f59c9643` |
| SDK crate / RPC | `0.1.0` / v7 | `0.1.0` / **v9**（破坏性升级，无 v7/v8 降级路径） |
| UI 官方 Release 归档 | v0.15.0 | v0.20.0 |
| Meow 内置上游 | `dc608d5c097abf96575d5b34f49952ddbd27c281`（引擎 4.5.4 / 基线 4.5.3-predictive.2） | 不变（上游无新增提交） |
| ModelTrace 内置上游 | `09a0ae5009d943aa6cb5dd3c914b83b7e70826ac`（v6，22 模型 / 2 家族） | `9dfc8ae9e6a162b5a7f27e088bf7db7e2ecca6ab`（v6，23 模型 / 2 家族，新增 `gpt-6.3-astra`） |
| Dubias 内置上游 | `6140828b5d2831af20851305f1dbd5758d2b041a`（83 模型 / 16 家族） | `faad7e4c3a79715b81864e075ca0a0aa17c3681a`（90 模型 / 17 家族，转移特征 shortlist 重排） |
| 插件、后端、前端版本 | v0.6.1 | v0.7.0；自动发布继续追加 UTC 时间戳 |
| 宿主清单范围 | `>=3.37.2, <4.0.0` | **`>=3.70.0, <4.0.0`**（宿主 v3.70.0 仅支持 RPC v9，旧宿主不支持 v9） |

Cargo 依赖与锁文件、CI 安装 CLI、构建文档均使用同一个 dereferenced 固定提交 `e110812fe1b6726459ce709ec11e7cb4f59c9643`。插件身份 `local.model-health`、`management` v2、`maintenance` v1、`runs` / `schedules` / `schedule_logs` 三个状态命名空间与 schemaVersion 1 均保持不变，不迁移或重算历史记录。

## SDK 与 Runtime 差异（v3.65.0 → v3.70.0）

对比 `v3.65.0..v3.70.0` 的 `gateway-plugin/sdk`、`gateway-plugin/runtime`、`apps/plugin-cli`、管理 API 与页面桥：

| 变更领域 | 上游变化 | 本插件的适配结论 |
| --- | --- | --- |
| RPC 协议升级至 v9（PR #987、#988） | 宿主 v3.70.0 仅接受 **RPC v9**（`protocol_versions: [9]`）；`FrameHeader` 仅保存控制字段与分段长度，完整 `Handshake`、`CallContext`、`params`、`result` 与 `Error` 均移入载荷；`Message` 不再派生 `Serialize`；流重组上限 64 MiB、待写缓冲预算 16 MiB、回调清理严格等待处理任务析构后归还名额 | 升级 `gateway-plugin-sdk` 与 `codex-proxy-plugin-cli` 至同一 v3.70.0 提交；将 `plugin.json` 的 `engines.codex-proxy-rs` 提高至 `>=3.70.0, <4.0.0`；同步更新离线冒烟宿主 `scripts/rpc_fixture.py`、`scripts/package-smoke.py`、跨语言固定帧夹具 `scripts/tests/fixtures/rpc-v9.json` 与 `backend/tests/smoke_codec.rs`；新增拒绝 RPC v5/v6/v7/v8 握手测试 |
| 字节型 HTTP 头改用标准带填充 Base64（PR #988） | `call::host::HttpRequest` / `HttpResponse` / `HttpStreamReadResult` 与 `MiddlewareHeader` 的字节型头值在 JSON 中统一使用标准带填充 Base64 字符串，拒绝旧数字数组 | `backend/src/updates.rs` 显式构造 `Vec<u8>` 请求头由 SDK 序列化；同步更新 `scripts/package-smoke.py`（`base64.b64decode`）与 `backend/tests/protocol.rs`（直接通过 SDK `HttpRequest` 反序列化校验），并在 `sdk_compatibility.rs` 新增 Base64 编码与拒绝旧数组断言 |
| `middleware` v7 与 `account_relation`（提交 `53e2577`、PR #925） | `middleware` 能力升级至 v7，为 `attempt` / `outbound` 阶段暴露 `account_relation`，并为 HTTP 中间件新增 `http_paths` | **本插件不注册 `middleware` 能力**（仅声明 `management` v2 与 `maintenance` v1，仅复用 `call::middleware::{MiddlewareHeader, http}` 作为 `host.dispatch_http` 线协议类型），不涉及 `middleware` v7 的 `account_relation` 适配；已在 `sdk_compatibility.rs` 显式断言清单不含 `Capability::Middleware` |
| 本插件使用的宿主回调与管理路由 | `host.auth.list/get_runtime`、`host.data.accounts.list`（`AccountFacts`）、`host.keys.list`、`host.models.list`、`host.state.get/put/delete`、`host.model.execute_stream/stream_read/stream_close`（GPE2/HME1/`WirePayload`）、`host.http.do_stream/stream_read/stream_close`、`host.dispatch_http` 均兼容；核对 `GET /api/admin/account-groups/options` 与 `POST /api/admin/accounts/batch-update`（新增可选 `rpmLimit`，`accountIds` + `enabled` 合同不变） | 全部手动检测、定时巡检分组同步与降智自动禁用链路零破坏性变更；`ScheduledTaskSet` 继续在父 `reconcile` future 内合作式驱动，完全符合 RPC v9 的 Suspend/Resume 与回调回收合同 |
| 宿主行为变化（v3.66.0–v3.70.0） | v3.66.0 暂时移除 OpenAI SIWC 授权入口；v3.68.1 调整账号亲和并按账号隔离会话/缓存键；v3.70.0 支持多节点 Gateway/Worker 部署、单账号每分钟请求限制、`host.backup` 业务归档流，以及将 OpenAI Cloudflare Cookie 与 OAuth `credential_revision` 隔离 | 本插件通过 `host.model.execute_stream` 显式绑定 `account_id` / `client_key_id` / `provider=openai` / `protocol=openai`，继续与网关限流和代理配置原生协同；账号身份校验仍接受正常凭据刷新，拦截换号或认证类型变更；不调用未使用的 `host.backup` 或全局设置写入接口。**多节点注意**：v3.70.0 多节点下 `Gateway` 处理 `management.handle` 而 `Worker` 运行 `maintenance.reconcile`，但握手不区分宿主角色，新启动/重启的 `Gateway` 实例在首次收到 `api/runs` 或 `api/schedules` 请求时会执行 `runner::initialize` 并将共享库中仍在执行的任务/巡检标记为中断，因此多节点场景下不建议在运行中重启或扩容 Gateway，推荐单机部署 |
| 管理页面桥（`bridge-contract.ts`） | 页面桥保持 `version = 2`（`window.codexProxyPlugin`）与 `--z-*` 主题协议不变 | 无需修改页面桥调用层 |

依据：[宿主兼容清单](https://github.com/zyycn/codex-proxy-rs/blob/e110812fe1b6726459ce709ec11e7cb4f59c9643/backend/crates/gateway-plugin/runtime/plugin-host-compatibility.json)、[RPC v9 帧头定义](https://github.com/zyycn/codex-proxy-rs/blob/e110812fe1b6726459ce709ec11e7cb4f59c9643/backend/crates/gateway-plugin/sdk/src/header.rs)、[宿主回调合同](https://github.com/zyycn/codex-proxy-rs/blob/e110812fe1b6726459ce709ec11e7cb4f59c9643/backend/crates/gateway-plugin/sdk/src/call/host.rs)、[页面桥合同](https://github.com/zyycn/codex-proxy-rs/blob/e110812fe1b6726459ce709ec11e7cb4f59c9643/frontend/src/views/plugins/components/plugin-management-frame/bridge-contract.ts)。

## UI 差异（v0.15.0 → v0.20.0）

宿主 v3.70.0 前端同步升级至 `@codex-proxy/ui` v0.20.0，对比 `v0.15.0..v0.20.0` 的全部组件导出、Props 与样式变更：

1. **按钮与图标按钮外观变更（v0.18.0）**：`ZButton` 移除 `variant="text"` 改为 `text` 属性；`ZIconButton` 默认改为与 `ZButton` 一致的实心背景，透明图标按钮需显式声明 `text`。已将 `SourceUpdates.vue` 的 `variant="text"` 改为 `text`，并为 `App.vue`、`SchedulePanel.vue`、`SourceUpdates.vue` 中所有工具栏与表格行内 `ZIconButton` 补充 `text`，避免视觉退化为实心方块（`vue-tsc` 因属性透传不会报错，已在浏览器 QA 中显式断言计算背景色为 `rgba(0, 0, 0, 0)`）。
2. **Tailwind Preflight 边距与 `ZInputNumber` 宽度变更（v0.18.0–v0.20.0）**：UI v0.19.0 在 `@codex-proxy/ui/styles.css` 中引入 Tailwind Preflight 清零了默认 `<p>` / `<ul>` 边距，导致说明卡片、错误面板与报告说明中的段落黏连；同时 `ZInputNumber` 默认宽度收窄为 `150px` 固定 `inline-flex`。已在 `frontend/src/styles/index.css` 的 `@layer components` 中恢复 `.explanation` / `.report-note` / `.error-panel` / `.sample-error` 段落与列表边距（不覆盖 `@layer utilities`），并为 `SchedulePanel.vue` 表单网格内的三个 `<ZInputNumber>` 补充 `class="w-full"` 与其他输入控件对齐。
3. **其他已用组件核对（v0.16.0–v0.20.0）**：本插件使用内置 `zhHans` 语言包，不自行实现 `UiLocale`；未使用已移除的 `ZSidebar`、`ZPopover`、`ZMessage` 或 `ZTable` 旧版表头调宽 API；`ZSegmented`、`ZSelect`、`ZTable`、`ZSwitch`、`ZInput`、`ZInputNumber`、`ZCard`、`ZTag`、`ZConfigProvider` 全部 Props 与事件均兼容。
4. **主题 Token 校验**：保留 `:root` 基础 Token 回退与 `theme.test.mjs` 变量白名单检查，全部 `--z-*` 变量均存在于 UI v0.20.0 主题中。

## 内置模型指纹上游检查与升级

- **Meow（`chen-006/meow-llm-detector`）**：核对默认分支仍停留在提交 `dc608d5c097abf96575d5b34f49952ddbd27c281`，无新增提交，`vendor/meow` 与 `vendor/meow-source.json` 保持不变。
- **ModelTrace（`xqy2006/ModelTrace`）**：同步至提交 `9dfc8ae9e6a162b5a7f27e088bf7db7e2ecca6ab`。
  - 原样更新 `fingerprint.py`、`v6_portable.py`、`data/unified_bank.json`（23 个模型 / 2 大家族，新增 `gpt-6.3-astra`），逐文件 SHA-256 记录于 `vendor/modeltrace/SOURCE.json`。
  - 上游在返回结果中新增 `decision_checks`（`tau_abs` / `dom_rival` / `dom_u` 逐项布尔判定）并更新了 `reject_reason_zh` 诊断表述；`modeltrace_adapter.py` 原样保留上游 `analysis`，前端在手动报告与定时巡检日志详情中均展示三项归因条件判定结果并优先展示 `reject_reason_zh`。
- **Dubias（`Ikaleio/dubias`）**：同步至提交 `faad7e4c3a79715b81864e075ca0a0aa17c3681a`（`built_at: 2026-12-27T08:59:18.383Z`）。
  - 原样更新全部离线 `lmfpd` 模块并新增上游基于纯 NumPy 的 shortlist 重排模块（`_context.py`、`_rerank.py`、`_sequence.py`）与新版 `data/shared_detector.bin`（含 `rerank_version = 2` 序列转移特征重排参考数据，12.73 MiB 未压缩 / 7.52 MiB xz 压缩，增量约 +2.41 MiB，整包预计约 30 MiB 仍在 CLI 32 MiB 限制内）；从上游 `data/unified_bank.json` 裁剪重新生成 `vendor/dubias/data/bank_meta.json`（90 个模型 / 17 个家族），逐文件 SHA-256 记录于 `vendor/dubias/SOURCE.json`。
  - `lmfpd/*.py` 通过 `engine/Dockerfile` 的 `--add-data` 打包进引擎目录；在 `engine/dubias_adapter.py` 中静态导入全部 `lmfpd` 依赖标准库（包含 Python 3.12 通过 `__getattr__` 懒加载的 `concurrent.futures.thread` 与 `ThreadPoolExecutor`、`collections.abc`、`dataclasses`、`functools`、`itertools`、`queue`、`threading`、`typing`、`weakref`），并在 `engine/tests/test_dubias.py` 通过 AST 扫描校验无遗漏。
  - 使用上游 `sdk/conformance/analyze.json` 全部 14 组一致性用例验证本地 `dubias_adapter.SCORER`，决策、预测模型、排序分与校准概率误差均小于 `1e-6`。

## 验证记录

环境：Windows、Rust 1.99.1、Node 22.19.0（CI 构建与发布仍使用 Node 24）、pnpm 12.14.0、Python 3.13.7 / NumPy、真实 Chrome（Playwright）。

| 检查 | 结果 |
| --- | --- |
| `python -X utf8 -B -m unittest discover -s engine/tests -v` | 26 项通过；覆盖 ModelTrace v6 `9dfc8ae`（23 模型、`gpt-6.3-astra`、`decision_checks`）、Dubias `faad7e4`（90 模型 / 17 家族、transition shortlist 重排、AST 静态导入校验、离线无 httpx/zstandard）与 Meow 回归 |
| Dubias 上游一致性用例（`sdk/conformance/analyze.json`） | 14/14 全部通过（误差 `< 1e-6`）；冷启动评分 0.55s，热缓存 0.05s |
| `python -X utf8 -B -m unittest discover -s scripts/tests -v` | 5 项通过；覆盖 RPC v9 帧编解码夹具（含 `error` / `end`）与 GPE2/HME1 模型流批次编解码 |
| `cargo clippy --locked --manifest-path backend/Cargo.toml --all-targets` | 通过，0 警告 |
| 指定 `MODEL_HEALTH_TEST_PYTHON` 执行 `cargo test --locked --manifest-path backend/Cargo.toml` | 95 项通过（27 单元 + 2 引擎取消 + 56 协议与定时巡检 + 7 SDK 兼容 + 3 冒烟编解码）；覆盖 RPC v9 帧（含 `error`/`end`）交叉校验、`HttpRequest`/`HttpResponse`/`HttpStreamReadResult`/`MiddlewareHeader` Base64 头与拒绝旧数组、拒绝 RPC v5–v8 握手、清单无中间件与 `>=3.70.0` 范围、ModelTrace 23 候选与 Dubias 90 候选 / 17 家族 |
| `pnpm --dir frontend install --frozen-lockfile`、`test`、`build` | 冻结安装、21 项前端单测、`vue-tsc` 类型检查与生产构建通过 |
| `scripts/browser-qa.mjs`、`updates-browser-qa.mjs`、`background-browser-qa.mjs`、`recovery-browser-qa.mjs` 与 `SchedulePanel` Playwright QA | 定时巡检（浅/深/并发实时排名/日志详情/全宽 `ZInputNumber`/390px 窄屏）、手动三方法（含 ModelTrace 三项判定条件与段落间距）、更新检查、生产 `sandbox="allow-scripts"` IIFE、`ZButton text` / `ZIconButton text` 透明背景、柔光与旧主题回退全部通过；`console_errors=0`、`page_overflow=0`、`direct_http=0` |
| 语法与仓库检查 | `py_compile`、`plugin.json` 重复键校验、`git diff --check` 通过 |

本机无 Docker；Linux 双架构（x86_64 / aarch64）内嵌引擎构建（含 Dubias 新增 `_context.py` / `_rerank.py` / `_sequence.py` 与新版 `shared_detector.bin` 打包）、v3.70.0 `cpr-plugin` 打包、32 MiB 包体积校验及受限容器 `package-smoke.py`（RPC v9）验收由推送 `main` 后的 release workflow 执行，以对应 GitHub Actions 结果为准。未安装真实宿主或调用计费模型；真实检测仍由使用者主动触发。

## 更新与回退

- **必须先将宿主升级至 Codex Proxy RS v3.70.0+**，再在插件管理中更新同一 `local.model-health` 至 v0.7.0（保留私有 `runs`、`schedules`、`schedule_logs` 状态，不卸载重装）。
- v3.70.0 宿主不再加载旧版 RPC v7 插件；v0.7.0 插件也无法加载在 v3.69.0 及更旧宿主上。如需回退宿主至 v3.69.0 或更早版本，须同时恢复数据库备份并切回对应的 RPC v7 插件制品（如 v0.6.1）。
- 已完成的旧 Meow / ModelTrace / Dubias 历史记录保持可读且不重算；未完成的旧 ModelTrace / Dubias 手动任务因指纹库哈希变更会提示 `baseline_changed`，结束旧任务后新建检测即可。制品仍仅支持 Linux glibc x86_64/ARM64。
