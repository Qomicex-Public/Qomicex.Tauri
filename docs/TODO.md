# 待办清单

> 最近核对：2026-12-18。已完成项与不采纳项见文末归档。
>
> ⚠️ **本文件是唯一事实源**。`docs/junsi-dev-docs/8-部署运维/TODO.md` 是文档索引内的指针，
> 不重复维护列表 —— 改待办请只改本文件。

## 待办（活跃）

### 由 2026-12-18 Android / MobileGlues 实测产生

- **MobileGlues PR 待合入与 pin bump**：平台层 PR [`Qomicex.Platform#19`](https://github.com/Qomicex-Public/Qomicex.Platform/pull/19)
  合入后，在 [`Qomicex.Tauri#570`](https://github.com/Qomicex-Public/Qomicex.Tauri/pull/570) bump `qomicex-platform`
  pin 与 `Cargo.lock` 并转正式 PR。
- **Android 真机 arm64 验证**：当前只在 MuMu Android 12 x86_64 模拟器完成冒烟（NG-GL4ES 与 MobileGlues 均可进入
  Minecraft 1.20.1 主菜单）；真机 arm64 的渲染器、窗口层、输入与精确退出码仍待实测。
- **MobileGlues 稳定性**：MuMu Android 12 x86_64 模拟器上主菜单停留约 100 秒后，进程在
  `libmobileglues.so (glTexImage2D)` → emulator `libGLESv2_enc.so (GL2Encoder::s_glTexImage2D)` memcpy 中
  SIGSEGV；同期 NG-GL4ES 保持存活。需真机与上游复测定位，本仓暂不绕过。
- **Zink 渲染器**：后置，暂未接入清单与设置（见 ADR-148）。
- **MobileGlues 未安装引导**：启动/接口会返回带来源链接的可读错误，但应用内一键跳转安装插件 APK 的引导尚未实现
  （见 ADR-148 风险项）。

### 由 2026-10-09 全项目 Review 产生

详见 [`2-架构设计/项目全景Review-2026-10.md`](junsi-dev-docs/2-架构设计/项目全景Review-2026-10.md)。

14 条（#225–#238；#239–#242 与 #233–#238 重复）**已全部处理**，见文末归档。
`#242` 中唯一保留待决策的一项：`tauri.conf.json` 的 `identifier` 仍为模板值
`com.tauri-app.qomicex-launcher` —— 决策与后续迁移要求见
[ADR-110](junsi-dev-docs/1-决策记录/ADR-110-保持tauri-identifier为模板值-com-tauri-app-qomicex-launcher-issue-238.md)。

### 由 2026-10-09 Review 产生（未建 issue，需人决策）

- **ADR 编号重复**：`ADR-015` ×2（版权隐私入口 / NAT 检测）、`ADR-102` ×2（Forge 加载器版本 / Technic SingleZip）。
  需决定是重编号还是加后缀，涉及历史 ADR 的交叉引用（2026-12-18 复核：当前 148 篇 ADR 文件，重复仍为这两组）。
- **ADR 编号缺失**：`003`、`041`、`056`、`057`、`058` 空缺（2026-12-18 复核仍空缺）。
- **前端无单测框架**：`playwright` 仅用于 `scripts/harness/`，需决定是否引入 vitest。
  现状：`scripts/test-*.mjs`（用仓库自带 tsc 编译真实源码后断言）覆盖 deepLink / updateChannel /
  i18n 步骤键 / plugin 主题同步等场景，属零依赖方案。
- **`src/theme/selfcheck.ts` 不受类型检查**（`tsconfig.json` 的 `exclude`）：该脚本用 `node:fs` 与
  `process`，而 tsconfig 面向 DOM，直接取消 exclude 会报 TS2307/TS2580（实测）。它可独立运行并通过
  （`node --experimental-strip-types src/theme/selfcheck.ts` 输出 `ok`）。若要纳入检查，需单独建
  一份带 `@types/node` 的 tsconfig。见 [ADR-109](junsi-dev-docs/1-决策记录/ADR-109-宿主Tailwind复用plugin-ui-preset-统一rounded-xl口径并收敛设置到DOM的双写-issue-238.md)。
- **全量 Prettier**：以 `AGENTS.md` §8「工具链现状」为准（2026-10-22 实测 380 个首方文件不符；数字随时间变化），
  必须作为一次独立的 `style:` 提交排期，不要顺手格式化。

## 技术债备忘（ponytail 有意简化，非 bug，等真实痛点再升级）

- `src/lib/simple-cache.ts` / `src/api/skin.ts`：全局内存缓存无淘汰，内存敏感时需 LRU
- `src-tauri/src/ipc.rs:260`：导出响应整体缓冲进内存，大文件应走 `ipc_stream`
- `src/pages/Accounts.tsx:96`：shift-select 搜索变化时区间选择漂移（MVP 可接受）
- CI（debug.yml / release.yml）：QEMU 下 pnpm tarball 校验异常的 workaround
- `resource_center.rs:708`：「全部」聚合源 total 为各源之和（近似）；FTB 整合包分页已由 913616b 修复

## 归档（已完成 / 不采纳，勿重复立项）

| 项 | 结果 |
|----|------|
| Android 移动端基础能力（进程内后端、JVM Service、渲染器与窗口层、精确退出码、双默认目录） | **已实现**：ADR-146 / 147 / 148 / 149 / 150，含 x86_64 模拟器主菜单冒烟 |
| FreeBSD x64/ARM64、Linux LoongArch64 与 Android 三 ABI 的 CI 交叉编译及发布产物 | **已实现**：ADR-151，`.github/workflows/reusable-platform-build.yml`；FreeBSD 走 `/usr/local` 布局 modern pkgng `.pkg` + system 自更新 zip，LoongArch64 产出 deb/rpm + system 自更新 zip |
| Android 渲染器设置（全局/实例、分辨率缩放、帧率上限） | **已实现**：PR #565（a0b82ebb），清单来自 `/api/renderer` |
| Android 自更新改用 APK 并拉起系统安装器、初始化资源向导补齐 | **已实现（待合并）**：提交 a1a57ebe / bb68bde9 及后续提交，位于 `feat/android-update-and-init-resources` 分支 |
| Android 通知栏停止、目录/卡片触屏适配 | **已实现**：PR #566（38d2c63e） |
| Android 16KB 页对齐、旧目录迁移 | **已实现**：f9370bf4 / #550 |
| Issue #86 主页插件组件位置重置 | 已修复，PR #91 合并（73d9361） |
| Issue #85 整合包 gameVersion 污染 | 已修复，PR #87 合并 |
| CF 在线整合包预览参数占位（原 modpack.rs:1312 TODO） | **不采纳**：install 管线下载 zip 后经 parse_curseforge_manifest 自动补全，安装完整可用；预览时提前下整个 zip 成本 > 收益 |
| mcmod 中文名 enrich（原 instance_files.rs:1001 TODO） | **已实现**（list_mods 442-479 行回填 + 前端 ModCard 消费），TODO 注释为过时残留已删 |
| skin.rs 换 axum Multipart（原 skin.rs:907 TODO） | **不采纳**：手写解析工作正常，换库是纯重构无行为变化 |
| FTB 翻页重复 | 已修复（913616b），聚合源 total 近似维持现状 |
| UpdateDialog 插件下载 cancel 语义 | 已随 b080e12 下载中心链路重写，待办失效 |
| 源码注释 ADR 引用错位（5 组 20+ 处） | **已修复**（2026-10-09）：081→085、087→100、103→105、082→084、4 处补 100 |
| `模块划分.md` / `完整项目架构图.md` / `构建部署.md` / `技术选型.md` 过时 | **已修复**（2026-10-09）：移除 C# 时代内容，计数改为实测值 |
| Issue #225–#238（14 条，含 #239–#242 重复项） | **已修复**（2026-10-10）：安全 #225/#226/#227、正确性 #228/#229/#230/#231/#232/#235、前端 #236、改进 #233/#234/#237/#238。方案见 ADR-109 / ADR-110，DTO 与端点变更已同步 `3-API规范/API列表.md` |
