# API 端点参考

> 更新日期：2026-12-18

后端基础地址：`http://localhost:5000`。前端 Vite 代理将 `/api/*` 转发到此地址。

> **当前状态（2026-12-18 核对）**：Rust 后端已实现 Connector、Plugin（含 wasm/download/files/shell/proxy/cache）、实例启动、实例文件（servers/lan-games/options）与 CurseForge 异步版本拉取等端点。下方按时间追加的旧快照中残留的「未移植 / 501 stub」说明仅代表当时状态，已过时；Android 相关端点见 `/api/renderer` 与 `/api/pojavexec`。

所有未捕获异常按统一错误格式返回（详见底部"错误格式"章节）。

---

## 目录

- [账号 Account](#1-账号-account)
- [认证 Auth](#2-认证-auth)
- [公告 Announcement](#3-公告-announcement)
- [联机 Connector](#4-联机-connector)
- [实例 Instance](#5-实例-instance)
- [实例文件 Instance Files](#6-实例文件-instance-files)
- [Java 运行时](#7-java-运行时)
- [启动 Launch](#8-启动-launch)
- [许可证 License](#9-许可证-license)
- [加载器 Loader](#10-加载器-loader)
- [日志 Log](#11-日志-log)
- [中文名 Mcmod](#12-中文名-mcmod)
- [整合包 Modpack](#13-整合包-modpack)
- [插件 Plugin](#14-插件-plugin)
- [进度 SSE](#15-进度-sse-stream)
- [资源中心 Resource Center](#16-资源中心-resource-center)
- [资源下载 Resource Download](#17-资源下载-resource-download)
- [资源补全 Resource Complete](#18-资源补全-resource-complete)
- [皮肤 Skin](#19-皮肤-skin)
- [系统 System](#20-系统-system)
- [更新 Update](#21-更新-update)
- [版本 Version](#22-版本-version)

---

## 1. 账号 Account

**分组前缀：** `/api/account`

### GET `/api/account`

列出所有已保存的账号。

**响应：** `List<StoredAccount>`

### GET `/api/account/{uuid}`

获取指定账号详情。

| 参数 | 类型 | 位置 | 说明 |
|------|------|------|------|
| uuid | string | path | 账号 UUID |

**响应：** `StoredAccount`

### POST `/api/account`

保存/更新账号。

**请求体：** `StoredAccount`

**响应：** `StoredAccount`

### DELETE `/api/account/{uuid}`

删除指定账号。

| 参数 | 类型 | 位置 | 说明 |
|------|------|------|------|
| uuid | string | path | 账号 UUID |

**响应：** `204 No Content`

### GET `/api/account/default`

获取默认账号。

**响应：** `StoredAccount` 或 `404`

### PUT `/api/account/{uuid}/default`

设为默认账号。

| 参数 | 类型 | 位置 | 说明 |
|------|------|------|------|
| uuid | string | path | 账号 UUID |

**响应：** `StoredAccount`

### DELETE `/api/account/default`

清除默认账号。

**响应：** `204 No Content`

### GET `/api/account/lost`

检查是否所有账号都已丢失。

**响应：** `{ "lost": bool }`

### GET `/api/account/offline-uuid?name={name}`

根据离线玩家名生成 UUID。

| 参数 | 类型 | 位置 | 说明 |
|------|------|------|------|
| name | string | query | 玩家名，必填 |

**响应：** `{ "uuid": "..." }`

### GET `/api/account/yggdrasil-meta?serverUrl={serverUrl}`

查询 Yggdrasil 认证服务器元信息。

| 参数 | 类型 | 位置 | 说明 |
|------|------|------|------|
| serverUrl | string | query | 认证服务器 URL |

**响应：** `{ "serverName": "..." }`

---

## 2. 认证 Auth

**分组前缀：** `/api/auth`

### POST `/api/auth/offline`

离线模式登录。

**请求体：**
```json
{ "username": "Player", "mode": "offline" }
```

**响应：** `AuthResponse`

### POST `/api/auth/microsoft/device-code`

开始 Microsoft 设备码登录流程。

**响应：** `AuthResponse`（包含 `deviceCode`, `userCode`, `verificationUri`）

### POST `/api/auth/microsoft/poll`

轮询 Microsoft 登录状态。

```json
{ "accessToken": "deviceCode" }
```

| 字段 | 类型 | 说明 |
|------|------|------|
| accessToken | string | 上一步返回的 deviceCode |

**响应：** `AuthResponse`

### POST `/api/auth/microsoft/info`

通过 Microsoft token 获取 Minecraft 档案并保存账号。

```json
{ "accessToken": "...", "refreshToken": "..." }
```

**响应：** `StoredAccount`

### POST `/api/auth/microsoft/refresh`

刷新 Microsoft 账号 Token。

```json
{ "accountUuid": "..." }
```

**响应：** `MicrosoftRefreshResponse`

### POST `/api/auth/yggdrasil`

Yggdrasil 认证登录。

```json
{
  "username": "...",
  "password": "...",
  "serverUrl": "https://littleskin.cn/api/yggdrasil"
}
```

**响应：** `YggdrasilProfilesResponse`

### POST `/api/auth/yggdrasil/select`

选择 Yggdrasil 档案并保存账号。

```json
{
  "accessToken": "...",
  "clientToken": "...",
  "serverUrl": "...",
  "selectedProfiles": [{ "id": "...", "name": "..." }]
}
```

**响应：** `List<StoredAccount>`

### POST `/api/auth/littleskin/device-code`

LittleSkin OAuth 设备代码流：请求设备代码对（issue #145，详见
[ADR-098](../1-决策记录/ADR-098-LittleSkin-改用-OAuth-设备代码流登录-issue-145.md) 与
[LittleSkin OAuth 登录接入方案](../2-架构设计/LittleSkin-OAuth-登录接入方案.md)）。

无请求体。后端以表单向 `https://open.littleskin.cn/oauth/device_code` 发起请求，
scope 固定为 `openid offline_access Yggdrasil.PlayerProfiles.Read
Yggdrasil.MinecraftToken.Create Yggdrasil.Server.Join`。

**响应：**

```json
{
  "userCode": "ABCD-EFGH",
  "deviceCode": "...",
  "verificationUri": "https://open.littleskin.cn/oauth/link",
  "verificationUriComplete": "https://open.littleskin.cn/oauth/link?user_code=ABCD-EFGH",
  "expiresIn": 300,
  "interval": 5
}
```

**错误：** 应用未通过设备代码流白名单时返回
`400 LITTLESKIN_OAUTH_NOT_WHITELISTED`（需按方案文档 §3.3 发工单申请）。

### POST `/api/auth/littleskin/poll`

轮询授权结果；授权完成后一并返回 OAuth 令牌与用户名下角色列表。

```json
{ "deviceCode": "..." }
```

**响应（待授权）：**

```json
{ "success": false, "isPending": true, "interval": 5 }
```

**响应（授权成功）：**

```json
{
  "success": true,
  "isPending": false,
  "accessToken": "<OAuth access token>",
  "refreshToken": "<OAuth refresh token>",
  "profiles": [{ "id": "...", "name": "..." }]
}
```

`slow_down` 时返回 `isPending: true` 并回传上游要求的新 `interval`。

### POST `/api/auth/littleskin/select`

为每个选中角色换取 Minecraft 令牌并保存账户。`serverUrl` 的 host 必须是
`littleskin.cn`（含子域），否则返回 `400 LITTLESKIN_ONLY`。

```json
{
  "accessToken": "<OAuth access token>",
  "refreshToken": "<OAuth refresh token>",
  "serverUrl": "https://littleskin.cn/api/yggdrasil",
  "selectedProfiles": [{ "id": "...", "name": "..." }]
}
```

**响应：** `List<StoredAccount>`

落库账户沿用 `loginMethod: "Yggdrasil"`（不新增枚举值），额外写入
`oauthProvider: "LittleSkin"` 与 `oauthRefreshToken`（后者**不**出现在
`GET /api/account` 列表响应中）。

### POST `/api/auth/tongyi`

统一通行证登录（通义/网易等）。

```json
{ "serverId": "...", "email": "...", "password": "..." }
```

**响应：** `StoredAccount`

### POST `/api/auth/validate`

验证 Token 有效性。

```json
{ "accessToken": "..." }
```

**响应：** `{ "valid": bool }`

### POST `/api/auth/invalidate`

作废 Token。

```json
{ "accessToken": "..." }
```

**响应：** `{ "message": "Token invalidated" }`

---

## 3. 公告 Announcement

### GET `/api/client/announcements?channel={channel}`

获取启动器公告。

| 参数 | 类型 | 位置 | 说明 |
|------|------|------|------|
| channel | string | query | 可选，公告频道 |

**响应：** `List<AnnouncementDto>`

---

## 4. 联机 Connector

**分组前缀：** `/api/connector`

### POST `/api/connector/host/port`

指定端口开房。

```json
{ "port": 25565 }
```

**响应：** `{ "roomCode": "...", "status": null, "error": null }`

### POST `/api/connector/host/instance`

基于实例开房。

```json
{ "instanceId": "..." }
```

**响应：** `{ "roomCode": null, "status": "hosting", "error": null }`

### POST `/api/connector/join`

加入房间。

```json
{ "code": "ABCD" }
```

**响应：** `{ "mcHost": "...", "mcPort": 25565 }`

### GET `/api/connector/status`

获取联机状态。

**响应：** `ConnectorStatusDto`

### GET `/api/connector/easytier/status`

获取 EasyTier 下载状态。

**响应：** `EasyTierDownloadStatus`

### POST `/api/connector/easytier/download`

触发 EasyTier 下载。

**响应：** `EasyTierDownloadStatus`

### POST `/api/connector/relay/reload`

重建联机客户端以应用最新的中继节点配置（issue #112）。无请求体。

**背景**：中继节点列表在 `ScaffoldingClient` 构造时固化，而客户端是进程级单例；
不重建的话，用户改完「设置 → 联机节点」必须重启启动器才生效。

**行为**：

- 检查与占用在同一把锁内完成（判 `Idle` → 置 `Reloading` 预留），因此并发建房/加入
  不会落进「拉取官方节点」的 await 窗口拿到旧客户端（旧 client 托管的 easytier 实例
  会因客户端被替换而失去归属、无法回收）。
- 拉取官方节点列表后，按「**自定义在前、官方在后**」拼合（同址去重）并原子替换。
- 处理结束（成功或失败）都会复位为 `Idle`。

**响应：**

```json
{ "reloaded": true, "customNodeCount": 1, "usingCustom": true }
```

**错误码：** `CONNECTOR_BUSY`(**409**，非空闲即正在联机/建房中)、`CONNECTOR_RELAY_INVALID`(400，落盘配置非法)

### 自定义联机节点设置（issue #112）

`GET/PUT /api/settings` 新增字段 `relayNodes: string[] | null`。语义：**自定义节点在前、
官方节点在后**；`null`/空数组 = 只用官方节点（默认，行为与引入本功能前一致）。

**支持的两类地址形态**（对齐 easytier `TunnelScheme` 全集）：

| 类别 | scheme | 格式要求 |
|------|--------|----------|
| 直连协议 | `tcp` `udp` `wg` `quic` `ws` `wss` `faketcp` | `scheme://host:port`，**必须带端口**，不允许 path/query/fragment |
| manual endpoint | `http` `https` `txt` `srv` `ring` | URL 形态，**允许 path、可省略端口**（easytier 自行 GET 该 URL 并解析响应体为真实节点地址） |

`https://` 是官方节点服务的形态（`https://etnode.../nodeN` → 返回 `tcp://...`），**必须支持**。

**校验**：`PUT /api/settings` 逐项严格校验，任一项非法即整份拒绝并返回
`CONNECTOR_RELAY_INVALID`(400)。读取已落盘配置时改为**宽松**模式：逐项跳过非法条目
并记录告警，保留合法节点（settings.json 可被手工编辑，整份丢弃会让好节点一起失效）。

**响应：** `204 No Content`

### POST `/api/connector/leave`

离开房间/停止联机。

**响应：** `{ "status": "idle" }`

### GET `/api/connector/scan-ports`

扫描 Java 端口。

**响应：** `{ "port": int | null }`

### GET `/api/connector/nat-type`

检测 NAT 类型。

**响应：** `NatTypeResult`

---

## 5. 实例 Instance

**分组前缀：** `/api/instance`

### GET `/api/instance`

获取所有实例。

**响应：** `List<GameInstance>`

### GET `/api/instance/default`

获取默认实例（ID）。

**响应：** `GameInstance` 或 `204 No Content`

### PUT `/api/instance/{id}/default`

设为默认实例。

**响应：** `GameInstance`

### DELETE `/api/instance/{id}/default`

清除默认实例。

**响应：** `204 No Content`

### POST `/api/instance`

创建实例。

**请求体：**
```json
{
  "name": "My Instance",
  "gameVersion": "1.20.1",
  "loader": "forge",
  "loaderVersion": "47.1.0",
  "javaPath": null,
  "maxMemory": 4096,
  "gameDir": ".minecraft"
}
```

**响应：** `GameInstance` (201 Created)

### GET `/api/instance/{id}`

获取实例详情。

**响应：** `GameInstance`

### PUT `/api/instance/{id}`

更新实例。所有字段可选。

```json
{
  "name": "...",
  "gameVersion": "...",
  "loader": "...",
  "loaderVersion": "...",
  "javaPath": "...",
  "maxMemory": 4096,
  "jvmArgs": "...",
  "isHidden": false,
  "versionIsolation": true
}
```

**响应：** `GameInstance`

### DELETE `/api/instance/{id}`

删除实例。

**响应：** `{ "message": "Instance xxx deleted" }` 或 `404`

### GET `/api/instance-groups`

实例自定义分组列表。

**响应：** `[{ "id": "4a7b375a-d72", "name": "建筑服", "color": "#22c55e" }]`

### POST `/api/instance-groups`

创建自定义分组。

**请求体：** `{ "name": "建筑服", "color": "#22c55e" }`（name 空/重名 → 400）

**响应：** `InstanceGroup`

### PUT `/api/instance-groups/{id}`

重命名 / 改色自定义分组。

**请求体：** `{ "name": "新名称", "color": "#3b82f6" }`（与其他分组重名 → 400）

**响应：** `InstanceGroup`

### DELETE `/api/instance-groups/{id}`

删除自定义分组，并清理所有实例对该分组的引用（`customGroupIds`）。

**响应：** `{ "message": "Group xxx deleted" }` 或 `404`

### POST `/api/instance/{id}/launch`

启动实例（异步）。

**请求体（可选）：**
```json
{
  "joinServer": "...",
  "joinWorld": "...",
  "accountUuid": "..."
}
```

**响应：** `LaunchResultDto` (`stage: "starting"`)

启动进度通过 `GET /api/instance/{id}/launch/progress` 轮询。

### GET `/api/instance/{id}/launch/progress`

轮询启动进度。

**响应：** `LaunchProgressDto`

### POST `/api/instance/{id}/launch/cancel`

取消启动。

**响应：** `{ "message": "..." }`

### POST `/api/instance/{id}/install`

触发实例安装（下载 Minecraft 版本/加载器/附加组件）。

```json
{
  "loader": "forge",
  "loaderVersion": "47.1.0",
  "addons": ["fabric-api"],
  "optifineVersion": null,
  "downloadThreads": 64,
  "versionIsolation": true,
  "downloadSourceId": 0
}
```

**响应：** `{ "message": "Install started for xxx" }`

### GET `/api/instance/{id}/install/progress`

轮询安装进度。

**响应：** `InstallProgressResponse`

### POST `/api/instance/{id}/install/pause`

暂停安装。

**响应：** `{ "message": "..." }`

### POST `/api/instance/{id}/install/resume`

恢复安装。

**响应：** `{ "message": "..." }`

### POST `/api/instance/{id}/install/cancel`

取消安装。

**响应：** `{ "message": "..." }`

### GET `/api/instance/loaders?gameVersion={version}&type={type}`

获取可用加载器列表。

| 参数 | 类型 | 位置 | 说明 |
|------|------|------|------|
| gameVersion | string | query | MC 版本，必填 |
| type | string | query | 可填 fabric / forge / neoforge / quilt / cleanroom / babric 等 |

**响应：** `List<LoaderVersionInfo>`

### POST `/api/instance/sync-scan`

把前端 `GET /api/versions/scan` 的结果回写为实例列表（实例列表的核心同步入口），返回同步后的实例列表。

**请求体：** `{ "gameDir": "...", "versions": [ { "name": "...", "dirName": "...", "gameVersion": "...", "loader": "...", "loaderVersion": "...", "iconData": null, "modpackName": null, "modpackVersion": null, "modpackAuthor": null, "modpackSummary": null } ] }`

| 字段 | 必填 | 说明 |
|---|---|---|
| `name` | 是 | 版本 JSON 的 `id`（扫描响应同名，用于显示） |
| `dirName` | 否 | **版本目录名**（= 实例记录的 `name` / `VersionDirName`）。后端以此为身份键匹配实例记录。缺省（旧客户端）时回退用 `name`，但名字与目录名不一致的实例会丢失设置（issue #244） |

**同步语义（issue #244）**：身份键是 `(gameDir, dirName)`，**不是** `name`。扫描产出的 `name` 取自版本 JSON 的 `id`，与目录名可以不同（如目录 `GTNH 2.8.4` 的 JSON `id` 为 `GT New Horizons`）；旧实现按 `name` 匹配，名字漂移时记录被判为「磁盘残留」删除、再用默认值重建，导致 `jvmArgs`/`maxMemory`/整合包元数据丢失且 `id` 被更换。此外，只要 `{gameDir}/versions/{记录.name}` 目录真实存在，该记录就不会被当作残留丢弃（判残留的依据是目录在不在，而非名字对不对得上）。

**响应：** `List<GameInstance>`

---

## 6. 实例文件 Instance Files

**分组前缀：** `/api/instance/{id}/files`

以下所有端点需要实例 ID。

### Mods

| 方法 | 路径 | 说明 |
|------|------|------|
| GET | `/mods` | 列出模组文件 |
| GET | `/mods/count` | 模组数量（含 .disabled） |
| GET | `/mods/progress` | 模组元数据加载进度 |
| GET | `/mods/metadata` | 模组元数据（名称、版本、描述、图标、CF/MR ID、`modId`/`dependencies` 依赖信息） |
| GET | `/installed-names?category=mods` | 已安装文件名列表 |
| POST | `/mods/enable?name=...` | 启用模组 |
| POST | `/mods/disable?name=...` | 禁用模组 |
| DELETE | `/mods?name=...` | 删除模组 |
| POST | `/mods/batch-enable` | 批量启用 `["a.jar","b.jar"]` |
| POST | `/mods/batch-disable` | 批量禁用 |
| POST | `/mods/batch-delete` | 批量删除 |
| GET | `/mods/check-updates?force=0\|1` | 模组更新检查（批次哈希匹配，独立 6h 缓存；`force=1` 强制联网，返回 `{updates, refreshed}`） |
| GET | `/mods/update-cache` | 只读读取更新检查缓存 `{updates, stale}`（前端列表加载后据此决定是否联网检查） |
| DELETE | `/mods/update-cache` | 删除该实例的更新检查磁盘缓存（更新成功后调用，避免下次自动检查返回过期条目） |

### Resourcepacks

| 方法 | 路径 | 说明 |
|------|------|------|
| GET | `/resourcepacks` | 列出资源包 |
| GET | `/resourcepacks/metadata` | 资源包元数据 |
| DELETE | `/resourcepacks?name=...` | 删除资源包 |

### Shaderpacks

| 方法 | 路径 | 说明 |
|------|------|------|
| GET | `/shaderpacks` | 列出光影包 |
| GET | `/shaderpacks/metadata` | 光影包元数据 |
| DELETE | `/shaderpacks?name=...` | 删除光影包；仅在删掉 pack 本体（或删除时已不存在）后清理同目录同名选项文件 `{name}.txt`（如 `BSL.zip.txt`），目录/缺失时不动 `.txt`；占用 409、无权限 403 |

### DataPacks

| 方法 | 路径 | 说明 |
|------|------|------|
| GET | `/datapacks` | 列出数据包 |
| GET | `/datapacks/metadata` | 数据包元数据 |
| DELETE | `/datapacks?name=...` | 删除数据包 |

### Screenshots

| 方法 | 路径 | 说明 |
|------|------|------|
| GET | `/screenshots` | 列出截图 |
| GET | `/screenshots/metadata` | 截图元数据 |
| GET | `/screenshots/{fileName}` | 获取截图文件（image/png） |
| DELETE | `/screenshots?name=...` | 删除截图 |

### Saves

| 方法 | 路径 | 说明 |
|------|------|------|
| GET | `/saves` | 列出存档 |
| GET | `/saves/metadata` | 存档元数据（含图标 base64） |
| POST | `/saves/copy` | 复制存档 `{ "name": "...", "newName": "..." }` |
| POST | `/saves/rename` | 重命名存档 `{ "oldName": "...", "newName": "..." }` |
| POST | `/saves/backup?name=...` | 备份存档 |
| DELETE | `/saves?name=...` | 删除存档 |
| GET | `/saves/{name}/settings` | 读取存档设置（level.dat NBT 精选字段；level.dat 缺失 → 404） |
| PUT | `/saves/{name}/settings` | 更新存档设置（写前自动备份 level.dat.qomicex.bak，失败回滚；返回最新值） |
| POST | `/saves/{name}/settings/restore` | 从 level.dat_old 恢复存档设置（_old 缺失 → 404） |

### Servers

| 方法 | 路径 | 说明 |
|------|------|------|
| GET | `/servers` | 服务器列表 |
| POST | `/servers` | 添加服务器 `{ "name": "...", "ip": "..." }` |
| DELETE | `/servers?ip=...` | 删除服务器 |
| GET | `/server-ping?address=...` | Ping 服务器 |
| GET | `/lan-games` | 发现局域网游戏 |

### Options

| 方法 | 路径 | 说明 |
|------|------|------|
| GET | `/options` | 获取游戏设置列表（中文） |
| GET | `/options/{name}` | 获取单项设置定义 |
| PUT | `/options/{name}` | 修改设置 `{ "value": "..." }` |

**响应模型 `FileEntryDto`：**
```json
{
  "name": "filename.jar",
  "size": 12345,
  "lastModified": "2026-01-01T00:00:00",
  "created": "2026-01-01T00:00:00",
  "isDirectory": false,
  "extension": ".jar"
}
```

---

## 7. Java 运行时

**分组前缀：** `/api/java`

### GET `/api/java/search?mode={mode}`

搜索系统 Java 运行时。

| 参数 | 类型 | 说明 |
|------|------|------|
| mode | string | `quick`（默认）或 `deep` |

**响应：** `List<JavaRuntimeInfo>`

### GET `/api/java/custom`

获取用户自定义 Java 列表。

### POST `/api/java/custom`

添加自定义 Java 路径。

```json
{ "path": "C:\\Program Files\\Java\\jdk-17\\bin\\javaw.exe" }
```

### DELETE `/api/java/custom`

删除自定义 Java。

```json
{ "path": "..." }
```

### GET `/api/java/list?mode={mode}`

获取合并后的 Java 列表（系统扫描 + 自定义）。

### POST `/api/java/validate`

验证 Java 路径是否有效。

```json
{ "path": "..." }
```

**响应：** `JavaRuntimeInfo`

### GET `/api/java/requirement?gameDir={dir}&version={version}`

获取版本所需的 Java 主版本号。

**响应：** `{ "requiredMajorVersion": 17 }`

### POST `/api/java/recommended`

获取推荐 Java。

```json
{ "minecraftVersion": "1.20.1", "gameDir": ".minecraft" }
```

**响应：** `JavaRuntimeInfo`

### `/api/java/download` 子分组

| 方法 | 路径 | 说明 |
|------|------|------|
| GET | `/download/catalog` | 获取可下载 Java 版本目录 |
| POST | `/download/start` | 开始下载 Java `{ "vendor": "temurin\|zulu", "version": 17, "platform": "windows", "architecture": "x64" }`，后台管线 queued→resolving→downloading→extracting→registering→completed，完成后自动注册运行时 |
| GET | `/download/progress/{taskId}` | 查询下载进度 |
| DELETE | `/download/{taskId}` | 取消下载 |
| POST | `/download/{taskId}/pause` | 暂停下载 |
| POST | `/download/{taskId}/resume` | 恢复下载 |
| GET | `/download/active` | 获取所有活跃下载状态 |

### 初始化资源（Android / LWJGL 兼容平台）

| 方法 | 路径 | 说明 |
|------|------|------|
| GET | `/api/lwjgl/status` | 返回 `{ "supported", "installed", "missing", "total" }`；检查启动器缓存 `{BaseDir}/QML/Runtime/lwjgl` 中四桶（legacy/3.3.3/3.4.1/3.4.3）当前平台 LWJGL 兼容库 |
| POST | `/api/lwjgl/download` | 下载当前平台四桶缺失文件并校验 SHA1；启动时按实例适配清单复制到 `{gameDir}/libraries` |
| GET | `/api/renderer` / POST `/api/renderer/{id}/download` | Android 渲染器清单与安装 |
| GET | `/api/pojavexec/status` | Android `libpojavexec.so` 安装状态（固定路径 `{BaseDir}/exec/libpojavexec.so`） |
| POST | `/api/pojavexec/download` | 下载并校验 Android `libpojavexec.so` |

---

## 8. 启动 Launch

**分组前缀：** `/api/launch`

### POST `/api/launch/{pid}/kill`

通过进程 ID 强制结束游戏进程（杀整个进程树：Windows `taskkill /T /F`，Unix 从叶子到根 `kill -9`）。

| 参数 | 类型 | 说明 |
|------|------|------|
| pid | int | path，进程 ID |

**响应：** `{ "message": "..." }`

> **已移除：`POST /api/launch`**（#237）。它与 `POST /api/instance/{id}/launch` 行为不一致
> （缺 `stage` 字段、恒用 `AuthMode::Offline` 跳过账号令牌刷新、无 license 校验），
> 且前端无任何调用者。启动统一走实例路径。

---

## 9. 许可证 License

**分组前缀：** `/api/license`

### GET `/api/license/status`

查询许可证状态。

**响应：** `LicenseStatusResponse`
```json
{
  "valid": true,
  "machineCode": "...",
  "licenseId": "...",
  "channel": "stable",
  "expireAt": "...",
  "isPermanent": false,
  "error": null
}
```

### POST `/api/license/activate`

激活许可证。

```json
{ "licenseToken": "..." }
```

**响应：** `LicenseActivateResponse`

---

## 10. 加载器 Loader

**分组前缀：** `/api/loaders`

### GET `/api/loaders/versions?gameVersion={v}&loader={type}`

获取某加载器可用版本列表。

| 参数 | 类型 | 说明 |
|------|------|------|
| gameVersion | string | 必填 |
| loader | string | 默认 `All`，可选 Fabric/Forge/NeoForge/Quilt 等 |

**响应：** `List<LoaderVersionInfo>`

### GET `/api/loaders/addons?loader={type}&gameVersion={v}`

获取加载器推荐附加组件（如 Fabric API、OptiFine、QSL）。

**响应：** `List<LoaderAddonInfo>`

---

## 11. 日志 Log

**分组前缀：** `/api/logs`

### GET `/api/logs`

列出日志文件。

**响应：** `List<LogEntry>`

### GET `/api/logs/export?path={base64EncodedPath}`

下载单个日志文件。

### POST `/api/logs/export-to`

导出日志到指定路径。

```json
{ "path": "...", "dest": "..." }
```

### POST `/api/logs/export-all-to`

打包所有日志为 zip。

`dest` 可选：省略（或传空串）时后端写到 `{数据目录}/logs/logs-<时间戳>.zip`
（毫秒精度，排他创建），并在响应的 `path` 里返回实际写入位置；传 `dest` 时
写入该路径（覆盖同名文件）。自动导出的归档不会再被打进后续导出包。

```json
{ "dest": "C:\\logs.zip" }
```

```json
{ "path": "C:\\Users\\me\\AppData\\Local\\qomicex-launcher\\logs\\logs-20261204-162157577.zip" }
```

### GET `/api/logs/export-all`

直接下载所有日志的 zip 包。

### DELETE `/api/logs?path={path}`

删除日志文件。

### POST `/api/logs/open`

用系统默认程序打开日志文件。

```json
{ "path": "..." }
```

### POST `/api/logs/open-dir`

用文件管理器打开日志所在目录。

```json
{ "path": "..." }
```

### GET `/api/logs/content?path={path}`

读取日志文件内容（前端查看器用）。只允许 logs 目录内文件；超大文件截断尾部 2MB。

**响应：**
```json
{ "path": "...", "content": "...", "truncated": false }
```

### POST `/api/logs/frontend`

前端 console 日志上报（构建版 Tauri 无控制台时仍可查看/落盘）。

```json
{ "level": "warn", "message": "..." }
```

写入 trace 缓冲 + `qomicex-backend.log`（前缀 `[frontend:level]`），返回 204。

---

## 12. 中文名 Mcmod

**分组前缀：** `/api/mcmod`

### GET `/api/mcmod/lookup?name={name}`

查询模组中文名与 mcmod.cn 词条 id。

**响应：** `{ "cnName": "钠", "mcmodId": 2785 }`

- `cnName`：中文名；未收录为 `null`。
- `mcmodId`：mcmod.cn `/class/{id}` 的词条 id；未收录或词条无 id 时为 `null`。前端据此渲染「MC百科」跳转入口，为 `null` 时**不渲染**（避免跳到空页）。该字段为后加项（原 C# DTO 无），只读 `cnName` 的旧调用方不受影响。

未收录示例：`{ "cnName": null, "mcmodId": null }`

### POST `/api/mcmod/batch`

批量查询中文名。

```json
["JEI", "OptiFine", "Sodium"]
```

**响应：** `{ "JEI": "JEI物品管理器", "OptiFine": "光影优化", "Sodium": "钠" }`

---

## 13. 整合包 Modpack

**分组前缀：** `/api/modpack`

### POST `/api/modpack/parse`

上传并解析整合包文件（.zip / .mrpack），为本地导入的第一步。

`multipart/form-data`，字段名 `file`（上限 4 GiB）。

支持格式探测：含 `modrinth.index.json` → Modrinth（mr）；含 `manifest.json`（`manifestType=minecraftModpack`）→ CurseForge（cf）；两者皆无 → `MODPACK_PARSE_FAILED`(400)。

文件保存到 `{BaseDir}/temp/modpack-uploads/{uuid}`（1 天后自动清理），响应带 `fileId` 句柄供 `/install` 传回复用，安装结束后删除。

**响应：** `ModpackParseResult`

```json
{
  "name": "TestPack",
  "summary": "...",
  "author": "...",
  "version": "1.0.0",
  "gameVersion": "1.20.1",
  "loader": "forge",
  "loaderVersion": "47.1.0",
  "source": "modrinth",
  "files": [{ "path": "mods/x.jar", "downloadUrl": "https://..." }],
  "optionalFiles": [
    { "projectId": 238222, "fileId": 9027818, "name": "jei-....jar", "size": 2367917 }
  ],
  "hasOverrides": true,
  "fileCount": 10,
  "fileId": "1ed395be-..."
}
```

`optionalFiles`：CurseForge 包中 `manifest.json` 标了 `required: false` 的可选模组清单（issue #129），默认**不安装**，需用户在导入预览勾选后经 `/install` 的 `optionalFileIds` 回传。仅 `source=curseforge` 可能非空，其余来源恒为 `[]`。`name`/`size` 由后端经 CF 批量文件接口补全；补全失败时 `name` 退化为 `"projectId:fileId"` 占位且 `size` 缺省，**不影响解析成功**。

**错误码：** `MODPACK_PARSE_FILE_REQUIRED`(400)、`MODPACK_PARSE_UPLOAD_FAILED`(400)、`MODPACK_PARSE_TOO_LARGE`(400)、`MODPACK_PARSE_FAILED`(400)

### POST `/api/modpack/resolve`

从在线源获取整合包信息。

```json
{
  "source": "modrinth",
  "projectId": "...",
  "versionId": "..."
}
```

### POST `/api/modpack/install`

开始安装整合包。本地导入时传 `fileId`（parse 返回）即可复用已上传文件：管道跳过包体下载，mr 按 URL 下载 mods、cf 按 manifest `projectID:fileID` 查 CF API 逐文件下载，随后从本地 zip 释放 overrides（overrides 是 API 找不到的文件）。

```json
{
  "source": "curseforge",
  "projectId": 12345,
  "versionId": 67890,
  "name": "My Pack",
  "gameDir": ".minecraft",
  "fileId": "1ed395be-..."
}
```

| 字段 | 必填 | 说明 |
|------|------|------|
| `name` | ✅ | 实例名 |
| `gameVersion` | ✅ | 游戏版本 |
| `gameDir` | ✅ | 实例根目录 |
| `versionIsolation` | ✅ | 版本隔离 |
| `loader`/`loaderVersion` | 条件 | 加载器（本地导入由 parse 结果带出） |
| `source` | 条件 | `modrinth` / `curseforge` / `ftb`；本地导入必传（驱动 mods 下载与 overrides 释放） |
| `fileId` | 条件 | 本地导入：`/parse` 返回的临时文件句柄 |
| `modpackFiles` | 条件 | 解析出的文件清单（本地导入传 parse 结果的 files） |
| `optionalFileIds` | ❌ | 勾选安装的可选模组 `fileId` 列表（issue #129，见 `/parse` 的 `optionalFiles`）。**不传 / 空数组 = 全部不安装**（与引入本功能前行为一致）；仅对 `required: false` 条目生效，必需条目恒装。CF 本地导入时管道会重新解析 zip，选择必须经此独立字段回传（`modpackFiles` 在本地分支不被读取） |

**响应：** `{ "message": "安装已启动", "versionId": "..." }`

**同包重装/重试（ADR-134）：** 建实例前按「同 `name` + 同 `gameDir`」查找现有记录；来源与项目/版本一致，或记录无来源字段但 `modpackName` 一致时**复用**该记录并在原目录继续安装（失败安装保留的半装文件由暂存与校验跳过），不再返回 `实例目录已被占用`。目标仍有进行中任务时直接返回现有 instanceId，不重复起管线。用户自建的同名实例（无 `modpackName`）仍按占用报错。

### POST `/api/modpack/install-direct`

一键安装整合包（插件/内部调用用）。与 `/install` 共享完整安装管线：后端自行解析来源并组装安装请求，调用方只需传定位信息。

```json
{
  "id": "MyPack",
  "type": "mr",
  "projectId": "abc",
  "fileId": "123",
  "gameDir": "C:/games/instances"
}
```

本地导入：`path` 传服务器端绝对路径（.zip / .mrpack），后端同步解析 + 后台安装（同 `/parse` 的格式探测与管道本地分支）。

| 字段 | 必填 | 说明 |
|------|------|------|
| `id` | ✅ | 实例名（同步为版本目录名） |
| `gameDir` | ✅ | 实例所在根目录 |
| `type` | 条件 | 在线来源：`mr`/`modrinth`、`cf`/`curseforge`、`ftb` |
| `projectId` | 条件 | 在线来源的项目 id（与 `fileId` 成对） |
| `fileId` | 条件 | 在线来源的版本 id |
| `path` | 条件 | 本地整合包路径（.zip / .mrpack），与 `type+projectId+fileId` 二选一 |
| `versionIsolation` | ❌ | 版本隔离，默认 `false` |
| `maxMemory` | ❌ | 默认 `4096` |

**响应：** `{ "instanceId": "..." }`（安装异步进行，进度走下载中心 / SSE）

**错误码：** `MODPACK_NAME_REQUIRED`(400)、`MODPACK_GAME_DIR_REQUIRED`(400)、`MODPACK_FILE_NOT_FOUND`(404)、`MODPACK_SOURCE_REQUIRED`(400)、`MODPACK_SOURCE_INVALID`(400)、`MODPACK_PARSE_FAILED`(400)

### POST `/api/modpack/technic/import`（issue #123 期1）

开始 Technic SingleZip 整合包导入（后台任务，进度走 `/modpack/progress/{instanceId}`）。与 MultiMC 导入同骨架：RAII 临时清理 / 大包后台解压 / 全局锁选名 / 失败回滚实例；版本隔离**强制**（zip 根 = minecraft 目录）。

```json
{
  "sourcePath": "C:/downloads/pack.zip",
  "name": "My Technic Pack",
  "gameDir": "C:/games/instances",
  "versionIsolation": true
}
```

| 字段 | 必填 | 说明 |
|------|------|------|
| `sourcePath` | ✅ | SingleZip 包体绝对路径（`/parse-path` 已验证存在；指向 `modpack-uploads/` 时导入后自动清理） |
| `name` | ✅ | 实例名（空时后端退化为 zip 文件名 / version.json name） |
| `gameDir` | ✅ | 实例根目录 |
| `versionIsolation` | ❌ | 接受但忽略（强制 `true`，同 MultiMC 语义） |

**管线步骤**：`extract`（解压 zip）→ `install-game`（嵌套标准安装管线装 MC + loader，loader 由 `bin/version.json` / modpack.jar 内 version.json 的 libraries 坐标识别）→ `copy-files`（包内容拷入 `versions/{name}/`，剔除 `bin/` 残壳，`libraries/` 落共享目录）→ `finalize`。

**格式识别**：`/modpack/parse`、`/modpack/parse-path`、`/install-direct`（`path` 分支）与拖拽分类均已自动识别 Technic 特征（zip 中央目录含 `bin/modpack.jar` 或 `bin/version.json`），返回 `packType: "technic"`、`source: "technic"`。

**错误码：** `TECHNIC_SOURCE_REQUIRED`(400)、`TECHNIC_SOURCE_NOT_FOUND`(404)、`TECHNIC_PARSE_FAILED`(400)、`TECHNIC_ANCIENT_PACK_NO_VERSION`(400，古董包无 `version.json` 且 `fmlversion.properties` 缺 `fmlbuild.mcversion`，无法确定 MC 版本)、`MULTIMC_SOURCE_PATH_RELATIVE`(400 源路径非绝对)、`MULTIMC_SOURCE_PATH_TRAVERSAL`(400 源路径含 `..`，与 MultiMC 导入共用 `validate_source_path`)。

> **古董包（JarMod）已支持（issue #180，ADR-106）**：`bin/modpack.jar` 内**无** `version.json` 的包不再报 `TECHNIC_JARMOD_UNSUPPORTED`（该错误码仅保留用于识别历史日志）。此类包改为：① MC 版本取 `fmlversion.properties` 的 `fmlbuild.mcversion`；② Forge 版本由 `forgeversion.properties` 的 `forge.major/minor/revision/build.number` 拼成（任一字段缺失则不识别 loader，而非拼出半截版本号）；③ 导入时把 jar 落盘到 `versions/{VDN}/jarmods/modpack.jar` 并在版本 JSON 声明 `jarmods`，由启动链合并出**非破坏性派生 jar** `{VDN}-jarmod.jar` 顶替主 jar 进入 classpath（主 jar 保持字节不变，SHA1 校验不受影响）。

#### 在线安装分支（issue #123 期2 / #151）

`POST /api/modpack/install-direct` 支持 `type: "technic"`，从资源中心一键安装 Technic 整合包。**该分支不读取请求体里的任何 URL**：直链由后端调 `api.technicpack.net/modpack/{slug}` 解析后下载，避免开放「下载任意 URL」的面。

```json
{
  "id": "My Technic Pack",
  "type": "technic",
  "projectId": "agrarian-skies",
  "gameDir": "C:/games/instances",
  "versionIsolation": true
}
```

| 字段 | 必填 | 说明 |
|------|------|------|
| `type` | ✅ | `"technic"` |
| `projectId` | ✅ | **整合包 slug**（不是数字 id：实测 `/modpack/{数字 id}` 返回 404，slug 是唯一可寻址键） |
| `fileId` | ❌ | **不接受**：Technic 无版本/fileId 概念（一个包 = 一个直链），此分支只要求 `projectId` |
| `gameVersion` | ❌ | 不用传：MC 版本以 zip 内元数据为准 |

**管线步骤**：`download`（后端解析直链 → 下载包体到任务目录）→ `extract` → `install-game` → `copy-files` → `finalize`。下载完成后会重新解析包内元数据并**回写实例记录**（`gameVersion`/`loader`/`loaderVersion`，以及 `modpackSource="technic"`、`modpackProjectId=slug`）——请求期只能用 API 的 `minecraft` 字段做初始提示，实测该字段与包内元数据可能不一致。

**分发形态判据**（`url` 字段）：字符串 = SingleZip（本分支支持）；`null` 且 `solder` 有值 = Solder 在线分发（期3 #181 已支持，走 Solder 专用管线）。实测 45 个候选中 32 个 SingleZip、13 个 Solder。

**Solder 分支（期3 #181，ADR-108）**：`distribution() == Solder` 时后端解析 `{solder}/modpack/{slug}`（选 build：recommended → latest → builds 末位）与 `{solder}/modpack/{slug}/{build}`（mod 清单），专用管线：并行下载全部 mod zip（带 MD5 校验，**清单项缺 md5 时跳过该条校验**、缺 url 时整条跳过下载/校验/解压）→ 按清单顺序解压叠加 → 装 vanilla MC → `copy-files` → jarmod 注入（Forge/FML 本体在包内 `bin/modpack.jar`，1.2.5 时代无 installer）。实例元数据 `loader=forge`/`loaderVersion={forge build}` 仅作标注（版本 JSON 是 vanilla 的，启动链不受影响）、`modpackVersion=所选 build`。**管线步骤**：`download-mods`(25) → `verify`(5) → `extract-merge`(10) → `install-game`(40) → `copy-files`(15) → `jarmod`(5)。

**不支持原地更新**：technic 实例不写入 `modpackOrigin`（`is_updatable_origin` 白名单仅 modrinth/curseforge）——该平台无「版本 id」可作更新判据，与 FTB 同待遇。

**错误码（在线分支）：** `MODPACK_SOURCE_REQUIRED`(400，缺 `projectId`)、`MODPACK_NOT_FOUND`(404，slug 不存在)、`MODPACK_SOURCE_INVALID`(400，未知 type)、Solder 分支：`TECHNIC_SOLDER_NO_BUILDS`(400，build 列表为空)、`TECHNIC_SOLDER_BUILD_NOT_FOUND`(400，所选 build 不存在)、`TECHNIC_SOLDER_BUILD_INVALID`(400，缺 minecraft 字段)、`TECHNIC_SOLDER_NOT_DISTRIBUTED`(400，非 Solder 分发却请求 Solder 管线)、`TECHNIC_SOLDER_MD5_MISMATCH`(500 任务失败，分发文件 MD5 校验不符)。`TECHNIC_SOLDER_UNSUPPORTED`(400) 保留但改义：既无 SingleZip 直链也无 Solder（无任何可用分发）。

### 整合包原地更新（issue #118）

> 仅**资源中心在线安装**（`origin: "resource-center"`）且**启用版本隔离**的整合包实例可更新。
> 手动导入 / 拖入 / MultiMC 导入 / `install-direct` 产生的实例一律不可更新（`eligible: false`）。
> 更新**绝不删除实例**：失败时按内部 journal 回滚到更新前状态。

安装侧相关字段（`POST /api/modpack/install` 请求体新增）：

| 字段 | 必填 | 说明 |
|------|------|------|
| `origin` | ❌ | 仅资源中心的两个安装对话框发送 `"resource-center"`；后端据此把实例标记为可更新 |
| `versionPublishedAt` | ❌ | 所选平台版本的发布时间（RFC3339）。当前版本被平台删除时作为「更新判定」的排序回退 |

实例记录（`GameInstance`）新增 5 个来源字段：`modpackSource`、`modpackProjectId`、`modpackVersionId`、`modpackOrigin`、`modpackVersionPublishedAt`。旧记录缺这些字段时 serde `default` 兼容（视为不可更新）。

**安装后落盘基线**：`{gameDir}/versions/{name}/.qomicex/modpack-manifest.json` —— 来源快照 + 每个托管文件的 `{path, sha1, kind}`（`kind` ∈ `content`/`override`）。清单写入失败只告警、不让安装失败；无清单的实例判定为不可更新（`MISSING_MANIFEST`）。

#### GET `/api/instance/{id}/modpack/update-check`

检查是否有可用更新。**不修改实例**。

**响应：**

```json
{
  "eligible": true,
  "reason": null,
  "current": { "versionId": "67890", "name": "1.0.0", "publishedAt": "2026-01-01T00:00:00Z", "presentOnPlatform": true },
  "updates": [
    {
      "versionId": "99999",
      "name": "1.1.0",
      "publishedAt": "2026-09-30T00:00:00Z",
      "gameVersions": ["1.21"],
      "loaders": ["neoforge"],
      "changesGameVersion": true,
      "changesLoader": true
    }
  ],
  "incomplete": false
}
```

| 字段 | 说明 |
|------|------|
| `eligible` | 是否可原地更新；`false` 时 `reason` 给出原因码 |
| `reason` | `NOT_RESOURCE_CENTER` / `UNSUPPORTED_SOURCE` / `MISSING_IDENTITY` / `NOT_VERSION_ISOLATED` / `MISSING_MANIFEST` |
| `current.presentOnPlatform` | 当前版本是否仍在平台列表中（被作者删除时为 `false`，此时用记录里的时间兜底） |
| `updates[]` | 发布时间**严格晚于**当前版本的所有版本；`changesGameVersion`/`changesLoader` 供 UI 显式标记跨版本更新 |
| `incomplete` | 平台版本列表可能缺项（CF 分页失败 / 当前版本发布时间不可知）。为 `true` 时「没有更新」**不可信**，UI 必须提示 |

判定规则：以平台 **id 定身份**、**`datePublished` 定先后**（版本名/`versionNumber` 不可靠：CF 上它就是文件名，且平台返回列表不保证有序）。`datePublished` 缺失或非法者不参与判定。

**错误码：** `INSTANCE_NOT_FOUND`(404)

#### POST `/api/instance/{id}/modpack/update-preview`

预览某目标版本将带来的变更。**只读**，不修改实例文件。

```json
{ "targetVersionId": "99999" }
```

**响应：** 五分类结果 + 跨版本变化标志。

```json
{
  "added": [{ "path": "mods/new.jar", "kind": "added" }],
  "updated": [{ "path": "mods/existing.jar", "kind": "updated" }],
  "locallyModified": [{ "path": "config/opt.toml", "kind": "locallyModified" }],
  "removed": [{ "path": "mods/old.jar", "kind": "removed" }],
  "keptModified": [{ "path": "config/mine.toml", "kind": "keptModified" }],
  "changesGameVersion": true,
  "changesLoader": false
}
```

| 分类 | 含义 | 更新时的处理 |
|------|------|--------------|
| `added` | 新包有、旧清单没有 | 新增 |
| `updated` | 两边都有且磁盘未被改动 | 覆盖 |
| `locallyModified` | 两边都有但磁盘哈希 ≠ 清单哈希（用户改过） | **先备份再覆盖** |
| `removed` | 旧清单有、新包没有，且磁盘未被改过 | 删除 |
| `keptModified` | 旧清单有、新包没有，但用户改过 | **保留，绝不删除** |

不在清单中的文件一律不动；`saves/` 下的一切既不写入也不删除。

**错误码：** `INSTANCE_NOT_FOUND`(404)、`MODPACK_NOT_UPDATABLE`(400)、`MODPACK_TARGET_REQUIRED`(400)、`MODPACK_ALREADY_TARGET`(400)、`MODPACK_SOURCE_UNSUPPORTED`(400)、`MODPACK_NO_DOWNLOAD`(400)、`MODPACK_INDEX_MISSING`(400)

#### POST `/api/instance/{id}/modpack/update`

启动原地更新（后台任务）。请求体同 `update-preview`。

**响应：** `{ "instanceId": "...", "started": true }`（进度走 `/api/instance/{id}/install/progress` 与 SSE 的 `installs[]`，同时取消走 `/api/instance/{id}/install/cancel`）

进度 DTO 的 `kind` 字段为 `modpack-update`，前端据此显示「更新整合包」标签且不提供暂停/继续。

**执行步骤**：`resolve` → `download`（下载到 `.qomicex/update-staging/`，此阶段不改实例）→ `backup` → `apply` → `finalize`。

**安全语义：**
- 进度 DTO 的步骤表见 `steps[]`；`stage` 取值为 `modpack-update-{resolve,download,backup,apply,finalize}`。
- 应用阶段**忽略取消**（半途中断会留下不一致实例）；取消请求等价于「跑完或整体回滚」。
- 失败 → 按 `.qomicex/update-backup/<时间戳>/` 备份 + `update-journal.json` 逆序回滚；回滚成功返回「已回滚到更新前状态」错误，回滚本身失败返回 `MODPACK_UPDATE_ROLLBACK_FAILED` 并附备份目录路径。
- **进程崩溃恢复**：后端启动时扫描各实例 journal，状态为 `applying` 的自动回滚（`backupStamp` 记在 journal 内，自包含）。
- 成功后重建清单、只保留最近一次备份。

**错误码：** `INSTANCE_NOT_FOUND`(404)、`INSTANCE_BUSY`(400)、`INSTANCE_RUNNING`(400)、`MODPACK_NOT_UPDATABLE`(400)、`MODPACK_TARGET_REQUIRED`(400)、`MODPACK_UPDATE_ROLLBACK_FAILED`(500)

### POST `/api/modpack/export/{instanceId}`

把已安装实例导出为整合包：`cf`（CurseForge zip，`manifest.json` + `overrides/`）、`mr`（Modrinth mrpack，`modrinth.index.json` + `overrides/`）或 `qml`（Qomicex 自有瘦身格式 `.qmodpack`，`qmodpack.index.json` + `overrides/`）。**异步任务**：创建任务并返回 `{ taskId }`（202），随后轮询 `GET /api/modpack/export/task/{taskId}` 查看进度，可经 `POST .../cancel` 取消。

```json
{ "format": "qml", "includeSaves": false, "includeScreenshots": false, "includeFiles": ["mods/a.jar"], "name": "My Pack", "version": "2.0.0", "author": "作者", "targetPath": "C:\\Users\\me\\Desktop\\My Pack.qmodpack" }
```

| 字段 | 必填 | 说明 |
|------|------|------|
| `format` | ✅ | `cf`/`curseforge`/`zip`、`mr`/`modrinth`/`mrpack` 或 `qml`/`qomicex`/`qmodpack` |
| `includeSaves` | ❌ | 是否含 `saves`，默认 `false`（无 `includeFiles` 时生效） |
| `includeScreenshots` | ❌ | 是否含 `screenshots`，默认 `false`（无 `includeFiles` 时生效） |
| `includeFiles` | ❌ | 包含文件白名单（相对路径数组，如 `mods/a.jar`）；不传 = 全量（向后兼容）；传入时由白名单唯一决定包含内容（覆盖 saves/screenshots 开关），目录条目由父目录链自动补全 |
| `name` | ❌ | 覆盖包名（trim 非空时生效，覆盖实例 `modpackName`） |
| `version` | ❌ | 覆盖包版本（trim 非空时生效，覆盖实例 `modpackVersion`；CF 写 `manifest.json.version`、MR 写 `modrinth.index.json.versionId`、QML 写 `qmodpack.index.json.version`） |
| `author` | ❌ | 覆盖作者（trim 非空时生效，覆盖实例 `modpackAuthor`；CF 写 `manifest.json.author`、QML 写 `qmodpack.index.json.author`；**mrpack 标准格式无 author 字段**） |
| `targetPath` | ❌ | 保存目标完整路径（系统保存对话框选择）。传了由后端在任务完成后把 zip 复制到该路径；不传则产物保留在 `{BaseDir}/temp/export-{taskId}.zip`，前端经 `GET .../download` 取字节（浏览器 fallback） |

**响应（202）：** `{ "taskId": "..." }`

**加载器支持策略：** CF/MR 格式不支持 `legacyfabric`/`babric`（导出任务 failed，错误提示改用 QML）；CF/MR 导出 `cleanroom` 实例自动用该 MC 版本最新 Forge 替代（`modLoaders.id = "forge-{ver}"` / `dependencies.{"forge": "{ver}"}`，Forge 版本经 core 查询，失败即报错）；QML 三种加载器原样导出。

**错误码：** `MODPACK_EXPORT_INSTANCE_NOT_FOUND`(404)、`MODPACK_EXPORT_FORMAT_INVALID`(400)

### GET `/api/modpack/export/task/{taskId}`

轮询导出任务进度。

**响应：** `{ taskId, instanceId, status: "running"|"completed"|"cancelled"|"failed", stage: "lookup"|"manifest"|"packing", percent: 0-100, currentFile?, error? }`

**错误码：** `MODPACK_EXPORT_TASK_NOT_FOUND`(404)

### POST `/api/modpack/export/task/{taskId}/cancel`

请求取消导出（置取消标志，反查/打包检查点尽快中断）。仅 running 任务可取消。

**响应：** `{ cancelled: true }`；非 running/不存在 → `MODPACK_EXPORT_TASK_NOT_CANCELLABLE`(404)

### GET `/api/modpack/export/task/{taskId}/download`

取完成后的 zip 字节（仅未传 `targetPath` 的任务；取走即清理任务与临时文件）。响应 `Content-Disposition: attachment` 的 zip 字节（扩展名按格式：`.zip`/`.mrpack`/`.qmodpack`）。

**错误码：** `MODPACK_EXPORT_TASK_NO_RESULT`(404)

导出内容：
- 源目录 = `{gameDir}/versions/{inst.name}`（版本隔离）或 `{gameDir}`；排除版本 json/jar、`libraries/versions/assets/logs/temp/crash-reports`、账户缓存（`usercache.json` 等）。`saves`/`screenshots` 在无白名单时由开关控制、有白名单时由白名单决定。
- **CF zip**：mods 用 CF fingerprint（32 位 MurmurHash2，种子 1、乘数 1540483477、忽略空白字节 9/10/13/32）反查 `POST /v1/fingerprints` 得 `projectID/fileID` 写入 `manifest.json` 的 `files[]`；mods 同时留在 `overrides/mods`（CF 惯例双份）。
- **mrpack**：mods 用 SHA1 反查 `POST v2/version_files` 得下载 URL/哈希/大小写入 `modrinth.index.json` 的 `files[]`；已解析 mods 不再进 overrides。
- **QML `.qmodpack`（瘦身格式）**：结合 mr/cf 优点——①mods **不打包本体**，双来源反查（Modrinth SHA1 优先，未命中的再 CF fingerprint）写入 `qmodpack.index.json` 的 `files[]`（`{path, sha1, size, source: "modrinth"|"curseforge", downloads[] 或 projectId+fileId}`），安装时在线下载（modrinth 直链 / curseforge 反查）；②**反查失败/无来源的 mods 兜底打包进 `overrides/mods`**（保证可装性）；③非 mod 文件（config/资源包/光影/存档等）全打包进 `overrides/`，文本类用 Deflated level 9、已压缩格式（png/zip 等）用 Stored 避免二次压缩。`qmodpack.index.json` 含 `formatVersion/game/gameVersion/loader/loaderVersion/name/version/author/summary/files`。
- 反查为 best-effort：失败（离线/无 key/限流）只影响 `files[]`，mods 回落 `overrides/mods`，导出不中断。

### GET `/api/modpack/export/files/{instanceId}`

读取实例可导出文件的完整树（HMCL 风格勾选列表）。与导出共用排除规则（版本 json/jar、`libraries/versions/assets/logs/temp/crash-reports`、账户缓存）；saves/screenshots 保留（是否包含由前端勾选决定）。

**响应：** `ExportTreeNode[]`——`{ name, path, type: "dir"|"file", size, fileCount, children[] }`；`size` 为文件大小或目录子树累计大小（字节），`fileCount` 为子树文件总数。

**错误码：** `MODPACK_EXPORT_INSTANCE_NOT_FOUND`(404)

---

## 14. 插件 Plugin

**分组前缀：** `/api/plugins`

### GET `/api/plugins`

列出所有插件。

**响应：** `List<PluginInfo>`

### GET `/api/plugins/{id}`

获取插件详情。

### POST `/api/plugins/rescan`

重新扫描插件目录。

**响应：** `{ "scanned": 5 }`

### POST `/api/plugins/install`

从目录安装插件。

```json
{ "sourceDir": "/path/to/plugin" }
```

### DELETE `/api/plugins/{id}`

卸载插件。

**响应：** `204 No Content`

### POST `/api/plugins/upload`

上传 .qplugin 包安装。

`multipart/form-data`，字段名 `plugin`。

### PUT `/api/plugins/{id}/state`

设置插件状态。

```json
{ "state": "active" }
```

state 可选：`installed` / `active` / `disabled`

### GET `/api/plugins/{id}/files/{*path}`

获取插件静态文件（HTML/JS/CSS/图片等）。

按 MIME 类型返回：`.css` → `text/css`, `.js` → `application/javascript`, `.html` → `text/html`, 图片 → 对应类型

### GET `/api/plugins/settings/{id}`

获取插件设置。

### POST `/api/plugins/settings/{id}`

保存插件设置。

```json
{ "key": "value", ... }
```

### POST `/api/plugins/cache/{id}`

写入插件缓存。需要插件声明 `cache:access` 权限。

```json
{ "key": "models", "value": { "list": [] }, "ttlSeconds": 3600 }
```

| 字段 | 类型 | 说明 |
|------|------|------|
| key | string | 必填，缓存键（≤512 字符） |
| value | json | 必填，任意 JSON 值 |
| ttlSeconds | int | 可选，过期秒数；不传为永久缓存 |

**响应：** `200`

### GET `/api/plugins/cache/{id}?key={key}`

读取插件缓存。key 不存在或已过期返回 `{ "value": null }`。

**响应：** `{ "value": <json> | null }`

### POST `/api/plugins/proxy`

CORS 代理：插件网页 fetch 外部 API 被 CORS 拒绝时，由后端转发请求绕开限制。需要插件声明 `network:cors_proxy` 权限。

```json
{
  "url": "https://api.example.com/data",
  "method": "GET",
  "headers": { "X-Test": "hello" },
  "body": null,
  "timeoutMs": 15000
}
```

| 字段 | 类型 | 说明 |
|------|------|------|
| url | string | 必填，目标 URL（仅 http/https） |
| method | string | 默认 GET |
| headers | object | 自定义请求头 |
| body | string | 请求体（POST/PUT/PATCH） |
| timeoutMs | int | 默认 15000，范围 1000–60000 |

**响应：** `{ "status": 200, "headers": {...}, "body": "文本内容", "bodyBase64": null }`

文本/JSON 响应走 `body`，二进制走 `bodyBase64`。**SSRF 防护**：禁内网/保留地址、不自动跟随重定向。错误码：`PROXY_INVALID_URL`(400)、`PROXY_SCHEME_NOT_ALLOWED`(400)、`PROXY_PRIVATE_ADDRESS`(400)、`PROXY_UPSTREAM_FAILED`(502)。

### POST `/api/plugins/log`

插件日志写入 trace 缓冲 + 落盘（`qomicex debug` 实时可见、诊断导出含）。需要插件声明 `plugin:log` 权限（前端桥 enforce）。

```json
{ "pluginId": "com.example.demo", "level": "info", "message": "hello" }
```

| 字段 | 类型 | 说明 |
|------|------|------|
| pluginId | string | 必填，插件 id（空则 400） |
| level | string | `debug` / `info` / `warn` / `error`，默认 info |
| message | string | 日志内容，多行逐行写入 |

**响应：** `204 No Content`。写入格式：`[plugin:{pluginId}:{level}] {message}`。

---

## 15. 进度 SSE Stream

### GET `/api/progress/stream`

SSE (Server-Sent Events) 实时进度流。每 300ms 推送一次。

**Content-Type:** `text/event-stream`

**事件格式：**
```
data: {"type":"progress","installs":[...],"javaDownloads":[...],"resources":[...],"summary":{"activeCount":3,"totalSpeed":12345.6}}
```

包含所有活跃的安装任务、Java 下载和资源下载的汇总状态。

---

## 16. 资源中心 Resource Center

**分组前缀：** `/api/resources`

### GET `/api/resources/search?source={src}&keyword={k}&page={p}&pageSize={s}&gameVersion={v}&loader={l}&category={c}&sort={sort}`

跨平台搜索资源（Modrinth / CurseForge / FTB）。

| 参数 | 类型 | 说明 |
|------|------|------|
| source | string | `modrinth`（默认）、`curseforge`、`ftb` |
| keyword | string | 搜索关键词 |
| page | int | 页码，从 1 开始 |
| pageSize | int | 每页条数 |
| gameVersion | string | 筛选 MC 版本 |
| loader | string | 筛选加载器 |
| category | string | 类别：`mod`、`modpack`、`resourcepack`、`shader`、`datapack` |
| sort | string | `relevance`、`downloads`、`updated`、`newest` |

**响应：** `ResourceSearchResponse`

> **`loader` 必须与 `category` 匹配**（#163）。加载器与资源类型强相关：光影包用
> `iris`/`optifine`、资源包用 `minecraft`、数据包用 `datapack`。传入与当前类型不
> 兼容的 loader 时，Modrinth 会返回 **0 条而非报错**，旧版会因此显示空白列表。
> 后端现在会丢弃不兼容的 loader（等价于不筛选）而不是让列表变空。可用取值见
> `/api/resources/loaders`。

> **聚合排序**：`source=all` 或 `category=aggregate` 时后端先按请求的 `sort` 向各源取累计前缀
> （`page × pageSize`，封顶 200）、合并去重，再统一排序切页。`sort` 会传给上游并由各源各自的
> 映射决定候选集合（各源映射不一致），本地按下载量降序不等于全局下载量前 N：当前前缀之外的
> 条目可能随后续页扩大前缀而进入，超过前缀上限的不会进入。`sort=relevance` 按「标题（英文/
> 数字字符重叠占比）> 标签 > 简介」重排，同分按下载量降序；查询词不含英文/数字字符（空关键词，
> 或纯中文且未解析出候选）时回退下载量降序；其余 `sort` 与缺省仍按下载量降序。
>
> 中文候选搜索分支（`category` 为 `mod`/`datapack` 且中文关键词解析出候选，包括
> `source=curseforge` 等单源请求）按每个候选查询分别取累计前缀（封顶 200）：CurseForge 最多
> 查询 5 个候选，Modrinth 还会合并按候选 slug 批量取回的工程，之后才在本地按上述规则统一排序
> （即使 `sort=updated`，本地窗口仍按下载量/相关度排序）。因此参与排序的条目数可能超过
> `page × pageSize` 与 200；该分支的 `total` 汇总各候选上游总数与 Modrinth slug 批量结果数，
> 未按去重后的条目计数，为近似值（封顶 200）。
>
> 例外：`source=all` 且 `category=save` 仅走 CurseForge 单源，不经过聚合归并，`sort` 直接交给
> CurseForge（如 `sort=updated` 按更新时间）。

### GET `/api/resources/loaders?source={src}&category={c}`

返回该「来源 + 资源类型」组合下**真正可用**的加载器选项（#163），供资源中心的
加载器筛选项渲染。

| 参数 | 类型 | 说明 |
|------|------|------|
| source | string | `all`（默认）、`modrinth`、`curseforge`、`ftb`、`technic` |
| category | string | `mod`（默认）、`modpack`、`resourcepack`、`shader`、`datapack`、`save`、`aggregate` |

**响应：** `List<{ slug, name }>`

- Modrinth 取 `v2/tag/loader` 的 `supported_project_types` 过滤（上游新增加载器自动生效）。
- CurseForge 仅 `mod` / `modpack` 有加载器概念，其余类型返回空列表。
- FTB 仅 `modpack`，取其实测 `modloader` target 名（`forge` / `fabric` / `neoforge`）。
- `category=aggregate`（聚合）返回各类型可用加载器的并集。
- 返回空列表表示该组合没有加载器概念，前端应隐藏该筛选控件。

#### Technic 源（issue #151）

`source=technic` 时，资源中心的所有端点都委派给 core 的 `TechnicSource`（`api.technicpack.net`）。**实测的语义差异（消费方必读，详见 ADR-105）：**

| 端点 | technic 行为 |
|------|------|
| `/resources/search` | 需要 `keyword`；**无关键词时后端自动改走 `GET /trending`**（该 API 对空 `q` 返回 400）。服务端**固定返回 15 条**（trending 20 条）且忽略 `sort`/`page` → 后端如实回报 `total`，不伪造分页（`page>1` 自然为空）。**列表项会并发打详情接口补全 `description`/`author`/`downloadCount`/`categories`/`iconUrl`**（列表接口只给 5 个字段），结果按 slug 缓存 1h，单条失败降级为列表数据 |
| `/resources/{id}` | `{id}` 必须是 **slug**（数字 id 返回 404，实测）；响应 `id` 同样回传 **slug**（与列表项一致，保证收藏唯一键一致），数字 id 不出现在 DTO 里，网页地址见 `projectUrl` |
| `/resources/{id}/versions` | Technic **无版本列表**：把「包本身」建模为唯一版本条目。SingleZip 的直链填入 `downloads`；**Solder 包 `downloads` 为空数组只表示「无 SingleZip 直链」，不代表不支持安装**——Solder 包走 `install-direct` 的专用管线（见上方 Solder 分支说明），前端的「保存到本地」按钮对 Solder 包无意义。`loaders` 恒为**空数组**（加载器需读包内 `version.json`，列表/详情接口拿不到）——注意该键**必须显式下发**，见下方契约说明 |
| `/resources/categories` | 返回空（该平台无类别体系；`tags` 为自由文本且形态不稳定：逗号/空格分隔或 null） |
| `/resources/loaders` | 仅 `modpack` 返回 `forge`/`fabric`/`neoforge`。**注意：这些值不可用于筛选**——Technic 列表接口不提供加载器维度，后端不执行 `loader` 过滤（前端也据此隐藏该控件）；提交 `loader` 会得到未过滤结果 |
| `/resources/{id}/dependencies` | 返回空（无依赖模型） |

technic **纳入聚合源**（`source=all` + `category=modpack`）：接受其无分页的限制，聚合时如实参与归并。聚合的 `total` 会收敛到实际可浏览上限（最多 200 条），避免报出取不到的条目数。

### GET `/api/resources/{id}?source={src}`

获取资源详情。

**响应：** `ResourceDetailDto`

### GET `/api/resources/{id}/versions?source={src}&gameVersion={v}&loader={l}`

获取资源版本列表。

**响应：** `List<ResourceVersionDto>`

> ⚠️ **契约（消费方必读）**：`gameVersions` / `loaders` / `downloads` 在**无值时也必须是空数组**，不能省略键。
>
> 前端 `ResourceVersion`（`src/types/index.ts`）把三者声明为**必填数组**，`ResourceDetail.tsx` 直接 `version.loaders.map(...)`。早期这三个字段带 `skip_serializing_if = "Vec::is_empty"`，空数组时整个键被序列化掉 → 前端反序列化后为 `undefined` → `undefined.map` 抛
> `TypeError: Cannot read properties of undefined (reading 'map')` → 详情页整页崩进 ErrorBoundary（显示「页面渲染异常」）。
>
> Technic 源**恒为**空 `loaders`（加载器需读包内 `version.json`，列表/详情接口拿不到），因此该来源的详情页**必然**命中此缺陷（issue #151 期2）。已移除这三个字段的 `skip_serializing_if`；`dependencies` / `datePublished` 等**可选**字段仍保持「无值不下发」。
>
> 回归护栏：`resource_version_dto_always_serializes_empty_arrays`（backend）。

### GET `/api/resources/{id}/versions/{versionId}/downloads?source={src}`

获取某版本的下载链接。

**响应：** `List<ResourceFileDto>`

### GET `/api/resources/{id}/dependencies?source={src}&versionId={v}&gameVersion={gv}&loader={l}`

递归解析依赖树。

**响应：** `List<ResolvedDependencyDto>`

### GET `/api/resources/ftb/{projectId}/export`

获取 FTB 整合包完整版本详情。

### POST `/api/resources/{id}/versions/start-fetch`

启动 CurseForge 版本列表异步拉取。

```json
{ "gameVersion": "1.20.1", "loader": "forge" }
```

**响应：** `{ "taskId": "...", "totalVersionCount": 0, "loadedVersionCount": 0 }`

### GET `/api/resources/versions/fetch-progress/{taskId}`

查询拉取进度。

### GET `/api/resources/versions/fetch-result/{taskId}`

获取拉取结果。

### GET `/api/resources/{id}/translate?source={src}`

获取资源的中文翻译（来自 mcimirror）。

### POST `/api/resources/translate-text`

翻译文本。

```json
{ "text": "Hello" }
```

**响应：** `{ "original": "Hello", "translated": "你好", "translatedAt": null }`

---

## 17. 资源下载 Resource Download

**分组前缀：** `/api/resource-download`

### POST `/api/resource-download/start`

开始下载资源到实例目录。

```json
{
  "instanceId": "...",
  "url": "https://...",
  "fileName": "mod.jar",
  "category": "mods",
  "targetPath": null
}
```

`category` 可选：`mods`、`resourcepacks`、`shaderpacks`、`datapacks`、`saves`、`screenshots`

**响应：** `{ "taskId": "...", "fileName": "..." }`

### POST `/api/resource-download/download-to`

下载到指定路径。

```json
{ "url": "...", "targetPath": "C:\\dest\\file.jar" }
```

### GET `/api/resource-download/{taskId}/progress`

查询下载进度。

**响应：** `DownloadProgressResponse`

### POST `/api/resource-download/{taskId}/cancel`

取消下载。

### POST `/api/resource-download/cancel-batch`

批量取消。

```json
{ "taskIds": ["id1", "id2"] }
```

---

## 18. 资源补全 Resource Complete

### POST `/api/resources/complete`

补全/安装指定的 Minecraft 版本资源。

```json
{ "versionId": "1.20.1", "checkOnly": false }
```

`checkOnly: true` 时仅检查是否已安装。

> **已移除：`GET /api/resources/complete/progress`**（#230）。它返回的是硬编码占位值
> （percentage 恒 0），与 `complete` 的 fire-and-forget `install_version` 之间没有联动，
> 且前端无任何调用者。真实安装进度请用 `GET /api/instance/{id}/install/progress`。

---

## 19. 皮肤 Skin

**分组前缀：** `/api/skin`

### GET `/api/skin/profile/{uuid}?type={type}&server={server}`

获取玩家皮肤档案。

| 参数 | 类型 | 说明 |
|------|------|------|
| uuid | string | path |
| type | string | `Microsoft`（默认）或 `Offline` |
| server | string | Yggdrasil 服务器地址 |

**响应：** `SkinProfile`

### GET `/api/skin/texture/{uuid}?type={type}&server={server}`

获取皮肤图片（返回 `image/png`）。

### POST `/api/skin/upload/{uuid}`

上传自定义皮肤。

`multipart/form-data`，字段名 `file`。

### DELETE `/api/skin/upload/{uuid}`

重置为默认皮肤。

---

## 20. 系统 System

**分组前缀：** `/api`

### GET `/api/health`

健康检查。

**响应：** `{ "status": "OK", "timestamp": "..." }`

### GET `/api/diagnostics/health`

详细健康检查（后端 + Modrinth + CurseForge）。

### GET `/api/system/info`

系统信息。`osDisplayName` 为友好的操作系统显示名：
- Windows：读注册表 `ProductName`（sysinfo 自动把 "Windows 10 " 前缀映射为 Windows 11），如 `Windows 11 Pro`
- macOS：`macOS <版本>（代号可选）`，如 `macOS 14.5`；有代号时为 `macOS 14.0 Sonoma`
- Linux：`/etc/os-release` 的 `PRETTY_NAME`，如 `Ubuntu 24.04.1 LTS`

**响应：** `SystemInfoResponse`
```json
{
  "os": "windows",
  "architecture": "x86_64",
  "osName": "Windows_NT",
  "osVersion": "Windows NT",
  "osVersionId": "unknown",
  "osDisplayName": "Windows 11 Pro",
  "gitCommit": "abc123",
  "memory": 17179869184,
  "availableMemory": 8589934592,
  "appVersion": "1.2.0",
  "dataDir": "C:/Users/me/AppData/Local/qomicex-launcher",
  "officialGameDir": "C:/Users/me/AppData/Roaming/.minecraft"
}
```

> `officialGameDir`：官方启动器（Mojang）的默认游戏目录——Windows `%APPDATA%\.minecraft`、macOS `~/Library/Application Support/minecraft`、Linux `~/.minecraft`。它同时是新装的默认 `gameDir`；目录管理用它生成不可删除的固定项。

### GET `/api/systeminfo`

同上（别名）。

### GET `/api/diagnostics/trace`

获取追踪缓冲区快照。

### GET `/api/diagnostics/trace/stream`

SSE 实时 trace 流（`text/event-stream`）：先逐行推送当前缓冲快照，再推送新追加行。供 `qomicex debug` / 日志面板实时查看后端与插件日志。每 15s 心跳保活；消费端断开即停止。

```
data: [plugin:com.example.demo:info] hello
```

### POST `/api/diagnostics/dump`

导出诊断转储。

**响应：** `{ "path": "..." }`

### GET `/api/settings`

获取启动器设置。

**响应：** `SettingsResponse`（30+ 字段，详见模型定义）

与 `/api/versions/scan` 相关的字段：`scanSkipJarProbe`（布尔，缺省/`false` = 关闭）。
开启会让扫描不再打开游戏 jar 读版本号，详见「GET `/api/versions/scan`」一节的交互说明。

### PUT `/api/settings`

保存启动器设置。

**请求体：** `SettingsResponse`（接受全部或部分字段）

**响应：** `204 No Content`

### GET `/api/settings/data-dir`

获取数据目录路径。

### PUT `/api/settings/data-dir`

修改数据目录。

```json
{ "path": "D:\\Qomicex" }
```

### POST `/api/settings/open-folder`

用文件管理器打开目录。

```json
{ "path": "C:\\..." }
```

### POST `/api/settings/open-backgrounds`

打开背景图片目录。

### GET `/api/settings/backgrounds`

列出背景图片文件名。

### GET `/api/settings/backgrounds/{name}`

获取背景资源。按扩展名返回 MIME（图片 / 视频，含 `video/x-matroska`）；
支持单段 `Range`（`bytes`，大小写不敏感）→ `206 + Content-Range`，
越界 → `416`，不认识的单位忽略 Range 返回完整 `200`。

### GET `/api/settings/download-sources/ping`

测试各下载源延迟。

**响应：** `List<DownloadSourcePing>`

### GET `/api/settings/mod-sources/ping`

测试各 Mod 源延迟。

### GET `/api/settings/download-source/auto-select`

自动选择最优下载源。

### GET `/api/settings/mod-source/auto-select`

自动选择最优 Mod 源。

### GET `/api/settings/file-download-sources/ping`

测试文件下载源延迟。测速目标为 pinned 的真实文件（Modrinth sodium jar）——
API 透传路径与文件路径是不同路由，测 API 不能证明文件路径可用。`id=1`（镜像源）
按实际下载顺序（MCIM → QML Mirror 节点）逐节点探测、取首个可用节点的链路总耗时；
官方 CDN 兜底不参与镜像源探测，全部镜像节点失败时镜像源报告不可用。

**响应：** `List<DownloadSourcePing>`

### GET `/api/settings/file-download-source/auto-select`

自动选择最优文件下载源（官方源 vs 镜像源，均并行测量、取延迟最低可用者），
写入 `fileDownloadSource`。

---

## 21. 更新 Update

### GET `/api/update/check?current={v}&channel={c}`

检查启动器更新。

| 参数 | 类型 | 说明 |
|------|------|------|
| current | string | 当前版本号 |
| channel | string | 可选，更新频道 |

**响应：** `UpdateCheckResponse`

### GET `/api/update/manifest?current={v}&target={t}&arch={a}`

获取 Tauri 更新清单。

| 参数 | 类型 | 说明 |
|------|------|------|
| current | string | 当前版本号 |
| target | string | 目标平台，如 `windows-x86_64` |
| arch | string | 架构 |

通过 header `X-Updater-Channel` 指定频道。

**响应：** `TauriManifestResponse`

---

## 22. 版本 Version

**分组前缀：** `/api/versions`

### GET `/api/versions?forceRefresh={bool}`

获取可用 Minecraft 版本列表。

### GET `/api/versions/latest?forceRefresh={bool}`

获取最新版本信息。

### GET `/api/versions/installed`

获取已安装的版本。

### GET `/api/versions/remote?source={int}`

获取远程版本列表。

### GET `/api/versions/scan?gameDir={dir}&mode={fast|full}`

扫描指定目录下的已安装版本，自动修复实例的 `gameVersion` 和 `loader`。

| 参数 | 默认 | 说明 |
|---|---|---|
| `gameDir` | — | 游戏根目录（其下 `versions/` 为实际扫描目标） |
| `mode` | `fast` | `fast`：命中扫描缓存的版本直接复用 jar 级结果，未命中的先走 JSON 链（毫秒级返回）；`full`：给未命中的条目补算 jar 级探测并写缓存 |

响应每个版本条目含 `name` 与 `dirName`：**`name`** 是版本 JSON 的 `id`；**`dirName`** 是版本目录名（= 实例记录的 `name` / `VersionDirName`）。二者可以不同（如目录 `GTNH 2.8.4` 的 JSON `id` 为 `GT New Horizons`），实例匹配与目录拼接必须用 `dirName`。

响应多一个 `refineRequired`（布尔）：有版本目录还没算过 jar 级探测（首次扫描、刚装好）时为 `true`，前端应再发一次 `?mode=full` 回填 `gameVersion`。

缓存落在 `{base_dir}/data/version-scan-cache.json`（按 `{name}.json` / `{name}.jar` 的长度+mtime 指纹失效）；删除该文件可强制全量重算。详见 ADR-084。

**与用户设置 `scanSkipJarProbe` 的交互**：该设置（`GET/PUT /api/settings`，默认关闭）
**优先于 `mode` 参数**。开启后请求里的 `mode=full` 被静默降级为 fast（不再打开任何
`{name}.jar`），且 `refineRequired` 恒为 `false`（否则调用方会反复发注定被降级的
full 请求）。作用范围仅限本端点，不影响启动/安装/整合包/联机；已有指纹缓存继续复用。
代价是 JSON 缺字段的版本 `gameVersion` 可能退化为 `inheritsFrom` 或目录名。
详见 ADR-084 决策 6。

**响应：** `ScanVersionsResponse`（见核心数据模型）

### GET `/api/versions/{name}`

获取版本元数据（完整 version JSON）。

### POST `/api/versions/{name}/install`

安装版本。

**响应：** `{ "message": "...", "versionId": "..." }`

### POST `/api/versions/{name}/uninstall`

卸载版本。

---

## 核心数据模型

### GameInstance

```json
{
  "id": "abc123def456",
  "name": "My Instance",
  "gameVersion": "1.20.1",
  "loader": "forge",
  "loaderVersion": "47.1.0",
  "javaPath": null,
  "maxMemory": 4096,
  "gameDir": ".minecraft",
  "accountName": null,
  "accountUuid": null,
  "accessToken": null,
  "jvmArgs": null,
  "lastPlayed": "2026-07-30T12:00:00",
  "playTime": 3600,
  "isHidden": false,
  "versionIsolation": true,
  "isDefault": false,
  "icon": null,
  "iconData": null,
  "modpackName": null,
  "modpackVersion": null,
  "modpackAuthor": null,
  "modpackSummary": null,
  "skipIntegrityCheck": false,
  "resolvedGameDir": null
}
```

### AuthResponse

```json
{
  "success": true,
  "username": "Player",
  "accessToken": "...",
  "uuid": "...",
  "userType": "offline",
  "errorMessage": null,
  "refreshToken": null,
  "deviceCode": null,
  "userCode": null,
  "verificationUri": null,
  "interval": null,
  "expiresIn": null,
  "isPending": null
}
```

### LaunchProgressDto

```json
{
  "stage": "checking",
  "message": "正在检查文件完整性...",
  "progress": 5.0,
  "isRunning": false,
  "processId": null,
  "exitCode": null,
  "error": null,
  "crashReport": null,
  "missingFiles": ["libraries/.../foo.jar"],
  "arguments": null,
  "currentFile": "libraries/.../bar.jar",
  "totalFiles": 42,
  "completedFiles": 10
}
```

---

## 错误格式

所有未捕获异常统一返回：

```json
{
  "code": "ERROR_CODE",
  "message": "人类可读错误描述",
  "detail": "详细技术信息（可选）",
  "traceId": "abc-123",
  "timestamp": "2026-07-31T12:00:00Z",
  "status": 500
}
```

常见 HTTP 状态码映射：

| 异常类型 | HTTP 状态码 |
|---------|-----------|
| `ApiException.BadRequest` | 400 |
| `ApiException.NotFound` | 404 |
| `FileNotFoundException` | 404 |
| `ArgumentNullException` | 400 |
| `HttpRequestException` | 502 |
| `TaskCanceledException` | 499 |
| `JsonException` | 400 |
| 其他未处理异常 | 500 |


### 2026-08-09 更新
# API 端点参考

> 更新日期：2026-08-09

后端基础地址：`http://localhost:5000`（绑定 127.0.0.1，`QOMICEX_PORT` 可覆盖）。前端 Vite 代理将 `/api/*` 转发到此地址。

**当前后端**：Rust Axum 0.8（`src-backend/qomicex-backend/`）。自 ADR-004 起为唯一主后端，C# 版 `Qomicex.Launcher.Backend.Neo` 保留在 `legacy` 分支。

**状态图例**：
- ✅ 已实现
- ⚠️ **501** — 路由已注册但返回 `501 NOT_IMPLEMENTED`（stub，等待服务移植）
- 🚫 未移植 — C# 版有、Rust 版尚未实现

**缺失模块**：🚫 `Plugin`（/api/plugins* 全部，含 wasm/download/files/shell/proxy/cache）、🚫 `Connector`（/api/connector* 全部）。

所有未捕获异常按统一错误格式返回（详见底部"错误格式"章节）。

---

## 目录

- [账号 Account](#1-账号-account)
- [认证 Auth](#2-认证-auth)
- [公告 Announcement](#3-公告-announcement)
- [联机 Connector](#4-联机-connector)
- [实例 Instance](#5-实例-instance)
- [实例文件 Instance Files](#6-实例文件-instance-files)
- [Java 运行时](#7-java-运行时)
- [启动 Launch](#8-启动-launch)
- [许可证 License](#9-许可证-license)
- [加载器 Loader](#10-加载器-loader)
- [日志 Log](#11-日志-log)
- [中文名 Mcmod](#12-中文名-mcmod)
- [整合包 Modpack](#13-整合包-modpack)
- [插件 Plugin](#14-插件-plugin)
- [进度 SSE](#15-进度-sse-stream)
- [资源中心 Resource Center](#16-资源中心-resource-center)
- [资源下载 Resource Download](#17-资源下载-resource-download)
- [资源补全 Resource Complete](#18-资源补全-resource-complete)
- [皮肤 Skin](#19-皮肤-skin)
- [系统 System](#20-系统-system)
- [更新 Update](#21-更新-update)
- [版本 Version](#22-版本-version)



### 2026-08-09 更新
## 4. 联机 Connector

> 🚫 **未移植**：本节为 C# 版（legacy 分支）端点，Rust 后端尚未实现 `/api/connector*`（对应 Rust crate `qomicex-connector-rust` 尚未接入）。

**分组前缀：** `/api/connector`



### 2026-08-09 更新
## 14. 插件 Plugin

> 🚫 **未移植**：本节为 C# 版（legacy 分支）端点，Rust 后端尚未实现 `/api/plugins*`（upload/files/settings/cache/proxy/wasm/download/shell 等全部端点）。插件系统详细规范见《插件系统 API》文档。

**分组前缀：** `/api/plugins`



### 2026-08-09 更新
### POST `/api/instance/{id}/launch`

> ⚠️ **501 stub**：Rust 后端已注册路由但未实现（等待 LaunchTracker 移植），返回 `501 NOT_IMPLEMENTED`。

启动实例（异步）。



### 2026-08-09 更新
### GET `/api/instance/{id}/launch/progress`

> ⚠️ **501 stub**：Rust 后端未实现，返回 `501 NOT_IMPLEMENTED`。

轮询启动进度。

**响应：** `LaunchProgressDto`

### POST `/api/instance/{id}/launch/cancel`

> ⚠️ **501 stub**：Rust 后端未实现，返回 `501 NOT_IMPLEMENTED`。

取消启动。



### 2026-08-09 更新
### Servers

> ⚠️ **501 stub**：Rust 后端未实现（servers/lan-games/server-ping 全部返回 501）。

| 方法 | 路径 | 说明 |
|------|------|------|
| GET | `/servers` | 服务器列表 |
| POST | `/servers` | 添加服务器 `{ "name": "...", "ip": "..." }` |
| DELETE | `/servers?ip=...` | 删除服务器 |
| GET | `/server-ping?address=...` | Ping 服务器 |
| GET | `/lan-games` | 发现局域网游戏 |

### Options

> ⚠️ **501 stub**：Rust 后端未实现（依赖 per-instance OptionsProvider，尚未移植）。

| 方法 | 路径 | 说明 |
|------|------|------|
| GET | `/options` | 获取游戏设置列表（中文） |
| GET | `/options/{name}` | 获取单项设置定义 |
| PUT | `/options/{name}` | 修改设置 `{ "value": "..." }` |



### 2026-08-09 更新
### POST `/api/resources/{id}/versions/start-fetch`

> ⚠️ **501 stub**：Rust 后端未实现（CurseForge 异步版本拉取未移植）。

启动 CurseForge 版本列表异步拉取。

### GET `/api/resources/versions/fetch-progress/{taskId}`

> ⚠️ **501 stub**：Rust 后端未实现，返回 `501 NOT_IMPLEMENTED`。

查询拉取进度。

### GET `/api/resources/versions/fetch-result/{taskId}`

> ⚠️ **501 stub**：Rust 后端未实现，返回 `501 NOT_IMPLEMENTED`。

获取拉取结果。



### 2026-08-09 更新
# API 端点参考

> 更新日期：2026-08-09

后端基础地址：`http://localhost:5000`（绑定 127.0.0.1，`QOMICEX_PORT` 可覆盖）。前端 Vite 代理将 `/api/*` 转发到此地址。

**当前后端**：Rust Axum 0.8（`src-backend/qomicex-backend/`）。自 ADR-004 起为唯一主后端，C# 版 `Qomicex.Launcher.Backend.Neo` 保留在 `legacy` 分支。

**状态图例**：
- ✅ 已实现
- ⚠️ **501** — 路由已注册但返回 `501 NOT_IMPLEMENTED`（stub，等待服务移植）
- 🚫 未移植 — C# 版有、Rust 版尚未实现

**缺失模块**：🚫 `Connector`（/api/connector* 全部，对应 Rust crate `qomicex-connector-rust` 尚未接入）。

所有未捕获异常按统一错误格式返回（详见底部"错误格式"章节）。



### 2026-08-09 更新
## 14. 插件 Plugin

**分组前缀：** `/api/plugins`（Rust `src-backend/qomicex-backend/src/endpoints/plugin.rs`，✅ 已实现）



### 2026-08-09 更新
## 4. 联机 Connector

> 🚫 **未移植**：本节为 C# 版（legacy 分支）端点，Rust 后端尚未实现 `/api/connector*`（对应 Rust crate `qomicex-connector-rust` 尚未接入 `app.rs`）。

**分组前缀：** `/api/connector`



### 2026-08-09 更新
### POST `/api/instance/{id}/launch`

启动实例（异步）。



### 2026-08-09 更新
### GET `/api/instance/{id}/launch/progress`

轮询启动进度。

**响应：** `LaunchProgressDto`

### POST `/api/instance/{id}/launch/cancel`

取消启动。



### 2026-08-09 更新
### POST `/api/resources/{id}/versions/start-fetch`

启动 CurseForge 版本列表异步拉取。

```json
{ "gameVersion": "1.20.1", "loader": "forge" }
```

**响应：** `{ "taskId": "...", "totalVersionCount": 0, "loadedVersionCount": 0 }`

### GET `/api/resources/versions/fetch-progress/{taskId}`

查询拉取进度。

### GET `/api/resources/versions/fetch-result/{taskId}`

获取拉取结果。



### 2026-08-12 更新
> **修订（2026-08-12）—— `/api/connector/host/instance` 与 `/api/connector/leave` 行为：**

### POST `/api/connector/host/instance`

基于实例开房（异步，立即返回 `status: "starting"`）。

```json
{ "instanceId": "..." }
```

**响应：** `{ "status": "starting", "message": null, "error": null }`

**启动进度/失败语义（Rust 重写后）：**
- 启动与建房在后台任务执行，进度写入 `LaunchTracker`（复用 `/api/instance/{id}/launch/progress` 轮询）：`starting` →（完整性/环境/启动）→ `running`（游戏已启动，正在检测局域网端口）→ 建房成功 `mode=host`。
- 启动失败：立即写 `failed` 阶段（`error` 含原因）+ `mode=idle` 复位，**不再白等端口轮询 60s**。
- 60s 内未检测到局域网端口 / 建房失败：写 `failed` 阶段 + `mode=idle`。

### POST `/api/connector/leave`

离开房间/停止联机。**Starting 阶段调用时会经 LaunchTracker 杀掉正在启动/已启动的游戏进程**（置取消信号 + kill + 清进度），后台端口轮询检测到取消后放弃建房。



### 2026-08-12 更新
> **修订（2026-08-12）—— 踢人端点：**

### POST `/api/connector/kick`

房主手动踢出指定 guest（仅 host 模式；踢房主自己返回 400 `CONNECTOR_KICK_SELF`，非 host 返回 400 `CONNECTOR_NOT_HOST`）。

```json
{ "machineId": "..." }
```

**响应：** `{ "status": "kicked" }`

**踢出语义（三层断开，`services::kick::KickManager`，经 connector 拓展接口实现）：**
1. **easytier**：`disconnect_peer(easytier_id)` 关闭该玩家全部虚拟网络连接（非 QML SCF 客户端不受 Scaffolding 协议控制，仅此手段；对方若持续在线可能自动重连——fork 无控制面 deny）
2. **Scaffolding TCP**：`ClientRegistry::disconnect_machine` 按 machine_id 定向取消连接令牌（QML guest 心跳失败后整体退出）
3. **玩家列表**：`remove_player` 移除 + 头像映射清理

依赖：`qomicex-connector-rust` rev `1207d45`（踢人能力）；easytier fork `EasyTier4QML` rev `8fccc86`（`PeerManager::close_peer` / `Easytier::disconnect_peer` 全断连接 API）。

**状态响应**：`ConnectorPlayer` 增加 `machineId` 字段（踢出按钮按 machineId 调用）。

### 2026-08-14 修订 —— 踢人语义升级（非 QML guest 可踢除）

> 取代上文「踢出语义（三层断开）」：`services::kick::KickManager` 现为**断开 + 黑名单**四步（**实现位于调用方 backend**，connector 仅提供拓展接口 `set_player_ping_handler` / 能力方法）：

1. **easytier peer 解析 + `deny_peer` 持久物理封禁**（2026-08-16 起由 `disconnect_peer` 升级）：优先已上报 `easytier_id`；未上报（不支持 `c:player_easytier_id` 的第三方 guest）时按 hostname `scaffolding-mc-guest-{machine_id前8位}`（Qomicex 系约定）或 SCF TCP 源虚拟 IP（`TcpServer::machine_source_ip` → `get_nodes()` 反查）定位 peer 后 `deny_peer`（入控制面黑名单 + 立即断连；对方入站/出站连接在建立处被拒，自动重连/重启也连不上——fork rev 9055aef+）。解析失败打 warn（可见性），不再静默跳过。
2. **已踢黑名单**：machine_id 记入 `kicked` 集合（含解析到的 peer id）。被踢 guest 再发 `c:player_ping` → 拒绝入列 + 响应状态 255（不刷新心跳 → 15s 心跳超时兜底剔除）+ 重复断开 SCF TCP 与 easytier。
3. **Scaffolding TCP**：`ClientRegistry::disconnect_machine` 按 machine_id 定向断开（找不到连接打 warn）。
4. **玩家列表**：`remove_player` 移除 + 头像映射清理。

**残余限制**：easytier fork 无控制面 deny，被踢 guest 的 easytier 连接仍会自动重连（黑名单在 SCF 层拦截其重新入列并重复断开 peer）；彻底封禁需给 fork 加控制面 deny（待办）。上游实现：`qomicex-connector-rust`（踢人黑名单 + peer 反查）。

### 2026-08-16 修订 —— 重连审核弹窗（允许/拒绝/拒绝且不再提示）

> 取代上文第 2 步「被踢 guest 再发 c:player_ping → 拒绝入列 + 状态 255」的**一律拒绝**语义：被踢玩家重连时，房主可人工放行（防误踢）。

- **GET `/connector/status`** 响应新增 `pendingKickReviews: [{ machineId, name, vendor }]`（仅 host 模式；`services::kick::KickManager::pending_reviews`）与 `kickedPlayers: [{ machineId, name, vendor }]`（已踢黑名单全量，前端"已踢玩家管理"解除 deny 用；`KickManager::kicked_players`）。
- **POST `/connector/kick/review`** `{ "machineId": "...", "action": "allow" | "reject" | "reject_silent" }`（仅房主）：
  - `allow`：`allow_peer` 解除 easytier deny + 从已踢黑名单移除 → 下一次 `c:player_ping` 正常入列；
  - `reject`：维持踢出，断开其等待中的 SCF TCP + easytier，下次重连可再次询问；
  - `reject_silent`：同 reject 并置 `prompt_disabled` → 后续重连静默拒绝（响应 255），不再弹窗。
- **被踢重连状态机**：首次 re-ping → 置 `pending`（记录玩家名/厂商），响应**状态 0** 保持 SCF TCP 连接（不刷新入列逻辑，玩家不入列），easytier 持续断开（数据面封禁）；重复 ping 不重复弹窗。弹窗关闭（Esc/遮罩/X）= `reject`。
- 前端：`Connect.tsx` 轮询 status 发现 `pendingKickReviews` 非空 → Dialog 三选，逐条处理。

## 2026-08-13 修订：Servers 端点已实现（不再 501）

上方 "### Servers" 一节标注的 "501 stub：servers/lan-games/server-ping 全部返回 501" 已失效，现全部由 Rust 后端真实实现（`src-backend/qomicex-backend/src/endpoints/instance_files.rs`，C# MapServerEndpoints → Rust 迁移）：

| 方法 | 路径 | 说明 | 实现 |
|------|------|------|------|
| GET | `/servers` | 服务器列表（OldServerEntryDto[]：name/ip/iconBase64?/acceptTextures，ip 映射自 ServerEntry.address） | list_servers |
| POST | `/servers` | 添加服务器 `{ "name": "...", "ip": "..." }`，缺字段 400；写入时 AcceptTextures=true → 200 | add_server |
| DELETE | `/servers?ip=...` | 删除服务器 → 204 NoContent | delete_server |
| GET | `/server-ping?address=...` | Ping 服务器，ServerState camelCase 直通（isOnline/ping/onlinePlayers/maxPlayers/version/description/errorMessage/iconBase64），address 必填否则 400 | server_ping |
| GET | `/lan-games` | 发现局域网游戏（5s 超时），LanServerEntry[] 直通（motd/address/port/displayAddress） | lan_games |

实现基于 core 的 `LocalResourcesFactory::create_server_manager(version, version_specific)`（qomicex-core-rust 6278009 / ADR-007）。Options 系列端点仍为 501 stub（依赖尚未移植的 per-instance OptionsProvider）。



### 2026-08-15 更新
### GET `/api/system/info`

系统信息。`osDisplayName` 为友好的操作系统显示名：
- Windows：读注册表 `ProductName`（sysinfo 自动把 "Windows 10 " 前缀映射为 Windows 11），如 `Windows 11 Pro`
- macOS：`macOS <版本>（代号可选）`，如 `macOS 14.5`；有代号时为 `macOS 14.0 Sonoma`
- Linux：`/etc/os-release` 的 `PRETTY_NAME`，如 `Ubuntu 24.04.1 LTS`

**响应：** `SystemInfoResponse`
```json
{
  "os": "windows",
  "architecture": "x86_64",
  "osName": "Windows_NT",
  "osVersion": "Windows NT",
  "osVersionId": "unknown",
  "osDisplayName": "Windows 11 Pro",
  "gitCommit": "abc123",
  "memory": 17179869184,
  "availableMemory": 8589934592,
  "appVersion": "1.2.0",
  "dataDir": "C:/Users/me/AppData/Local/qomicex-launcher",
  "officialGameDir": "C:/Users/me/AppData/Roaming/.minecraft"
}
```

> `officialGameDir`：官方启动器（Mojang）的默认游戏目录——Windows `%APPDATA%\.minecraft`、macOS `~/Library/Application Support/minecraft`、Linux `~/.minecraft`。它同时是新装的默认 `gameDir`；目录管理用它生成不可删除的固定项。


### 2026-08-15 更新
### GET `/api/system/info`

系统信息。`osDisplayName` 为友好的操作系统显示名：
- Windows：读注册表 `ProductName`（sysinfo 自动把 "Windows 10 " 前缀映射为 Windows 11），如 `Windows 11 Pro`
- macOS：`macOS <版本>（代号可选）`，如 `macOS 14.5`；有代号时为 `macOS 14.0 Sonoma`
- Linux：`/etc/os-release` 的 `PRETTY_NAME`，如 `Ubuntu 24.04.1 LTS`

**响应：** `SystemInfoResponse`
```json
{
  "os": "windows",
  "architecture": "x86_64",
  "osName": "Windows_NT",
  "osVersion": "Windows NT",
  "osVersionId": "unknown",
  "osDisplayName": "Windows 11 Pro",
  "gitCommit": "abc123",
  "memory": 17179869184,
  "availableMemory": 8589934592,
  "appVersion": "1.2.0",
  "dataDir": "C:/Users/me/AppData/Local/qomicex-launcher",
  "officialGameDir": "C:/Users/me/AppData/Roaming/.minecraft"
}
```

> `officialGameDir`：官方启动器（Mojang）的默认游戏目录——Windows `%APPDATA%\.minecraft`、macOS `~/Library/Application Support/minecraft`、Linux `~/.minecraft`。它同时是新装的默认 `gameDir`；目录管理用它生成不可删除的固定项。

### 2026-08-16 更新：Yggdrasil ALI 地址解析端点

### POST `/api/account/yggdrasil-resolve`

Yggdrasil 外置登录的 **ALI（API 地址指示）** 解析：把用户输入的缩略地址解析为完整 API 根地址。实现遵循 [authlib-injector 启动器技术规范](https://yushijinhun.github.io/authlib-injector/zh/%E5%90%AF%E5%8A%A8%E5%99%A8%E6%8A%80%E6%9C%AF%E8%A7%84%E8%8C%83.html)。

**请求体：**
```json
{ "url": "littleskin.cn" }
```

| 字段 | 类型 | 说明 |
|------|------|------|
| url | string | 用户输入的地址；可缺省协议（自动补 `https://`）、可为完整 API 根 |

**解析规则：**
1. 无协议 → 补 `https://`（不降级到明文 http）；
2. GET 该地址（跟随 HTTP 重定向）；
3. 响应含 `X-Authlib-Injector-API-Location` 头 → 该头指向 API 根（相对地址基于最终响应 URL 解析；指向自身则视为当前地址即 API 根）；
4. 无该头 → 当前（规范化后的输入）地址即 API 根。

**响应：** `{ "apiRoot": "https://littleskin.cn/api/yggdrasil", "changed": true, "insecure": false }`

| 字段 | 类型 | 说明 |
|------|------|------|
| apiRoot | string | 解析后的 API 根地址（解析失败场景下前端回退用原始输入） |
| changed | boolean | 是否与输入地址不同 |
| insecure | boolean | apiRoot 是否为明文 `http://`（前端据此显示明文传输警告） |

**错误：** 空 url → `400 BAD_REQUEST`；网络/TLS/DNS 等传输失败 → `502 UPSTREAM_ERROR`（非 2xx 响应不算失败，仍按上述规则检查 ALI 头）。


### 2026-09-12 更新

### 2026-09-12 更新：赞助者鸣谢（爱发电代理）

### GET `/api/client/sponsors`

返回爱发电赞助者列表，供「设置 → 关于 → 鸣谢赞助者」卡片展示。后端代理爱发电开放 API
`POST https://afdian.com/api/open/query-sponsor`（分页合并，按累计金额降序）。

**凭证（仅后端环境变量，绝不进前端/仓库）：**

| 变量 | 说明 |
|------|------|
| `AFDIAN_USER_ID` | 爱发电开发者 user_id |
| `AFDIAN_API_TOKEN` | 爱发电 API Token（仅参与签名，不传输） |

签名规则：`sign = md5(token + "params" + params + "ts" + ts + "user_id" + user_id)`，params 固定 `{"page":N}`。

**响应体：** `SponsorDto[]`（camelCase）
```json
[
  {
    "name": "Hee",
    "avatar": "https://pic1.afdiancdn.com/user/xxx/avatar/xxx.jpg",
    "amount": "13.00",
    "plan": "独立永久方案"
  }
]
```

| 字段 | 类型 | 说明 |
|------|------|------|
| name | string | 赞助者昵称（非唯一） |
| avatar | string | 头像 URL |
| amount | string | 累计赞助金额（折扣前，含兑换码虚拟值，非实际提现额） |
| plan | string | 当前赞助方案名；无方案时为空串 |

**行为：**
- 未配置凭证 → 返回 `[]`（前端据此隐藏卡片），不报错。
- 上游失败 → 回退 `{BaseDir}/QML/sponsors.json` 缓存；成功则写回缓存。
- 分页安全上限 20 页（每页 20 条）。



### 2026-09-12 更新

### 2026-09-12 修订：赞助者鸣谢端点（架构修正）

### GET `/api/client/sponsors`

返回爱发电赞助者列表，供「设置 → 关于 → 鸣谢赞助者」卡片展示。

**架构（重要）：** 爱发电凭证（user_id / api_token）属秘密，**只存放于 Qomicex Web 后端服务器**
（`api.qomicex.top`，仓库 `C:\Project\Web.Backend`，Cloudflare Worker）。启动器本地后端**不持有任何凭证**，
仅转发 Web 后端端点，因此所有用户看到同一份列表。

```
爱发电 API ──(token，仅服务器)──> api.qomicex.top /api/client/sponsors ──转发──> 启动器后端 ──> 关于页
```

**启动器后端行为：** 转发 `GET https://api.qomicex.top/api/client/sponsors`；失败时回退
`{BaseDir}/QML/sponsors.json` 缓存，成功写回缓存（同 announcement 模式）。

**响应体：** `SponsorDto[]`（camelCase），按累计金额降序
```json
[
  {
    "name": "爱发电用户_5bc5c",
    "avatar": "https://pic1.afdiancdn.com/...",
    "amount": "12.00",
    "plan": "长期支持"
  }
]
```

| 字段 | 类型 | 说明 |
|------|------|------|
| name | string | 赞助者昵称（非唯一） |
| avatar | string | 头像 URL |
| amount | string | 累计赞助金额（折扣前，含兑换码虚拟值，非实际提现额） |
| plan | string | 当前赞助方案名；无方案时为空串 |

**Web 后端端点**（`api/src/routes/client/sponsors.ts`）：代理爱发电
`POST https://afdian.com/api/open/query-sponsor`（分页合并，签名
`md5(token + "params" + params + "ts" + ts + "user_id" + user_id)`，用 `node:crypto`）。
成功响应经 Workers Cache API 缓存 10 分钟；凭证缺失或上游失败返回 `[]`。
凭证经 `wrangler secret put AFDIAN_USER_ID` / `AFDIAN_API_TOKEN` 配置。



### 2026-09-15 更新

## 世界预览（存档地图瓦片）

移植自独立工具 world-viewer（Tauri + Leaflet）。存档只读打开，按需渲染 256×256 地图瓦片（浮雕着色）。详见 `1-决策记录/ADR-080-世界预览-移植-world-viewer-领域层为后端服务---HTTP-瓦片端点.md`。

### POST /api/instance/{id}/world/open

打开实例下的一个存档，返回世界元信息并替换当前预览会话。

**请求体**

| 字段 | 类型 | 说明 |
|------|------|------|
| `name` | string | 存档目录名（`saves/` 下的一级目录，不接受路径分隔符） |
| `key` | string | 前端生成的会话/缓存键（存档路径哈希，见下） |

**响应** `{ key, info: WorldInfo }`。失败：400 `INVALID_NAME`/`INVALID_KEY`/`WORLD_OPEN_FAILED`、404 `SAVE_NOT_FOUND`/`INSTANCE_NOT_FOUND`。

`WorldInfo`（camelCase）：

```ts
{
  saveDir: string; saveName: string; levelName: string;
  worldSeed: string;        // 字符串：i64 超出 JS 安全整数范围会静默丢精度
  instanceRoot: string;
  dimensions: { id: number; name: string; regionDir: string; chunkCount: number; hasData: boolean }[];
  player: { x: number; y: number; z: number; dimension: number; name: string } | null;
  waypoints: { name: string; x: number; y: number; z: number; dimension: number;
               color: string; kind: string; source: 'journeymap'|'xaero'|'voxelmap' }[];
  paletteEntries: number; paletteMappedBlocks: number;
}
```

### GET /api/instance/{id}/world/tile/{key}/{dim}/{z}/{x}/{y}?ymax=N

渲染一个瓦片，返回 `image/png`（`Cache-Control: no-store`）。

| 参数 | 说明 |
|------|------|
| `key` | 必须与 `open` 时的 key 一致，否则 409 `WORLD_TILE_UNAVAILABLE`（防止切换存档后残留请求渲染出错误世界） |
| `dim` | 维度 id（0 主世界 / -1 下界 / 1 末地 / 其余为模组维度） |
| `z` | 缩放 0..4（z=0 覆盖 16×16 区块，1 像素 = 1 方块；z=4 覆盖 1 区块） |
| `x`,`y` | 瓦片坐标（可为负） |
| `ymax` | 高度切层上限，0..255。缺省或 `4294967295`（前端的「全高」哨兵值）表示全高 |

**响应头**：`X-Tile-Empty: 1` 表示该瓦片覆盖区域没有任何已生成区块（前端画棋盘格占位，与「仍在加载」区分），`0` 表示有地形。

### POST /api/instance/{id}/world/close

关闭会话并释放区块缓存。204，无响应体。

| 参数 | 类型 | 说明 |
|------|------|------|
| `key` | string，query，可选 | 只关闭该 `key` 的会话槽位。多窗口分别预览不同存档时不会误关其他窗口的会话（#233）。省略则关闭全部会话（兼容旧调用方） |

会话按 `key` 分槽（上限 4 个，LRU 淘汰；每个会话约 78 MB 区块缓存），因此多窗口同时预览不同存档互不影响。

### 前端瓦片缓存键

瓦片 URL 中的 `key` 由 `src/api/world-view.ts` 的 `worldKeyOf(savePath)` 生成：32 位回绕哈希（`Math.imul(31, h) + charCode`）后 base36 编码，前缀 `w`。它同时参与浏览器 HTTP 缓存与 `CachedTileLayer` 内存缓存的键，因此切换存档不会复用上一个世界的地图。

后端 `services/world_view/ported_tests.rs` 的 `all_saves_smoke::tile_path_carries_a_world_key` 是该算法的镜像实现（含对真实前端产出的精确值断言），两端不能各自漂移。



### 2026-09-15 更新

## 世界预览：同步上游 world-viewer（2026-09-15）

同步上游三个提交：`c9b7466`（小数 zoom 全黑修复）、`af8ec7f`（状态栏 Y/方块）、`fb12ca8`（高度范围动态适配）。

### 小数 zoom 必须取整（`_clampZoom` 覆写）

地图启用 `zoomSnap: 0.25`，滚轮缩放会停在小数 `mapZoom`（0.5 / 2.5）。Leaflet 的 `redraw()` 与 `_update()` 把 `map.getZoom()` **直接**当瓦片 zoom 用（不像 `_setView` 会先取整），`_tileZoom` 因此变成 0.5，URL 变成 `/0.5/-3/-2.png`。后端按整数解析 zoom → 400/404，前端记入 `failures` 后不再重试 → **地图全黑**；缩放一次走 `_setView`（内部取整）即恢复，所以现象是「全黑后随便缩放一次就正常」。

修复：覆写 `_setView`/`redraw`/`_update` 三条路径共用的唯一收口 `_clampZoom`，在其中 `Math.round`。保留 0.25 的平滑缩放粒度。

实测（`src/lib/world-tile-layer.ts`）：覆写后 `0.5→1`、`2.5→3`、`3.5→4`、`0.75→1`、`-0.25→0` 全为整数；原生实现同样输入原样返回小数。

### 高度范围按维度动态适配

`WorldDimensionInfo` 新增两个字段：

| 字段 | 说明 |
|------|------|
| `minY` | 该维度可能包含的最低方块 Y（含）。1.18+ 主世界为 -64 |
| `maxY` | 该维度可能包含的最高方块 Y（含）。1.20+ 主世界为 319 |

高度不在 `level.dat` 里（`min_y`/`height` 属于数据包定义），只能从区块推导：1.13+ 区块携带完整 section 列表（含空 section），极值即真实范围；1.13 之前只存非空 section（GTNH 仅 Y=0..4），无法推导，回退 0..255。两种格式用 `block_states` 是否存在区分，**不能靠 section 数量**（legacy 的 section 数同样可能大于 1）。

前端滑块绑定当前维度的 `minY..maxY`，切维度时重置高度避免越界，滑块下方显示范围。

实测：GTNH(1.7.10) 为 `0..255`，Aegis(1.20+) 为 `-64..319`。

### `ymax` 改为有符号（`i64`）

原按 `u32` 解析，`ymax=-64` 会解析失败并**静默回退到全高**，负 Y 过滤形同失效。改为 `i64` 后负高度是合法过滤值；全高哨兵仍是 `4294967295`，但解析为该维度自身的 `maxY`（不再固定 255，否则 1.20+ 世界会静默隐藏所有 Y>255 的方块）。

实测同一瓦片响应体大小：`4294967295` = `319`（91985B）> `0`（44698B）> `-64`（3125B，与上游记录一致）；`-1000` 正确钳位到 `-64`。

### 悬停探测端点

```
GET /api/instance/{id}/world/probe/{key}/{dim}/{x}/{z}?ymax=N
```

返回该世界列最顶层非空气方块：

```ts
{ y: number | null; name: string | null; id: string | null }
```

地图是 `CRS.Simple` 二维平面，方块 Y 不在平面内，前端推不出来，只能由后端用与渲染同源的列扫描（复用 `TileCache` 的区块缓存与 `top_block_ref`）给出。`ymax` 语义与瓦片协议一致。未生成区块返回全 `null`；`key` 与当前会话不符返回 409。

前端在 `mousemove` 上以 150ms 节流调用，并用递增序号丢弃过期响应（避免慢回包覆盖新结果）。

实测：`(0,0)` 在 `ymax=4294967295/70` 取到 `y=64 minecraft:sand`，`ymax=0` 取到 `y=0 minecraft:deepslate`，`ymax=-64` 取到 `y=-64 minecraft:bedrock`；未生成区块返回 `null`。

### 与上游的差异（移植适配）

上游 `probe_block` 的缓存键是 `(x>>4, z>>4)`，**不含维度**——正是本项目已修复的缺陷（见 ADR-080）。移植时使用本项目的三元组 `ChunkKey = (dim, cx, cz)`。



### 2026-09-16 更新

### 缩放控件自绘（2026-09-15）

地图原先使用 Leaflet 原生缩放控件（`zoomControl: true`）。原生控件是白色方块 + 18px 粗体等宽字符（`.leaflet-control-zoom-in/out` 用 `'Lucida Console', Monaco, monospace`），与启动器的圆角/暗色/图标风格不搭。

改为 `zoomControl: false`，用启动器组件自绘，位置与原生一致（地图左上角）：

```tsx
<div className="absolute left-3 top-3 z-[500] flex flex-col gap-1">
  <Tooltip content={t('instanceDetail.worldPreview.zoomIn')}>
    <Button size="sm" variant="outline" aria-label={...}
            disabled={zoom >= MAX_ZOOM} onClick={() => zoomBy(1)}
            className="h-7 w-7 bg-background/80 p-0 backdrop-blur">
      <Plus className="h-3.5 w-3.5" />
    </Button>
  </Tooltip>
  {/* Minus 同理，disabled={zoom <= MIN_ZOOM} */}
</div>
```

要点：

- **组件**：`Button`（`variant="outline"` + `size="sm"`）+ `Tooltip`，与启动器其它图标按钮同一套样式（`rounded-md`、`border-input`、`hover:bg-accent`、`text-muted-foreground`）。
- **图标**：`Plus`/`Minus`（lucide）。Button 的 `[&_svg]:size-4` 生效，实际 16x16，与底部「取消」按钮的图标一致。
- **半透明**：`bg-background/80` + `backdrop-blur`，避免按钮完全遮住下方瓦片。
- **边界禁用**：`zoom` 状态由 `zoomend` 事件维护（`ensureMap` 里 `setZoom(map.getZoom())` 初始化），到 `MAX_ZOOM`/`MIN_ZOOM` 时对应按钮 `disabled`。
- **步进**：`zoomBy(delta)` 用 `Math.round(map.getZoom()) + delta`，与 Leaflet `zoomDelta` 默认值 1 一致；先取整是为了兼容 `zoomSnap: 0.25` 留下的小数 zoom。

实测（Chromium + Tauri mock 注入）：原生控件节点数 `0`；两个按钮均为 `28x28`、图标 `16x16`、`rounded-md`；点击放大瓦片 URL 的 z 段 `2 → 3` 逐级递增且全为整数；到上限 `放大` 按钮 `disabled`、到下限 `缩小` 按钮 `disabled`。

### 2026-09-16 更新

## 世界预览：同步上游 world-viewer `8828130`（1.13-1.17 区块格式 + 旧版方块名配色）

同步上游 `8828130`（fix(world): 支持 1.13-1.17 区块格式与旧版方块名配色）。端点契约**无变更**，仅领域层解析与配色修复。

### 1.13–1.17 是独立于 1.18+ 的第三种区块布局

| 版本 | sections 位置 | 调色板 / 数据 | 解析入口 |
|---|---|---|---|
| ≤1.12.2 | `Level.Sections[]` | `Blocks`/`Data`/`Add` 数字 id | `parse_sections_fast` |
| 1.13–1.17 | `Level.Sections[]` | `Palette` + `BlockStates` **平级标签** | `parse_sections_fast`（新增分支） |
| 1.18+ | 根级 `sections[]` | `block_states` 复合标签 | `parse_sections_modern` |

修复前 1.13–1.17 存档被解析成空 section → 地图一片空白（实测 1.14.4/1.16.5 渲染 0 像素）。

### 两种 long 打包布局（bits 不能整除 64 时）

| 版本 | 布局 |
|---|---|
| 1.13–1.15 | 连续打包，条目可跨 long 边界 |
| 1.16+ | 补齐打包，条目不跨界 |

由 long 数组长度反推（`BlockStates::from_parts` 的 `spans`），无需读版本号：

```
per_long   = 64 / bits
padded     = ceil(4096 / per_long)
contiguous = ceil(4096 * bits / 64)
spans = (len == contiguous && len != padded)
```

bits 为 4/8 时两种布局恰好一致，故只需区分 5/6/7。

### 旧版方块名配色（LEGACY_ALIASES）

1.13 扁平化重命名了大量方块但外观未变，而内置颜色表按**现代名**建键 → 1.0–1.12.2 存档拿旧名查表全部落空、返回兜底灰 `#505050`。实测 1.8.9 地表 68% 的列落灰。

修复：`palette::LEGACY_ALIASES`（55 项，如 `minecraft:grass` → `minecraft:grass_block`）在 `vanilla_color()` 查表前解析。旧名集合在整个 1.0–1.12.2 区间固定，故一张表覆盖全部版本，无需按版本枚举。

实测覆盖（每存档 16 区块 × 4096 地表列，统计 `color_ref` 返回 `unknown` 的比例）：

| 存档 | 修复前 | 修复后 |
|---|---|---|
| 1.6.4 (`New World`) | — | 0.0% |
| 1.8.9 | 68.0% | 0.0% |
| 1.14.4 | 25.3% | 0.0% |

### 回归保护

`services/world_view/ported_tests.rs`：`mod palette_packing`（5 项，含合成数据的连续布局覆盖——本机无 1.13–1.15 存档）、`mod legacy_colors`（3 项）、`mod all_saves_smoke`（扩至 9 个存档）。

负向验证：注释掉 `legacy_alias()` 调用 → `legacy_colors` 2 项 FAILED；还原 `block_states: None` → `all_saves_smoke` FAILED（1.14.4/1.16.5 渲染 0 像素）。

### 顺带修复的本地缺陷

`palette_index` 在 `bits == 0` 且 `data.is_some()` 时执行 `64 / 0` → panic（上游同样存在）。现已提前返回 `Some(0)`。

### 2026-09-17 更新

## 世界预览：同步上游 world-viewer `4e6f71d` + `1dc33cf`（生物群系染色/水面透视 + 缓存并发优化）

同步上游两个提交。**端点路径不变**，但瓦片查询参数新增三个渲染开关。

### 瓦片 URL 新增渲染开关

```
GET /api/instance/{id}/world/tile/{key}/{dim}/{z}/{x}/{y}?ymax=N&water=1&shade=1&alt=1
```

| 参数 | 类型 | 效果 | 缺省 |
|---|---|---|---|
| `water` | 0\|1 | 透视水面（扫描到水底并按深度混色） | 开 |
| `shade` | 0\|1 | 地形浮雕着色 | 开 |
| `alt` | 0\|1 | 高度明暗项（`shade` 的子项） | 开 |

三个开关均**缺省为开**，因此不带它们的旧 URL 行为不变。

### 生物群系染色（真实 biome，非固定平原绿）

原先草/叶一律乘固定平原绿，全图一个色。现按真实 biome 查表：

| 存档版本 | biome 来源 | 索引方式 |
|---|---|---|
| 1.18+ | 每个 section 的 `biomes`（palette + packed data） | 4×4×4 格：`(y>>2)*16 + (z>>2)*4 + (x>>2)` |
| 1.15–1.17 | `Level.Biomes` IntArray，1024 项 | 同上 |
| 1.7–1.14 | `Level.Biomes` ByteArray，256 项 | 每列 `z*16 + x` |

数据表 `biome_tints.rs`：79 条数字 id + 67 条命名空间 biome。

**两条染色公式（易错点）**——调色板对不同方块存的颜色性质不同：

| 调色板颜色 | 判定 | 公式 |
|---|---|---|
| 灰色（草、树叶等原版未染色纹理） | `max-min <= 24` | `(base * tint) >> 8`（原版公式） |
| 已着色（水 `#2e43f4`、芦苇、模组树叶） | 否 | 相对平原基准的比例缩放，保留亮度只换色相 |

若对已着色方块也直接乘 tint，会被二次压暗（水变近黑）。这是除 ADR-001 之外新增的一条契约。

实测（GTNH 同瓦片 dim0 z0 x-2 y-2）：

| 指标 | 数值 |
|---|---|
| 水下像素色数（开水面透视） | 139 |
| 水下像素色数（关） | 16 |
| 水下蓝色通道均值（开/关） | 181.2 / 238.8 |
| 水列解析出水底 | 2179 / 2179（100%） |
| 实测草方块出现的群系数 | 3（色值各不相同） |

### 性能：缓存与并发（实测视口渲染 332ms → 164ms，2.0x）

| 项 | 改动 |
|---|---|
| region IO | 缓存文件句柄与 8KB header，改用位置读（pread）使句柄可跨线程共享。原先每 chunk 重开文件，一个 z=0 瓦片 open 324 次 |
| 淘汰策略 | 「随机踢 25%」→ LRU，并修掉 O(n²) 的逐条最小值扫描（改为每批排序一次） |
| 并发 | chunk 以 `Arc<ChunkData>` 交出，锁只保护 map，几十毫秒的 surface 扫描移出锁 |
| 容量 | 4096 → 8192（根因是容量而非淘汰策略：一个 z=0 视口需约 6500 chunk） |
| 前端 | `CachedTileLayer` bitmap 缓存加上限 512，此前无上限 |

本机实测（`perf_*` 测试）：

```
A) old: open+header/chunk:  21.8 ms  (0.067 ms/chunk)
B) new: cached handle     :  13.5 ms  (0.042 ms/chunk)   => 省 38%
byte-identical chunks     : 256

cap   4096 ( 39 MB)  hit 17%  evict 60416
cap   8192 ( 78 MB)  hit 53%  evict 33792
cap  12288 (116 MB)  hit 71%  evict 21504

per chunk: 9.7 KiB
mismatching renders: 0 / 24   (8 线程 × 3 轮，容量 64 的极端压力下仍字节一致)
```

### 本项目相对上游的适配

`WorldViewService.tile()` 原先把**整个 session 锁**跨 `render_tile` 持有，比上游的 cache 锁更粗，串行化问题同样存在（上游实测 6 并发仅 0.94x）。移植时一并收窄：`WorldSession.cache` 改 `Arc<TileCache>`，只在取 `region_dir`/`ymax` 那一段持锁。

另沿用本项目在 ADR-080 已修的 `ChunkKey = (dim, cx, cz)`（上游是二元组）。

### 回归保护

`services/world_view/ported_tests.rs` 新增 5 个 mod：`water_and_biomes`（7 项）、`perf_concurrency`（2 项）、`perf_region_io`（2 项）、`perf_chunk_memory`（1 项）、`perf_sweep`（1 项）；`biome.rs` 内置 7 项单测。

负向验证（三次，均已还原）：

1. `needs_tint` 阈值 24 → 255 → `biome::tests::already_coloured_blocks_are_left_alone` FAILED
2. 关掉 shade 的水面混合 → `water_toggle_changes_the_render` FAILED
3. 读 raw 时偏移量去掉 `+5` → `cached_reader_matches_original_bytes` FAILED

测试总数 182 → **203**（全绿）。


### 2026-09-17 更新

### 渲染开关的 UI 实现

三个开关（`water`/`shade`/`alt`）在侧栏「渲染」区使用 **plugin-ui 的 `Switch` 组件**（`src/components/ui` 导出），而非原生 `<input type="checkbox">`——启动器 UI 规范统一用 Switch 表达布尔开关。

| 项 | 实现 |
|---|---|
| 组件 | `Switch`（radix `SwitchPrimitive`，`role="switch"`） |
| 布局 | `flex items-center justify-between gap-2` + `text-xs`，标签左、开关右；与相邻「高度切层」section 的 `p-3` + `border-b` 风格一致 |
| 事件 | `onCheckedChange`（radix 语义，非 `onChange`） |
| 无障碍 | 每个 Switch 带 `aria-label`（同标签文案） |
| 联动 | `altitude` 是 `shading` 的子项：`shading` 关闭时 `altitude` 的 Switch `disabled`，其所在行 `opacity-50` |

> 不复用 `SettingRow`：该组件为全宽 Settings 页设计（`px-4 py-3` + `glass-surface` 卡片），塞进 240px（`w-60`）侧栏过重且与相邻 section 风格冲突。

**开关变化不新增失效逻辑**：三个开关都写进瓦片 URL，`CachedTileLayer` 的模板比较会自动清缓存重绘。



### 2026-10-04 更新
### POST `/api/plugins/install-url`

从 URL 下载 `.qplugin` 包并安装（issue #127 深链快捷安装）。

```json
{ "url": "https://example.com/plugin.qplugin" }
```

Query：`allowUnsigned=true` 时跳过强制签名校验（前端风险确认后传；缺省要求有效签名，与 `/plugins/upload` 同口径）。

**校验与限制：**

- 仅接受 `http` / `https`；主机经 DNS 解析后逐 IP 拒绝内网与保留地址（复用 `/plugins/proxy` 的 `validate_target`）。
- 下载体积上限 64 MiB（`INSTALL_URL_MAX_BYTES`），超限返回 400 `INSTALL_URL_TOO_LARGE`。
- 下载失败/非 2xx 返回 502 `UPSTREAM_ERROR`。

**响应：** 与 `GET /api/plugins` 列表同构的 `PluginInfo`。

**消费方：** 深链 `qomicex-launcher://install/plugin?url=…`（前端 `installPluginFromUrl` → `src/components/DeepLinkHandler.tsx`）。



### 2026-10-04 更新（PR #172 审计修复 + PR #173 证书校验修复）

`POST /api/plugins/install-url` 的**三处**安全加固 + 一个新错误码：

**1. 不跟随 HTTP 重定向**（`plugin_download_client`，`state.rs`）

原实现用共享 `http_client`（reqwest 默认最多跟随 10 跳）。`validate_target` 只校验**初始主机**，跟随后的目标不重校验 → 公网 URL 可 302 到 `127.0.0.1` 绕过 SSRF 防护。现改用专用 `plugin_download_client`，`redirect(Policy::none())`，UA / 60s 超时 / 代理沿用共享设置。

代价与依据：官方分发实测不依赖重定向（`cdn.qomicex.top/plugins/...` 用 `redirect=manual` 取是 **200 直出、无 Location**），故直接禁用而非逐跳重校验。

新增错误码：**400 `INSTALL_URL_REDIRECT_NOT_ALLOWED`**（响应为 3xx 时返回，提示「出于安全考虑不跟随，请提供直链」）。

**2. 下载改为流式边收边判**

原实现 `resp.bytes()` 先整包读进内存再检查大小：响应无 `Content-Length`（chunked）时，60 秒超时内可累积远超 64 MiB 的内存。现改为 `bytes_stream()` 逐块累加，累加值一旦越过 `INSTALL_URL_MAX_BYTES` 立即返回 400 `INSTALL_URL_TOO_LARGE`。`Content-Length` 头部预检保留为快速路径。

**3. 该客户端刻意不继承 `ignore_ssl_cert`**（PR #173 补修）

`danger_accept_invalid_certs` 会让 TLS 校验完全失效，而这个端点下载的是**马上要被当成代码安装的 `.qplugin`** —— 继承用户的「忽略 SSL」设置（本意是给自签名/内网镜像放行）等于允许中间人替换正在安装的插件，与本端点其余防护（SSRF 校验 / 禁重定向 / 体积上限）自相矛盾。**代理与 `no_proxy` 仍然继承**（不降低安全边界，且不继承会破坏企业内网环境）。

官方分发（`cdn.qomicex.top`）用有效证书，正常路径不受影响；确需自签名源的场景应走「本地上传」，那条路用户能看到实际文件。

> 该条同时是 CodeQL `rust/disabled-certificate-check`（severity **high**）的修复：该规则对 PR 变更行报警，先前 `danger_accept_invalid_certs` 出现在新增行上即被标记。**注意**：查 CodeQL 告警时必须显式传 `ref=refs/pull/<N>/merge` —— 该 API 不加 `ref=` 时只返回默认分支告警，曾因此误判过一次「无新告警」。

**验证证据**（本机真实后端 + 临时 `QOMICEX_HOME`，`:5099` / `:5096`）：

| 用例 | 修复前 | 修复后 |
| :--- | :--- | :--- |
| `http://github.com/a.qplugin`（301） | 502 `UPSTREAM_ERROR`（跟到 github 后 406，**证明跳转确实发生**） | **400 `INSTALL_URL_REDIRECT_NOT_ALLOWED`** |
| 官方包 `cdn.qomicex.top/.../1.0.0.qplugin` | 200 | **200**（流式路径走通，安装落盘；**不继承 ignore_ssl 后仍 200**，证书校验未破坏正常路径） |
| 无 `Content-Length` + 上限压至 1 KiB（抽掉头部预检的探针） | — | **400 `INSTALL_URL_TOO_LARGE`**（拦截来自逐块累加本身） |
| 回环 `http://127.0.0.1:1/…` | 400 `PROXY_PRIVATE_ADDRESS` | 400 `PROXY_PRIVATE_ADDRESS`（回归不变） |



### 2026-10-11 更新
### GET `/api/connector/nat-type`

检测本机 NAT 映射行为（STUN，RFC 5780 映射行为测试；结果缓存 5 分钟）。后端在**同一个本地 UDP socket** 上向多台候选 STUN 服务器并发发起 binding 请求，比较各目标返回的映射端口/地址是否一致来判定映射行为。

实现要点：

- 候选主机名**并行解析且只取 IPv4**：socket 绑定 IPv4，双栈主机名若首个解析地址为 IPv6，直接按主机名发送会在该 socket 上失败、白白跳过可用服务器。DNS 解析与请求收发**共用同一 3s 预算**。
- 缓存写入带**单调探测序号**：并发探测乱序完成时只有序号更大的结果可写入，避免较早的探测覆盖较新的结果并重置 5 分钟生命周期。

**响应：** `NatTypeResult`

| 字段 | 类型 | 说明 |
|:---|:---|:---|
| `type` | `"cone" \| "symmetric" \| "blocked" \| "unknown"` | 类型判定（见下表） |
| `reason` | `NatReason` | 判定依据/失败原因，**结构化** `{ code, ...参数 }`，由前端按当前语言翻译 |
| `publicIp` | `string \| null` | 探测到的本机公网映射 IP；未探测到为 `null` |
| `publicPort` | `int \| null` | 探测到的本机公网映射端口；未探测到为 `null` |

**`type` 判定语义：**

| 值 | 判定条件 | 含义 |
|:---|:---|:---|
| `cone` | 所有响应的映射端口/地址一致（端点无关映射） | 锥形类，打洞成功率高 |
| `symmetric` | 映射端口随目标变化（地址相关/地址端口相关映射） | 对称 NAT，打洞困难 |
| `blocked` | 全部候选服务器解析失败、发送失败或无响应 | 无法完成探测 |
| `unknown` | 仅 1 台服务器响应，不足以比较 | 映射行为未知 |

**`reason` 结构化 code：**

| code | 参数 | 含义 |
|:---|:---|:---|
| `endpointIndependentMapping` | `servers`, `port` | 端点无关映射 |
| `addressDependentMapping` | `servers`, `port` | 地址相关映射 |
| `addressAndPortDependentMapping` | `servers` | 地址端口相关映射（对称 NAT） |
| `singleServerResponded` | `servers`, `responded` | 仅部分服务器响应，不足以判定 |
| `noServerResponded` | `servers` | 全部无响应 |
| `noServerResolvable` | `servers` | 全部无法解析 |
| `resolveTimeout` | `servers` | 解析超时 |
| `udpBindFailed` | `error` | 本地 UDP 绑定失败 |
| `probeSendFailed` | `servers` | 全部发送失败 |

**响应示例：**

```json
{
  "type": "cone",
  "reason": { "code": "endpointIndependentMapping", "servers": 6, "port": 29192 },
  "publicIp": "182.107.142.140",
  "publicPort": 29192
}
```

**已知限制：** RFC 3489 的 filtering 测试（进一步区分完全锥形/受限锥形/端口受限锥形）依赖服务器支持 `CHANGE-REQUEST` 属性。实测扫描 30 台公共 STUN 服务器、15 台可达，**无一支持**该属性，故 filtering 无法判定，本端点只返回映射行为结论。`blocked` 表示探测未获响应，不等同于「UDP 被防火墙阻断」——`reason.code` 用于区分具体原因。

---


### 2026-10-22 更新
### 分发受限文件补全（issue #291）

CurseForge 的作者可以关闭 Project Distribution Toggle。开关关闭后，API 仍返回项目与文件元数据，但 `downloadUrl` 变为 `null`——这是**作者的明确拒绝**，不是接口故障。换 API Key、拼 CDN 直链、特殊 Token 均无效且违反第三方 API 条款，因此启动器不做任何绕过，改为登记阻塞清单并由用户手动补全。

判定逻辑集中在纯函数 `services::modpack_blocked::blocked_from_batch`（`null` 与空串同等对待），首次安装（`endpoints/modpack.rs` 的 CF 分支）与原地更新（`endpoints/modpack_update.rs`）共用。

**落盘位置：** `{gameDir}/versions/{instanceName}/.qomicex/blocked-mods.json`。与 `modpack-manifest.json` 同目录——实例改名走整目录 `rename`，清单一并搬走。清单为空时**删除文件**而非保留 `items: []`，避免 UI 误报。

**进度字段：** `InstallProgress.blockedFiles`（与 `failedFiles` 分开：它不是下载失败，而是已知且可操作的阻塞）。安装产物已落盘，但只要有阻塞条目，任务状态就停在非终态的 `awaiting-files`，下载中心显示「待补全」，由用户手动补齐后才转 `completed`；补全前更新/修复会返回 `MISSING_MODS_PENDING`，避免覆盖等待态。

#### GET `/api/modpack/blocked/{instanceId}`

读取实例的待补全清单。读取时顺带核对 `mods/`：用户直接把 jar 放进目录也算补上（有 `sha1` 的必须哈希一致），剔除后回写清单；清单清空时把等待态任务转 `completed`。

**响应：** `BlockedModList`

```json
{
  "schemaVersion": 1,
  "items": [
    {
      "projectId": 1654570,
      "fileId": 9274793,
      "fileName": "mmcr-neoforge-mc1.21.1-0.1.3.jar",
      "sha1": "86674eebcc8a20286dfdaaa1e3c21fd668500847",
      "fileLength": 5102525,
      "pageUrl": "https://www.curseforge.com/projects/1654570",
      "filePageUrl": "https://www.curseforge.com/minecraft/mc-mods/modular-machinery-community-refoxed/files/9274793"
    }
  ]
}
```

清单为空时返回 `items: []`，下载中心据此把任务卡转完成。

**错误码：** `INSTANCE_NOT_FOUND`(404)

> `pageUrl` 用 `https://www.curseforge.com/projects/{projectId}`：实测该形式 302 到 slug 页（HTTP 200），而 `projects/{id}/files/{fileId}` 是 404。

> `filePageUrl`（issue #301，可选）：精确到该文件版本的下载页，由项目的 `links.websiteUrl` 拼 `/files/{fileId}` 得到，形如 `https://www.curseforge.com/minecraft/mc-mods/{slug}/files/{fileId}`（实测 HTTP 200 且落到对应 File ID）。它是**尽力而为**的展示字段：需要调用 `POST /v1/mods` 解析项目网站地址（100 条一批、单次超时 10 s、结果进程内缓存），解析失败或未配置 CurseForge API Key 时**整个字段缺失**，前端退回 `pageUrl`。该字段不写回 `.qomicex/blocked-mods.json`，`schemaVersion` 不变，旧 sidecar 照常读取。三个返回 `BlockedModList` 的端点（GET 与两个 submit）都会带上它，`DELETE` 返回空清单。`scan-downloads` 同样带上它。

#### POST `/api/modpack/blocked/{instanceId}/submit`

拖入补全：一次可提交多个文件，前端不知道哪个文件对应哪条清单，由后端按清单 `sha1` 匹配；仅对无哈希的旧条目退回文件名匹配，匹配不到直接拒绝。

**请求体：** 同下方 `{ "path": "..." }`。

**行为：** 计算源文件 SHA-1 → 匹配条目 → 校验并复制到 `mods/` → 返回剩余条目。

**错误码：** 同下方，另有 `BLOCKED_UPLOAD_UNMATCHED`(400 文件无法对应到任何待补条目)

#### POST `/api/modpack/blocked/{instanceId}/submit/{fileId}`

登记用户手动下载的 jar。`fileId` 走**路径**而非表单字段：前端用 `plugin-dialog` 选文件拿到的就是绝对路径，读进内存再重传一遍纯属浪费（重型 mod 可达数百 MB），与既有 `/modpack/parse-path` 同一思路。

**请求体：**

```json
{ "path": "C:/Users/me/Downloads/mmcr-neoforge-mc1.21.1-0.1.3.jar" }
```

**行为：** 按 `fileId` 找清单条目 → 用条目 `sha1` 校验 → 通过后复制到 `mods/`（隔离实例为 `versions/{name}/mods/`）并从清单移除 → 返回剩余条目；清单清空时把等待态任务转 `completed`。

- 校验失败**不落盘、不清清单**，返回 `BLOCKED_UPLOAD_REJECTED`(400)，错误消息含期望与实际 SHA-1。
- 条目无 `sha1`（旧接口/字段被裁）时只做文件名检查并放行。
- **源文件不删除、不移动**：那是用户自己的下载，可能还有别的实例要用。
- 文件名经 `is_safe_rel_path` 校验，拒绝 `../`、`a/b`、盘符与 UNC（zip-slip 防护）。

**响应：** `BlockedModList`（补全后的剩余清单，前端直接用它刷新）

**错误码：** `INSTANCE_NOT_FOUND`(404)、`BLOCKED_UPLOAD_FILE_NOT_FOUND`(400 路径不存在)、`BLOCKED_UPLOAD_TOO_LARGE`(400 超 512 MiB)、`BLOCKED_ENTRY_NOT_FOUND`(404 条目已被补全或实例已更新)、`BLOCKED_UPLOAD_REJECTED`(400 校验失败或文件名非法)

#### POST `/api/modpack/blocked/{instanceId}/scan-downloads`

从系统下载文件夹补全（ADR-133）。用户更习惯在浏览器里直接下载，回来后还要自己找文件、逐条选择；本端点扫描 `dirs::download_dir()` 下的 `.jar` / `.litemod`，按 `sha1` 匹配清单条目，仅对无哈希的旧条目退回文件名匹配，命中的复制进 `mods/` 并从清单移除。

**请求体：** 无。

**行为：**

- 候选上限 200 个文件、单个不超过 512 MiB，按修改时间倒序优先算新下载的文件；超出上限只是少扫，不报错。
- 源文件**不删除、不移动**，与手动补全一致。
- 没有命中时返回的是**复查 `mods/` 之后**的剩余清单（用户已直接放入目录的文件同样会被剔除）；调用方不应以「请求前后长度是否变化」判断下载目录是否命中。

**响应：** `BlockedModList`（补全后的剩余清单）

**错误码：** `INSTANCE_NOT_FOUND`(404)、`DOWNLOAD_DIR_NOT_FOUND`(400 系统下载目录无法解析)、`BLOCKED_UPLOAD_REJECTED`(400 命中文件校验失败)

> 前端「应用内下载」不经过本端点：独立 webview 窗口打开精确文件页，用户在页面点 Download 后由 Tauri 的 `on_download` 捕获 CDN 地址并回传，再走下面的 `/fetch`。

#### POST `/api/modpack/blocked/{instanceId}/fetch`

由启动器下载受限文件（ADR-133）。CF 的下载确认页倒计时结束后用 `mode:"cors", credentials:"omit"` 的 fetch 取 CDN 文件；在 WebView2 里这条链路只触发 `on_download` 的 `Requested`，既不落盘也不回调完成。小窗捕获到地址后取消浏览器下载并调用本端点。

**请求体：**

```json
{ "fileId": 7107048, "url": "https://mediafilez.forgecdn.net/files/7107/48/xxx.jar" }
```

- `url` 只允许 `https://*.forgecdn.net`（地址来自页面，不校验等于开放任意 URL 下载面），否则 `BLOCKED_FETCH_URL_REJECTED`(400)。
- 流式下载到 `{gameDir}/temp`，复用 `accept_blocked_file` 做 SHA-1 校验与落盘，临时文件随后删除。
- 下载期间进度写入进程内快照，供下面的 `progress` 端点轮询。

**响应：** `BlockedModList`（补全后的剩余清单）

**错误码：** `INSTANCE_NOT_FOUND`(404)、`BLOCKED_ENTRY_NOT_FOUND`(404)、`BLOCKED_FETCH_URL_INVALID`(400 地址无法解析)、`BLOCKED_FETCH_URL_REJECTED`(400 非 `*.forgecdn.net`)、`BLOCKED_FETCH_NO_SHA1`(400 条目缺校验值，需手动导入)、`BLOCKED_FETCH_BUSY`(409 该文件已在下载中)、`BLOCKED_FETCH_ORIGIN_REJECTED`(403 非本机来源)、`BLOCKED_UPLOAD_REJECTED`(400 落盘校验失败)、`UPSTREAM_ERROR`(502 CDN 非成功状态或下载流读取失败)、`INTERNAL_ERROR`(500 本地临时目录创建失败)

#### GET `/api/modpack/blocked/{instanceId}/fetch/{fileId}/progress`

应用内下载进度（前端每 400ms 轮询）。下载结束后保留最后一份快照。

```json
{ "downloaded": 1048576, "total": 5102525, "done": false, "error": null }
```

`total` 未知时缺省；`done=true` 表示已落盘；`error` 非空表示失败原因。

#### DELETE `/api/modpack/blocked/{instanceId}`

放弃补全：清空清单并把等待态任务转 `cancelled`。实例保留（缺文件仍能启动，只是依赖它们的模组会在游戏内报错）。

**响应：** `BlockedModList`（空清单）

**错误码：** `INSTANCE_NOT_FOUND`(404)

> **原地更新的额外过滤**：目标版本分发受限的文件，若实例里已有同名文件则**不计入**阻塞清单——更新只差这一版文件时用户手头那个照样能跑，报出来只会让人以为实例坏了。

#### DELETE `/api/modpack/staging`

丢弃失败安装留下的暂存文件（ADR-124）。

在线整合包安装失败时，版本隔离目录会被移入 `{gameDir}/.qml-install-staging/{key}/payload`，只删除实例记录；重试同一 `source/project/version` 时搬回并跳过已完整的文件。用户在下载中心移除失败任务即不再重试，前端调用本端点删除暂存，下次安装从头下载。

**查询参数：** `gameDir`（绝对路径或相对启动器基础目录）、`source`、`projectId`、`versionId`（与安装请求一致，用于生成暂存键）。坐标均为可选字段，缺失时按「没有可删条目」处理。

**响应：**

```json
{ "dropped": true }
```

坐标不完整（缺少 `gameDir` / `projectId` / `versionId`）、暂存不存在，或条目内记录的坐标与查询不一致时返回 `{ "dropped": false }`，不视为错误。

**错误码：** `STAGING_ORIGIN_REJECTED`(403 非本机来源)、`INTERNAL_ERROR`(500 目录删除失败)

> 来源校验：后端监听 `127.0.0.1` 且 CORS 放行任意来源，本端点额外要求 `Origin` 为本机地址或 Tauri 自定义协议，否则 403。跨站页面无法借浏览器请求删掉用户的续传文件；不带 `Origin` 的命令行调用不受限制。

> 暂存条目同时受 7 天 TTL 约束：每次发起整合包安装时会顺手清理过期条目。

---




### 2026-11-05 更新

---

## 实例自动内存推荐（issue #319）

### GET `/api/instance/{id}/memory-recommendation`

按实例当前模组数与系统内存计算推荐最大堆内存。模组数统计 `mods/` 下的 `.jar` / `.zip` / `.litemod` 及其 `.disabled` 变体。

**响应：**
```json
{
  "recommendedMb": 13056,
  "modCount": 300,
  "modpack": true,
  "ceilingMb": 16384,
  "javaMajorVersion": 17,
  "supportedGcs": ["auto", "g1", "zgc", "parallel", "serial"]
}
```

计算规则（`M` = 模组数，`p` = 是否整合包）：

- `desired = 1792 + 24M + 0.04M² + 512p`
- 参考内存 `R = 总内存`
- 分档比例 `f(R)`：`R < 8192` → 0.55；`< 16384` → 0.65；`< 32768` → 0.70；否则 0.75
- `ceiling = min(max(1024, f(R) * R), 绝对上限)`，绝对上限标准模式 16384，实例开启专家模式后 `min(0.75 * 总内存, 32768)`
- `result = max(min(round256(min(max(desired, 2048), ceiling)), floor(ceiling / 256) * 256), 1024)`
- `ceiling < 2048` 时结果允许低于 2048，但不会低于 1024

实例字段：

- `memoryMode`：缺失/null 与 `"auto"` 表示启动前按上述规则重算；`"custom"` 表示使用用户填写的 `maxMemory`（前端上限为总内存，不受推荐 `ceiling` 限制）。
- `memoryExpertMode`：只放宽推荐封顶，`true` 时封顶为 `min(0.75 * 总内存, 32768)`。
- `gc`：`auto`（默认）/ `g1` / `zgc` / `parallel` / `serial` / `cms`。`supportedGcs` 按版本 JSON 链声明的 Java 大版本过滤（CMS 仅 Java 8，ZGC 需 Java 15+）；启动时再按运行时实际版本校验，不兼容回退 G1；用户 `jvmArgs` 自带 `-XX:+Use*GC` 时以其为准。

以上字段随实例写入 `qomicex.json`。



### 2026-11-20 更新
### 日志导出压缩说明

`GET /api/logs/export` 与 `POST /api/logs/export-to` 均输出 gzip 数据：

- `GET /api/logs/export` 响应 `Content-Type: application/gzip`，`Content-Disposition` 文件名为 `<原文件名>.gz`。
- `POST /api/logs/export-to` 把 gzip 数据流式写入 `dest`，`dest` 应以 `.gz` 结尾。



### 2026-11-20 更新
### GET `/api/resources/resolve?source=&slug=&category=&gameVersion=&loader=`

按平台 slug 精确解析单个工程（issue #373，「下载前置」使用）。`source` 支持 `modrinth` / `curseforge`（Modrinth 走 `/v2/project/{slug}`，CurseForge 走 `slug=` 查询）。

- 命中：返回 `{ source, id, slug, title }`，供前端直接跳工程详情。
- 未命中：返回 `null`。
- 给了 `gameVersion` / `loader` 时，要求该工程至少有一个匹配版本，否则按未命中处理。



### 2026-11-29 更新
### 皮肤库与在线目录（issue #407）

**路由前缀：** `/api/skin`（与上方 Skin 端点同前缀）

皮肤库存放于 `{BaseDir}/QML/skins/library/{id}.png` + `{id}.json`，每项独立文件，无全局索引。仅接受 64×64、64×32、128×128、128×64 的 PNG，单张上限 2 MiB；`{id}` 仅允许字母数字（1–32 位），用于阻止路径穿越。

#### GET `/api/skin/library`

列出本地皮肤库，按 `createdAt` 降序。

**响应体：** `LibrarySkin[]`

```json
[{ "id": "1930a1b2c3", "name": "Steve", "model": "classic", "source": "local", "createdAt": 1795932000000 }]
```

#### POST `/api/skin/library?name={name}&model={classic|slim}`

multipart 上传 PNG（字段名 `file`）入库。**响应体：** `LibrarySkin`

#### POST `/api/skin/library/import`

```json
{ "url": "https://textures.minecraft.net/texture/<hash>", "name": "可选", "model": "classic" }
```

仅允许 http/https，拒绝 localhost / 回环 / 私网字面量主机；下载上限 2 MiB。**响应体：** `LibrarySkin`

#### POST `/api/skin/library/from-player`

```json
{ "query": "Notch" }
```

按正版昵称或 UUID 解析 Mojang 档案并下载官方皮肤入库。**响应体：** `LibrarySkin`

#### PUT `/api/skin/library/{id}`

```json
{ "name": "新名称", "model": "slim" }
```

重命名 / 改手臂模型。**响应体：** 更新后的 `LibrarySkin`

#### DELETE `/api/skin/library/{id}`

删除该皮肤（同时删除 png 与 json）。**响应体：** `{ "message": "..." }`

#### GET `/api/skin/library/{id}/texture`

返回 `image/png` 原图，用于预览与应用。

#### GET `/api/skin/lookup?query={name|uuid}`

查询正版玩家官方皮肤（昵称或 UUID），供前端预览。

**响应体：**

```json
{ "uuid": "069a79f444e94726a5befca90e38aaf5", "name": "Notch", "model": "classic", "skinUrl": "http://textures.minecraft.net/texture/<hash>" }
```

#### GET `/api/skin/catalog?source={skinmc|mineskin|littleskin|mczwlt}&sort={latest|popular|random|today}&tag={slug}&keyword={kw}&page={n}&after={cursor}`

在线皮肤目录。`source` 默认 `skinmc`。

- `page`：`skinmc` / `littleskin` / `mczwlt` 生效，范围 1–500；`mineskin` 用 `after` 游标。
- `sort`：`skinmc` 支持 `latest|popular|random|today`；`littleskin` 仅 `latest`（映射 `time`）与 `popular`（映射 `likes`），其余回落 `time`；`mineskin` / `mczwlt` 忽略。
- `tag`：仅 `skinmc`，仅允许 `[a-z0-9-]`（≤40 字符）。
- `keyword`：仅 `littleskin` / `mczwlt`，≤60 字符，后端负责 URL 编码。
- `after`：仅 `mineskin` 游标。

**响应体：**

```json
{
  "source": "skinmc",
  "items": [{ "source": "skinmc", "id": "6bacbc4f-38c4-465c-a1d3-7e126a7d314a", "name": "ProxyF0xy", "model": "classic" }],
  "next": "2",
  "fallback": false
}
```

SkinMC 请求失败时自动切换到 MineSkin：此时 `source` 为 `mineskin`、`fallback` 为 `true`、`next` 为 MineSkin 游标。目录页缓存 5 分钟。

#### GET `/api/skin/catalog/texture?source={source}&id={id}`

代理返回目录皮肤原图（`image/png`，缓存 1 小时），规避前端跨域/混合内容。SkinMC 的 `id` 为皮肤 UUID，MineSkin 的 `id` 为 64 位纹理哈希。



### 2026-11-29 更新
### POST `/api/skin/library/sync-accounts`

把账户列表里所有账户当前使用的皮肤导入皮肤库（issue #407）。

- 逐账户解析：本地覆盖皮肤优先，其次 Microsoft / Yggdrasil 官方档案；Offline 账户没有本地或远端皮肤时跳过。
- 按贴图内容哈希（sha256 前 16 字节）去重：已在库中的皮肤不会重复创建，重复调用返回 `added: 0`；同一皮肤反复导入也复用同一条目。
- 单个账户失败（无皮肤、下载失败、尺寸不合法）只跳过该账户，不影响整体同步。

**响应体：**

```json
{
  "added": 1,
  "items": [
    {
      "id": "1a226186b56",
      "name": "SkinTester",
      "model": "classic",
      "source": "account:SkinTester",
      "createdAt": 1795935464278,
      "hash": "b11c8cb56153c4c344c970093b346439"
    }
  ]
}
```

库条目新增 `hash` 字段；旧条目首次读取时自动补算并写回。



### 2026-11-29 更新
### 2026-11-29 更新（在线皮肤来源扩展）

`GET /api/skin/catalog` 新增 `source=littleskin|mczwlt` 与 `keyword` 参数（issue #407）。

| source | 列表 / 搜索上游 | 贴图解析 |
|:--|:--|:--|
| `littleskin` | `https://littleskin.cn/skinlib/list?filter=skin&sort={time\|likes}&keyword={kw}&page={n}` | `/texture/{tid}` 取 `hash` → `/textures/{hash}` |
| `mczwlt` | `https://www.mczwlt.net/api/hub/search/resource?limit=20&page={n}&type=67890843334c577af0ad3e08&query={kw}` | `/api/hub/skin/{id}/download`（302 → PNG） |

- `keyword`：最长 60 字符，仅 `littleskin` / `mczwlt` 生效；后端用 reqwest 的 query 构建请求，关键词自动百分号编码（中文同理）。
- `sort`：`littleskin` 的 `latest` → `time`、`popular` → `likes`，其余回落 `time`；`mczwlt` 无排序参数。
- 模型映射：上游 `alex` → `slim`，其余（`steve` 等）→ `classic`。
- 贴图代理 `GET /api/skin/catalog/texture?source=littleskin|mczwlt&id=...` 返回 `image/png`；`littleskin` 的 tid → hash 结果缓存 1 小时。
- `POST /api/skin/library/from-catalog` 同样支持这两个 `source`。



### 2026-11-29 更新
### 2026-11-29 更新（皮肤库去重说明）

皮肤库按贴图内容哈希（sha256 前 16 字节）去重，**去重键不包含手臂模型**：同一 PNG 以 `classic` / `slim` 重复导入会复用已有条目，已有条目的模型保持不变，新请求的模型被忽略。需要改模型请调用 `PUT /api/skin/library/{id}`。



### 2026-11-29 新增

#### 配置与存档云同步 `/api/sync/*`（issue #403）

设计见 ADR-143。首期只提供 `local` 与 `webdav` 两类同步目标，可并存多个，顺序由用户配置。
凭据机器绑定加密后单独落盘（`data/sync-providers.dat`），**响应里永远没有明文**。

| 方法 | 路径 | 说明 |
|---|---|---|
| GET | `/sync/providers` | 目标列表（凭据只给掩码 + `hasSecret`）；同时返回支持的 `kinds` |
| POST | `/sync/providers` | 新建。`kind` 决定需要 `path`（local）还是 `url`（webdav） |
| PUT | `/sync/providers/{id}` | 修改。**类型不可变更**（`SYNC_KIND_IMMUTABLE`），需换类型请重建 |
| DELETE | `/sync/providers/{id}` | 删除目标，同时清掉其凭据与同步基线（云端快照不删） |
| POST | `/sync/providers/{id}/test` | 连通性（local 做真实读写探测；webdav 用 `PROPFIND Depth: 0`） |
| GET | `/sync/config` | 目标 + 计划 + 每实例存档开关 + 方向 |
| PUT | `/sync/config` | 改 `schedule` / `instances` / `direction` / 目标 `order` |
| POST | `/sync/run` | 启动同步，返回 `taskIds[]`（多目标逐个跑；已有任务在跑返回 409 `SYNC_BUSY`） |
| GET | `/sync/run/{taskId}` | 任务快照：`stage` / `percent` / `currentFile` / `conflicts` / `actions` |
| POST | `/sync/run/{taskId}/cancel` | 取消 |
| GET | `/sync/snapshots?providerId=` | 该目标的历史快照（来自远端 `index.json`） |
| POST | `/sync/conflicts` | **预检**：只读到比较完成就返回，不写本机也不上传 |
| POST | `/sync/restore` | 按快照恢复；写入前自动备份、失败回滚 |
| GET | `/sync/history` | 各目标最近一次成功同步时间与条目数 |

`POST /sync/run` 请求体：

```json
{
  "providerIds": ["..."],        // 省略 = 全部已启用目标
  "direction": "twoWay",         // twoWay | pushOnly | pullOnly
  "includeSaves": true,          // 还要受每实例开关约束
  "onlyWhenChanged": true,       // 默认 true：内容没变就跳过上传
  "resolutions": [               // 有冲突时必需，否则任务以 conflict 结束
    { "unit": "saves/<instanceId>", "choice": "local" }
  ],
  "auto": false                  // true = 自动快照（参与保留轮转）
}
```

任务 `status`：`running` / `completed` / `conflict` / `cancelled` / `failed`。

冲突单位（`unit`）的粒度：配置文件 = 该文件路径；存档 = `saves/<instanceId>`
（一个实例的整份存档必须整体裁决，混搭会产出打不开的世界）。`choice` 取值
`local` / `remote` / `both`（`both` 仅存档，云端版本落到旁边的
`saves (云端 <时间戳>)` 目录，不覆盖本机）。

**同步包里不含**：本机绝对路径（`gameDir` / `defaultJavaPath` / `customJavaRuntimes` /
`directories` / `backgroundImage` / `fontFamily`）、本机网络与凭据
（`proxyHost` / `ignoreSslCert` / `bingApiKey`）、安装态标记
（`initialized` / `downloadTimeoutMigrated`）、实例账号令牌与图标 base64。

### 2026-12-05 更新

#### 翻译接口（#429 更新）

- `POST /api/resources/translate-text` 的 provider 由 `settings.translationProvider` 决定，默认 `index`（Index-Translate 公共 API，整段翻译、保留 Markdown）。返回 `{original, translated, translatedAt}`，翻译失败时 `translated` 为 `null`。
- `GET /api/resources/{id}/translate` 仍读 mcimirror 预翻译缓存；缺译文时由前端回退到 `translate-text`。

### 2026-12-08 更新

#### 光影包删除同步清理选项文件（#456）

`DELETE /api/instance/{id}/files/shaderpacks?name=...` 除删包本体外，还删除同目录的同名选项文件 `{name}.txt`（`name` 含扩展名，即 `BSL.zip` → `BSL.zip.txt`，由 OptiFine/Iris 随加载写入）。`name` 指向目录等非普通条目、或 pack 已不存在时返回 204 且不动 `.txt`（同名的 `.txt` 可能是用户自己创建的文本，不冒误删风险）；连续删除两次均返回 204。pack 删除成功后才清理 sidecar，sidecar 名字因加 `.txt` 超出文件系统上限时视为不存在。pack 或 `.txt` 被占用返回 409 `SHADERPACK_FILE_IN_USE`，无权限返回 403，其它失败返回 500。`config/iris.properties` 等全局配置不随单个包删除；去扩展名的 `BSL.txt` 不删（可能是用户笔记或目录包配置）。


### 2026-12-18 更新
#### Android 渲染器与 POJAVEXEC

- `GET /api/renderer`：Android 请求远程清单并追加（同名覆盖）已安装且官方签名校验通过的 MobileGlues 插件条目（`renderer: "mobileglues"`、`plugin: true`、`files: []`）；远程清单请求失败时仍返回插件条目；桌面平台返回空列表。
- `POST /api/renderer/{id}/download`：`id=mobileglues` 时直接返回插件库路径与版本，不请求清单、不下载；未安装、签名不符或库缺失返回 400 `RENDERER_INSTALL_FAILED`。
- `GET /api/pojavexec`、`GET /api/pojavexec/status`：Android POJAVEXEC 原生库清单与安装状态。
- `GET/PUT /api/settings`：Android 相关字段 `androidRenderer`（默认 `ng-gl4es`，可选 `mobileglues`）、`androidResolutionScale`（25–100）、`androidMaxFrameRate`（0 或 10–260）；实例配置 `qomicex.json` 可在 `androidRenderer` / `androidResolutionScale` / `androidMaxFrameRate` 上覆盖全局，`null` 表示跟随全局。
