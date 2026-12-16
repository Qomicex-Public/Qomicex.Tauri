# ADR-150：Android 双默认游戏目录与目录打开

## 背景

Android 上 README/ADR-135 的「官方启动器目录」实际是应用私有 `files/game`，名称误导；同时缺少公共存储目录，用户的 Mod/存档无法在系统文件管理器中访问。所有「打开文件夹」后端走 `open::that_detached`，Android 无桌面 shell，全部失败；且私有目录系统文件管理器无法进入。

## 决策

1. Android 固定展示两个默认目录：**私有目录**（默认，`{QOMICEX_HOME}/game`）和 **公有目录**（当前用户共享存储根的 `QML/games`，标准设备即 `/storage/emulated/0/QML/games`；共享存储根由 Kotlin `Environment.getExternalStorageDirectory()` 解析并经 `QOMICEX_PUBLIC_GAMES_DIR` 传给后端；解析失败时 `/systeminfo` 不返回 `publicGameDir`，前端不展示公有目录，不回退到写死的 user 0 路径）。后端 `/systeminfo` 新增 `privateGameDir` / `publicGameDir`；桌面端保持 ADR-135 官方启动器目录不变。
2. 公有目录需要 Android 存储权限：API 30+ 引导到 `MANAGE_EXTERNAL_STORAGE` 的应用详情授权页，API 29- 请求传统外部存储写权限；未授权时保留私有目录并提示，不切换。授权后从设置页返回时自动切换到待切换的公有目录。
3. Android 端所有打开文件夹入口（实例、Mod/资源包/Shader/数据包/存档/截图、日志、背景、Java 目录等）统一打开应用内文件夹浏览器；桌面端继续使用系统资源管理器。后端 `/settings/list-dir` 提供目录列举，`/settings/backgrounds-dir` 提供背景目录路径。后端 Android 分支不再使用 `open::that_detached` 并返回明确错误。
4. Android 卡片 hover 操作区采用输入模态检测（`data-input-modality`）：触摸点击卡片先展开操作菜单；外接鼠标移动/点击切回 PC hover 模式；Mod/资源等更多按钮与右键菜单触摸长按可直接触达。

## 验证

- Android 新装默认目录为私有目录；目录管理显示私有/公有两个固定项；授权后可切换公有目录并持久化。
- 实例/Mod/日志/背景等打开文件夹在 Android 打开应用内浏览器，可进入子目录、返回上级、复制路径；桌面行为不变。
- 触摸卡片点击展开操作菜单、点外部关闭；鼠标 hover 路径回归正常；长按打开上下文菜单。

Refs: #546 #547 #551
