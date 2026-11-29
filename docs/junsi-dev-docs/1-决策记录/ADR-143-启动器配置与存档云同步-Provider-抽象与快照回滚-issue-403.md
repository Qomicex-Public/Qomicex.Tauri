# ADR-143 启动器配置与存档云同步：Provider 抽象与快照回滚（issue #403）

| 项目 | 内容 |
|---|---|
| 状态 | 已采纳 |
| 日期 | 2026-11-29 |
| 提案人 | AI Agent |
| 关联 | issue #403、ADR-097（原地更新 journal 回滚）、ADR-128（收藏导入导出）、ADR-132（更新弹窗跨版本）、ADR-139（前端状态层） |

## 背景

issue #403 希望启动器支持通过 Gist / WebDAV / S3 / OneDrive / Google Drive，或生成本地配置包，
对配置与存档做云备份与同步；设置页要有「同步与云」分区管理 Provider，并支持定时同步、
有变化时同步、多版本切换；收藏夹与存档页要有备份提示。

仓库现状（立项时实测）：

- `services/crypt.rs` 已有两种加密：`encrypt_to_base64`（机器绑定，凭据用）与
  `encrypt_with_password`（口令派生，跨机还原用）。
- `services/account.rs` 已有「口令加密备份包 + 整体还原」的端到端范式。
- `services/archive.rs` 的 zip 解包已带 zip-slip 与解压炸弹上限。
- `services/export_tracker.rs` / `install_tracker.rs` 已有「异步任务 + 轮询进度 + 取消」范式。
- `services/modpack_update.rs` 已有「journal + 备份目录 + 逆序回滚 + 启动自愈」范式。
- `services/instance_config.rs` 已有实例配置白名单（`ALLOWED_KEYS`）与导入侧
  `sanitize_import_map`。

因此本功能**不需要新依赖**，是把这些既有能力组合成一个新的子系统。

## 决策

### 1. 首期只做 local + WebDAV，Provider 由用户自选且可并存

`SyncProvider` trait 只保留四个扁平动词（`put` / `get` / `delete` / `test`），键是
不含 `/` 的扁平名（`index.json`、`snapshot-<id>.zip`）。**不做目录抽象**：Gist 没有真目录，
造出目录语义会逼出一个谁都不合适的中间层；未来加 S3 / Gist 只需再实现同一组动词。

代码里**没有默认 Provider，也没有内置优先级**。`order` 完全由用户在设置页调，
`scheduler` 按 `order` 升序逐个跑；`enabled` 由用户勾。首期实现：

| 类型 | 说明 |
|---|---|
| `local` | 目标目录。既是需求本身（本地备份），也是全部同步逻辑的离线回归底座 |
| `webdav` | 坚果云 / Nextcloud / Alist 等，只用到 `GET` / `PUT` / `DELETE` / `PROPFIND` |

不自动 `MKCOL`：目标集合必须已存在。拼错路径应当立刻报错，而不是在用户服务器上
悄悄造一堆空目录。

### 2. 同步单位是「整包 + 单位级裁决」

包格式 `qomicex-sync.zip`：`manifest.json`（路径/大小/SHA-256）+ 各配置投影 +
`instance-config/<id>.json` + 可选 `saves/<id>/…`。

三方比较（本地 / 远端 / 基线）的**裁决粒度**是「同步单位」：

- 配置文件 = 一个文件一个单位；
- 存档 = **一个实例的整份 `saves/`**。理由：世界的 `level.dat` 与 `region/*.mca`
  若来自不同版本，结果是打不开或区块错乱，逐文件混搭没有意义。

同一单位内若一半「本地改了」、一半「远端改了」，升级为冲突 —— 没有单一正确答案。

### 3. 冲突不自动裁决，整次运行中止

存在未裁决冲突时 `runner::run` 返回冲突清单并**不写任何数据**。用户逐项选
`local` / `remote` / `both`（`both` 仅存档）后带 `resolutions` 重跑。

首次同步（没有基线）且两边都有同路径、内容不同 → 也报冲突。曾考虑「首次一律以远端
优先」以加速新机器恢复，但任何误判都会静默覆盖一端；让用户选一次只要几秒，
代价远小于丢数据。只有「一边有一边完全没有」（新增文件）才按方向自动处理。

`both` 不碰本机存档，而是把云端版本落到旁边的 `saves (云端 <时间戳>)` 目录 ——
这样「两份都留」不产生任何破坏性操作，也就在 journal 的管辖范围之外安全。

### 4. 覆盖前必须可回滚（照抄 ADR-097 的 journal）

`services/sync/journal.rs`：写盘前把将被覆盖的目标 `rename` 进
`QML/sync-backup/<stamp>/` 并登记到 `QML/sync-journal.json`（状态 `applying`），
再动用户数据；任一步失败按登记逆序还原；启动时发现 `applying` 自动回滚，
不猜「也许写完了」。用 `rename` 而不是复制：存档动辄几百 MB，复制一份会让
「恢复一次存档」的磁盘占用翻倍且耗时数分钟。跨卷时退回复制 + 删除。

### 5. 设置走「排除表投影」，本机路径一律不同步

同步包里的 `settings.json` **不是**磁盘原文件，而是投影子集。用排除表而不是白名单：
白名单会静默吞掉将来新增的偏好项。排除项三类：

1. 本机绝对路径：`gameDir` / `defaultJavaPath` / `customJavaRuntimes` / `directories` /
   `backgroundImage` / `fontFamily`；
2. 本机网络与凭据：`proxyHost` / `ignoreSslCert` / `bingApiKey`；
3. 安装态标记：`initialized` / `downloadTimeoutMigrated`。

恢复时以**本机现有设置**为底，只覆盖包里带且本机已知的键 —— 本机路径永不被云端覆盖，
旧包里的残留键也不会复活。`DENIED_KEYS` 有单测守着。

### 6. 凭据机器绑定加密、单独落盘、永不入包

`data/sync-providers.dat` 用 `crypt::encrypt_to_base64`（机器码派生），语义是
「换机即不可用」—— 刻意的：凭据不该跟着同步包走到别的机器。HTTP 响应只回掩码
（用户名原文 + 密码/令牌末位），明文永不进响应与日志。

### 7. 同步专用 HTTP 客户端：不继承「忽略 SSL」、禁重定向

与 `plugin_download_client` 同口径（ADR-132 评审已踩过一次）：同步会把整份存档与
配置送出/取回，「用户为自签名镜像打开的忽略证书」不该扩大成「任何中间人都能读写
你的云端备份」。代理与 `no_proxy` 仍然继承（内网 NAS 场景离不开）。

同时允许内网目标地址（NAS 是主场景），但只接受 `http` / `https` scheme。

### 8. 存档逐实例显式勾选，运行中跳过

默认全部关闭。理由：存档体积大、冲突后果重，不能默认替用户决定。实例运行中
（`launch_tracker.running_states()`）跳过其 `saves/` —— 游戏正在写文件，此刻打包
必然是半截状态，恢复回去等于毁档。跳过会在结果里作为 warning 呈现，不算失败。

### 9. 长任务：独立线程 + 轮询

打包（Deflated 压缩）与存档 IO 是阻塞操作。同步任务跑在独立线程 + 独立 runtime
（与 `export_tracker` 同口径），`POST /sync/run` 立刻返回 `taskId`，前端 800ms
轮询进度。预检与恢复这两条在 async handler 里也要做阻塞 IO 的路径，改用
`tokio::task::spawn_blocking` —— 否则 `runner` 内部自建 runtime 会 panic
（`Cannot start a runtime from within a runtime`，实测踩过）。

### 10. 每次都重新读盘再打包

`runner::pack_local` 不用调用方传入的 settings 快照，而是自己 `load_settings()`。
原因：拉取之后要重打包，此时本机 `settings.json` 已被恢复流程改写，用旧快照会把
刚拉下来的值又推回去，形成「拉完立刻覆盖云端」的循环（实测复现过）。

## 备选方案

### 备选 一：直接用每个 Provider 的目录树同步（逐文件 PUT）

- 优点：无需包格式，历史版本交给服务端
- 缺点：WebDAV `PROPFIND` 各家返回差异极大；N 个文件 = N 个请求，弱网下不可用；
  Gist 根本没有目录
- 为何不选：自建「快照包 + 索引」比依赖服务端行为可靠得多，且天然给出多版本切换

### 备选 二：配置类也做逐文件合并（类似 git 的 merge）

- 优点：冲突时能保留两边改动
- 缺点：语义合并（`instances.json` 的数组元素谁赢）复杂度高、出错面大，收益很小
- 为何不选：用户真正在意的是「切过去之后东西都在」，不是「两边的半份都要」

### 备选 三：不做 journal，直接覆盖 + 出错提示

- 优点：实现量少一半
- 缺点：覆盖存档时进程被杀会留下半截世界
- 为何不选：这条路 ADR-097 已经在整合包更新上验证过是错的

### 备选 四：引入 `notify` 做文件变化监听

- 优点：「有变化就同步」响应更及时
- 缺点：inotify / FSEvents / ReadDirectoryChangesW 差异大，还要处理编辑器临时文件风暴
- 为何不选：轮询指纹（默认 30 分钟兜底 + 打包后比对哈希）已满足需求，
  且不引入新依赖

## 影响

后端新增：

- `src-backend/qomicex-backend/src/services/sync/`
  （`mod` / `paths` / `manifest` / `settings_projection` / `snapshot` / `provider/{trait_def,local_dir,webdav}` / `secrets` / `config` / `catalog` / `baseline` / `journal` / `restore` / `runner` / `tracker` / `service`）
- `src-backend/qomicex-backend/src/endpoints/sync.rs`

后端改动：

- `app.rs` 注册 `endpoints::sync::router()`
- `state.rs` 加 `AppState.sync`（独立 HTTP 客户端）
- `main.rs` 启动后拉起 `scheduler_loop`（含启动时 journal 自愈）

前端新增：

- `src/api/sync.ts`、`src/stores/syncStore.ts`
- `src/components/{SyncTab,SyncProviderDialog,SyncRunDialog,SyncSnapshotList}.tsx`

前端改动：

- `src/pages/Settings.tsx`：`CATEGORIES` 加 `sync`，加对应 `TabContent`

i18n：`qomicex-tauri-i18n` 7 种语言的 `settings.ts` 各加一个 `sync` 块。

## 修订记录

| 日期 | 版本 | 修改内容 | 修改人 |
|---|---|---|---|
| 2026-11-29 | v1.0 | 初版创建（issue #403 首期：local + WebDAV + 配置类 + 可选存档） | AI Agent |
