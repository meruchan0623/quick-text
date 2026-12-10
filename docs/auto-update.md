# 自动更新与发布

Quicktext 的自动更新包在本机签名打包后上传到自己的更新服务器；首次安装用的安装包由 GitHub Actions 发布到 GitHub Release（见下文「GitHub Release」）。更新服务器不绑定任何厂商，接口见「更新服务器」一节。

## 客户端（`src-tauri/src/autoupdate.rs`、`src-tauri/src/update.rs`）

- 更新服务器在编译时由环境变量 `QT_UPDATE_SERVERS` 写进程序，远端不能改写。值是逗号分隔的 `https://` 基础地址，最多两个：第一个是正式服，第二个（可选）是测试服，例如 `https://updates.example.com,https://test-updates.example.com`。客户端请求 `{基础地址}/client-updates/v1/quicktext/stable/{macos|windows}/latest.json`。
- 配了两台时，每次检查同时请求两份清单，取版本较新的那份；版本相同时用正式服。一台失败时只用另一台，两台都失败才算检查失败；都返回 204 或旧版本，就是已是最新。
- 渠道在编译时由 `QT_UPDATE_CHANNEL` 写入，只认 `stable`。发布脚本和 `scripts/build-*.{sh,ps1}` 默认都设成 `stable`。没有渠道或没有 `QT_UPDATE_SERVERS`（例如直接运行 `tauri build`、`tauri dev`）时不访问更新服务器，设置页的「检查更新」会提示本机构建不能检查。
- 后台：启动 60 秒后检查一次，之后每 6 小时检查一次。发现新版本就在后台下载，用内嵌公钥验证 minisign 签名（`requireSignedVersion`：签名必须绑定版本号，防止降级）。验证通过后，托盘菜单顶部出现「重启以更新到 x.y.z」，同时弹出系统通知。不重启也可以：之后从托盘点「退出全部」时会静默安装。关机等其他退出方式不会安装。
- 设置页「检查更新」走同一套逻辑：显示版本、日期、更新说明，来自测试服时加「测试服」标记 →「下载更新」（有进度条，下载后验签）→「重启并更新」。
- 下载好的包会记住提供它的清单地址。退出时安装要恢复这次更新，用的就是这个地址。
- Windows 只有 MSI 安装版能自动更新，便携版 ZIP 不会。

## 更新服务器

任何能提供下面两个接口的服务都可以，最简单的是对象存储或静态文件服务加一个上传入口。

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
- 不要用重定向指向别的主机：更新包地址直接写在 `url` 里即可。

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

## GitHub Release

推送 main 后，`ci` 工作流在全部检查通过时构建安装包，发布到 GitHub Release `v<版本>` 并标记为 Latest；同一版本已经发布过就不再构建。构建用仓库变量（Settings → Secrets and variables → Actions → Variables）`QT_UPDATE_SERVERS` 作为更新服务器；没设时照常发布，但装上的客户端不会自动更新，工作流会给出警告。每个 Release 附带：

- `Quicktext_<v>_aarch64.dmg`、`Quicktext_<v>_x64_zh-CN.msi`，以及内容完全相同、文件名固定的副本 `Quicktext_aarch64.dmg`、`Quicktext_x64_zh-CN.msi`；
- `Quicktext-<v>-Source-deps.zip`、`SHA256SUMS-{macos,windows}.txt`。

下载页可以直接链接固定文件名，始终下载 Latest Release 中的版本：

- `https://github.com/<owner>/<repo>/releases/latest/download/Quicktext_aarch64.dmg`
- `https://github.com/<owner>/<repo>/releases/latest/download/Quicktext_x64_zh-CN.msi`

改名会让这些链接失效（文件名定义在 `ci.yml` 的 `LATEST_ASSETS`）。GitHub 上的安装包与本机发布的使用同一更新服务器和更新公钥，装上后从更新服务器自动更新，所以每个版本都要同时发布到更新服务器（见下节），否则已安装的客户端收不到这一版。

原先的手动过渡工作流 `release`（GitHub `updater-stable` 更新源）已删除；`updater-*` 这两个 Release 保持原样，不再更新。

## 发布（本机脚本）

先在 `release-notes/<版本>.txt` 写好给用户看的更新说明（纯文本，1–4000 字），或者用 `--notes` / `--notes-file` 传入。版本号仍用 `node scripts/version.mjs bump …` 修改。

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
