# 自动更新与发布

Quicktext 默认从 GitHub Release 自动更新：推送 main 后 GitHub Actions 构建、签名并发布 Release，每个 Release 带上更新清单 `latest-macos.json` / `latest-windows.json`，已安装的客户端从 Latest Release 读取清单并更新。Fork 后也可以换成自建更新服务器（见「自建更新服务器」）。

## 客户端（`src-tauri/src/autoupdate.rs`、`src-tauri/src/update.rs`）

- 更新源在编译时由环境变量 `QT_UPDATE_SERVERS` 写进程序，远端不能改写。值是逗号分隔的 `https://` 地址，最多两个：第一个是正式源，第二个（可选）是测试源。每一项可以是：
  - 清单地址模板，含 `{platform}`（换成 `macos` / `windows`），可选 `{channel}`。GitHub Release 用的就是这种：`https://github.com/<owner>/<repo>/releases/latest/download/latest-{platform}.json`；
  - 或自建更新服务器的基础地址，客户端请求 `{基础地址}/client-updates/v1/quicktext/stable/{macos|windows}/latest.json`。
- CI 构建默认用本仓库的 GitHub Release 模板；仓库变量 `QT_UPDATE_SERVERS` 可以覆盖它。
- 配了两个源时，每次检查同时请求两份清单，取版本较新的那份；版本相同时用正式源。一个失败时只用另一个，都失败才算检查失败；都返回 204 或旧版本，就是已是最新。
- 渠道在编译时由 `QT_UPDATE_CHANNEL` 写入，只认 `stable`。发布脚本和 `scripts/build-*.{sh,ps1}` 默认都设成 `stable`。没有渠道或没有 `QT_UPDATE_SERVERS`（例如直接运行 `tauri build`、`tauri dev`）时不检查更新，设置页的「检查更新」会提示本机构建不能检查。
- 后台：启动 60 秒后检查一次，之后每 6 小时检查一次。发现新版本就在后台下载，用内嵌公钥验证 minisign 签名（`requireSignedVersion`：签名必须绑定版本号，防止降级）。验证通过后，托盘菜单顶部出现「重启以更新到 x.y.z」，同时弹出系统通知。不重启也可以：之后从托盘点「退出全部」时会静默安装。关机等其他退出方式不会安装。
- 设置页「检查更新」走同一套逻辑：显示版本、日期、更新说明，来自测试源时加「测试服」标记 →「下载更新」（有进度条，下载后验签）→「重启并更新」。
- 下载好的包会记住提供它的清单地址。退出时安装要恢复这次更新，用的就是这个地址。
- 清单和更新包的下载会跟随重定向（GitHub 的 `releases/latest/download/…` 会跳转到文件存储）；安全性靠签名验证，不靠下载地址。
- Windows 只有 MSI 安装版能自动更新，便携版 ZIP 不会。

## GitHub Release（默认更新源）

推送 main 后，`ci` 工作流在全部检查通过时构建安装包，发布到 GitHub Release `v<版本>` 并标记为 Latest；同一版本已经发布过就不再构建。

### 版本号自动升级

不用手动改版本号。全部检查通过后，`release-meta` 运行 `scripts/release-version.mjs`，按上一个 `v<X.Y.Z>` 标签之后的提交信息（Conventional Commits）决定升哪一位：

| 提交 | 升级 |
|---|---|
| `feat: …` | 次版本，0.5.3 → 0.6.0 |
| `fix:` / `perf:` / `refactor:` / `revert:`，或不符合格式的提交信息 | 修订号，0.5.3 → 0.5.4 |
| `type!: …` 或正文含 `BREAKING CHANGE:` | 主版本；主版本为 0 时只升次版本 |
| 只有 `docs:` / `ci:` / `chore:` / `test:` / `style:` / `build:` | 不发版 |

升级时，CI 会改写全部版本清单（同 `scripts/version.mjs bump`），并用 `feat` / `fix` / `perf` / `revert` 提交的标题生成 `release-notes/<版本>.txt`（文件已存在就不覆盖）。然后提交 `chore(release): v<版本>`，打标签 `v<版本>`，推回 main，再构建这个提交。这次推送不会再触发一次 CI。推送后本地记得 `git pull`。

- 想自己写更新说明或指定版本：本地运行 `node scripts/version.mjs bump <版本>`，并写好 `release-notes/<版本>.txt` 一起推送。CI 发现版本号已经高于上个标签，就沿用这个版本号。
- 想手动指定升级幅度：在 Actions 里手动运行 `ci`（Run workflow），把 `bump` 选为 patch / minor / major / none。
- 连续推送时，几个 run 会排队依次运行，不会互相取消。某个 run 运行时 main 已经有更新的提交，它就跳过发版，交给最新的 run。
- 发版失败后，用 Re-run 重跑同一个 run，会接着构建已经提交的版本，不会再升一次版本号。

每个 Release 附带：

- 安装包 `Quicktext_<v>_aarch64.dmg`、`Quicktext_<v>_x64_zh-CN.msi`，以及内容完全相同、文件名固定的副本 `Quicktext_aarch64.dmg`、`Quicktext_x64_zh-CN.msi`；
- 更新包 `Quicktext_<v>_aarch64.app.tar.gz`（macOS）与 MSI 本身（Windows），各带 `.sig`；
- 更新清单 `latest-macos.json`、`latest-windows.json`，由 `scripts/update-manifest.mjs` 生成（先用 `src-tauri/update-keys/current.pub` 验签），更新说明取 `release-notes/<版本>.txt`；
- `Quicktext-<v>-Source-deps.zip`、`SHA256SUMS-{macos,windows}.txt`。

更新签名私钥放在仓库 secret `TAURI_SIGNING_PRIVATE_KEY` / `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`。私钥缺失或与 `current.pub` 不配对时发布直接失败，不会发出一个已装客户端升不上去的版本。

已装客户端总是读 Latest Release 的清单，所以只有标记为 Latest 的版本会被推送给用户；把某个 Release 取消 Latest，客户端就停在之前的版本。

下载页可以直接链接固定文件名，始终下载 Latest Release 中的版本：

- `https://github.com/<owner>/<repo>/releases/latest/download/Quicktext_aarch64.dmg`
- `https://github.com/<owner>/<repo>/releases/latest/download/Quicktext_x64_zh-CN.msi`

改名会让这些链接失效（文件名定义在 `ci.yml` 的 `LATEST_ASSETS`）。

### 从旧更新源迁移

0.5.3 及更早的版本把更新源（自建服务器地址）编在程序里，看不到 GitHub 上的清单。要让它们迁移过来，需要往旧更新源再发布一次「桥接版本」：GitHub 上发布某个版本后，在打包机上把 `QT_UPDATE_SERVERS` 设为 GitHub 模板（`https://github.com/<owner>/<repo>/releases/latest/download/latest-{platform}.json`），`QT_PUBLISH_URL` / `QT_PUBLISH_KEY` 设为旧服务器，用 `scripts/publish-update.*` 以同一版本号构建并上传（见「发布到自建更新服务器」）。旧客户端升到桥接版本后，之后就从 GitHub 更新；旧服务器上不必再发新版本。

原先的手动过渡工作流 `release`（GitHub `updater-stable` 更新源）已删除；`updater-*` 这两个 Release 保持原样，不再更新。

## 自建更新服务器

不用 GitHub Release 时，任何能提供下面两个接口的服务都可以，最简单的是对象存储或静态文件服务加一个上传入口。

### 客户端读取（必需）

`GET {基础地址}/client-updates/v1/quicktext/stable/{macos|windows}/latest.json`

- 有可用版本时回 200，正文是 Tauri updater v2 的静态清单：

  ```json
  {
    "version": "0.5.3",
    "notes": "更新说明（纯文本）",
    "pub_date": "2026-12-10T00:00:00Z",
    "platforms": {
      "windows-x86_64": {
        "url": "https://updates.example.com/files/Quicktext_0.5.3_x64_zh-CN.msi",
        "signature": "<.sig 文件内容>"
      }
    }
  }
  ```

  macOS 的平台键是 `darwin-aarch64`，包为 `Quicktext_<v>_aarch64.app.tar.gz`。`scripts/update-manifest.mjs` 能从签好的包生成这份清单，并先用公钥验签。
- 还没有发布任何版本时回 204。

### 发布上传（可选，发布脚本使用）

`POST {发布地址}/client-updates/v1/publish`，请求头 `X-Client-Publish-Key: <发布密钥>`，multipart 字段：

| 字段 | 内容 |
| --- | --- |
| `product` | `quicktext` |
| `platform` | `macos` 或 `windows` |
| `version` | 版本号，建议服务端只接受比已有版本更高的 |
| `notes` | 更新说明，纯文本，1–4000 字 |
| `signature` | 更新包 `.sig` 的内容 |
| `updater_file` | 更新包文件 |
| `publish` | `true` 时直接上架；省略时存为草稿，由管理员上架 |

成功回 2xx。服务端收到后应当用同一把公钥验签（签名须绑定版本号），再更新对应平台的 `latest.json`。不想做上传接口，也可以用 `--dry-run` / `-DryRun` 只构建签名，再自己把包和 `update-manifest.mjs` 生成的清单放到静态服务上。

## 发布到自建更新服务器（本机脚本）

用 GitHub Release 时不需要这一节（桥接版本除外）。

先在 `release-notes/<版本>.txt` 写好给用户看的更新说明（纯文本，1–4000 字），或者用 `--notes` / `--notes-file` 传入。版本号用 `node scripts/version.mjs bump …` 修改（走 GitHub Release 时由 CI 自动升级，见上文）。

| 平台 | 命令 | 首次下载与更新包 |
|---|---|---|
| macOS（Apple Silicon） | `scripts/publish-update.sh --publish` | `Quicktext_<v>_aarch64.app.tar.gz` |
| Windows x64 | `pwsh -File scripts/publish-update.ps1 -DependencySourcesZip <Source-deps.zip> -Publish` | `Quicktext_<v>_x64_zh-CN.msi` |

使用 `--dry-run` 或 `-DryRun` 可先构建、签名并验签，不上传。

- 脚本依次执行：检查版本、说明和环境变量 → 构建（写入 `QT_UPDATE_CHANNEL=stable` 和 `QT_UPDATE_SERVERS`）→ 系统签名 → 用 `tauri signer sign --app-version` 签更新包，并用 `src-tauri/update-keys/current.pub` 验签 → multipart 上传到 `POST {QT_PUBLISH_URL}/client-updates/v1/publish`。不带 `--publish` / `-Publish` 时上传为草稿。
- `--skip-build` / `-SkipBuild` 复用已构建的 .app 或 MSI，只重新打包、签名、上传，也用于上传失败后重传。
- Windows 构建走 `scripts/build-windows.ps1`，和其他可分发构建一样，必须带第三方声明和依赖源码包（`-DependencySourcesZip`），缺了直接失败。macOS 跳过这道只针对 Windows 的检查，因为 macOS 的声明和源码包流程还没有。

## 环境变量与密钥（只放在打包机上，不进仓库）

脚本先读取 `~/.quicktext-release.env`（macOS，`KEY=value` 行）或 `%USERPROFILE%\.quicktext-release.env.ps1`（Windows，`$env:KEY = '...'` 行），可用 `QT_RELEASE_ENV` 指定别的文件。

- `QT_UPDATE_SERVERS`：编进程序的更新服务器（见「客户端」），必填。
- `QT_PUBLISH_URL`：上传到哪台服务器的基础地址，例如测试服；`--dry-run` 时不需要。
- `QT_PUBLISH_KEY`：上传用的发布密钥，通过请求头 `X-Client-Publish-Key` 发送，不会打印出来。
- 更新签名私钥：`TAURI_SIGNING_PRIVATE_KEY`（内容）或 `TAURI_SIGNING_PRIVATE_KEY_PATH`（文件，默认 `~/.config/quicktext-signing/updater.key`），密码放在 `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`。对应的公钥是 `src-tauri/update-keys/current.pub`，也写在 `tauri.conf.json` 的 `plugins.updater.pubkey` 中，两处必须一致；更新服务器验签用的也是这把公钥。私钥丢失后，已安装的客户端将无法再更新。Fork 后自行分发时用 `npx tauri signer generate` 生成自己的密钥对，替换这两处公钥，并同步修改 `src-tauri/src/autoupdate.rs` 测试中的 key id。
- macOS 系统签名：固定的自签名身份（`QUICKTEXT_SIGNING_IDENTITY`，默认 `Quicktext Local Signing`，见 `scripts/setup-macos-signing.sh`）。没有找到这个身份时脚本直接失败，不会退回 ad-hoc 签名。macOS 按证书记住用户授予的权限，所以每次发布都要用同一张证书。要和 CI 发布的版本衔接，就在打包机上导入 CI 用的那张证书（secret `MAC_DEV_CERTIFICATE`），并把 `QUICKTEXT_SIGNING_IDENTITY` 设成 `MAC_DEV_SIGNING_IDENTITY`。换了证书，用户更新后需要重新授权一次。
- Windows 代码签名证书是可选的（`-CertificateThumbprint`）。不签名时，SmartScreen 会在首次安装时警告。
