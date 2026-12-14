# 团队话术（云端快捷话术表）

日期：2026-10-28　状态：实施中

Quicktext 可以订阅一台话术服务器上维护的「团队话术」表，由管理员集中维护、各台客户端定时同步（群控）。它与本机的「我的指令」完全分开：同步只读下载，不写 `active.json`，个人指令的保存、回滚、导入导出和 Excel 都不包含团队话术。服务器不限实现，满足 §1 与 §3 的两个只读接口即可，搭建方法见 §7。

## 1. 下载内容

`GET {服务器地址}/integrations/quick-text/v1/phrase-table`，请求头 `Authorization: Bearer <同步密钥>`，有缓存时带 `If-None-Match`。

```json
{
  "format": "quicktext-cloud-phrases",
  "schema_version": 1,
  "revision": 12,
  "updated_at": "2026-10-28T08:30:00+00:00",
  "rules": [
    {
      "id": "6f1c2a0e-6c55-4b4e-9d43-0d6a3e1f2b7c",
      "enabled": true,
      "group": "退款",
      "description": "退款到账时间",
      "ignore_case": false,
      "match": { "kind": "literal", "value": "tkdz" },
      "trigger_mode": "terminator",
      "terminator": null,
      "ime_erasure": null,
      "action": { "type": "text", "method": "paste", "source": { "type": "inline", "value": "您好，退款一般 3–5 个工作日原路退回。" } },
      "parameter": { "type": "default_match" },
      "notification": { "enabled": false, "message": "" }
    }
  ]
}
```

- `rules[]` 就是 `Rule` 的序列化格式。读不了的条目（未知动作类型、字段类型错）跳过并计入 `unreadable_count`，不影响其他条目。
- 必须 `format == "quicktext-cloud-phrases"`；`schema_version` 必须是 1 及以下，更高则报 `schema_newer`，保留旧缓存。
- 客户端准入（客户端独立执行，在写缓存和编译之前；服务端最好在保存时按同样的上限校验）：
  - 整表：`rules` 数组超过 2000 项（含读不了的条目）时整表拒绝，报 `too_many_rules`，在读取任何条目之前判定；保留旧缓存与引擎现状。
  - 逐条：`match.kind` 必须是 `literal`，缩写不超过 64 个字符，正文不超过 20000 个字符；不符合的判为 `invalid`（见 §4），不进编译。
  - 启动时读缓存走同一套准入（防止旧版本写下或手改的缓存）。
- 响应：200 正文 + `ETag`；304 表示没变；401 表示密钥无效。
- `rules[]` 可以含 `image` 动作（`{ "type": "image", "asset": "<sha256>.<扩展名>", "name": "…" }`）。图片文件单独下载，见 §3 和 [粘贴预设图片与 ZIP 配置包](image-and-zip-package.md) §5。

## 2. 本机存放

- `prefs.json` 的 `app.cloud`（不进导出、不进版本历史）：
  ```json
  { "enabled": false, "base_url": "", "key": "", "auto_sync_minutes": 30, "disabled_ids": [], "mappings": [] }
  ```
  `auto_sync_minutes` 取 0（仅手动）、15、30、60、120、240；`disabled_ids` 是本机停用的团队话术 id（原始 id，不带前缀）；`mappings` 是映射到「我的指令」的团队话术记录（每条含 `cloud_id` 及本机可编辑的 `enabled`、`group`、`description`、`ignore_case`、`match_value`、`trigger_mode`、`terminator`，不复制操作正文）。云端删条目、切换服务器或关闭订阅时，`mappings` **不**自动清理（只清理失效的 `disabled_ids`）。
- 数据目录 `cloud-phrases.json`：最近一次成功下载的表，`{ "source": "...", "etag": "...", "synced_at": "RFC3339", "table": { …下载内容… } }`，原子写入。启动时先读它，断网也能用。
  - `source` 是这份表的下载地址，按下载时同一规则规范化（`base_url` 去首尾空白、末尾 `/` 和已带上的下载路径后拼接路径，协议和主机名小写），例如 `https://phrases.example.com/integrations/quick-text/v1/phrase-table`。
  - 只有 `source` 与当前 `base_url` 规范化后的下载地址一致时才装载（启动时、修改设置时都核对）。不一致（含没有 `source` 的旧文件、地址为空或非法）的缓存一律不用并尽量删除；删除失败时 `status.last_error` 为 `io`，message 为「旧服务器地址的团队话术缓存（cloud-phrases.json）无法删除，其中的话术不会被使用；请检查数据目录的权限」。因为来源不符的缓存永远不会装载，删除失败也不会让旧服务器的话术在重启后重新生效。
  - `prefs.json` 读不出时本次不启用同步，缓存保持原样（不装载、不删除）。

## 3. 下载规则

- 地址：`base_url` 去掉末尾 `/` 后拼接路径；`base_url` 本身已以该路径结尾（把完整下载地址填进来）时先去掉它，不会拼两次。只允许 `https://`；`http://` 仅允许 `localhost`、`127.0.0.1`、`[::1]`（本地开发）。
- 超时 15 秒；正文上限 2 MiB（超过报 `too_large`）；`User-Agent: Quicktext/<版本>`。
- 时机：启动加载完成后先装载缓存，再在后台拉取一次；之后按 `auto_sync_minutes` 定时（0 只关闭定时器，启动时和修改设置后仍各同步一次）；「立即同步」手动触发；修改同步设置后立即同步一次。同一时间只跑一个同步。
- 不跟随重定向（按 `http_status` 处理）；代理只认环境变量 `HTTP(S)_PROXY` / `NO_PROXY`，不读系统代理设置。
- `base_url` 变化（按上面的规范化比较）时清除内存与磁盘上的缓存和同步记录，直到下次同步成功前团队话术为空（删除失败的处理见 §2）。
- 成功（200）：校验格式 → 写缓存 → 重新装载引擎 → 发 `cloud-state` 事件。304：只更新 `last_success_at`。失败：保留缓存和引擎现状，记录错误。
- 错误码：`not_configured`（未开启或缺地址/密钥）、`invalid_url`、`unauthorized`（401/403）、`network`、`timeout`、`http_status`（其他非 2xx/304；404 的 message 提示检查服务器地址，其余提示稍后再试）、`too_large`、`too_many_rules`（超过 2000 条，见 §1）、`invalid_format`、`schema_newer`、`io`（缓存读写失败）、`asset_download`（图片下载、校验或写入失败）。
- 成功（200）的处理顺序里，「校验格式」包含 §1 的整表准入；逐条准入在合并时、编译之前进行。
- 图片：话术表 200 或 304 之后、装载引擎之前，逐张下载表中 `image` 动作缺失的资源（缺失时 304 也要补）：`GET {服务器地址}/integrations/quick-text/v1/phrase-assets/{asset}`，同样的密钥、超时、不跟随重定向和代理规则，正文上限 10 MiB，校验 SHA-256 与文件签名后原子写入数据目录 `assets/`。资源名不符合 `^[a-f0-9]{64}\.(png|jpg|gif|bmp|webp)$` 的不请求。
  - 单张失败不影响其他话术：该话术判 `invalid`（`asset_missing`），表照常生效，`last_success_at` 照常更新，`last_error` 记 `asset_download`，下次同步重试。401/403 记 `unauthorized` 并停止这次的其余下载；连续 3 张连接失败或超时时，其余留到下次同步，避免服务器不可用时长时间占住同步。同步设置变化后也不再继续下载。
  - 有图片到达，或还有话术在等图片（可能已由导入带来）时重新装载引擎，304 也一样。

## 4. 与「我的指令」合并

引擎装载的是「生效配置」：以个人配置为底（版本号、总开关、全局设置都取个人配置），规则列表 = 个人规则（原顺序）+ 生效的团队话术（id 加 `cloud:` 前缀，按下载顺序）。没开启订阅或没有团队话术时，生效配置与个人配置完全相同。

每条团队话术的状态：

| 状态 | 条件 | 进引擎 |
| --- | --- | --- |
| `mapped` | `id` 在 `app.cloud.mappings` 中已建立映射（且原规则自身通过准入） | 否（由映射项接管编译与启停，原缩写不再触发，也不计入原缩写 `overrides`） |
| `active` | 其余条件都不满足 | 是；有**已启用**的个人规则与它触发相同时，该个人规则不进引擎，`overrides` 记它们的 id（见下） |
| `disabled_remote` | 云端 `enabled` 为 false | 否 |
| `disabled_local` | id 在 `disabled_ids` 里 | 否 |
| `invalid` | 编译前的检查：个人规则已占用 `cloud:<id>` 这个 id；动作类型不在放行范围（`automation_not_allowed`，见下）；`text` / `send_keys` 不是 `inline` 正文、`send_keys` 带 `syntax_variables` 或步骤要粘贴本机文件（`action_not_allowed`）；`image` 的 `asset` 不合规（`image_asset`）或图片不在资源库（`asset_missing`，「图片尚未下载，将在下次同步时重试」）；`match.kind` 不是 `literal`（`regex_not_allowed`，「团队话术只支持普通缩写，不支持正则」）；缩写超过 64 个字符（`match_too_long`）；正文超过 20000 个字符（`body_too_long`，`html` 与 `plain_text` 各自计算）；正文（含 `html` 与 `plain_text`）含 `{cliptext}`、`{selection}` 或 `{param:`（子串判断，偏保守）。通过以上检查的才进宽松编译，编译失败的也判 `invalid`。`problem` 记中文原因 | 否 |

放行的动作类型：`text`、`send_keys`（`inline` 正文）、`html`、`hotkey`、`image`、`open`、`steps`、`replay`。`steps`、`replay` 的步骤里有 `common`、`reusable` 判 `automation_not_allowed`，有 `paste_files`、`paste_image` 判 `action_not_allowed`，步骤里的文字和 HTML 同样受正文长度和占位符限制。`none`、`reusable`、`common`、`quicker` 判 `invalid`（`automation_not_allowed`），problem 为「这类操作不通过团队话术同步运行；可导出配置包后导入「我的指令」，审阅后启用」。`open`、`steps`、`replay` 同步后不经用户确认就可运行，服务器被攻破或同步密钥泄露时，等于能在所有订阅的电脑上运行程序，所以要像管理部署权限一样管理同步密钥和话术编辑权限。正文不能把本机剪贴板、选中文字或动作参数带进输出（这三种占位符的诊断码为 `local_data_placeholder`，problem「正文含 {cliptext}、{selection} 或 {param:…}，团队话术只输出固定文字」）。`image` 的显示名不作为模板读取。日期占位符 `{0:…}` 照常可用。被判 `invalid` 的话术不进生效配置，执行时也就不会为它们读取剪贴板或选区。建议服务端保存时同样拒绝这三种占位符，让编辑者当场看到问题。

引擎装载生效配置时，`config` 与 `compiled` 在同时持有两把锁（先 `config` 后 `compiled`，与 macOS 输入回调的顺序一致）的情况下一起替换，读取方不会看到「新缩写 + 旧正文」的组合。候选在匹配时就从同一份快照里取出规则副本（macOS 回调同时持两把锁匹配并按 id 取规则；Windows 从匹配用的 `compiled` 里取规则），执行器执行的是候选自带的 `rule.action`。所以替换之前匹配到的候选按它匹配时的规则执行，与在同步前一刻输入等价。仅团队话术变化的重新装载（同步更新、本机停用或启用、同步设置变化）**不**递增 `engine.generation`、不设置取消：执行器在逐字删除缩写、逐字输出时持续检查代次，递增会让正在执行的指令（包括个人指令）中途停止并留下残缺输入。保存、回滚、导入个人配置时照旧暂停、取消并递增代次。

团队话术的执行不计入个人配置的「最近一次可用版本」（last-known-good）：只有规则 id 属于当前个人 `active` 配置的成功执行才算（按 id 是否在个人规则中判断，不看 `cloud:` 前缀；合并已保证个人规则占用 `cloud:<id>` 时对应团队话术判为 `invalid`）。

编译前就判为 `invalid` 的话术不会被编译；进入编译的最多 2000 条、都是不超过 64 个字符的普通缩写，编译开销有上限。安全模式下团队话术不进引擎，也不编译：状态只来自编译前的检查（只有编译才会发现的问题此时仍显示为 `active`），离开安全模式后才合并并编译。

判定顺序（未映射条目）：`disabled_remote` → `disabled_local` → `invalid`，都不是即 `active`。

已映射条目（`app.cloud.mappings`）：
- 原团队话术条目标记为 `mapped`（若原规则自身准入失败则仍为 `invalid` 并带 `mapped: true`），不再以原缩写进引擎、不再受 `disabled_ids` 控制，也不再以原缩写覆盖个人规则。
- 映射项在「我的指令」中的状态：`source_unavailable`（订阅已关闭、尚未同步或云端表已找不到对应 `cloud_id`，**不进引擎**）、`disabled`（`mapping.enabled == false`，**不进引擎**）、`invalid`（映射触发词或云端来源动作/正文/图片未通过安全准入或宽松编译，**不进引擎**）、`active`（以映射项的本地缩写/触发键/大小写与云端最新 `action` / `parameter` / `notification` / `ime_erasure` 组装唯一规则 `cloud:<cloud_id>` 进引擎）。
- 处于 `active` 的映射项按其映射后的缩写参与个人规则同缩写覆盖判定（`CloudMappingEntry.overrides`）。
- 若 `app.cloud.mappings` 与普通个人规则产生同缩写冲突，仍遵循团队话术优先；历史旧副本不自动改写。

**同一缩写时团队话术优先。** 团队话术判为 `active` 之后，与它触发相同的**已启用**个人规则被它取代：`match.kind` 相同，且 `match.value` 相同（任一方 `ignore_case` 为 true 时按小写比较）。被取代的个人规则不进生效配置（规则列表里去掉，其余个人规则保持原顺序，编译后的 `order` 随之重排），触发该缩写时执行 `cloud:<id>`；`overrides` 按个人规则的顺序记下它取代的全部个人规则 id（同一缩写可以有多条个人规则）。只有真正生效的团队话术才取代个人规则：被云端或本机停用、判为 `invalid`（含编译失败）的团队话术不取代任何规则，个人规则照常触发；本机停用某条团队话术，就是让自己的同名指令重新生效的办法。个人规则本身没有启用时不算被取代。个人规则保存在 `active.json` 里的内容不变，被取代只发生在引擎装载的生效配置里。按缩写判断，不比较两边「忽略大小写」造成的覆盖范围差异：个人规则忽略大小写、团队话术区分大小写时，个人规则整条被取代。其余长短不同的重叠缩写沿用现有优先级（字面先于正则、长的先于短的）。个人配置保存、启动加载、同步完成、本机停用变化后都重新合并并装载引擎。`disabled_ids` 中对不上任何团队话术的 id 在下次成功同步后清理。

## 5. IPC 契约（新增）

命令：

| 命令 | 参数 | 返回 |
| --- | --- | --- |
| `get_cloud_state` | 无 | `CloudState` |
| `set_cloud_settings` | `{ settings: { enabled, base_url, key?, auto_sync_minutes } }`，`key` 省略或为 null 表示不改，空串表示清除；`base_url`、`key` 先去首尾空白 | `CloudState`。不等待同步：开启时在后台同步一次。设置非法时报 `validation`，诊断码为 `invalid_url`（`settings.base_url`）、`invalid_key`（`settings.key`）、`invalid_interval`（`settings.auto_sync_minutes`），message 为中文。开启但地址或密钥为空不算非法，同步时报 `not_configured` |
| `sync_cloud_now` | 无 | `CloudState`（等同步结束；同步失败不报错，看 `status.last_error`） |
| `set_cloud_rules_disabled` | `{ ids: string[], disabled: boolean }` | `CloudState` |
| `map_cloud_rules` | `{ ids: string[] }` | `CloudState`（批量幂等映射可读且通过准入的团队话术，含云端/本机停用项） |
| `unmap_cloud_rules` | `{ ids: string[] }` | `CloudState`（批量取消映射，不影响云端团队话术） |
| `update_cloud_mapping` | `{ mapping: CloudMapping }` | `CloudState`（更新单条映射的缩写、触发设置、分组、说明与启停；非法时报 `validation`） |
| `batch_update_cloud_mappings` | `{ ids: string[], patch: { enabled?, group? } }` | `CloudState`（批量启停或移至分组） |

事件 `cloud-state`：载荷为 `CloudState`，在同步开始/结束、设置变化、本机停用变化、映射变化、个人配置保存后发送。

```ts
interface CloudState {
  settings: { enabled: boolean; base_url: string; has_key: boolean; auto_sync_minutes: number };
  status: {
    syncing: boolean;
    last_attempt_at: string | null;   // RFC3339
    last_success_at: string | null;
    last_error: { code: string; message: string } | null;
    revision: number | null;          // 当前缓存表的 revision
    updated_at: string | null;        // 当前缓存表的 updated_at
    unreadable_count: number;
  };
  rules: Array<{
    id: string;                        // 原始 id（不带 cloud: 前缀）
    rule: Rule;                        // 云端原样规则
    status: 'active' | 'mapped' | 'disabled_remote' | 'disabled_local' | 'invalid';
    disabled_local: boolean;           // id 是否在 disabled_ids 里（与 status 无关）
    mapped?: boolean;                  // 是否已映射到我的指令
    map_problem?: string;              // 未映射但不可映射时的中文原因
    overrides?: string[];              // 仅 active 且取代了个人规则时：被取代的个人规则 id
    problem?: string;                  // 中文、面向用户
  }>;
  mappings: Array<{
    mapping: CloudMapping;
    status: 'active' | 'disabled' | 'source_unavailable' | 'invalid';
    source_rule?: Rule;                // 云端最新原规则（来源失效时省略）
    overrides?: string[];              // 仅 active 且取代了个人规则时：被取代的个人规则 id
    problem?: string;                  // 来源失效或不可用时的中文说明
  }>;
}
```

- 密钥只写不读：`CloudState` 里只有 `has_key`。
- `last_error.message` 与 `problem` 会原样显示给用户，必须是中文、用户能看懂的文本；开发细节只进日志。
- `sync_cloud_now` 遇到正在进行的同步时等待并返回那次的结果，不再跑第二次。
- 安全模式下设置、同步、本机停用都放行（不写 `active.json`），引擎照常处于暂停。

## 6. 界面

- 「文本指令管理」顶部切换「我的指令 (N) | 团队话术 (M)」。
- 团队话术视图：同样的搜索、分组页签和表格列；「停用」列换成「本机停用」（已映射条目禁用该开关并提示由「我的指令」控制）；多一列「状态」（生效、已映射、云端已停用、本机停用、无法使用）；取代了个人指令的团队话术在状态下注明「覆盖我的指令「…」」；行操作固定为「查看」（只读详情）、「映射」（已映射时原地切换为「取消映射」并免确认直接取消）、「复制」（逐字段安全重建 `text`/`image`/`html`/无变量内联 `send_keys` 为独立个人规则写入 `active.json`，含 `<= 20000` 字符与禁用 `{cliptext}`/`{selection}`/`{param:` 校验）；详情弹窗底部提供「关闭 / 复制 / 映射(取消映射)」；批量栏提供「本机启用 / 本机停用 / 映射 / 取消映射 / 复制」（批量映射/取消映射免确认，批量复制单次 `save_config` CAS 追加）；没有新增、编辑、删除、导入。顶部显示来源、版本、上次同步时间和「立即同步」，失败时显示错误。
- 「我的指令」合并展示个人规则与映射项（显示「团队映射」徽标，来源失效时显示「来源失效」）；映射项支持修改缩写（仅普通缩写）、触发方式、触发键、忽略大小写、分组、说明、启停及免确认取消映射（行内、纯映射批量栏与编辑弹窗均免确认直达，存在 `source_unavailable` 映射时批量栏额外提供「清理失效映射 (N)」一键移除；含个人指令的批量删除仍保留确认弹窗），操作内容随团队话术只读同步；被未映射或已映射团队话术取代的普通个人规则显示「被团队话术覆盖」标记（鼠标悬停说明是哪条话术，以及如何恢复）。
- 「参数设置」新增「团队话术同步」：开关、服务器地址、同步密钥（只写，已设置时显示「已设置」并可替换或清除）、自动同步间隔、「保存并同步」。
- 运行记录中 `cloud:` 开头的规则 id 用团队话术表查名称。
- 总开关「启用文本指令」同时控制两张表。

## 7. 搭建话术服务器

任何能按下面规则回应两个 `GET` 的 HTTP 服务都可以作为话术服务器：自研后台、现有业务系统里加两个接口、对象存储加网关，或仓库里的[参考服务器](../examples/phrase-server/)（Node.js 18+，零依赖，约 150 行）。客户端只读，不会向服务器写任何东西。

### 7.1 必须实现的接口

客户端把「服务器地址」（下称 `{base}`，去掉末尾 `/`）拼上固定路径：

| 接口 | 成功 | 其他响应 |
| --- | --- | --- |
| `GET {base}/integrations/quick-text/v1/phrase-table` | 200，正文为 §1 的 JSON（≤ 2 MiB），建议带 `ETag` | 请求带 `If-None-Match` 且表没变时回 304；密钥无效回 401 或 403 |
| `GET {base}/integrations/quick-text/v1/phrase-assets/{asset}` | 200，图片字节（≤ 10 MiB），建议 `Cache-Control: private, max-age=31536000, immutable` | 没有这张图回 404；密钥无效同上 |

- 鉴权：两个接口都带 `Authorization: Bearer <同步密钥>`。密钥是服务端自己发放的任意可见 ASCII 字符串，客户端不解析。建议能按人或按部门发放、单独作废，并用定长比较防计时攻击。
- `{asset}` 是 `<文件内容 SHA-256 小写十六进制>.<png|jpg|gif|bmp|webp>`。客户端下载后会重新算哈希、检查文件签名，不符就丢弃，所以服务端按内容寻址存图即可。
- 不要用重定向：客户端不跟随 3xx，会按 `http_status` 报错。
- 必须是 `https://`；`http://` 只在 `localhost`、`127.0.0.1`、`[::1]` 上被接受，用于本机调试。
- `ETag` 可以是表内容的哈希，也可以是 `revision`。不回 `ETag` 也能用，只是每次都整表下载。
- 地址可以带路径前缀（如 `https://example.com/api`），客户端照样拼接；用户把完整下载地址填进来时客户端会去掉重复的路径。

### 7.2 话术表怎么来

`rules[]` 的每一项就是 Quicktext 配置里的规则（`Rule`）。最简单的维护方式：

1. 管理员在自己的 Quicktext 里建好、试好指令。
2. 「导出」ZIP 配置包，`package.json` 里的 `config.rules` 就是现成的规则数组，`assets/` 就是要放到服务器上的图片。
3. 把规则放进 §1 格式的表里，`revision` 加 1，发布。客户端在下一个同步周期（或用户点「立即同步」）拿到新表。

在已有后台里做编辑界面时，建议：

- 保存时按 §1 的上限和 §4 的放行规则校验，在服务端就拒绝客户端会判 `invalid` 的条目（正则缩写、超长、含 `{cliptext}` / `{selection}` / `{param:` 的正文、不放行的动作类型、引用了不存在的图片）。
- 对所有动作类型做结构校验后原样保存，不要丢弃不认识的字段，这样导入导出无损。
- 提供 ZIP 导入导出，格式同 [粘贴预设图片与 ZIP 配置包](image-and-zip-package.md) §3，`package.json` 的 `format` 为 `quicktext-cloud-phrases`；Quicktext 的「导入」也能直接读这种 ZIP。
- 删除条目时，可以先把 `enabled` 改成 `false` 发布一段时间，各客户端会显示「云端已停用」，比直接消失更容易被注意到。

### 7.3 安全

团队话术里的 `open`、`steps`、`replay` 同步后不经确认就会在每台客户端上运行。谁能改话术表、谁拿到同步密钥，谁就能在所有订阅的电脑上打开网页、文件或程序。所以：

- 话术编辑权限和密钥发放按部署权限管理，保留修改记录。
- 只对内网或必要的出口开放服务，前面放 TLS 反向代理。
- 密钥泄露时作废旧密钥、发新密钥；客户端在「参数设置 → 团队话术同步」替换即可。
