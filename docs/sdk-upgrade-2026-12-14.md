# v0.5.0 同步宿主 v3.65.0 / UI v0.15.0 与 ModelTrace v6

2026-12-14（北京时间）通过 GitHub Releases API 确认最新正式版为 [宿主 v3.65.0](https://github.com/zyycn/codex-proxy-rs/releases/tag/v3.65.0)（2026-12-13 13:15 UTC 发布，不采用预发行 `v3.66.0-rc.*`）和 [UI v0.15.0](https://github.com/zyycn/codex-proxy-ui/releases/tag/v0.15.0)（2026-12-12 07:35 UTC 发布）。本次同时核对两个内置模型指纹上游：[Meow](https://github.com/chen-006/meow-llm-detector) 默认分支仍为 `dc608d5` 无新增提交；[ModelTrace](https://github.com/xqy2006/ModelTrace) 默认分支于 2026-11-25 推进至提交 `09a0ae5`（Absolute-Dominance v6 开集指纹算法）。

本次按正式标签对比 [宿主 v3.44.0 → v3.65.0](https://github.com/zyycn/codex-proxy-rs/compare/v3.44.0...v3.65.0)、[UI v0.9.1 → v0.15.0](https://github.com/zyycn/codex-proxy-ui/compare/v0.9.1...v0.15.0) 与 [ModelTrace 6cd4a8f → 09a0ae5](https://github.com/xqy2006/ModelTrace/compare/6cd4a8ff0f3f4e49d6d6969dd2fbadfa1569fde2...09a0ae5009d943aa6cb5dd3c914b83b7e70826ac)，不跟随浮动 `main`。

## 版本与兼容范围

| 对象 | 升级前 | 本次目标 |
| --- | --- | --- |
| SDK / 打包 CLI | v3.44.0，`c622f085748f812936a7371fcc85d1621fa72ca8` | v3.65.0，`11fe2359ebc75bc03c1ff7227e5ef9c3146d6a29` |
| SDK crate / RPC | `0.1.0` / v7 | 不变 |
| UI 官方 Release 归档 | v0.9.1 | v0.15.0 |
| Meow 内置上游 | `dc608d5c097abf96575d5b34f49952ddbd27c281`（引擎 4.5.4 / 基线 4.5.3-predictive.2） | 不变（上游无新增提交） |
| ModelTrace 内置上游 | `6cd4a8ff0f3f4e49d6d6969dd2fbadfa1569fde2`（v5，18 模型） | `09a0ae5009d943aa6cb5dd3c914b83b7e70826ac`（v6 开集归因，22 模型） |
| 插件、后端、前端版本 | v0.4.4 | v0.5.0；自动发布继续追加 UTC 时间戳 |
| 宿主清单范围 | `>=3.37.2, <4.0.0` | 保持 |

Cargo 依赖与锁文件、CI 安装 CLI、构建文档使用同一固定提交；UI 只更新官方预构建归档与 pnpm 锁文件；其他锁定依赖不变。插件身份 `local.model-health`、management v2、maintenance v1、`runs` schemaVersion 1 和 16 槽位均不变，不迁移或重算历史记录。

## SDK 与 Runtime 差异：全部已用合同保持兼容

对比 `v3.44.0..v3.65.0` 的 `gateway-plugin/sdk`、`gateway-plugin/runtime`、`apps/plugin-cli` 与管理页面桥：

| 变更领域 | 上游变化 | 本插件的适配结论 |
| --- | --- | --- |
| RPC 协议与已声明能力 | `PROTOCOL_VERSION` 保持 `7`；`management` v2、`maintenance` v1 不变；`scheduler` 升级至 v4（新增 `session_bound` 与 `role`） | 本插件只声明 `management` v2 与 `maintenance` v1，不注册调度器，合同完全兼容 |
| 清单与打包校验 | SDK 新增 `Manifest::from_json_slice` 拒绝任意层级重复 JSON 键；`validate_file_paths` 对 `main`、`resources` 和 `package.files` 强制 ASCII 大小写不敏感判重与父目录冲突检查；打包 CLI 复用 SDK 校验 | 核对本插件 `plugin.json` 无重复键，所有资源路径大小写唯一且无目录冲突；在 `sdk_compatibility.rs` 新增重复键与大小写路径冲突测试 |
| 本插件使用的宿主回调 | `host.auth.list/get_runtime`、`host.keys.list`、`host.models.list`（runtime 新增 `codex → openai` 映射）、`host.state.get/put`、`host.model.execute_stream/stream_read/stream_close`（GPE2/HME1/WirePayload）、`host.http.do_stream/stream_read/stream_close` 线协议和类型不变；v3.64.0 修复 `host.auth.list` 加载账号分组 | 现有全部调用与响应解码零破坏性变更，保留显式绑定 `account_id`、`client_key_id`、`provider=openai`、`protocol=openai` |
| 新增未用回调与服务变更 | 新增 `host.data.quota.history`、`host.keys.get_budget_window/set_budget_window`；中间件新增 `omitBodyAt` 与 `websocketErrorCodes`；`call::services::settings` 重命名/新增运行设置字段（如 `QuotaResetConfig`、`PromptRewriteRule`、`account_affinity`、`account_warmup_cron`） | 本插件不注册中间件、不读写宿主全局运行设置或 Key 预算窗口，不因未使用接口提高宿主兼容下限 |
| 取消超时与页面桥 | v3.60.3 将插件取消发送排队和确认等待分别改为宿主排队期限（默认各 30 秒，原为固定 250ms）；管理页面桥维持 v2（`window.codexProxyPlugin`） | 减少批量取消时误终止正常会话的风险；页面桥 `version === 2` 与 `--z-*` 主题协议不变 |

依据：[宿主兼容清单](https://github.com/zyycn/codex-proxy-rs/blob/11fe2359ebc75bc03c1ff7227e5ef9c3146d6a29/backend/crates/gateway-plugin/runtime/plugin-host-compatibility.json)、[清单校验](https://github.com/zyycn/codex-proxy-rs/blob/11fe2359ebc75bc03c1ff7227e5ef9c3146d6a29/backend/crates/gateway-plugin/sdk/src/manifest.rs)、[RPC 取消期限](https://github.com/zyycn/codex-proxy-rs/blob/11fe2359ebc75bc03c1ff7227e5ef9c3146d6a29/backend/crates/gateway-plugin/runtime/src/rpc/calls.rs)、[页面桥合同](https://github.com/zyycn/codex-proxy-rs/blob/11fe2359ebc75bc03c1ff7227e5ef9c3146d6a29/frontend/src/views/plugins/components/plugin-management-frame/bridge-contract.ts)。

## 宿主行为变化分析（v3.45.0 → v3.65.0）

| 上游变化 | 本插件的适配结论 |
| --- | --- |
| v3.65.0 新增 OpenAI **SIWC（Sign in with ChatGPT）** 账号认证（`authentication_kind = "siwc"`，`upstream_user_id = Some(subject)`，`upstream_account_id = None`） | 现有 `AccountIdentity` 将非空 `upstream_user_id` 视作稳定上游身份：SIWC 正常刷新令牌推进 `credential_revision` 时可继续续测，更换 `subject` 或切换认证类型时拒绝继续并保留历史。在 `protocol.rs` 新增 SIWC 刷新与换号协议测试 |
| v3.46.0 起 OAuth / API Key 的 Responses 请求忽略客户端 `max_output_tokens`；v3.65.0 中 SIWC 转发 `max_output_tokens`（OpenAI 预览说明提示不支持，建议省略） | ModelTrace 请求本身省略 `max_output_tokens`、`reasoning` 与采样参数，对 OAuth / API Key / SIWC 均原生兼容；Meow 保持原版 `build_payload`（含 `max_output_tokens: 256`）不变，单题响应受 1 MiB 缓冲与 256 字节摘录限制，若 SIWC 拒绝或返回 `response.incomplete` 则记为单题错误并暂停，不参与评分 |
| v3.56.0 移除原生协议间内置转换（Responses / Messages / GenAI 各自直连同协议上游）；v3.45.1 允许 OpenAI API Key 账号选择 Messages 上游 | 本插件始终发起原生 `provider=openai`、`protocol=openai`（Responses）调用，不受影响；若用户误选仅支持 Messages 协议的 API Key 账号，宿主拒绝后任务暂停并展示原因，不直连或换号 |
| v3.46.0 统一出口代理规则（未指定账号代理时使用网关环境代理，未配环境代理时直连）；v3.62.0 / v3.65.0 新增按模型限流、Daybreak 档位筛选与排班 | 全部由宿主在 `host.model.execute_stream` 与 `host.http.do_stream` 内部执行；显式绑定账号仍不参与队满换号或降档，被拒后暂停等待人工确认 |

单题总预算 120 秒、流读取 90 秒、维护交接余量 150 秒和固定账号约束保持不变。

## UI 差异（v0.9.1 → v0.15.0）与旧宿主兼容

对比 `v0.9.1..v0.15.0` 的全部组件导出、Props、主题 Token 与发布说明：

1. **移除的旧属性核对**：UI v0.15.0 移除 `Card.title`（改 `header`）、`ColorPicker.allow-alpha/presets`、`Scrollbar.always-visible`、`Select.empty-text`（改 `no-data-text`）和 `Table.scrollbar-always-visible`。本插件页面只使用 `ZCard` 的 `#header`/`#body` 插槽、`ZTable` 保留的 `empty-text`、以及 `ZSelect` / `ZSegmented` / `ZButton` / `ZIconButton` / `ZTag` / `ZConfigProvider`，未调用任何已移除属性。
2. **可筛选 `ZSelect` 交互变更（v0.11.0+）**：`filterable` 选择器改为在触发器内直接渲染 `<input role="combobox">` 输入关键词，不再在弹层内创建独立「搜索选项」输入框。`App.vue` 通过 `aria-labelledby` 绑定标签无需改动，浏览器 QA 脚本同步适配新的内联筛选输入与外层 `.z-select > div` 圆角断言。
3. **旧宿主新增 `--z-*` Token 回退（关键兼容项）**：UI v0.15.0 中 `ZSegmented`、`ZButton`、`ZSelect`、`ZTable` 等组件新增依赖 `--z-segmented-track-bg`、`--z-segmented-selected-bg`、`--z-segmented-selected-shadow`、`--z-button-shadow`、`--z-button-active-shadow`、`--z-input-edge-color`、`--z-table-row-height-lg`（以及 v0.9 新增的 `--z-popover-shadow`）。`v3.37.2–v3.44.0` 旧宿主不会内联注入这些变量。我们在 `frontend/src/styles/index.css` 的 `:root` 中提供与 UI v0.15.0 默认派生公式一致的基础回退（复用旧宿主已有的 `--z-input-bg`、`--z-color-bg-container`、`--z-box-shadow-tertiary`、`--z-box-shadow`、`--z-table-row-height`），新宿主的内联样式优先级高于 `:root`，不覆盖宿主主题。
4. **柔光材质侧栏圆角（v0.15.0）**：`soft` 材质默认将 `layout-sider-border-radius` 设为 `18px`（`default` 仍为 `0px`，支持 `component.layoutSiderBorderRadius` 显式覆盖），其余卡片/控件尺寸与圆角在材质切换时保持一致；同步更新 `frontend/tests/theme.test.mjs`。

## 内置模型指纹上游检查与升级

- **Meow（`chen-006/meow-llm-detector`）**：检查默认分支 `main` 仍停留在提交 `dc608d5c097abf96575d5b34f49952ddbd27c281`（2026-10-03），无新增提交，`vendor/meow` 与 `vendor/meow-source.json` 保持不变。
- **ModelTrace（`xqy2006/ModelTrace`）**：上游默认分支更新至 `09a0ae5009d943aa6cb5dd3c914b83b7e70826ac`（2026-11-25，“升级v6指纹算法，压缩指纹库体积，优化提示词并支持api并发测试”）。
  - **原样引入文件**：直接从上游 Git 对象提取 `fingerprint.py`、`v6_portable.py`（纯 IEEE-754 float64 NumPy 实现，无 SciPy 运行时依赖，无需修改 `engine/requirements-build.txt`）、`data/unified_bank.json`（22 模型：12 GPT + 10 Claude，新增 `gpt-6.1-sol`、`gpt-6.1-terra`、`gpt-6.2-astra`、`gpt-6.2-sol`）与 `LICENSE`，逐文件 SHA-256 记录于 `vendor/modeltrace/SOURCE.json`。
  - **引擎适配（`engine/modeltrace_adapter.py`）**：
    - 题长范围由 `292..=332` 更新为 `308..=342`（与上游 `generate_challenges` 的 `range(308, 343)` 对齐）。
    - v6 引入开集未知来源 `U` 与绝对优势拒绝阈值（默认 `tau_abs=0.46`、`dom_rival=1.65`、`dom_u=1.40`）。满 3 个有效样本且 `decision == "accept"` 时输出 `verdict: "attributed"`；满 3 个有效样本但 `decision == "reject"` 时输出 `verdict: "insufficient"` 与 `reasons: [reject_reason]`，完整保留上游 `analysis`（含 `decision`、`accepted_model`、`reject_reason_zh`、`unknown_probability`、`in_library_probability` 等，单条报告约 8.8 KiB，远低于 256 KiB 状态上限）。保持 `verdict` 枚举集合与 `runs` schemaVersion 1 兼容，历史 v5 记录和回退场景均不会触发记录异常。
  - **页面适配（`App.vue`、`presentation.ts`、`api/index.ts`）**：
    - 对 v6 开集报告展示「前 5 候选 · 开集归因概率」，将「未知 / 库外模型」参与前 5 排序并在下方汇总中列出「未知 / 库外来源」概率。
    - 满 3 题但被 v6 拒绝归因时，结论明确显示「未匹配（拒绝归因）」（与样本不足的「证据不足」区分），并在说明区展示上游 `reject_reason_zh` 精确数值诊断。
    - 历史 v5 ModelTrace 记录缺少 `decision` / `unknown_probability` 字段时，自动沿用原「库内相对概率」与「更接近」展示逻辑，不重算旧结果。

## 验证记录

环境：Windows、Rust 1.99.1、Node 22.19.0（CI 构建与发布仍使用 Node 24）、pnpm 12.14.0、Python 3.13.7 / NumPy、真实 Chrome（Playwright）。

| 检查 | 结果 |
| --- | --- |
| `python -X utf8 -B -m unittest discover -s engine/tests -v` | 17 项通过；覆盖 ModelTrace v6 逐文件 SHA-256、22 模型目录、`308–342` 题长校验、真实入库样本 `accept`（`gpt-6-astra`）与合成样本开集 `reject`（`outside_library_or_incompatible`）、以及 Meow 回归 |
| `python -X utf8 -B -m unittest discover -s scripts/tests -v` | 5 项通过 |
| `cargo fmt --check --manifest-path backend/Cargo.toml` | 通过 |
| 指定 `MODEL_HEALTH_TEST_PYTHON` 后执行 `cargo test --locked --manifest-path backend/Cargo.toml` | 68 项通过（13 单元 + 2 引擎取消 + 44 协议 + 6 SDK 兼容 + 3 冒烟编解码，文档测试 0 项）；新增覆盖 v3.65.0 清单重复键与大小写路径校验、OpenAI SIWC 刷新放行与身份变化拦截、ModelTrace v6 22 候选与开集拒绝 |
| `pnpm --dir frontend install --frozen-lockfile`、`test`、`build` | 冻结安装、10 项前端单测、`vue-tsc` 类型检查与生产构建通过 |
| `scripts/browser-qa.mjs` | 双方法切换、内联可筛选 `ZSelect`、ModelTrace v6 接受与开集拒绝（`?scenario=reject`）、开始/暂停/继续/结束、浅/深/窄屏及空/错/加载状态通过；`console_errors=0`、`page_overflow=0` |
| `scripts/updates-browser-qa.mjs` | 更新检查与错误隔离、生产 IIFE 隔离页（`sandbox="allow-scripts"`）、地址复制、v0.15.0 柔光主题与移除全部新增 Token 的 v0.8 旧宿主回退（`ZSegmented` / `ZSelect` / `ZCard` / 弹层）全部通过；`direct_http=0`、`console_errors=0`、`page_overflow=0` |
| `scripts/background-browser-qa.mjs` & `scripts/recovery-browser-qa.mjs` | 后台刷新/关页/断连恢复、异常记录查看与结束流程全部通过 |
| 语法与仓库检查 | `py_compile`（含 `v6_portable.py`、`package-smoke.py`）、清单无重复键校验、`release.yml` 固定提交/说明核对、`git diff --check` 通过 |

已查看当前生产隔离页与预览截图（`review/screenshots/sdk-theme-light-soft.png`、`sdk-theme-dark-soft.png`、`sdk-theme-dark-legacy.png`、`modeltrace-light-report.png`、`modeltrace-reject.png`），确认 v0.15.0 柔光主题、v0.8 旧宿主深色窄屏回退与 ModelTrace v6 开集接受/拒绝界面渲染正常。

本机无 Docker；Linux 双架构（x86_64 / aarch64）内嵌引擎构建（含 `v6_portable.py` 打包）、`cpr-plugin` 打包及受限容器 `package-smoke.py` 验收由推送 `main` 后的 release workflow 执行，以对应 GitHub Actions 结果为准。未安装真实宿主或调用计费模型；真实检测仍由使用者主动触发。

## 更新与回退

更新同一 `local.model-health`，保留私有 `runs` 状态，不卸载重装。已完成的旧 Meow / ModelTrace v5 历史记录保持可读且不重算；未完成的旧 ModelTrace v5 任务因基线变更会提示 `baseline_changed`，可结束旧任务后新建检测。v0.5.0 沿用相同的 `runs` 存储结构、状态枚举和 `verdict` 值域，可在兼容宿主上安全切回旧插件制品；升级前仍建议保留旧安装包与宿主数据备份。宿主升级及数据库迁移（含 v3.65.0 迁移 `0057`）遵循宿主发布说明。制品仍仅支持 Linux glibc x86_64/ARM64。
