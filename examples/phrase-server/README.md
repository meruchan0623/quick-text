# 团队话术参考服务器

给 Quicktext「团队话术同步」用的最小服务端：零依赖，Node.js 18+，只读提供一张话术表和其中的图片。协议见 [团队话术](../../docs/cloud-phrases.md) §7。

```bash
cd examples/phrase-server
QUICKTEXT_SYNC_KEYS=change-me node server.mjs
```

然后在 Quicktext「参数设置 → 团队话术同步」里开启订阅，服务器地址填 `http://localhost:8787`，同步密钥填 `change-me`，点「保存并同步」。

## 维护话术

- 编辑 `phrase-table.json`，每次改完把 `revision` 加 1。客户端下次同步时拿到新表（服务器按内容算 ETag，没变时回 304）。
- `rules[]` 的格式与 Quicktext 配置里的规则相同。最省事的写法：先在 Quicktext 里建好指令，导出 ZIP 配置包，从 `package.json` 的 `config.rules` 里复制过来。
- 「粘贴图片」用到的图片放进 `assets/` 目录（没有就新建），文件名必须是内容的 SHA-256（小写十六进制）加扩展名，如 `3a7b…e1.png`。导出的 ZIP 配置包里的 `assets/` 可以直接拷过来。
- 想停用某条，把它的 `enabled` 改成 `false`，各客户端同步后自动停用。

## 环境变量

| 变量                  | 默认         | 说明                                                   |
| --------------------- | ------------ | ------------------------------------------------------ |
| `QUICKTEXT_SYNC_KEYS` | 无（必填）   | 同步密钥，多个用逗号分隔，可按部门或人员发放、单独作废 |
| `PORT`                | `8787`       | 监听端口                                               |
| `HOST`                | `127.0.0.1`  | 监听地址                                               |
| `DATA_DIR`            | 脚本所在目录 | 放 `phrase-table.json` 和 `assets/` 的目录             |

## 上线

客户端只接受 `https://`（`http://` 只允许 localhost），所以正式使用时放在 TLS 反向代理后面，例如 Caddy：

```
phrases.example.com {
    reverse_proxy 127.0.0.1:8787
}
```

团队话术里的「打开」「多步骤」「录制回放」同步后不经确认就会在各台电脑上运行，拿到同步密钥或服务器写权限的人就能在所有客户端上运行程序。请像管理部署权限一样管理密钥和 `phrase-table.json` 的修改权限。
