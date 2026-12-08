# ADR-144 core 与启动器的能力边界与复用规则

| 属性 | 内容 |
|---|---|
| 状态 | 已采纳 |
| 日期 | 2026-12-08 |
| 提案人 | AI Agent |
| 决策 | JunSi_233 |
| 关联 | 2026-12 五域只读审计；issue #444（首个收敛目标） |

## 背景

qomicex-core-rust 是独立开源的 Minecraft 启动库，目标是承载通用能力，供启动器与其他调用方复用。启动器私有数据与 UI 编排留在主仓。

2026-08 的 Rust 后端迁移按 C# Neo 后端的 VersionEndpoints 整批移植（commit "feat(backend): port version/loader/java endpoints (batch 2)"，2026-08-07），把加载器检测、游戏版本回退链等逻辑带进了主仓；而 core 已在 2026-08-06 的 b6 批次实现 get_modloader_type。此后主仓与 core 各自演进，形成两份甚至三份实现。

2026-12 对版本、安装、资源站、认证/启动、本地文件五个域做只读审计，确认重复的根因主要不是偷懒，而是 core 的可用能力大多是 pub(crate) 或粒度过窄（缺批量/分页/per-instance 入口），主仓只能照抄。已出现的行为分叉包括：NeoForge 1.20.1 被判成 Forge（issue #444）、/versions/installed 与 /versions/scan 对同一磁盘给出不同结论、CurseForge loader 映射漂移、options.txt 分隔符在 core 与主仓不一致、GC 参数可能与 core 默认 G1 冲突。

## 决策

一、能力归属
core 负责通用能力：
- 版本扫描原语、游戏版本识别、加载器识别与版本提取、jar 路径选择
- jar/zip/NBT/options.txt/servers.dat/level.dat/mod 元数据解析
- 认证 provider（Microsoft/离线/Yggdrasil）、Java 发现与版本解析
- 启动执行、各加载器安装器、资源补全
- Mojang/BMCLAPI/Forge/NeoForge/Modrinth/CurseForge/FTB/Technic 的协议客户端、分页、过滤
- SHA1/murmur2/镜像 URL 改写/受限解压等通用工具

启动器主仓负责私有能力：
- 实例记录、实例身份键 dirName、qomicex.json、整合包元数据与导出/更新暂存
- 扫描指纹缓存、fast/full 两段式、state、PCL 图标
- 插件 Hook、设置、联机房间、皮肤库与 LittleSkin OAuth、崩溃收集
- MultiMC/Technic 本地包导入、world_view 的 region/palette 解析、安装流水线编排

二、主仓允许做的事
只允许调用 core、为自己的 HTTP/插件 API 做 DTO 映射、缓存结果、编排多步业务流程。禁止在主仓复制 core 已有的判定、解析、协议、校验逻辑。

三、缺失能力的处理
主仓需要而 core 没有或不可用时，先扩 core：补公开 API、类型、rustdoc 和边界测试，再由主仓调用。core 的公开 API 不得依赖启动器私有 DTO、UI 文案或实例配置格式。确需临时例外时，必须开 issue 记录范围、期限和移除计划，不得长期并存。

四、公开 API 要求
pub 导出；输入输出使用通用模型；覆盖真实样本与边界（残缺 JSON、旧格式、未知 loader）；不改变既有输出时先写 characterization 测试；会改变输出的，必须在 PR 中列出前后差异与受影响调用方。

五、迁移顺序
1) 用真实 JSON/目录样本固定旧行为；
2) core 暴露或新增 API，core PR 先合；
3) 主仓在**同一提交**里切换到 core，并把 qomicex-core-rust pin bump 到已合入的 core 提交，删除副本；
4) 跑主仓 CI（checkout 能拉到该 core 提交）；
5) 桌面 UI、/versions/installed、Android JNI 使用同一份结果。

六、评审规则
新增任何识别/解析/协议代码前，PR 必须说明为何不能放进 core；触碰重复实现的 PR 必须写明使用的 core API。

## 备选方案

### 方案 维持主仓与 core 两份实现
- 优点：短期改动小，不动子模块
- 缺点：同一磁盘/同一 JSON 两边结论可能不同；#444、CurseForge loader、options.txt 已实际分叉；每次修复要改多处
- 否决理由：重复已产生用户可见缺陷，维护成本持续增长

### 方案 把所有逻辑都搬进 core（含实例、缓存、UI DTO）
- 优点：唯一实现最彻底
- 缺点：core 会被启动器私有模型和 UI 需求污染，失去独立开源库的通用性
- 否决理由：违反 core 的公共定位

### 方案 一次性大重构
- 优点：一步到位
- 缺点：扫描、安装、启动都是高频路径，回归面过大，无法逐项验证
- 否决理由：按能力分批，每批先 characterization 再切换

## 影响

- core 公共 API 面扩大，需要 rustdoc、边界测试和版本兼容说明
- 主仓删除重复实现后，部分输出会变正确（NeoForge 1.20.1、/versions/installed、CF loader 映射），需要逐项复现并在 PR 说明
- options.txt 迁移前必须先修 core 的分隔符处理（core 按第一个 `=` 切，值含 `=` 会截断），否则迁移会把合法选项值改错
- 子模块 pin bump 成为常规流程；主仓 CI 需能拉取 core 分支/提交（actions/checkout submodules: recursive）
- 新增评审门禁：识别/解析/协议逻辑不得在主仓复制；临时例外需 issue 记录移除计划
- core 独立开源：公开 API 的命名、文档和破坏性变更需按库的标准处理

## 附录：审计范围与重复清单

2026-12-08 对以下五域做只读审计（未编译、未跑测试；【已证明】为代码或数据确定，【已读证】为已读代码确认路径存在但未构造恶意样本复现，【潜在】需先复现）。跨域重复（加载器检测、CF 分页、SHA1、镜像改写）在表内重复计数：

| 域 | A 纯重复 | B 夹带重复 | 代表项 |
|---|---:|---:|---|
| 版本扫描 | 1 | 2 | 加载器检测三份；游戏版本回退链；jar 路径选择 |
| 安装 / 整合包 / 下载 | 6 | 4 | CF 指纹、SHA1、CF 分页、镜像改写、安装器 URL、QML overrides |
| 资源站 / 网络 | 5 | 3 | CF 分页与 DTO、Modrinth tags/详情、CF host 判定 |
| 认证 / Java / 启动 | 4 | 6 | 离线 UUID、Yggdrasil 登录、JVM 分词、进程树、Java 需求版本 |
| 本地资源 / 文件 | 5 | 4 | options.txt、目录列举、存档复制、mods 双层缓存 |

已确认的行为分叉（修复时需逐项复现）：

- NeoForge 1.20.1 被判为 Forge（issue #444）。
- `/versions/installed` 与 `/versions/scan` 对同一磁盘给出不同 loader/版本结论。
- CurseForge `modLoader` 枚举映射漂移（`resource_center.rs` 将 2 当 Forge）。
- options.txt 分隔符：core 按第一个 `=` 切，值里含 `=` 会被截断；主仓取 `=`/`:` 较早者，是兼容基准。**迁移前必须先修 core 的 `=` 处理**，否则合法选项值会被破坏。
- GC 参数：core 恒注入 G1，主仓允许 ZGC/Parallel 等（【潜在】，需实跑 JVM）。
- QML 覆盖目录解压缺少路径穿越校验与回滚（【已读证】：`release_qml_overrides` 把 `overrides/` 后的 zip 条目名直接交给 `modpack_target_path` 拼接并创建文件，`..` 条目可写出实例目录外；未构造恶意 zip 实测）。**发布阻断项，发布前必须修复。**

## 修订记录

| 日期 | 版本 | 修改内容 | 修改人 |
|---|---|---|---|
| 2026-12-08 | v1.0 | 初版创建 | AI Agent |
