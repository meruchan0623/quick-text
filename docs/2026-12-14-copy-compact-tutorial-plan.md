# Quicktext 功能调整、列表紧凑化、版本更新交互式教程与全仓优化执行计划（定稿版）

- **制定 / 修订日期**：2026-12-14（v3 定稿；v1/v2 已备份至会话 `scratch/2026-12-14-copy-compact-tutorial-plan.v1.md` 与 `.v2.md`）
- **基线版本 / 提交**：`v0.7.3`（`HEAD = c051ac1`，并兼容保留工作区 `14:07` 未提交改动：顶栏 `.header-sync` 同步间隔下拉框与「立即同步」按钮、`AUTO_SYNC_MINUTES` 新增默认 `2` 分钟档、`DEFAULT_HINT_DURATION_MS = 3000`）
- **当前阶段**：计划定稿阶段（当前仓库源码中尚无已落地的教程组件文件，原计划 §4.2 的「固定底部控制栏」已按最新要求改为按钮内嵌跟随引导块移动）
- **已确认决策记录**：
  1. **团队话术「复制」动作白名单扩展**：在逐字段安全重建的前提下，除固定内联纯文本 `text` 与合法图片 `image` 外，**一并放行 `html` 与无语法变量的内联 `send_keys`**（仍严格禁止 `{cliptext}` / `{selection}` / `{param:` 本机数据占位符、本地文件源与 `<= 20000` 字符上限，拒绝直接透传服务端原始对象）。
  2. **团队话术行内操作按钮布局**：保留行内 `查看` 按钮，操作列固定为 **`查看 | 映射（激活后为 取消映射） | 复制`** 并列（双击行同样可打开查看）。
  3. **第四部分 8 项全仓优化全部纳入本次执行范围**：原 8 项深度审查优化项全部升级为本次正式实施项，按模块无冲突分批落地并逐项验收。
  4. **教程引导交互升级（v3 新增）**：① **操作按钮跟随引导块**（移除独立固定底栏，`跳过 / 上一步 / 下一步(完成)` 内嵌于浮动引导提示卡片内随目标一体移动）；② **双层聚光灯高亮**（每步同时高亮「当前需点击/操作的主目标元素」与「关联上下文内容区」）；③ **完整覆盖 6 项教学内容**（检查监听状态、服务器轮询间隔、映射、复制、多选操作、设置）。
- **验证水位声明**：本文现状判断与基线结果基于全量源码静态审查、前端基线检查（`typecheck` / `lint` / `format` / `version:check` / `vitest` 27 文件 679 用例）及本机 macOS Rust 工作区单测实跑；计划内各项改动的运行时行为与跨平台打包将在代码实施阶段逐层验收（详见第七章）。

---

## 目录

1. [全量改动文件清单与实施批次编排](#1-全量改动文件清单与实施批次编排)
2. [一、「复制到我的指令」功能恢复与映射操作调整](#2-一复制到我的指令功能恢复与映射操作调整)
3. [二、列表紧凑化方案](#3-二列表紧凑化方案)
4. [三、版本更新交互式教程方案](#4-三版本更新交互式教程方案)
5. [四、全仓深度优化实施项（8 项全部纳入本次执行）](#5-四全仓深度优化实施项8-项全部纳入本次执行)
6. [五、实施批次与并行编排路径](#6-五实施批次与并行编排路径)
7. [六、验证方案、当前基线验证结果与未验证边界](#7-六验证方案当前基线验证结果与未验证边界)

---

## 1. 全量改动文件清单与实施批次编排

四部分（需求一～三 + 第四部分全部 8 项优化）涉及的完整文件清单、改动职责与所属实施批次如下：

| 层次 / 模块 | 文件路径 | 改动性质 | 所属批次 | 覆盖内容 |
| :--- | :--- | :---: | :---: | :--- |
| **Rust 领域层** | `crates/domain/src/matching.rs` | 修改 | 批次 A | 优化项 4：`MatchKind::Literal` 非正则预折叠后缀快速匹配、`MatchKind::Regex` `RegexSet` 预筛 |
| | `crates/domain/src/hint.rs` | 修改 | 批次 A | 优化项 4：`hint_candidates` 预计算输入词小写并复用 `CompiledRule` 预存小写缩写前缀 |
| **Rust 平台层** | `crates/platform/src/macos.rs` | 修改 | 批次 A | 优化项 3：monitor 线程增加 `paused` 门控与空闲节流探测，移除 `execute` 中冗余 `s.last` 中间写入 |
| | `crates/platform/Cargo.toml` | 修改 | 批次 A | 优化项 7：将仅 Windows 使用的 `arboard` / `crossbeam-queue` / `thiserror` 迁入 `[target.'cfg(windows)'.dependencies]` |
| | `crates/platform/src/supervisor_wiring.rs` | 修改 | 批次 A | 优化项 7：修复 `the_driver_and_the_watchdog_stop_when_the_engine_shuts_down` 的 `Healthy` 提交竞态 |
| **CI 与工程规范** | `.github/workflows/ci.yml` | 修改 | 批次 A | 优化项 7：`macos-check` 补齐 `clippy` 与 `cargo test`（含 `--features mock,fault-injection`） |
| | `.agents/rules/project-memory.md` | 修改 | 批次 C | 优化项 3/7：校准已移除的 `layout_safe` 记录与现行 `ci.yml` 自动升版工作流说明 |
| **Tauri 存储与宿主层** | `src-tauri/src/store/prefs.rs` | 修改 | 批次 B | 需求三：`AppPrefs` 新增宽容反序列化的 `last_seen_tutorial_version: Option<String>` |
| | `src-tauri/src/store/mod.rs`<br>`src-tauri/src/app_state.rs` | 修改 | 批次 B | 需求三 + 优化项 2：`Store` 缓存 `AppPrefs` 内存镜像，`Store::state()` 迁出锁内重复读盘与跨进程 `autostart` / `input_status` 探测，并新增 `app_version` 与 `last_seen_tutorial_version` 输出 |
| | `src-tauri/src/store/atomic.rs` | 修改 | 批次 B | 优化项 6：`atomic_json` 在写盘、`sync_all` 或 `replace_file` 失败时清理残留 `.json.tmp` |
| | `src-tauri/src/store/meta.rs`<br>`src-tauri/src/store/revisions.rs` | 修改 | 批次 B | 优化项 6：`StoreMeta` 新增 `highest_revision` 单调水位，每次 `publish` 在保护白名单之外滚动保留最近 30 个历史版本 |
| | `src-tauri/src/commands/settings.rs`<br>`src-tauri/src/main.rs`<br>`src-tauri/src/diagnostics/logging.rs` | 修改 | 批次 B | 需求三 + 优化项 2：新增 `set_tutorial_seen_version` 命令、同步更新 `Store` 内存偏好缓存、启动阶段单次读取 `prefs.json` 分发、补登 `prefs.tutorial_seen` 日志事件表 |
| | `src-tauri/src/commands/legacy.rs`<br>`src-tauri/src/commands/import_export.rs`<br>`src-tauri/src/commands/diagnostics.rs`<br>`src-tauri/src/commands/rules.rs` | 修改 | 批次 B | 优化项 2 + 优化项 6：重 I/O 命令改为 `pub async fn` + `rfd::AsyncFileDialog` + `spawn_blocking`；`pending_import` 暂存 ZIP 图片字节，延后至确认保存时在锁外落盘 `assets/` |
| | `src-tauri/src/diagnostics/panic.rs` | 修改 | 批次 B | 优化项 6：`crash-*.txt` 按最多保留最新 50 份滚动清理 |
| | `src-tauri/src/tray.rs` | 修改 | 批次 B | 优化项 3：移除 `LastNotifier` 4 Hz 轮询线程与 `if !cfg!(windows)`，全平台统一走 `Observer::executed` -> `HistoryNotices` 通知管线 |
| | `src-tauri/src/cloud/fetch.rs`<br>`src-tauri/src/cloud/sync.rs` | 修改 | 批次 B | 优化项 8：`CloudSync` 复用标准代理与回环 `no_proxy` 两个 `reqwest::Client` 实例（单请求级 `.timeout`） |
| | `src-tauri/src/autoupdate.rs` | 修改 | 批次 B | 优化项 8：改用可被退出信号立即唤醒的 `Condvar` 等待替代阻塞池线程 1 小时 `sleep` |
| **前端功能与视图层** | `src/lib/cloud.ts`<br>`src/lib/cloud.test.ts` | 修改 | 批次 C | 需求一：恢复并扩展 `phraseCopy`（放行 `text`、`image`、`html`、无变量内联 `send_keys`）与新增 `planCloudCopy` |
| | `src/lib/rules.ts`<br>`src/lib/rules.test.ts` | 修改 | 批次 C | 优化项 1：修复分组计数函数以同时支持个人 `ReadableRule` 与团队映射项分组统计 |
| | `src/CloudPhrases.tsx`<br>`src/CloudPhrases.test.tsx` | 修改 | 批次 C | 需求一 + 二 + 优化项 5：行内 `查看 \| 映射(取消映射) \| 复制`、详情弹窗与批量栏 `映射 / 取消映射 / 复制`、内联 `继承` 类名、`useMemo` / `useDeferredValue` 与超长列表轻量窗口化 |
| | `src/App.tsx`<br>`src/App.test.ts` | 修改 | 批次 C | 需求一 + 二 + 三 + 优化项 1/5/7/8：单条与批量 `copyPhrases`、移除「我的指令」3 处取消映射确认弹窗、修复映射分组页签与「全部」徽标计数、提供「清理失效映射」按钮、`useMemo` 与轻量行窗口化、接入 `UpdateTutorial` 与设置页重看入口、消除测试 `act(...)` 警告 |
| | `src/lib/tutorial.ts`<br>`src/UpdateTutorial.tsx`<br>`src/UpdateTutorial.test.tsx` | **新增** | 批次 C | 需求三：版本更新判定、6 步模拟界面双层聚光灯高亮、操作按钮内嵌跟随浮动引导块组件及完整单测 |
| | `src/ipc/types.ts`<br>`src/model.ts`<br>`src/ipc/mock.ts`<br>`src/ipc/mock.test.ts` | 修改 | 批次 C | 需求三：同步 `State` 的 `app_version` / `last_seen_tutorial_version` 类型与 `set_tutorial_seen_version` Mock 实现 |
| | `src/style.css` | 修改 | 批次 C | 需求二 + 三：双列表紧凑化样式与交互式教程模拟舞台样式（白天/暗黑双主题） |
| **产品与契约文档** | `docs/cloud-phrases.md`<br>`docs/ipc-contract-0.4.md` | 修改 | 批次 C | 同步团队话术「映射 / 取消映射 / 复制」行为契约与新增教程偏好 IPC 说明 |

---

## 2. 一、「复制到我的指令」功能恢复与映射操作调整

### 2.1 逐项功能契约与安全边界

1. **恢复「复制到我的指令」并扩展放行 `text`、`image`、`html`、内联无变量 `send_keys`**：
   - **语义边界**：「映射」写 `prefs.json`（正文随云端同步、不进导出）；「复制」写 `active.json`（生成全新 `crypto.randomUUID()` 的独立个人规则副本，后续可自由编辑操作内容、进入导出包与版本历史）。
   - **白名单逐字段安全重建（`src/lib/cloud.ts` `phraseCopy`）**：
     - 拒绝 `rule === null`、`entry.status === 'invalid'`、存在 `entry.map_problem`、`rule.match.kind !== 'literal'`、`rule.match.value === ''` 或字符数 `> CLOUD_MAX_TRIGGER_CHARS`（64）；
     - 动作字段按 `src/lib/ruleShape.ts:285-301` 严格按类型逐字段重建，剥离任何未知键，且所有文本字段均须满足长度 `<= CLOUD_MAX_BODY_CHARS`（20000）且不含 `LOCAL_INPUT_PLACEHOLDERS`（`{cliptext}`、`{selection}`、`{param:`）：
       - `text`：要求 `method === 'paste' || method === 'keys'` 且 `source.type === 'inline'`、`typeof source.value === 'string'` → 重建 `{ type: 'text', method, source: { type: 'inline', value } }`；
       - `image`：要求 `isImageAsset(action.asset)` 为真 → 重建 `{ type: 'image', asset: action.asset, name: str(action.name) }`；
       - `html`：要求 `typeof action.html === 'string' && typeof action.plain_text === 'string'`（均通过长度与占位符校验）→ 重建 `{ type: 'html', html: action.html, plain_text: action.plain_text }`；
       - `send_keys`：要求 `source.type === 'inline'`、`typeof source.value === 'string'`，且 `!Array.isArray(action.syntax_variables) || action.syntax_variables.length === 0`（无语法变量，且通过长度与占位符校验）→ 重建 `{ type: 'send_keys', source: { type: 'inline', value: source.value }, syntax_variables: [] }`；
       - 其余自动化动作（如 `open`、`steps`、`replay`、`hotkey` 等）返回明确中文原因（提示该动作类型不支持复制为本地副本，请使用「映射」）；
     - 终止键保留 `model.ts:125` 定义的合法终止键集合 `['space', 'tab', 'enter', 'semicolon']`（去重过滤后若为空则回退 `null` 继承全局默认终止键）；其余规则顶层字段均由 `newRule(platform)` 默认值初始化。
   - **每条团队话术均提供入口**：无论该条当前处于 `active`、`mapped`、`disabled_remote`、`disabled_local` 还是 `invalid`，列表每行均渲染 `复制` 按钮；已映射条目同样允许复制出独立个人副本；不满足准入时按钮置 `disabled` 并在外层 `<span title={copyReason}>` 展示中文禁用原因。
2. **团队话术操作按钮布局与精简文案**：
   - 单行 `操作` 列（`src/CloudPhrases.tsx` `.row-tools`）固定并列三个按钮：**`查看`**、**`映射`（已映射时切换为 `取消映射`）**、**`复制`**。
   - 映射状态动态切换：
     - 未映射（`!isMapped(entry)`）：显示 **`映射`**，`disabled={busy || !canMap || mapReason !== null}`，点击调用 `onMap([phrase])`；
     - 已映射（`isMapped(entry)`，即 `entry.mapped === true || entry.status === 'mapped'`）：不再置灰显示「已映射」，改为可点击的 **`取消映射`**（带 `.danger` 警示色，`disabled={busy || !canMap}`），点击直接调用 `onUnmap([entry.id])`，**不弹确认窗口**。
   - 「查看团队话术」只读详情弹窗（`PhraseDetail` `.modal-footer`）底部同步提供：`关闭`、`复制`、`映射`（已映射时为 `取消映射`）。
3. **「我的指令」取消映射免确认直达**：
   - 移除以下全部 3 处取消映射确认弹窗，点击后立即调用 `unmapPhrases`：
     1. 「我的指令」列表映射行的行内 `取消映射` 按钮（`src/App.tsx:1396-1411`）；
     2. 「我的指令」顶部批量栏按钮（`src/App.tsx:1244-1281`）在**仅勾选映射项**（`selectedPersonalIds.length === 0 && selectedMappingIds.length > 0`，按钮显示 `取消映射`）时的分支；当勾选包含普通个人指令（纯个人指令或个人+映射混选，按钮显示 `删除`）时，**继续保留** `confirmAction` 防误删个人规则正文；
     3. `MappingEditor`（「编辑团队映射」弹窗，`src/App.tsx:2051-2061`）左下角 `取消映射` 按钮。
4. **全选（批量）操作同步支持「映射 / 取消映射 / 复制」且与单条行为一致**：
   - 团队话术批量栏（`src/CloudPhrases.tsx` `.batch.cloud-batch`）提供：`本机启用`、`本机停用`、**`映射`**、**`取消映射`**、**`复制`**：
     - **批量 `映射`**：基于 `planCloudMapping(selectedRows)`，`selectedPlan.toMap.length > 0 && !busy && canMap` 时可点；点击直接对 `toMap` 调用 `map_cloud_rules`（已映射项幂等跳过，与单条操作一致不弹多余阻断确认框；若含不可映射项则在底部状态栏汇报 `已映射 X 条到我的指令，跳过 Y 条不可映射`，并从 `selected` 清除已完成映射的 ID）。
     - **批量 `取消映射`**：提取 `selectedMappedIds = selectedRows.filter((r) => isMapped(r.entry)).map((r) => r.entry.id)`；`selectedMappedIds.length > 0 && !busy && canMap` 时可点（未含已映射项时置灰提示 `所选团队话术均未映射`）；点击**不弹确认框**，直接调用 `unmap_cloud_rules(selectedMappedIds)` 并清理已处理勾选，状态栏提示 `已取消 N 条团队话术映射`。
     - **批量 `复制`**：基于 `planCloudCopy(selectedRows)`；`selectedCopyPlan.toCopy.length > 0 && !busy && canCopy`（安全模式或保存进行中 `canCopy` 为 `false`）时可点；在闭包外一次性为 `toCopy` 生成固定 `Rule[]` 后通过**单次** `save_config` CAS 追加写入 `active.json`（仅生成 1 个新 revision），清理已复制项勾选并在状态栏提示 `已复制 X 条团队话术到我的指令`（若有跳过项则附 `，跳过 Y 条不可复制`）。

---

## 3. 二、列表紧凑化方案

### 3.1 根因与空间预算优化

当前默认 `1240 × 840` 窗口下列表单屏仅能显示约 **9 行**（`650px` 最小高度窗口仅约 **6 行**），核心瓶颈在于：
1. `src/style.css:790-793` 的 `td .muted { display: block; margin-top: 2px; }` 使「我的指令」与「团队话术」`触发字符` 列中的 `<small className="muted">继承</small>`（覆盖约九成常规规则）强制折为第二行，配合 `th, td { padding: 10px 12px }` 将单行高度撑至 **`~58–60px`**；
2. 顶栏、工作区外边距、工具栏与分组栏纵向留白偏宽（合计约 `295px`）。

### 3.2 具体样式与结构调整（`src/style.css`、`src/App.tsx`、`src/CloudPhrases.tsx`）

保持多语言（简/繁/英/日/韩）自然排版与可读字号（表体 `12.5px`、不引入 `break-all`），执行以下精确收紧：
- **消除 `继承` 强制双行**：在 `App.tsx`（个人规则行与映射行）及 `CloudPhrases.tsx` 的 `触发字符` 列将 `<small className="muted">继承</small>` 改为 `<small className="muted inline-note">继承</small>`，在 `src/style.css` 定义 `td .inline-note { display: inline; margin: 0 0 0 5px; font-size: 11px; }`；团队话术 `状态` 列中单行短提示（`由「我的指令」控制`）同样保持紧凑行高 `1.3`。
- **收紧单元格与行内控件**：
  - `table` 字号 `13px → 12.5px`，`th { padding: 6px 9px }`，`td { padding: 5px 9px; line-height: 1.35 }`；
  - 首列复选框列 `width: 44px → 34px`、`padding-left: 18px → 12px`；
  - 缩写胶囊 `td strong`：`padding: 1px 6px; font-size: 12px`；`.markers i`：`padding: 0 5px; font-size: 10.5px`；
  - 行操作按钮 `.row-tools button`：`padding: 2px 6px; min-height: 22px`（使 `查看 | 映射(取消映射) | 复制` 三按钮并列紧凑不拥挤）；
  - `table` `min-width: 940px → 860px`，`.cloud-table` `min-width: 1080px → 980px`，`.summary` `max-width: 200px → 240px`。
- **收紧外框纵向留白**：
  - `header`：`height: 52px → 46px; padding: 0 18px; gap: 12px`；
  - `.workspace`：`padding: 12px 20px → 8px 16px`；
  - `.view-switch`：`margin-bottom: 10px → 6px`，按钮 `min-height: 26px → 24px`；
  - `.toolbar`：`padding: 10px 16px → 6px 12px; gap: 8px`，搜索框与工具栏按钮 `min-height: 36px → 30px`（`.cloud-source button` `28px`）；
  - `.list-bar`：`padding: 8px 16px → 5px 12px; gap: 6px 12px`，`.group-tabs button` `min-height: 28px → 24px`，`.batch button` `min-height: 26px → 24px; padding: 1px 8px`；
  - `footer`：`padding: 10px 24px → 6px 18px`。

**紧凑化效果**：外框总高由 `~295px` 降至 `~243px`，常规单行高度由 `~58px` 降至 **`~33–34px`**，默认 `840px` 窗口单屏可见行数提升至 **约 16～17 行**（`650px` 最小高度窗口提升至 **约 11～12 行**）。

---

## 4. 三、版本更新交互式教程方案

### 4.1 后端偏好持久化与触发判定

1. **`prefs.json` 字段与 IPC 扩展**：
   - `src-tauri/src/store/prefs.rs`：`AppPrefs` 新增 `#[serde(default, skip_serializing_if = "Option::is_none")] pub last_seen_tutorial_version: Option<String>`，实现宽容读取（非字符串值回退 `None` 并记 `store.prefs_invalid`）。
   - `src-tauri/src/app_state.rs`：`AppState`（`load_state` 载荷）新增 `app_version: String`（`env!("CARGO_PKG_VERSION")`）与 `last_seen_tutorial_version: Option<String>`（直接取自 `Store` 内存缓存的 `AppPrefs`，零额外读盘）。
   - `src-tauri/src/commands/settings.rs` & `main.rs` & `diagnostics/logging.rs`：新增 `#[tauri::command(rename_all = "snake_case")] pub fn set_tutorial_seen_version(version: String, store: State<Managed>) -> Result<String, CommandError>`（允许在安全模式下调用，校验非空且 `<= 64` 字符，写盘后同步更新 `Store` 内存 `AppPrefs` 并记录 `prefs.tutorial_seen` 事件）。
   - 前端 `localStorage`（`quicktext.tutorial.seen-version`）作为旧版后端降级兜底。
2. **自动弹出与重看规则（`src/lib/tutorial.ts`）**：
   - 当 `ready === true`、`safeMode === null`、当前无其他打开的编辑/导入模态框，且 `state.app_version` 非空、`effectiveSeenVersion !== state.app_version` 时自动打开 `<UpdateTutorial>`；
   - 用户点击 **「跳过」**、右上角关闭 `×`、按 `Esc`，或在末步点击 **「完成」** 时立即关闭弹窗并调用 `set_tutorial_seen_version` 记录当前 `app_version`；同一版本后续启动不再弹出，下次版本更新（`app_version` 变化）后再次自动展示；
   - 在「设置」页（`CandidateHintSection` 卡片内）提供 **「查看交互教程」** 按钮，支持随时手动重开；
   - `src/ipc/mock.ts` 的 `MockOptions` 新增 `tutorial?: 'seen' | 'due'`（默认 `'seen'`），确保既有 161 个 `App.test.ts` 用例不受自动弹窗干扰，专项测试传 `{ tutorial: 'due' }` 覆盖自动触发链路。

### 4.2 双层聚光灯高亮、按钮跟随浮动引导块与 6 步交互剧本（`src/UpdateTutorial.tsx`）

基于原生 `<Modal>` 构建高还原度模拟主界面舞台（适配默认 `1240 × 840` 与最小 `900 × 650` 窗口、白天/暗黑双主题），所有交互均在**隔离模拟界面沙盒**内运行，不改动真实 `active.json`：

1. **操作按钮内嵌跟随引导块（不再设置独立固定底栏）**：
   - **彻底取消原计划中的底部独立固定控制栏**；将步骤进度标签（`第 k / 6 步`）、标题、说明文案以及操作按钮组（左侧 **`跳过`**，右侧 **`上一步`**、**`下一步` / 末步 `完成`**）全部内嵌在同一个浮动引导提示卡片 **`.tutorial-popover`** 内。
   - **定位与跟随机制**：每切换一步，`UpdateTutorial` 通过 `ResizeObserver` / `getBoundingClientRect()` 测量当前步骤主操作目标（`[data-tutorial-role="primary"]`）相对于模拟舞台容器的几何矩形，按步骤预设首选方位（`bottom` / `top` / `left` / `right`，带 `12px` 间距与指向三角箭头 `.tutorial-arrow`）计算 `.tutorial-popover` 的 `(left, top)`；当目标靠近视口右缘或底缘（如顶栏右侧「设置」按钮或表格右侧行内「映射 / 复制」按钮）时自动做边界夹紧（clamp）或反向翻转（flip），并通过 CSS `transform` / `top` / `left` 平滑过渡（`prefers-reduced-motion: reduce` 下瞬时定位），实现**引导提示文字与操作按钮始终紧贴当前高亮目标一体移动**。
2. **双层聚光灯高亮（主操作目标 + 关联内容区）**：
   - 舞台其余无关区域通过半透明暗色遮罩（`.tutorial-dim` / 非高亮区块降对比度）压暗，突出焦点；
   - **主操作目标（Primary Action Target，`[data-tutorial-role="primary"]`）**：抬升 `z-index` 置于遮罩之上，施加高对比主题色实线边框、外发光聚光环与柔和脉冲提示（`box-shadow: 0 0 0 3px var(--accent), 0 0 0 7px color-mix(...)`），且保持真实可点击/可选择交互；
   - **关联上下文内容（Related Context，`[data-tutorial-role="related"]`）**：同样置于遮罩之上保持清晰可读，施加次级辅助高亮描边与浅色底纹（`outline: 1.5px dashed var(--accent-bright)` + `--surface` 原亮度），让用户同时看清“当前该点哪里”和“点完后哪块关联状态会随之变化”。
3. **6 步完整教学内容与高亮映射表**：

| 步骤 | 教学主题 | 主操作目标高亮（用户操作点） | 关联内容高亮（联动观察区） | 引导块（含跟随按钮）附着位置与实操反馈 |
| :---: | :--- | :--- | :--- | :--- |
| **1** | **检查监听状态** | 顶栏左侧 `.header-status` 中的 **`暂停监听 / 恢复监听`** 按钮（含异常态下的 `去授权` / `修复引擎` 动作位） | 顶栏引擎状态圆点徽标（`引擎运行中` / `引擎已暂停`）及顶栏生效计数摘要 `.header-summary`（`已启用 X / Y 条指令`） | 引导块紧贴顶栏左侧状态区**正下方**浮出；点击模拟按钮可实时切换运行/暂停指示灯颜色与状态文案。 |
| **2** | **服务器轮询间隔** | 顶栏右侧 `.header-sync` 中的 **`选择同步间隔` 下拉框**（如 `每 2 分钟` / `每 15 分钟` / `仅手动`）与 **`立即同步`** 按钮 | `我的指令 \| 团队话术` 切换器中的团队话术计数徽标及列表上方来源同步状态栏（`来自 … · v12 · 上次同步 …`） | 引导块随焦点平移至顶栏 `.header-sync`**正下方**；用户在下拉框切换轮询间隔或点「立即同步」可看到底部状态与同步版本号即时刷新。 |
| **3** | **映射（含取消映射）** | 团队话术示例行（如 `tkdz`）操作列中的 **`映射`** 按钮（点击后原地切换为 **`取消映射`**） | 该团队话术行的 `状态` 列（`生效` ⇄ `已映射 · 由「我的指令」控制`）及下方联动展示的「我的指令」`团队映射` 预览条 | 引导块移动并锚定在目标行操作列**左侧/下方**；点击「映射」演示正文随团队同步且可改个人缩写，再点「取消映射」演示免确认直接解除。 |
| **4** | **复制** | 团队话术示例行操作列中的 **`复制`** 按钮 | 该行的 `操作类型 / 摘要` 列，以及点击后在「我的指令」预览区新生成的独立个人规则副本（标明可自由修改正文、独立于云端） | 引导块随目标微移对准 **`复制`** 按钮；点击后即时生成一条无只读限制的个人副本，直观对比「映射」与「复制」的差异。 |
| **5** | **多选操作** | 表头 **`全选` 复选框**、列表行复选框，以及 `.cloud-batch` 批量操作栏中的 **`映射` / `取消映射` / `复制` / `本机启停`** 按钮组 | 被勾选的多条团队话术高亮行，以及批量栏左侧的 **`已选 N 条`** 计数统计 | 引导块移动至 `.list-bar` 批量操作栏**正下方**；勾选全选或点击批量「映射 / 取消映射 / 复制」可一次更新多行状态，行为与单条保持一致。 |
| **6** | **设置** | 顶栏 `.settings-toggle` **`设置`** 按钮（点击或进入本步预览后同时高亮设置页关键配置项） | 模拟展开的「设置」核心面板区：含 **启动时自动开始监听 / 黑名单程序**、**新手提示（含候选提示时长与「查看交互教程」重看入口）**、**团队话术同步（服务器地址、密钥与轮询间隔）** 及 **检查更新 / 执行日志** | 引导块跟随至顶栏 `设置` 按钮及设置面板旁，按钮组中的主按钮变为 **`完成`**；点击「完成」或「跳过」即记录当前版本已读并收起引导。 |

### 4.3 教程教学内容与体验深化补充项

在保留 4.1 与 4.2 全部已定稿机制和 6 个基础教学步骤的前提下，结合 Quicktext 实际业务痛点与跨平台边界，增补以下 **6 项**深化教学与交互机制：

#### 补充项 1：同缩写优先级与「被团队话术覆盖」冲突消解教学
- **补充内容**：演示当「我的指令」中的个人规则（尤其是用户刚点击「复制」生成的同缩写个人副本）与生效中的团队话术（或团队映射）缩写相同时，系统按「团队话术优先」规则抑制个人规则并标记 **`被团队话术覆盖`** 徽标；同步教会用户两种消解路径——① 仅需改触发词、保留云端正文时用「映射」修改个人缩写；② 需启用改过正文的个人「复制」副本时，在团队话术页勾选原话术的 **`本机停用`** 即可让个人规则恢复生效。
- **与现有教学步骤的关系**：紧接 **步骤 3（映射）** 与 **步骤 4（复制）** 的结果联动展示（可作为步骤 4 模拟复制后的联动提示或紧随其后的衔接步），闭环解释「映射 / 复制 / 本机停用」三者的配合关系，防止用户复制并修改正文后因未停用原团队话术而误判“修改未生效”。
- **实施阶段关注点**：模拟舞台状态机需复用 `src/lib/cloud.ts` `overridingPhrases` 的同名判定逻辑（含 `ignore_case` 小写折算）；当用户在模拟表中切换 `本机停用` 复选框时，`被团队话术覆盖` 徽标须实时显隐，关联高亮区同步框选该徽标变化。

#### 补充项 2：外部输入框「缩写试炼场」、触发方式差异与输入法状态教学
- **补充内容**：在教程中内置一个隔离的「模拟外部聊天输入框 + 屏幕右侧候选提示浮窗」，直观教学三项高频使用前提：① **Quicktext 自身窗口与密码/只读框受保护不触发展开**（切勿在软件顶部的「搜索指令」框里试打缩写）；② **终止键触发（输入缩写后再按空格/分号）与即时触发**的区别，以及中文输入法选字态下空格用于选词、建议在英文态输入缩写；③ 输入满 2 个字符时右侧自动浮现「新手候选提示」（只提示、不抢焦点）。
- **与现有教学步骤的关系**：承接 **步骤 1（检查监听状态）** 与 **步骤 6（设置 › 新手提示）**，补齐现有 6 步聚焦于管理面板操作而缺少“实际在聊天软件里怎么打字触发”的最后一公里实操。
- **实施阶段关注点**：当键盘焦点位于模拟聊天输入框内时，须暂停教程全局的 `ArrowLeft` / `ArrowRight` 切步快捷键监听（仅保留 `Esc` 失焦或退出），防止用户在输入框内移动光标时误切步骤；终止键示例需按当前 `platform` 过滤（如 Windows 不展示不支持的 `Tab / 回车`）。

#### 补充项 3：个人指令「保存即生效」机制与 ZIP / Excel 导入导出选型教学
- **补充内容**：针对「我的指令」主工具栏（`启用文本指令` 总开关、`＋ 添加指令`、`导入`、`导出 ▾`），简要教学：① 新建、编辑、单条启停和复制指令均为**保存即刻生效**（无草稿、无需二次点应用），而「设置」页全局参数修改（如黑名单、词分隔符）会显示顶栏 `参数有未保存修改` 胶囊，须点 `保存参数设置` 落盘；② **ZIP 配置包**（含预设图片，适合跨机完整备份迁移）、**Excel（`.xlsx`）**（适合批量表格改写文字指令）与**原版 Quicker JSON 导入**的区别，并点明团队话术与映射存于本机 `prefs.json`、不会随个人导出包外流。
- **与现有教学步骤的关系**：作为「我的指令」视图对 **步骤 3/4（团队话术转入我的指令）** 与 **步骤 6（设置页参数保存）** 的补充拼图，消除两种保存机制与三种导入导出格式的选型困惑。
- **实施阶段关注点**：工具栏右侧 `＋ 添加指令 / 导入 / 导出` 紧靠窗口右缘，浮动引导块（含跟随按钮）锚定在此处时，需确保在 `900px` 最小窗口宽度下卡片水平夹紧（clamp）后，指向三角箭头 `.tutorial-arrow` 仍独立按目标按钮中心计算偏移，不出现箭头指偏。

#### 补充项 4：「首次全量引导」与「版本升级增量引导（What's New）」双模式编排
- **补充内容**：将教程步骤集升级为按版本号标注的声明式结构：全新安装（`last_seen_tutorial_version === null`）或从设置页手动点击重看时，运行覆盖全部模块的**全量引导**；老用户跨版本升级（`last_seen_tutorial_version` 非空且小于当前 `app_version`）时，默认仅抽取**上次已读版本之后新增或变更的步骤**组成精简增量引导（并在浮动引导块内附 `查看完整教程` 切换入口）。
- **与现有教学步骤的关系**：不删减任何已定稿步骤，而是在 `src/lib/tutorial.ts` 为现有 6 步及新增补充步标记 `introducedIn` 版本元数据，避免老用户在后续每次小版本升级时重复阅读早已熟悉的基础步骤而养成“盲点跳过”习惯。
- **实施阶段关注点**：跨多版本跳级升级（如从 `0.7.3` 直升 `0.9.0`）时，复用 `src/lib/update.ts` 的 `compareSemver(step.introducedIn, lastSeenVersion) > 0` 聚合所有未读特性步骤并保序去重；若某次补丁版本无任何新增 UI 教学步，直接更新已读版本号或仅在设置页保留入口，不弹出空教程。

#### 补充项 5：平台差异化（Windows / macOS）与未订阅/未授权态情境提示
- **补充内容**：① 说明**关闭主窗口仅隐藏到系统托盘/菜单栏常驻**（macOS 同时收起 Dock 图标，彻底退出走托盘菜单），避免新手关窗后找不到软件；② 按当前运行平台差异化提示系统边界（macOS 重点说明首次及重装后通过顶栏 `去授权` 开启辅助功能与输入监控权限；Windows 说明普通权限无法向管理员权限窗口注入输入）；③ 针对尚未配置团队话术服务器的用户，提示先在设置页填入服务器地址与同步密钥开启订阅，再使用顶栏轮询间隔与映射/复制。
- **与现有教学步骤的关系**：以平台感知文案融入现有 **步骤 1（检查监听状态）**、**步骤 2（服务器轮询间隔）** 与 **步骤 6（设置）**，无需额外堆叠冗余步数即可消除跨平台图文不符。
- **实施阶段关注点**：模拟舞台接收 `platform`（`'windows' | 'macos' | undefined`）与 `cloudSubscribed`（`boolean`）作为上下文字段切换对应标签文案；`UpdateTutorial.test.tsx` 需同时覆盖 Windows 与 macOS 两套文案断言。

#### 补充项 6：浮动引导块的「双矩形联合避让」与「实操不瞬跳」交互保护
- **补充内容**：① **实操即时反馈、手动控制推进**：用户在模拟舞台点击主高亮目标（如点击 `映射`、`复制`、勾选复选框或切换轮询间隔）时，舞台立即展示真实联动变化并在引导块内显示简短完成反馈，但**不自动瞬跳到下一步**，让用户有充足时间观察「关联内容高亮区」的状态变化后再点跟随按钮中的 `下一步`；② **主目标 + 关联区双矩形避让**：浮动引导块定位时同时避让主操作目标与关联高亮区，防止引导块遮挡用户正要观察的联动结果。
- **与现有教学步骤的关系**：直接强化已确定的 **「操作按钮跟随引导块」** 与 **「高亮操作目标及关联内容」** 两项核心交互要求，解决单点锚定浮动卡片容易盖住邻近关联高亮列（如锚定行末 `映射` 按钮时盖住左侧紧邻的 `状态` 列）的布局隐患。
- **实施阶段关注点**：将定位算法抽离为纯函数 `computePopoverPosition({ stageRect, primaryRect, relatedRects, popoverSize, preferredPlacement })` 放在 `src/lib/tutorial.ts`：候选方位按与 `primaryRect` 零重叠且与 `relatedRects` 重叠面积最小打分择优；当测试环境（如 Vitest `jsdom`）各元素 `getBoundingClientRect()` 返回全 `0` 时，自动走确定性安全兜底坐标，确保单测与极端窄窗下均不越界。

---

## 5. 四、全仓深度优化实施项（8 项全部纳入本次执行）

### 优化项 1（P0｜前端缺陷修复）：修复「我的指令」分组页签漏计团队映射项及「全部」计数口径不一致
- **涉及文件**：`src/lib/rules.ts`、`src/lib/rules.test.ts`、`src/App.tsx`、`src/App.test.ts`
- **现状问题**：`App.tsx:696` 将 `CloudMapping` 混入 `countByGroup`，但 `rules.ts:16` 内部通过 `isReadableRule` 过滤掉了所有非 `ReadableRule` 对象，导致映射项的分组完全未计入 `.group-tabs`（仅含映射项的新分组甚至不显示分组页签）；同时 `App.tsx:1167`「全部」页签显示 `config.rules.length`，与上方 `我的指令 <small>{totalMineCount}</small>` 及右侧 `共 {totalMineCount} 条` 不一致。
- **实现方式**：
  1. 在 `src/lib/rules.ts` 新增 `addGroupCounts(counts: Map<string, number>, groups: Iterable<unknown>): Map<string, number>`（或令分组统计显式合并 `countByGroup(config.rules)` 与映射项 `m.entry.mapping.group`），保持无法读取的损坏原始条目不被误计入普通分组；
  2. 将 `src/App.tsx:1167` 的 `全部` 徽标统一改为 `totalMineCount`；新增「仅团队映射存在于独立分组时分组页签展示、计数与点击筛选」单测。

### 优化项 2（P0｜主线程阻塞与锁竞争治理）：`Store` 内存缓存 `AppPrefs`、迁出锁内外部探针，并将重 I/O 命令异步化
- **涉及文件**：`src-tauri/src/store/mod.rs`、`src-tauri/src/app_state.rs`、`src-tauri/src/main.rs`、`src-tauri/src/commands/settings.rs`、`src-tauri/src/commands/runtime.rs`、`src-tauri/src/commands/legacy.rs`、`src-tauri/src/commands/import_export.rs`、`src-tauri/src/commands/diagnostics.rs`、`src-tauri/src/commands/rules.rs`
- **现状问题**：
  1. `Store::state()` 在持有全局 `Store` 锁期间连续两次读盘解析 `prefs.json`（冷启动累计读盘 7 次），并在锁内执行 `autostart::is_enabled()` 及 `quicker_platform::input_status()`（macOS 触发跨进程 AX IPC）；
  2. `save_config`、`export_config`、`import_config`、`export_excel_*`、`export_diagnostics`、`preview_image*`、`import_image_asset`、`preview_file` 均为同步命令，直接在 UI 主线程执行正则编译、多文件 `sync_all`、最高 128 MiB ZIP/日志压缩与 32 MB 图片编解码。
- **实现方式**：
  1. `Store` 新增 `app_prefs: prefs::AppPrefs` 内存缓存（`Store::load` 时一次读取初始化，`main.rs` 启动阶段复用该内存结果分发给剪贴板、`cloud::init` 与 `HintControl`；`set_auto_listen`、`set_candidate_hint`、`set_tutorial_seen_version` 经 `update_prefs` 写盘后同步更新 `store.lock().set_app_prefs(...)`）；
  2. 为 `Store` 提供轻量 `state_snapshot()`，在释放 `Store` 锁后再调用 `autostart::is_enabled()` 与 `quicker_platform::input_status()` 组装最终 `AppState`（保留原 `Store::state(&self)` 内部委托给快照组装，兼容全部既有单测调用点）；
  3. 将 `export_config`、`import_config`、`export_excel_template`、`export_excel_config`、`export_diagnostics`、`preview_file`、`preview_image`、`import_image_asset`、`preview_image_asset`、`save_config` 改为 `pub async fn`：
     - 涉及原生文件对话框时（`path.is_none()`），使用 `rfd::AsyncFileDialog`（遵守 macOS 主线程面板约束，且对话框打开期间不持锁、不阻塞事件循环）；
     - 将磁盘读写、`sync_all`、ZIP 构建/解析、Excel 生成/解析、日志脱敏打包与图片缩放编码放入 `tauri::async_runtime::spawn_blocking`。

### 优化项 3（P0｜macOS 空闲功耗与托盘通知修复）：统一 `tray.rs` 通知管线并门控 macOS 50 Hz 跨进程 AX 轮询
- **涉及文件**：`src-tauri/src/tray.rs`、`src-tauri/src/diagnostics/logging.rs`、`crates/platform/src/macos.rs`
- **现状问题**：
  1. `tray.rs:205-211,248,334-401` 在非 Windows 平台仍启用遗留的 4 Hz `LastNotifier` 轮询线程且 `run_notification` 将 `"succeeded"` 误判为 `Outcome::Failed`，导致 macOS 开启通知的无副作用规则成功执行后误弹「动作执行失败」，且 250ms 内连发会漏通知；
  2. `macos.rs:1059-1089` 的 monitor 线程在 `paused == true` 或长期无按键空闲时仍以 50 Hz（每 20 ms）无条件发起跨进程 AX IPC。
- **实现方式**：
  1. 在 `src-tauri/src/tray.rs` 删除 `#[cfg(not(windows))] LastNotifier`、`run_notification` 及 `TrayStatus::executed` 中的 `if !cfg!(windows) { return; }`（若 `tray.notify_start_failed` 事件不再存在，同步从 `logging.rs` 事件表移除以通过静态事件表一致性测试），全平台统一由 `EventBus` 的 `Observer::executed` -> `HistoryNotices` 驱动通知；顺带移除 `macos.rs:2442` 在 worker 写入正式带 generation 的 `ExecutionResult` 之前对 `s.last` 的冗余写入；
  2. 在 `crates/platform/src/macos.rs`：
     - 新增原子时间戳 `LAST_KEY_ACTIVITY_MS: AtomicU64`（在 `tap` 键盘回调收到按键事件时更新当前单调毫秒计数）；
     - monitor 线程当 `monitor.paused.load(Ordering::SeqCst)` 为 `true` 时**跳过 `probe_foreground()`**，仅以 `200 ms` 周期做轻量 `IsSecureEventInputEnabled()` 状态同步；
     - 在监听态下：距离最近一次按键 `< 3000 ms` 的活跃输入窗口期内保持 `50 ms`（20 Hz）焦点探测以支撑退格/输入会话边界；超过 `3000 ms` 无按键的空闲期自动退避至 `500 ms`（2 Hz）低频巡检，并在恢复监听的首轮循环立即刷新一次 `ENVIRONMENT`，将空闲期跨进程 AX IPC 削减 96% 且不牺牲打字期焦点切换感知。

### 优化项 4（P1｜按键热路径匹配与候选提示性能）：`Literal` 规则非正则后缀匹配、`RegexSet` 预筛与 `hint` 零重复小写分配
- **涉及文件**：`crates/domain/src/matching.rs`、`crates/domain/src/hint.rs`
- **现状问题**：每条 `MatchKind::Literal` 规则均编译为独立 `Regex`，3000 条规则（个人 + 2000 团队话术）下每次终止键最多跑 6000 次 `Regex::captures`；`hint.rs` 每次击键对每条忽略大小写规则重复调用 `.to_lowercase()` 分配堆内存。
- **实现方式**：
  1. `CompiledRule` 存储字面量快速匹配结构 `CompiledLiteral { raw: String, char_count: usize, folded_chars: Option<Vec<char>> }`（`MatchKind::Literal` 不再构造 `regex::Regex`）：
     - `ignore_case == false`：直接 `input.ends_with(&lit.raw)`（零堆分配 `O(|trigger|)` 字节比较），命中起始字节偏移 `start = input.len() - lit.raw.len()`，`erase_chars = lit.char_count`；
     - `ignore_case == true`：从 `input.char_indices().rev()` 倒序取末尾字符，将每个字符 `.to_lowercase()` 与预计算的 `folded_chars` 逆序逐一比对（精确处理 Unicode 单字符折叠及多码位折叠边界，命中后直接由原 `input[start..]` 实际切片与实际原字符数给出 `matched` 与 `erase_chars`，`captures = vec![Some(matched.clone())]`）；
  2. `CompiledConfig` 为少量 `MatchKind::Regex` 规则额外构建一个 `Option<(regex::RegexSet, Vec<usize>)>`，当存在正则规则时先用 `RegexSet::matches(input)` 单次多模式预筛出命中的规则下标集合，仅对命中项调用单条 `re.captures(input)` 提取捕获组；
  3. `hint.rs` 在 `hint_candidates` 外层对当前 `word` 预计算一次 `let word_lower = word.to_lowercase();`，对 `CompiledRule` 直接复用编译期预存的 `lower_literal: Option<String>` 执行 `starts_with(&word_lower)`。

### 优化项 5（P1｜前端大列表渲染与搜索防卡顿）：`useMemo` 结构校验缓存、`useDeferredValue` 搜索与超长表格轻量行窗口化
- **涉及文件**：`src/App.tsx`、`src/CloudPhrases.tsx`、`src/lib/VirtualTableRows.tsx`（或内聚辅助 Hook `src/lib/useRowWindow.ts`）
- **现状问题**：`App.tsx` 每次渲染对所有规则重复跑 3 遍递归 `isRuleShape` + `hasUnsafeNumber` 且全量挂载数千行 `<tr>` DOM。
- **实现方式**：
  1. 在 `App.tsx` 用 `useMemo([config.rules])` 一次性单遍扫描产出 `{ readable, unreadable, personalGroupCounts, ruleNames, precomputedSearch }`；用 `useMemo([cloud.state])` 缓存 `mappingRows` 与 `overridden`；在 `CloudPhrases.tsx` 用 `useMemo([state])` 缓存 `cloudRows`、分组统计与预计算小写搜索串；
  2. 搜索过滤输入结合 `useDeferredValue(search)`，保证大表打字时输入框即时响应；
  3. 新增零依赖轻量表格窗口化 Hook `useRowWindow(totalRows, scrollContainerRef, { rowHeight: 34, overscan: 16, threshold: 200 })`：
     - 当过滤后行数 `<= 200`（涵盖绝大多数常规场景与全部既有 Vitest DOM 查询单测）时**全量原样渲染**，确保现有单测零脆弱性；
     - 当行数 `> 200`（如 2000 条团队话术或 `?mock=10000` 压测档）时自动启用上下 `<tr aria-hidden="true" className="virtual-spacer"><td colSpan={...} style={{ height }} /></tr>` 窗口化切片渲染，将实际挂载的 `<tr>` 恒定控制在约 50～60 行以内。

### 优化项 6（P1｜存储膨胀治理与原子写清理）：`revisions/` 受保护滚动裁剪、`atomic_json` 失败清理、导入图片延迟落盘与崩溃文件轮转
- **涉及文件**：`src-tauri/src/store/atomic.rs`、`src-tauri/src/store/meta.rs`、`src-tauri/src/store/revisions.rs`、`src-tauri/src/store/mod.rs`、`src-tauri/src/commands/legacy.rs`、`src-tauri/src/diagnostics/panic.rs`
- **实现方式**：
  1. **`atomic_json` 失败临时文件清理（`atomic.rs`）**：将 `File::create` 之后的写入、`sync_all` 与 `replace_file` 放入统一结果检查，一旦返回 `Err` 立即执行 `let _ = fs::remove_file(&tmp);`（对目录型同名阻碍无副作用，保持既有故障单测兼容）；
  2. **受保护的 `revisions/` 滚动裁剪（`meta.rs` & `revisions.rs`）**：
     - `StoreMeta` 新增 `#[serde(default)] pub highest_revision: u64`；`next_revision` 取 `max(self.active.revision, meta.highest_revision, occupied_max) + 1` 并在 `publish` 写 `store-meta.json` 时同步更新 `highest_revision`，保证裁剪旧文件后版本号依旧严格单调递增；
     - 每次 `publish` 成功后（仅当 `safe_mode.is_none()` 且 `meta.backup_pre_0_4.is_some()` 已完成升级备份门禁时），构建受保护版本号集合 `protected = { active.revision, previous.revision, meta.last_good_revision, meta.previous_revisions[*].active/revision }`，保留 `protected` + 按版本号降序最新的 **30 个**历史版本，自动删除更早的 `<k>.json` 与 `<k>.metadata.json`（不触碰 `.corrupt-*` 隔离文件）；
  3. **导入预览图片延迟落盘（`store/mod.rs` & `commands/legacy.rs`）**：
     - 将 `Store::pending_import` 扩展为持有 `PendingImport { config: Config, unresolved: Vec<MigrationItem>, assets: BTreeMap<String, Vec<u8>> }`；
     - `import_from` 预览阶段仅在内存中校验并暂存 `assets`（不提前写 `data_dir/assets/`），待用户点击「确认导入并生效」调用 `save_config(config, Some(token))` 时，先校验 `token` 取出暂存图片并在 `Store` 锁外写入 `assets/`，再持锁执行 `publish_with_metadata`（取消导入预览零残留文件；同步更新 `legacy.rs` 相关单测）；
  4. **崩溃记录轮转（`diagnostics/panic.rs`）**：在 `set_crash_dir` 启动初始化及新写 `crash-*.txt` 后，扫描数据目录下 `crash-*.txt` 按文件名（UTC 时间戳）排序，超出最新 **50 份**的旧文件自动清理。

### 优化项 7（P1｜跨平台 CI 门禁与偶发竞态修复）：补齐 macOS CI `clippy`/`test`、条件化 Windows 依赖并修复 `supervisor_wiring` 与前端 `act` 竞态
- **涉及文件**：`crates/platform/Cargo.toml`、`crates/platform/src/supervisor_wiring.rs`、`.github/workflows/ci.yml`、`src/App.test.ts`
- **实现方式**：
  1. `crates/platform/Cargo.toml`：将仅 `#[cfg(windows)]` 使用的 `arboard`、`crossbeam-queue`、`thiserror` 移至 `[target.'cfg(windows)'.dependencies]`（不新增任何外部依赖，`Cargo.lock` 在 `--locked` 下直接兼容，消除 macOS 编译的 3 条 `unused dependency` 警告）；
  2. `crates/platform/src/supervisor_wiring.rs:756`：将 `wait_until("driver ticking", || executor.budget_checks.load(Ordering::SeqCst) > 0)` 强化为同时等待 `rig.state() == HealthState::Healthy`，消除首轮 tick 观测与提交之间的微秒级关停竞态；
  3. `.github/workflows/ci.yml`：在 `macos-check` 任务中增加 `components: clippy`、`cargo clippy --workspace --all-targets --locked -- -D warnings -A clippy::unwrap_used -A clippy::expect_used`、`cargo test --workspace --locked` 与 `cargo test --workspace --locked --features mock,fault-injection`；
  4. `src/App.test.ts:4577,4687`：将两处直接触发 `cloud-state` 广播的 `await backend.handle('map_cloud_rules', ...)` 包裹进 `await mounted.act(async () => { ... })`，清零 Vitest 运行期的 React `not wrapped in act(...)` stderr 警告。

### 优化项 8（P2｜网络复用、自动更新休眠唤醒与失效映射清理）：复用云端 `reqwest::Client`、优化 `autoupdate` 休眠并提供「清理失效映射」入口
- **涉及文件**：`src-tauri/src/cloud/fetch.rs`、`src-tauri/src/cloud/sync.rs`、`src-tauri/src/autoupdate.rs`、`src/App.tsx`、`src/App.test.ts`
- **实现方式**：
  1. 在 `src-tauri/src/cloud/fetch.rs` 新增 `HttpClients`（懒初始化并缓存 `proxy_client` 与 `loopback_no_proxy_client` 两个 `reqwest::Client`，统一配置 `redirect::Policy::none()`、`user_agent(USER_AGENT)` 与 `pool_idle_timeout(Duration::from_secs(30))`，将 `limits.timeout` 改为在每次 `client.get(...).timeout(limits.timeout)` 请求级别设置），存入 `CloudSync` 供话术表拉取与批量图片下载全程复用 TLS 连接（不改动 `Cargo.toml` / `Cargo.lock`）；
  2. 在 `src-tauri/src/autoupdate.rs` 为 `AutoUpdate` 增加 `wake: parking_lot::Condvar` + `Mutex<bool>`，在退出请求置位时立即 `notify_all()` 唤醒后台定时检查等待，避免无取消通道的 1 小时盲睡占住阻塞池线程；
  3. 在 `src/App.tsx`「我的指令」批量操作栏（当 `mappingRows` 中存在 `entry.status === 'source_unavailable'` 条目时）渲染轻量次级按钮 **`清理失效映射 (N)`**，点击后免确认直接调用 `unmapPhrases(unavailableCloudIds)` 一键移除所有来源已失效的残留映射。

---

## 6. 五、实施批次与并行编排路径

进入编码阶段时，按文件归属边界划分为三个顺序衔接、内部可并行的实施批次（编码完成后按功能块分批验收）：

1. **批次 A（Rust 领域层 + 平台层 + CI，互不重叠）**：
   - 子任务 A1（`crates/domain/`）：实施 **优化项 4**（`matching.rs` 字面量快速路径 + `RegexSet`、`hint.rs` 小写去重），跑通 `cargo test -p quicker-domain --locked` 与匹配基准验证；
   - 子任务 A2（`crates/platform/` + `.github/workflows/ci.yml`）：实施 **优化项 3 平台部分**（`macos.rs` 暂停门控与活跃度分级探测）与 **优化项 7 Rust/CI 部分**（`Cargo.toml` 条件依赖、`supervisor_wiring.rs` 竞态修复、`ci.yml` macOS `clippy`+`test`），跑通 `cargo clippy` 与 `cargo test -p quicker-platform --locked`（零警告、零失败）。
2. **批次 B（Tauri 宿主层：`src-tauri/`）**：
   - 实施 **需求三后端契约**（`prefs.rs`、`app_state.rs`、`settings.rs`、`logging.rs`）+ **优化项 2**（`Store` 缓存 `AppPrefs`、锁外探针、重 I/O 命令异步 `spawn_blocking`）+ **优化项 3 托盘部分**（`tray.rs` 统一 `HistoryNotices`）+ **优化项 6**（`atomic.rs`、`meta.rs`、`revisions.rs`、`legacy.rs` 延迟图片落盘、`panic.rs` 轮转）+ **优化项 8 后端部分**（`fetch.rs`/`sync.rs` 复用 `reqwest::Client`、`autoupdate.rs` 可唤醒等待）；
   - 跑通 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked`、`cargo test --workspace --locked` 及 `--features mock,fault-injection`。
3. **批次 C（前端功能、紧凑样式、交互教程与文档同步：`src/` + `docs/`）**：
   - 实施 **需求一**（恢复并扩展 `phraseCopy`/`planCloudCopy`、行内 `查看 | 映射(取消映射) | 复制`、批量操作一致性、「我的指令」3 处取消映射免确认）+ **需求二**（`style.css` 双列表紧凑化与内联 `继承`）+ **需求三前端**（`tutorial.ts`、`UpdateTutorial.tsx`、设置页重看入口、`mock.ts`）+ **优化项 1**（映射分组页签与「全部」徽标修复）+ **优化项 5**（`useMemo`、`useDeferredValue`、`useRowWindow` 轻量窗口化）+ **优化项 7 前端部分**（消除 `App.test.ts` `act` 警告）+ **优化项 8 前端部分**（「清理失效映射」按钮）+ 文档同步（`docs/cloud-phrases.md`、`docs/ipc-contract-0.4.md`、`.agents/rules/project-memory.md`）；
   - 跑通 `npm run doctor`、`npm run check:bundle`、`npm run version:check` 及浏览器预览双主题多尺寸走查。

---

## 7. 六、验证方案、当前基线验证结果与未验证边界

### 7.1 本阶段（计划定稿阶段）已实测的基线验证结果

本阶段未改动任何代码，当前工作区（macOS，`HEAD = c051ac1`）实跑基线结果如下：

| 检查项 | 执行命令 | 基线结果 | 实测记录 |
| :--- | :--- | :---: | :--- |
| 前端类型 / 规范 / 格式 / 版本检查 | `npm run typecheck && npm run lint && npm run format && npm run version:check` | **全部通过** | 零错误、零警告，`0.7.3` 版本清单一致 |
| 前端单元与集成测试 | `npm run test` | **679 / 679 通过** | 27 个测试文件全部通过（17.33s）；`src/App.test.ts` 存在 2 条 `not wrapped in act(...)` 警告（已在优化项 7 安排清除） |
| Rust `quicker-domain` 测试 | `cargo test -p quicker-domain --locked` | **全部通过** | 42 个库内单测 + 13 个集成测试套件全部通过 |
| Rust `quicktext`（`src-tauri`）测试 | `cargo test -p quicktext --locked` | **340 / 340 通过** | 0 失败（2 个需公网的平台 TLS 用例按设计 `ignored`） |
| Rust `quicker-platform` 测试 | `cargo test -p quicker-platform --locked` | **首跑偶发 1 失败 / 单独复跑通过 + 3 条依赖警告** | 高并发首跑 `the_driver_and_the_watchdog_stop_when_the_engine_shuts_down` 复现 `Starting != Healthy` 竞态，单独复跑通过；macOS 下 3 条未使用依赖警告（均已在优化项 7 安排修复） |

### 7.2 编码实施后的全量验收方案

1. **自动化单测与契约回归**：
   - 前端新增与更新单测覆盖：`phraseCopy` 四种动作类型（`text`、`image`、`html`、无变量 `send_keys`）准入与拒绝边界、`planCloudCopy` 去重分流、团队话术行内 `查看 | 映射(取消映射) | 复制` 与批量栏 5 按钮联动、「我的指令」3 处取消映射无确认弹窗而个人删除保留确认弹窗、团队映射独立分组页签展示与「清理失效映射」按钮、`useRowWindow` 在 `> 200` 行（含 2000/10000 行）下的窗口化渲染、`UpdateTutorial` 版本更新自动弹出/跳过/上一步/下一步/完成持久化及设置页重开、Vitest 全程零 `act(...)` stderr 警告。
   - Rust 新增与更新单测覆盖：`Literal` 非正则后缀匹配（含 ASCII/Unicode 大小写折叠、`word_separators` 边界、S-17 优先级平局 `tied_rule_ids`）与既有 `match_priority` / `semantics` 等价性、`Store` 内存 `AppPrefs` 同步与 `last_seen_tutorial_version` 宽容读写、`tray.rs` 全平台 `HistoryNotices` 成功/失败通知不再误报、`atomic_json` 失败无 `.json.tmp` 残留、`revisions/` 裁剪保留 `last_good_revision` / `previous` + 最新 30 版且 `highest_revision` 单调递增、取消导入预览不向 `assets/` 写孤儿图片、`crash-*.txt` 50 份上限轮转、`supervisor_wiring` 连续循环跑无竞态失败、`logging.rs` 事件表双向扫描测试通过。
2. **全套门禁命令**：
   - `npm run doctor`（`typecheck` + `lint` + `format` + `test`）
   - `npm run check:bundle` & `npm run version:check`
   - `cargo fmt --all -- --check`
   - `cargo clippy --workspace --all-targets --locked -- -D warnings -A clippy::unwrap_used -A clippy::expect_used`（在本机 macOS 实跑零警告）
   - `cargo test --workspace --locked` & `cargo test --workspace --locked --features mock,fault-injection`
3. **UI 与视觉实测（通过浏览器预览 / 本地窗口验收）**：
   - 在 `1240 × 840` 默认尺寸与 `900 × 650` 最小尺寸、白天与暗黑双主题下，实测核验「我的指令」与「团队话术」紧凑行高（单屏 15～17 行）、多语言文本排版无异常截断、三按钮与批量五按钮不挤占重叠，以及版本更新交互式教程 6 步双层聚光灯高亮、按钮随浮动引导块移动定位与视口边缘自动翻转避让。

### 7.3 未验证或本机无法直接验证的边界

1. **当前处于计划阶段，上述改动代码尚未落盘执行**：7.2 节各项新增功能测试、性能对比与视觉验收将在下一阶段编码完成后实测并给出证据。
2. **Windows 原生环境与 WebView2 实机表现无法在本机（macOS）直接实测**：Windows `[target.'cfg(windows)'.dependencies]` 编译分支、Windows WebView2 字体渲染行高与高 DPI 缩放、以及 `espanso-win32` 原生输入钩子需通过 GitHub Actions Windows CI 任务与 Windows 机器验收。
3. **远端生产/测试话术服务器与签名安装包跨版本自动升级**：本地通过 `MockBackend`、`FakeServer` 及预设 `QUICKER_TEXT_DATA_DIR` 旧版 `prefs.json` 验证同步、映射、复制与跨版本教程弹出；不向线上 TSim_CS 服务写测试数据，完整签名包自动下载重启安装链路需在发版至测试渠道后实机验证。
