// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

export interface SystemInfo {
  osName: string
  os: string
  osVersion: string
  architecture: string
  osVersionId: string
  osDisplayName: string
  gitCommit: string
  memory: number
  availableMemory: number
  /** 启动器版本（CARGO_PKG_VERSION） */
  appVersion?: string
  dataDir?: string
  /** 官方启动器（Mojang）的默认游戏目录（跨平台解析）。 */
  officialGameDir?: string
  /** Android 私有默认游戏目录（应用私有存储） */
  privateGameDir?: string
  /** Android 公有游戏目录（/storage/emulated/0/QML/games） */
  publicGameDir?: string
}

export interface JavaRuntime {
  name: string
  path: string
  version: string
  versionID: number
  /** 后端实际序列化字段名（majorVersion）；versionID 为旧类型，运行时空值 */
  majorVersion?: number
  type: string
  arch: string
  state: string
  discoveredBy?: string
}

export interface JavaDownloadVendorInfo {
  id: string
  name: string
  platforms: string[]
  architectures: string[]
  versions: number[]
  isRecommended?: boolean
}

export interface JavaDownloadCatalogResponse {
  vendors: JavaDownloadVendorInfo[]
}

export interface JavaDownloadStartRequest {
  vendor: string
  version: number
  platform: string
  architecture: string
}

export interface JavaDownloadStartResponse {
  taskId: string
  status: string
  targetDir: string
}

export interface JavaDownloadProgressResponse {
  taskId: string
  status: string
  progress: number
  speed: number
  fileName: string
  targetDir: string
  error: string | null
}

export interface Account {
  name: string
  uuid: string
  token: string
  accessToken: string
  refreshToken: string
  loginMethod: string
  lastUsed?: number
  hasToken?: boolean
  isDefault?: boolean
  serverUrl?: string | null
  /** OAuth 提供方（如 `'LittleSkin'`）；密码登录账户为 undefined。issue #145 */
  oauthProvider?: string | null
}

export interface MicrosoftOAuthResponse {
  deviceCode: string
  userCode: string
  verificationUri: string
  expiresIn: number
  interval: number
}

export interface YggdrasilLoginRequest {
  email: string
  password: string
  serverUrl: string
}

export interface YggdrasilAccount {
  name: string
  uuid: string
  accessToken: string
  clientToken: string
}

export interface YggdrasilProfileInfo {
  id: string
  name: string
}

export interface YggdrasilProfilesResponse {
  success: boolean
  accessToken?: string
  clientToken?: string
  profiles?: YggdrasilProfileInfo[]
  errorMessage?: string
}

export interface SuggestedSolution {
  title: string
  description: string
  action: string
}

export type IssueCategory =
  | 'Memory'
  | 'ModConflict'
  | 'JavaRelated'
  | 'Resource'
  | 'Performance'
  | 'Network'
  | 'Unknown'

export type IssueSeverity = 'Critical' | 'Error' | 'Warning' | 'Info'

export interface DetectedIssue {
  name: string
  patternId: string
  category: IssueCategory
  severity: IssueSeverity
  lineNumber: number
  matchedText: string
  capturedGroups: Record<string, string>
  solutions: SuggestedSolution[]
}

export interface LogAnalysisResult {
  isSuccess: boolean
  minecraftVersion: string | null
  modLoader: string | null
  loadedMods: string[]
  stackTrace: string | null
  rawLogExcerpt: string | null
  issues: DetectedIssue[]
  errorMessage: string | null
}

export interface CrashAnalysisResult {
  analysis: LogAnalysisResult
  mcloGsUrl: string | null
  qrCodeBase64: string | null
}

export interface CrashDialogState {
  instanceId: string
  title: string
  message: string
  detail?: string | null
  crashReport?: string | null
  args?: string | null
  analysis?: LogAnalysisResult | null
  mcloGsUrl?: string | null
  qrCodeBase64?: string | null
  loading: boolean
  error?: string
}

export interface ConnectorPlayer {
  name: string
  vendor: string
  iconBase64: string | null
  kind: 'host' | 'guest'
  machineId: string
}

/** 已踢玩家申请重新加入（房主弹窗三选：允许/拒绝/拒绝且不再提示）。 */
export interface KickReviewRequest {
  machineId: string
  name: string
  vendor: string
}

export interface ConnectorGameInfo {
  gameVersion: string
  loader: string | null
  loaderVersion: string | null
}

export interface ConnectorStatus {
  mode: 'idle' | 'starting' | 'host' | 'guest'
  roomCode: string | null
  mcHost: string | null
  mcPort: number | null
  gameInfo: ConnectorGameInfo | null
  players: ConnectorPlayer[]
  pendingKickReviews: KickReviewRequest[]
  kickedPlayers: KickReviewRequest[]
  error: string | null
}

export interface EasyTierStatus {
  installed: boolean
  status: 'idle' | 'resolving' | 'downloading' | 'extracting' | 'installed' | 'failed'
  progress: number
  speed: number
  error: string | null
}

/** 实例可选的垃圾回收器；实际可选项由版本 JSON 的 Java 大版本过滤。 */
export type GcOption = 'auto' | 'g1' | 'zgc' | 'parallel' | 'serial' | 'cms'

export interface GameInstance {
  id: string
  name: string
  gameVersion: string
  loader: string | null
  loaderVersion: string | null
  javaPath: string | null
  maxMemory: number
  /** 内存模式：缺失/null 与 'auto' = 启动前按模组数自动重算；'custom' = 使用用户值 */
  memoryMode?: 'auto' | 'custom' | null
  /** 内存专家模式：允许堆超过 16 GiB（上限 32 GiB） */
  memoryExpertMode?: boolean | null
  /** 垃圾回收器：null/缺失 = 自动 */
  gc?: GcOption | null
  gameDir: string
  accountName: string | null
  accountUuid: string | null
  accessToken: string | null
  jvmArgs: string | null
  lastPlayed: string | null
  playTime: number
  isHidden: boolean
  versionIsolation: boolean | null
  isDefault: boolean
  /** 游戏窗口模式：null = 跟随全局 */
  gameWindowMode?: string | null
  /** 仅 mode=custom 时使用 */
  gameWindowWidth?: number | null
  gameWindowHeight?: number | null
  /** 进程优先级：null = 跟随全局 */
  processPriority?: string | null
  /** Android 渲染器覆盖：null/缺失 = 跟随全局 */
  androidRenderer?: string | null
  /** Android 分辨率缩放百分比（25-100）：null/缺失 = 跟随全局 */
  androidResolutionScale?: number | null
  /** Android 帧率上限（0 = 不限）：null/缺失 = 跟随全局 */
  androidMaxFrameRate?: number | null
  icon: string | null
  iconData: string | null
  modpackName: string | null
  modpackVersion: string | null
  modpackAuthor: string | null
  modpackSummary: string | null
  // --- 整合包来源（issue #118）：仅资源中心安装写入，是「可原地更新」的判定依据 ---
  /** 平台来源："modrinth" / "curseforge" */
  modpackSource?: string | null
  /** 平台项目 id */
  modpackProjectId?: string | null
  /** 平台版本 id（更新的身份标识） */
  modpackVersionId?: string | null
  /** 仅 `"resource-center"` 表示该实例可原地更新 */
  modpackOrigin?: string | null
  /** 当前版本发布时间（RFC3339） */
  modpackVersionPublishedAt?: string | null
  skipIntegrityCheck?: boolean
  resolvedGameDir: string | null
  /** 所属自定义分组 id 列表（多对多） */
  customGroupIds?: string[]
  /** 用户自定义备注名（ENH-01） */
  remark?: string | null
}

export interface CreateInstanceRequest {
  name: string
  gameVersion: string
  loader?: string
  loaderVersion?: string
  javaPath?: string | null
  maxMemory: number
  memoryMode?: 'auto' | 'custom' | null
  memoryExpertMode?: boolean | null
  gc?: GcOption | null
  gameDir: string
  accountName?: string
  accountUuid?: string
  accessToken?: string
  jvmArgs?: string | null
  versionIsolation?: boolean | null
  /** 游戏窗口模式：null = 跟随全局 */
  gameWindowMode?: string | null
  gameWindowWidth?: number | null
  gameWindowHeight?: number | null
  /** 进程优先级：null = 跟随全局 */
  processPriority?: string | null
  /** Android 渲染器覆盖：null/缺失 = 跟随全局 */
  androidRenderer?: string | null
  /** Android 分辨率缩放百分比（25-100）：null/缺失 = 跟随全局 */
  androidResolutionScale?: number | null
  /** Android 帧率上限（0 = 不限）：null/缺失 = 跟随全局 */
  androidMaxFrameRate?: number | null
  icon?: string | null
  skipIntegrityCheck?: boolean
  iconData?: string | null
  modpackName?: string
  modpackVersion?: string
  modpackSummary?: string
  modpackAuthor?: string
  customGroupIds?: string[]
  /** 用户自定义备注名（ENH-01） */
  remark?: string | null
}

export interface LaunchResult {
  success: boolean
  processId: number
  error?: string | null
  detail?: string | null
  arguments?: string | null
  stage?: string | null
  missingFiles?: string[]
  exitCode?: number | null
  crashReport?: string | null
}

export interface LaunchProgress {
  stage: string
  message: string
  progress: number
  error?: string | null
  processId?: number | null
  exitCode?: number | null
  crashReport?: string | null
  missingFiles?: string[]
  arguments?: string | null
  isRunning: boolean
  totalFiles?: number
  completedFiles?: number
}

export interface ScannedVersionLoader {
  type: string
  version: string
}

export interface ScanVersionsResponse {
  path: string
  versions: ScannedVersion[]
  noJsonDirs: string[]
  /** 有版本目录的 jar 级探测结果还没算过（首次扫描/刚装好），
   *  此时 fast 段给出的 gameVersion 只是 JSON 链的猜测，应再请求 `?mode=full` 回填。 */
  refineRequired?: boolean
}

/** `scanVersions` 顺手带回的后端元信息（不占用返回值，保持 hook 契约稳定）。 */
export interface ScanMeta {
  refineRequired: boolean
}

export interface ScannedVersion {
  name: string
  /** 版本目录名（= 实例记录的 name / VersionDirName）。`name` 是版本 JSON 的 id，
   *  二者可不同（issue #244 GTNH）；实例匹配与目录拼接必须用本字段。 */
  dirName?: string
  gameVersion: string
  state: string
  stateDescribe: string
  loaders: ScannedVersionLoader[]
  iconData?: string
  modpack?: {
    iconData?: string
    modpackName?: string
    modpackVersion?: string
    modpackAuthor?: string
    modpackSummary?: string
  } | null
}

export interface LoaderVersionInfo {
  type: number
  version: string
  minecraftVersion: string
  downloadUrl: string
  sha1: string
  isRecommended: boolean
  publishedAt: string | null
}

export interface LoaderAddonInfo {
  id: string
  label: string
  recommended: boolean
  description: string
  iconUrl: string
  projectUrl: string
  downloads: number
}

export interface MissingFile {
  name: string
  path: string
  url: string
  sha1: string
}

export interface VerifyResourcesResult {
  complete: boolean
  totalCount: number
  missingFiles: MissingFile[]
}

export interface RepairResourcesResult {
  status: string
  missingCount: number
}

export interface InstallStepInfo {
  id: string
  status: 'pending' | 'active' | 'done' | 'failed' | 'skipped'
  percent?: number
  /** 合成总进度权重（并行管线中多步可同时 active） */
  weight?: number
  /** 管线自带显示标签（可选）：插件/新管线的步骤命名通道，渲染优先于
   * `downloads.steps.{id}` 词条——不依赖启动器 i18n 更新。 */
  label?: string
}

export interface InstallProgressResponse {
  instanceId: string
  status: string
  stage: string
  progress: number
  error: string | null
  totalFiles: number
  completedFiles: number
  failedFiles: number
  currentFile: string
  /**
   * 因 CurseForge 作者关闭第三方分发而需手动补全的文件数（issue #291）。
   *
   * 与 `failedFiles` 分开：它不是下载失败，而是已知且可操作的阻塞——
   * 安装仍可完成，由用户在下载中心补上缺的文件。
   */
  blockedFiles?: number
  currentFileProgress: number
  speed: number
  isPaused: boolean
}

/**
 * 一个因 CurseForge 分发限制无法自动获取的必需文件（issue #291）。
 *
 * 后端在安装/更新时把这类条目落盘到实例的 `.qomicex/blocked-mods.json`，
 * 前端据 `pageUrl` 引导用户手动下载，再用 `sha1` 校验补全。
 */
export interface BlockedModFile {
  projectId: number
  fileId: number
  /** 落盘文件名（`mods/` 下）。CF 未提供时为空串，展示用 projectId/fileId 兜底 */
  fileName: string
  /** CF 提供的 SHA-1，用于补全时校验；缺失表示该响应没带哈希 */
  sha1?: string
  fileLength?: number
  /** CurseForge 项目页直达链接 */
  pageUrl: string
  /**
   * 精确到该文件版本的文件页（issue #301）。
   *
   * 后端按项目的 `links.websiteUrl` 拼 `/files/{fileId}` 得到，需要联网解析，
   * 因此可能缺失——缺失时退回 `pageUrl`（项目页，用户得自己在 Files 里找版本）。
   */
  filePageUrl?: string
}

export interface BlockedModList {
  schemaVersion: number
  items: BlockedModFile[]
}

/**
 * 资源的细分类别（下载中心分组用）。
 *
 * `DownloadTask.type` 粒度太粗：模组 / 资源包 / 光影都会落成 `file` 或 `batch`，
 * 真正区分它们的 `category` 只作为目录参数发给后端，后端快照不回传。该字段由
 * 各发起点在前端写入，仅用于下载中心分组展示。
 *
 * 命名刻意避开 `category`——后者在代码里指的是后端目录路由字符串
 * （`mods` / `resourcepacks` / `shaderpacks` …，含复数与大小写差异）。
 */
export type DownloadResourceKind = 'mod' | 'modpack' | 'resourcepack' | 'shader' | 'datapack' | 'save'

/**
 * 失败任务的重建描述符。
 *
 * 只保存「重跑一次安装所需的最小参数」：不存 iconData、不存 modpack 文件清单
 * （前者是 base64 图片、后者可达数百条，放进 localStorage 会撑爆配额）。
 * 失败安装会回滚并删除实例记录，因此重试不是重新排队，而是按本描述符重建实例。
 */
export type RetrySpec =
  | {
      kind: 'game'
      name: string
      gameVersion: string
      gameDir: string
      loader?: string
      loaderVersion?: string
      addons?: string[]
      icon?: string
    }
  | {
      kind: 'modpack'
      name: string
      gameVersion: string
      source: string
      projectId: string
      versionId: string
      gameDir: string
      versionIsolation: boolean
      icon?: string
    }

export interface DownloadTask {
  id: string
  name: string
  type: 'game' | 'resource' | 'repair' | 'file' | 'batch' | 'java' | 'modpack' | 'modpack-update'  /**
   * 资源细分类别，供下载中心分组。可选：旧任务（持久化在 localStorage 里）没有该
   * 字段，此时由 `getTaskGroup` 按 `type` 回退，缺信息的一律进「其他」组——
   * 绝不能默认成 `mod`，否则会把光影/资源包误报成模组。
   */
  resourceKind?: DownloadResourceKind
  gameVersion: string
  loader?: string
  loaderVersion?: string
  addons?: string[]
  status: 'queued' | 'downloading' | 'paused' | 'completed' | 'failed' | 'cancelled' | 'awaiting-files'
  stage?: string
  progress: number
  speed?: number
  currentFile?: string
  totalFiles?: number
  completedFiles?: number
  /**
   * 因 CurseForge 分发限制待手动补全的文件数（issue #291）。
   * 只在 `awaiting-files` 状态有意义；补齐后随之清空。
   */
  blockedFiles?: number
  /** 当前文件批次下载进度 0-100（按字节；仅下载阶段 > 0） */
  currentFileProgress?: number
  error?: string
  createdAt: string
  completedAt?: string
  icon?: string
  instanceId?: string
  /** 后端安装管线分步状态（game/modpack 任务；SSE 下发） */
  steps?: InstallStepInfo[]
  /** 后端安装管线类型（install/modpack/server/...，SSE 下发）。
   * 自动补卡的后端发起任务（如服务端搭建）据此分流专属交互。 */
  kind?: string
  /** for file downloads */
  taskId?: string
  /** for batch tasks - all child taskIds */
  batchTaskIds?: string[]
  /** for file downloads - bytes so far / total bytes */
  downloadedBytes?: number
  totalBytes?: number
  /**
   * 失败后可重建的参数。缺省表示该任务无法重试（下载中心据此隐藏重试按钮，
   * 避免出现「点重试等于删除」）。
   */
  retry?: RetrySpec
  /**
   * 重试已发起、正在重建目标（建实例 / 重新解析整合包清单）。
   *
   * 此期间卡片仍带着**旧**的 instanceId，而后端 tracker 会把上一次失败记录
   * 保留 5 分钟；若不跳过 SSE 对账，下一拍就会把卡片刷回此前那条失败原因
   * （表现为「点重试立刻又显示超时」）。重建完成、拿到新 instanceId 后清除。
   */
  retryPending?: boolean
}

export interface ResourceDownloadState {
  taskId: string
  url: string
  targetPath: string
  fileName: string
  progress: number
  speed: number
  status: string
  error?: string
  downloadedBytes: number
  totalBytes: number
  createdAt: string
}

export interface RemoteVersionInfo {
  id: string
  type: string
  releaseTime: string
  url: string
}

export interface ResourceItem {
  id: string
  title: string
  description: string
  author: string
  iconUrl: string
  downloadCount: number
  source: string
  categories: string[]
  projectUrl: string
  slug: string
  latestVersion: string
  /**
   * 条目的**真实**资源类型（mod / modpack / shader / …）。后端在 `category=aggregate`
   * （聚合分类）下逐类型查询并原样返回该类型，所以聚合视图里每项都可能不同。
   *
   * 卡片动作（安装 / 详情 / 收藏）必须用它而不是页面筛选值，否则聚合下会把
   * shader 当成 mod 去解析版本、把收藏记成 `aggregate`（与分类视图重复）。
   * 旧接口/旧快照可能不带此字段，读取方需回退到页面分类。
   */
  category?: string
}

export interface ResourceDetail extends ResourceItem {
  body: string
}

/**
 * 资源收藏条目（`GET/POST /api/resource-favorites`）。
 *
 * 唯一键 `source + id + category`；同时携带卡片渲染所需的资源快照，使收藏视图
 * 无需再请求详情即可复用 `ResourceCard` 渲染与安装。
 * `folderIds` / `note` / `tags` 为收藏夹分组 / 备注 / 自定义标签字段；
 * 一条收藏可归属 **0~N 个** 收藏夹（空数组 = 未分组），备注与标签始终只有一份
 * （属于资源本身，不随收藏夹变化）。
 */
export interface ResourceFavorite {
  source: string
  id: string
  category: string
  title: string
  description: string
  author: string
  iconUrl: string
  downloadCount: number
  categories: string[]
  projectUrl: string
  slug: string
  latestVersion: string
  folderIds: string[]
  note: string | null
  tags: string[]
  createdAt: string
}

/**
 * 资源收藏夹（`GET/POST/PUT/DELETE /api/resource-favorite-folders`）。
 *
 * 收藏项通过 `ResourceFavorite.folderIds` 引用本类型（多对多）；`folderIds` 里指向
 * 不存在夹子的 id 前端按「未分组」忽略（防御手工改过的 JSON）。
 * 删除收藏夹**只解除关联**，收藏条目本身保留。
 */
export interface ResourceFavoriteFolder {
  id: string
  name: string
  createdAt: string
}

export interface ResourceSearchResponse {
  items: ResourceItem[]
  total: number
  page: number
  pageSize: number
}

export interface ResourceFile {
  url: string
  fileName: string
  size: number
}

export interface FileEntry {
  name: string
  size: number
  lastModified: string
  isDirectory: boolean
  extension: string
}

/**
 * 原理图预览资源包（POST /instance/{id}/schematics/assets 响应）。
 * blockstates/models 的键为完整 id（minecraft:xxx / minecraft:block/xxx），
 * textures 为 base64 PNG。
 */
export interface SchematicAssetsBundle {
  blockstates: Record<string, unknown>
  models: Record<string, unknown>
  textures: Record<string, string>
  /** 动画精灵图贴图 id（有 .mcmeta animation）——渲染时只取首帧 16×16。 */
  animated: string[]
  source: string
  missingBlocks: string[]
}

export interface ModUpdateEntry {
  fileName: string
  name: string
  currentVersion: string
  latestVersion: string
  projectId: string
  source: string
  downloadUrl: string
  newFileName: string
  /** 资源图标（调用方从 enrich 后的 mods 列表合并），显示在下载中心 */
  iconUrl?: string
}

/** 模组声明的一条强制前置依赖（issue #165） */
export interface ModDependency {
  /** 被依赖的 mod id */
  modId: string
  /** 版本约束谓词；无约束 → 空串 */
  versionRange?: string
}

export interface ModMetadata {
  fileName: string
  name: string
  version: string
  description: string
  authors: string[]
  iconUrl?: string | null
  iconBase64?: string | null
  curseForgeId?: number | null
  modrinthId?: string | null
  /** Modrinth 版本（文件）id（enrich 反查后填充） */
  modrinthVersionId?: string | null
  /** CurseForge 文件 id（enrich 反查后填充） */
  curseForgeFileId?: number | null
  source?: string | null
  mcmodId?: number | null
  chineseName?: string | null
  active: boolean
  fileSize?: number
  lastModified?: string
  /** 模组自身声明的 mod id（issue #165 依赖闭包判定的键）；解析不到 → 空串 */
  modId?: string
  /** 强制前置依赖（issue #165）；无声明 → 空数组 */
  dependencies?: ModDependency[]
  /**
   * 本 jar 额外提供的 mod id（issue #165 / #373）：嵌套 Jar-in-Jar 子模块 + 元数据
   * 声明的 `provides` 别名。
   * 典型如 `fabric-api` 通过 `META-INF/jars/` 提供 `fabric-lifecycle-events-v1`
   * 等数十个子模块 id；Forgified Fabric API 用 mods.toml 的
   * `provides = ["fabric", "fabric-api"]` 声明别名——依赖判定必须把这些也算作
   * 「已提供」，否则误报缺失。不含自身 modId。
   */
  providesIds?: string[]
}

/** mods/enrich 返回条目（两段式第二步：按 fileName 合并 id 到列表） */
export interface ModEnrichEntry {
  fileName: string
  curseForgeId?: number | null
  modrinthId?: string | null
  modrinthVersionId?: string | null
  curseForgeFileId?: number | null
  source?: string | null
  /** 远程图标 URL（本地无图标时反查填充） */
  iconUrl?: string | null
  /** 远程项目名称（CF name / MR title） */
  name?: string | null
  /** mcmod.cn 中文名 */
  chineseName?: string | null
  /** mcmod.cn id */
  mcmodId?: number | null
}

export interface ResourcePackMetadata {
  fileName: string
  name: string
  description: string
  version: string
  packFormat: number
  iconBase64?: string | null
  curseForgeId?: number | null
  modrinthId?: string | null
  source?: string | null
}

export interface ShaderMetadata {
  fileName: string
  name: string
  description: string
  version: string
  iconBase64?: string | null
  curseForgeId?: number | null
  modrinthId?: string | null
  source?: string | null
}

export interface SaveMetadata {
  name: string
  filePath: string
  lastPlayed: number
  iconBase64?: string | null
}

/** 世界预览：单个维度的元信息（POST /instance/{id}/world/open）。 */
export interface WorldDimensionInfo {
  id: number
  name: string
  regionDir: string
  chunkCount: number
  hasData: boolean
  /** 该维度可能包含的最低方块 Y（含）。1.18+ 主世界为 -64。 */
  minY: number
  /** 该维度可能包含的最高方块 Y（含）。1.20+ 主世界为 319。 */
  maxY: number
}

/** 世界预览：某一世界列最顶层非空气方块（GET .../world/probe/...）。 */
export interface WorldBlockInfo {
  /** 顶层非空气方块的方块 Y；整列为空时为 null。 */
  y: number | null
  /** 人类可读名称（已知时优先用 JourneyMap 显示名）。 */
  name: string | null
  /** 原始方块标识：命名方块为 name，旧格式为 id:meta。 */
  id: string | null
}

/** 世界预览：玩家最后位置。 */
export interface WorldPlayerInfo {
  x: number
  y: number
  z: number
  dimension: number
  name: string
}

/** 世界预览：路径点（JourneyMap / Xaero / VoxelMap 合并）。 */
export interface WorldWaypoint {
  name: string
  x: number
  y: number
  z: number
  dimension: number
  color: string
  kind: string
  /** "journeymap" | "xaero" | "voxelmap" */
  source: string
}

export type BiomePalette = Record<number, [string, [number, number, number]]>

/** 世界预览：存档元信息。 */
export interface WorldInfo {
  saveDir: string
  saveName: string
  levelName: string
  /** 世界种子。必须以字符串传递：i64 超出 JS 安全整数范围会静默丢精度。 */
  worldSeed: string
  seedMap?: { version: string; dimensions: number[]; palette: BiomePalette } | null
  canPredictStructures: boolean
  structureGeneration: { era: 'legacy' | 'classic' | 'caves' | 'modern'; largeBiomes: boolean } | null
  instanceRoot: string
  dimensions: WorldDimensionInfo[]
  player: WorldPlayerInfo | null
  waypoints: WorldWaypoint[]
  paletteEntries: number
  paletteMappedBlocks: number
}

/** 精选游戏规则子集（level.dat Data.GameRules，String "true"/"false" 或数字字符串） */
export interface SaveGameRules {
  keepInventory: boolean
  doDaylightCycle: boolean
  doFireTick: boolean
  mobGriefing: boolean
  doMobSpawning: boolean
  doWeatherCycle: boolean
  /** 生物掉落物 */
  doMobLoot: boolean
  /** 方块掉落物 */
  doTileDrops: boolean
  /** 实体掉落物 */
  doEntityDrops: boolean
  /** 自然生命恢复 */
  doNaturalRegeneration: boolean
  /** 立即重生 */
  doImmediateRespawn: boolean
  /** 幻翼生成 */
  doInsomnia: boolean
  /** 掠夺者巡逻队生成 */
  doPatrolSpawning: boolean
  /** 流浪商人生成 */
  doTraderSpawning: boolean
  /** 溺水伤害 */
  drowningDamage: boolean
  /** 摔落伤害 */
  fallDamage: boolean
  /** 火焰伤害 */
  fireDamage: boolean
  /** 冰冻伤害 */
  freezeDamage: boolean
  /** 死亡消息 */
  showDeathMessages: boolean
  /** 公告进度 */
  announceAdvancements: boolean
  /** 命令方块输出 */
  commandBlockOutput: boolean
  /** 命令反馈 */
  sendCommandFeedback: boolean
  /** 简化调试信息 */
  reducedDebugInfo: boolean
  /** 禁用鞘翅移动检查 */
  disableElytraMovementCheck: boolean
  /** 旁观者生成区块 */
  spectatorsGenerateChunks: boolean
  /** 限制合成 */
  doLimitedCrafting: boolean
  /** 随机刻速度（0=禁用） */
  randomTickSpeed: number
  /** 出生点半径 */
  spawnRadius: number
  /** 实体堆叠上限 */
  maxEntityCramming: number
}

/** 存档设置（level.dat Data 精选白名单字段，与后端 LevelDatSettings 对应）。
 * 难度/极限/锁定/出生点在 1.21.2+ 存档中读写 difficulty_settings / spawn 复合（后端透明映射）。 */
export interface SaveSettings {
  levelName: string
  /** 0=生存 1=创造 2=冒险 3=旁观 */
  gameType: number
  /** 0=和平 1=简单 2=普通 3=困难 */
  difficulty: number
  allowCommands: boolean
  hardcore: boolean
  /** 锁定难度（1.21.2+ 读 difficulty_settings.locked） */
  difficultyLocked: boolean
  /** 世界时间（tick） */
  time: number
  /** 昼夜时间（0-24000） */
  dayTime: number
  raining: boolean
  thundering: boolean
  /** 晴天剩余时间（0=无限） */
  clearWeatherTime: number
  /** 降雨剩余时间 */
  rainTime: number
  /** 雷暴剩余时间 */
  thunderTime: number
  spawnX: number
  spawnY: number
  spawnZ: number
  randomSeed: number
  /** 流浪商人生成概率（0=禁用） */
  wanderingTraderSpawnChance: number
  /** 流浪商人生成延迟（tick） */
  wanderingTraderSpawnDelay: number
  /** 世界边界中心 X */
  borderCenterX: number
  /** 世界边界中心 Z */
  borderCenterZ: number
  /** 世界边界大小 */
  borderSize: number
  /** 世界边界安全区 */
  borderSafeZone: number
  /** 边界外每格伤害 */
  borderDamagePerBlock: number
  /** 边界警告距离 */
  borderWarningBlocks: number
  /** 边界警告时间（秒） */
  borderWarningTime: number
  gameRules: SaveGameRules
}

export interface ScreenshotMetadata {
  fileName: string
  filePath: string
  createdAt: string
  fileSize: number
}

export interface DataPackMetadata {
  fileName: string
  name: string
  description: string
  version: string
  packFormat: number
  iconBase64?: string | null
  curseForgeId?: number | null
  modrinthId?: string | null
  source?: string | null
}

export interface ServerEntry {
  name: string
  ip: string
  iconBase64?: string | null
  acceptTextures?: boolean
}

export interface LanGameEntry {
  ip: string
  port: number
  motd: string
  worldName: string
  onlinePlayers: number
  maxPlayers: number
  gameVersion: string
}

export interface ServerState {
  name: string
  address: string
  isOnline: boolean
  ping: number
  onlinePlayers: number
  maxPlayers: number
  version: string
  description: string
  errorMessage: string
  iconBase64?: string | null
}

export interface ResourceVersion {
  id: string
  name: string
  versionNumber: string
  gameVersions: string[]
  loaders: string[]
  downloads: ResourceFile[]
  dependencies: ModrinthDependency[]
  datePublished: string
}

export interface ModrinthDependency {
  versionId: string | null
  projectId: string
  fileName: string | null
  dependencyType: string
}

export interface ResolvedDependency {
  projectId: string
  name: string
  iconUrl: string
  versionId: string
  versionNumber: string
  downloadUrl: string
  fileName: string
  category: string
  source: string
}

export interface GameSettingDto {
  name: string
  defaultValue: string
  currentValue: string
  description: string
  validValuesRaw: string
  introducedVersion: string
  isAvailableInCurrentVersion: boolean
  valueKind: string
}

export interface ModpackFileEntry {
  path: string
  downloadUrl: string | null
  size: number | null
}

/** CurseForge manifest 中 required:false 的可选模组条目（issue #129） */
export interface ModpackOptionalFile {
  projectId: number
  fileId: number
  /** 展示名（CF 文件名）；补全失败时为 `projectId:fileId` 占位 */
  name: string
  size: number | null
}

export interface ModpackParseResult {
  name: string
  summary: string | null
  author: string | null
  version: string | null
  gameVersion: string
  loader: string
  loaderVersion: string | null
  source: string
  files: ModpackFileEntry[]
  /** 可选模组清单，默认全部不勾选；仅 CurseForge 来源非空（issue #129） */
  optionalFiles?: ModpackOptionalFile[]
  hasOverrides: boolean
  fileCount: number
  overridesZip: string | null
  iconData: string | null
  /** 本地导入：上传临时文件句柄，随 /modpack/install 传回 */
  fileId?: string | null
  /** 整合包类型：modrinth / curseforge / qomicex / multimc / technic（issue #123 期1） */
  packType?: string | null
  /** MultiMC 导入：multimc-imports 解压根句柄，随 /modpack/multimc/import 传回 */
  sourceId?: string | null
  /** MultiMC 导入：源 zip / 文件夹绝对路径（解析阶段不落盘时用） */
  sourcePath?: string | null
}

export interface ModpackInstallRequest {
  name: string
  gameVersion: string
  loader: string | null
  loaderVersion: string | null
  maxMemory?: number
  gameDir: string
  versionIsolation: boolean
  modpackFiles: ModpackFileEntry[]
  /** 勾选安装的可选模组 fileId 列表（issue #129）；不传/空数组 = 全部不安装 */
  optionalFileIds?: number[] | null
  overridesZip: string | null
  iconData?: string | null
  modpackName?: string | null
  modpackVersion?: string | null
  modpackAuthor?: string | null
  modpackSummary?: string | null
  source?: string | null
  projectId?: string | null
  versionId?: string | null
  optifineVersion?: string | null
  /** 本地导入：parse 返回的临时文件句柄 */
  fileId?: string | null
  /** 本地导入：整合包绝对路径（parse-path 流程回传，后端直接读本地包体） */
  localPath?: string | null
  /**
   * 安装来源标记（issue #118）。**仅资源中心的两个安装对话框**发送
   * `'resource-center'`，后端据此把该实例标记为「可原地更新」。
   * 本地导入 / 拖入 / MultiMC / install-direct 一律不发送。
   */
  origin?: 'resource-center' | null
  /** 所选平台版本的发布时间（RFC3339，issue #118），更新排序的回退依据 */
  versionPublishedAt?: string | null
}

// --- 整合包原地更新（issue #118）---

/** 不可原地更新的原因码（与后端 `NotEligibleReason` 对齐）。 */
export type ModpackNotEligibleReason =
  | 'NOT_RESOURCE_CENTER'
  | 'UNSUPPORTED_SOURCE'
  | 'MISSING_IDENTITY'
  | 'NOT_VERSION_ISOLATED'
  | 'MISSING_MANIFEST'

/** 当前已安装版本的信息。 */
export interface ModpackCurrentVersion {
  versionId: string
  name?: string | null
  publishedAt?: string | null
  /** 当前版本是否仍在平台版本列表中（被作者删除时为 false）。 */
  presentOnPlatform: boolean
}

/** 一个可更新到的候选版本。 */
export interface ModpackUpdateCandidate {
  versionId: string
  name: string
  publishedAt?: string | null
  gameVersions: string[]
  loaders: string[]
  /** 该候选变更了 Minecraft 版本（UI 需显式标记 + 更强警告）。 */
  changesGameVersion: boolean
  /** 该候选变更加载器类型。 */
  changesLoader: boolean
}

/** `GET /instance/{id}/modpack/update-check` 响应。 */
export interface ModpackUpdateCheck {
  eligible: boolean
  reason?: ModpackNotEligibleReason | null
  current?: ModpackCurrentVersion | null
  updates: ModpackUpdateCandidate[]
  /**
   * 平台版本列表可能缺项（CF 分页失败 / 当前版本发布时间不可知）。
   * 为 true 时「没有更新」不可信，UI 必须提示用户而不是显示「已是最新」。
   */
  incomplete: boolean
}

/** 单条变更条目。 */
export interface ModpackChangeEntry {
  path: string
  kind: string
}

/** `POST /instance/{id}/modpack/update-preview` 响应。 */
export interface ModpackUpdatePreview {
  added: ModpackChangeEntry[]
  updated: ModpackChangeEntry[]
  /** 磁盘哈希 ≠ 清单哈希（用户改过）→ 更新时先备份再覆盖。 */
  locallyModified: ModpackChangeEntry[]
  removed: ModpackChangeEntry[]
  /** 新包已移除但用户改过 → 保留，不删除。 */
  keptModified: ModpackChangeEntry[]
  changesGameVersion: boolean
  changesLoader: boolean
}

export interface ModpackExportRequest {
  /** cf（CurseForge zip）、mr（Modrinth mrpack）、qml（Qomicex .qmodpack）或 qml2（Qomicex .qmodpack2） */
  format: 'cf' | 'mr' | 'qml' | 'qml2'
  includeSaves?: boolean
  includeScreenshots?: boolean
  /** 包含文件白名单（相对路径）；不传 = 全量（向后兼容），传入时由白名单决定包含 */
  includeFiles?: string[]
  /** 覆盖包名（trim 非空时生效，覆盖实例 modpackName） */
  name?: string
  /** 覆盖包版本（trim 非空时生效，覆盖实例 modpackVersion） */
  version?: string
  /** 覆盖作者（trim 非空时生效，覆盖实例 modpackAuthor；仅 CF manifest.json 写入，mrpack 无此字段） */
  author?: string
  /** 保存目标路径（系统保存对话框选择的完整路径）；不传则后端保留临时产物，前端经 download 端点取字节 */
  targetPath?: string
  /** `.qmodpack2`（v2）导出选项；仅 format=qml2 时使用 */
  qmodpack2?: Qmodpack2ExportOptions
}

/** `.qmodpack2` 导出选项（高级设置 + 导出前选项） */
export interface Qmodpack2ExportOptions {
  savesSbk?: boolean
  optimizeResourcepacks?: boolean
  minifyShaderpacks?: boolean
  noLookup?: boolean
  skipVerify?: boolean
  meta?: Qmodpack2ManualMeta
}

/** `.qmodpack2` 手工高级设置（覆盖自动检测） */
export interface Qmodpack2ManualMeta {
  jvmArgs?: string[]
  maxMemory?: number
  components?: Qmodpack2Component[]
  patches?: Qmodpack2Patch[]
  libraries?: Qmodpack2Library[]
}

export interface Qmodpack2Component {
  uid: string
  version?: string
  /** local | remote */
  source?: 'local' | 'remote' | string
  /** local 时的补丁路径（相对实例目录，如 patches/xxx.json） */
  patch?: string
  dependencyOnly?: boolean
}

export interface Qmodpack2Patch {
  uid: string
  /** local 文件绝对路径 */
  path?: string
  /** remote URL */
  url?: string
}

export interface Qmodpack2Library {
  /** maven 相对路径 */
  path: string
  /** 本地文件绝对路径 */
  file?: string
  url?: string
}

/** 导出文件树节点（GET /modpack/export/files/{instanceId}） */
export interface ModpackExportFileNode {
  name: string
  /** 相对路径（`/` 分隔） */
  path: string
  type: 'dir' | 'file'
  /** 文件大小；目录为子树累计大小（字节） */
  size: number
  /** 子树文件总数 */
  fileCount: number
  children?: ModpackExportFileNode[]
}

export interface ModpackInstallDirectRequest {
  id: string
  type?: string
  projectId?: string
  fileId?: string
  path?: string
  gameDir: string
  versionIsolation?: boolean
  maxMemory?: number
}

export interface ModpackInstallDirectResult {
  instanceId: string
}

/** MultiMC 导入解析结果（POST /modpack/multimc/parse | parse-folder）。 */
export interface MultiMcParseResult {
  /** zip 上传：{BaseDir}/temp/multimc-imports/{uuid} 句柄 */
  sourceId?: string
  /** 文件夹：实例根目录绝对路径 */
  sourcePath?: string
  name: string
  gameVersion: string
  loader: string
  loaderVersion: string | null
  iconData?: string | null
  /** 恒为 "multimc"（文件夹入口） */
  packType?: string | null
}

/** MultiMC 导入请求（POST /modpack/multimc/import）。 */
export interface MultiMcImportRequest {
  sourceId?: string
  sourcePath?: string
  name: string
  gameDir: string
  versionIsolation: boolean
}

export interface NatTypeResult {
  type: 'cone' | 'symmetric' | 'blocked' | 'unknown'
  /** 判定依据/失败原因：结构化 code + 参数，由前端按语言翻译（不下发英文散文） */
  reason: NatReason
  publicIp: string | null
  publicPort: number | null
}

/** NAT 判定原因（对应后端 NatReason 枚举，`code` 用于 i18n 查表） */
export interface NatReason {
  code:
    | 'endpointIndependentMapping'
    | 'addressDependentMapping'
    | 'addressAndPortDependentMapping'
    | 'singleServerResponded'
    | 'noServerResponded'
    | 'noServerResolvable'
    | 'resolveTimeout'
    | 'udpBindFailed'
    | 'probeSendFailed'
  servers?: number
  responded?: number
  port?: number
  error?: string
}

export interface SkinProfile {
  profileId: string | null
  profileName: string | null
  skinUrl: string
  capeUrl: string | null
  model: string
  skinSource?: string
}

/** 皮肤库条目（GET /skin/library）。issue #407 */
export interface LibrarySkin {
  id: string
  name: string
  model: string
  source: string
  createdAt: number
  /** 贴图内容哈希（sha256 前 16 字节），用于去重；旧条目可能缺失。 */
  hash?: string
}

/**
 * 在线目录条目（GET /skin/catalog）。`id` 的格式由 `source` 决定：
 * SkinMC UUID / MineSkin 64 位纹理哈希 / LittleSkin 数字 tid / 红石中继站 24 位十六进制资源 id。
 */
export interface CatalogSkin {
  source: string
  id: string
  name: string
  model: string
}

/** 在线玩家查询结果（GET /skin/lookup?query=）。 */
export interface PlayerLookup {
  uuid: string
  name: string
  model: string
  skinUrl: string
}

export interface CatalogPage {
  source: string
  items: CatalogSkin[]
  next: string | null
  /** SkinMC 请求失败时后端已自动切到 MineSkin。 */
  fallback: boolean
}

/** 微软披风（GET /minecraft/profile 的 capes 数组项）。 */
export interface McCape {
  id: string
  state: string
  alias?: string | null
}
