# ADR-142 离线账户本地 Yggdrasil 皮肤服务与内嵌 authlib-injector

状态：已采纳
日期：2026-11-29

## 背景

issue #413：离线账户只能用默认皮肤，启动器里换的皮肤进不了游戏。离线启动走
`AuthMode::Offline`，启动参数里没有任何皮肤来源，游戏端只会按默认皮肤渲染。

同时发现既有外置登录链路是断的：`resolve_auth_options`（`instance.rs`）只生成
`--authlibInjector={url}` 写进 `AuthOptions.authlib_injector_param`，而 core 只在版本 JSON
含 `${authlib_injector_param}` 时才消费它（`jvm_args.rs`），仓库里既没有 authlib-injector
jar，也没有任何 `-javaagent`。也就是说 Yggdrasil 账户进外置登录服同样拿不到皮肤/认证。

参照实现：HMCL、Zalith Launcher 都用「启动器内置本地 Yggdrasil + 内嵌 authlib-injector」
解决离线皮肤，metadata 用 RSA 公钥、textures 属性用 SHA1withRSA 签名。

## 决策

### 1. 后端内置本地 Yggdrasil 服务（`endpoints/local_yggdrasil.rs`）

- 独立监听 `127.0.0.1:0`（动态端口），不复用主 `/api` 监听：release 用
  `QOMICEX_NO_TCP=1` 关闭 TCP 监听，挂在主监听上会失效；动态端口也避免被占用。
- 只暴露 `Offline` 账户，且只读取本地皮肤文件（`{BaseDir}/QML/skins`），不代理任何远端。
- 端点：
  - `GET /`：metadata，`skinDomains: ["localhost","127.0.0.1"]`，`signaturePublickey` 为
    进程内一次性生成的 RSA-2048 公钥 PEM。
  - `GET /sessionserver/session/minecraft/profile/{uuid}`：有本地皮肤才返回 `textures`
    属性（`url = http://localhost:{port}/textures/{uuid}/{sha1}.png`，slim 带
    `metadata.model`），签名对象是 base64 后的 `value` 字符串。
  - `POST /sessionserver/session/minecraft/join`：204。
  - `GET /textures/{uuid}/{file}`：返回本地 PNG；`file` 必须与当前皮肤内容的 SHA-1
    一致，否则返回不可缓存的 404。
- 账户 UUID 存的是带连字符形式，游戏请求无连字符，两种都查；皮肤文件本来就按无连字符
  命名（`skin_path`）。
- 离线启动时 core 会把 `--uuid` 覆盖成 `OfflinePlayer:{name}` 的 v3 UUID
  （`jvm_args.rs` legacy 分支），与账户里可能存在的随机/手填 UUID 不一致。服务端直接
  查不到时，按「名称派生的离线 UUID」回退匹配离线账户，再返回该账户的本地皮肤；
  否则游戏请求 profile 会 404 并回退默认皮肤（1.12.2 实测）。

### 附带修正：`GET /api/account/offline-uuid`

新增账户时前端用该接口预填 UUID。原实现照搬 C# legacy 控制器
（`hash[6] |= 0x40` + `new Guid(hash).ToString("D")`）：版本位写成 4，且 `.NET`
GUID 的小端重排让 UUID 与游戏启动时 core 生成的 v3 UUID 完全不同。现改为复用
`auth::offline_uuid`（MD5 + version 3 + RFC 4122 variant，标准字节序），与
`qomicex_core::util::platform::generate_uuid`、Java `UUID.nameUUIDFromBytes` 一致。
存量自定义 UUID 的账户不改写，靠上面的名称回退继续工作。
- 绑定/解包失败只记 warn，不阻断启动器启动；此时离线账户回退默认皮肤。

### 2. 内嵌 authlib-injector

- 版本 1.2.8（sha256 `9c7f4343e6c82034958ffb48c14a2cb0c85928be7283103ce17da00c6d5a7b10`）
  放进 `src-backend/qomicex-backend/Resources/authlib-injector.jar`，`include_bytes!` 进后端，
  启动时写到 `{BaseDir}/authlib-injector-1.2.8.jar`（版本进文件名，升级不复用旧文件）。
- 内嵌而非联网下载：离线可用、版本可控；许可证原文随 `Resources/authlib-injector-COPYING.md`
  一起分发（AGPLv3 独立程序，聚合分发）。
- 注入方式：把 `-javaagent:{jar}={api_root}` 合并进 `LaunchOptions.java_options.extra_jvm_args`，
  core 已在默认 JVM 参数段拼接该字段（`jvm_args.rs`），**子模块零改动**。
  - 离线账户：只有存在本地皮肤才注入，没有皮肤保持原版行为；
  - Yggdrasil / 统一通行证：始终按账户 `serverUrl` 注入；
  - 用户 JVM 参数里已含 `-javaagent` 时跳过，避免与整合包内置 agent 重复。

### 3. 界面

`AccountDetail` 对离线账户开放「上传皮肤 / 选择手臂模型 / 重置皮肤」（与 Microsoft 同一套
按钮和 i18n key），内置皮肤库本来就走 `POST /api/skin/upload`，离线分支落本地。

### 附带修正：`--authlibInjector` 遗留参数

旧 `resolve_auth_options` 把 `authlib_injector_param` 设为 `--authlibInjector={url}`，只对
含 `${authlib_injector_param}` 的版本 JSON 有意义。1.12.2 这类没有 `arguments.jvm`
的 legacy JSON 会把它当 JVM 参数传给 java，直接 `Unrecognized option` 退出（统一通行证
账户实测）。现改为始终 `None`，统一由 `-javaagent` 注入；空占位符经
`split_command_line` 自然丢弃。

### 附带修正：贴图 URL 不能带 query

1.12.2 的 `ThreadDownloadImageData` 会把 URL 最后一段直接当缓存文件名写到
`assets/skins/<前两位>/`；`/textures/{uuid}?v={sha1}` 里的 `?` 在 Windows 上是非法
文件名字符，写入抛 `FileNotFoundException`，皮肤回退默认。现改为
`/textures/{uuid}/{sha1}.png`：内容哈希仍在 URL 里负责缓存失效，但整段是合法文件名。

## 备选方案

### 用 CustomSkinLoader / 资源包

- 优点：不改启动链
- 缺点：依赖模组、版本兼容差（1.19.3 后资源包方案失效）、用户需自行安装
- 为何不选：issue 要的是启动器内换肤即生效

### 让用户自建 Blessing Skin，走现有外置登录

- 优点：零新子系统
- 缺点：要求用户部署 PHP + MySQL 站点，普通玩家做不到
- 为何不选：把复杂度推给用户，不解决「离线账户换肤」

### 复用主 5000 端口挂 `/yggdrasil`

- 优点：少一个监听
- 缺点：release 关闭 TCP 后直接失效，动态端口还会被占用
- 为何不选：与 `QOMICEX_NO_TCP` 冲突

### 联网下载 authlib-injector 并缓存

- 优点：可跟上游更新
- 缺点：离线环境不可用，版本漂移可能破坏兼容
- 为何不选：体积不足 400 KB，内嵌更稳

## 影响

- 后端：新增 `endpoints/local_yggdrasil.rs`；`main.rs` 起独立监听；`instance.rs` 注入
  `-javaagent`；`skin.rs` 暴露 `get_local_skin` / `local_skin_model` / `local_skin_exists`；
  `Cargo.toml` 新增 `rsa`、`rand`，`sha1` 开启 `oid`。
- 前端：`AccountDetail.tsx` 离线账户开放本地换肤入口。
- 已知限制：
  - 只保证**自己**的皮肤可见；其他玩家的皮肤取决于对方/服务端的皮肤源。
  - 模组版本 JSON 若自带 `${authlib_injector_param}`，可能与本次注入重复；只在用户 JVM
    参数层面做了去重。
  - 游戏日志会出现 `You are using HTTP protocol, which is INSECURE!`，属预期（本机回环）。
  - 后端进程退出后皮肤获取失败，但不会影响已启动的游戏。

## 修订记录

| 日期 | 版本 | 修改内容 | 修改人 |
|---|---|---|---|
| 2026-11-29 | v1.0 | 初版创建（issue #413） | AI Agent |
