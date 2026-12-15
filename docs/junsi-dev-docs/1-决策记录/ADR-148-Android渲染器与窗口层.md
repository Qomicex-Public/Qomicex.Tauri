# ADR-148 Android 渲染器与窗口层

| 项目 | 内容 |
|---|---|
| 状态 | 提议中 |
| 日期 | 2026-12-14 |
| 提案人 | AI Agent |
| 审批人 | JunSi_233 |
| 关联 | issue #545；ADR-147 |

## 背景

ADR-147 把 JVM 放进 `:game` 前台 Service，由 libjli 的 `JLI_Launch` 承载，进程结束即游戏结束。该 ADR 明确把渲染器 `.so` 与 EGL 参数列为范围外，因此当前 `qomicex_platform::JvmLaunchPlan.renderer_library` 恒为 `None`（`Qomicex.Platform/src/plan.rs` 注释标注占位），`env` 亦为空。Android 上 JVM 能启动并执行到 LWJGL 初始化，但拿不到 GL 实现，画面无法初始化。

平台侧已有能力：`Qomicex.Libraries` 的 `/api/adaptation?os=android&arch=…&version=<LWJGL 桶>` 返回 Android LWJGL natives（lwjgl / opengl / sdl / shaderc / spvc / vma / stb / openal / jemalloc / freetype）、`jvm` 参数模板，以及按渲染器分组的 `env`。实测（arm64，3.4.3）：

- `jvm`：`-Dorg.lwjgl.opengl.libname=${render_library}`
- `gl4es` 分组 env：`LIBGL_ES=3`、`LIBGL_GL=21`
- `zink` 分组 env：`GALLIUM_DRIVER=zink`、`MESA_GL_VERSION_OVERRIDE=3.3`

Libraries 只托管 LWJGL natives 与参数模板，不托管渲染器 `.so`。

## 决策

1. **窗口层仍用 `GameService` + AIDL 单通道，Surface 经 AIDL 传给 `:game`**。主进程 `MainActivity` 在游戏运行时叠加全屏 `SurfaceView`，通过 `IGameService.setSurface()` 把 `Surface` 交给 `:game` 的 `GameService`；`surfaceChanged` / `surfaceDestroyed` 走同一接口。JVM 仍在 `GameService` 内启动，日志与退出仍经 `IGameCallback` 回传主进程。
   - 不新增 `GameActivity`：多一个进程内 Activity 会多一条生命周期与回调线路，而且日志/退出仍必须跨进程回到主进程的句柄注册表，AIDL 省不掉。
   - `Surface` 是 `Parcelable`，跨进程交给渲染方是 Android 的常规用法；EGL 初始化发生在 `:game` 进程（`PlatformBridge.setupBridgeWindow`），主进程只提供窗口。
   - 输入事件后续复用同一 AIDL 通道（#554），不新开路径。
2. **渲染器矩阵**：

   | 渲染器 | 许可 | 形态 | 条件与说明 |
   |---|---|---|---|
   | NG-GL4ES | MIT | 内置默认 | `libng_gl4es.so` 约 2.3MB、`libshaderconv.so` 约 8MB；支持到 1.21.4；不依赖 Vulkan |
   | MobileGlues | LGPL-2.1 | 可选插件 APK | 上游只发 APK，不打包进启动器；检测到已安装时把该 APK 的 `nativeLibraryDir` 加入 `LD_LIBRARY_PATH` 并设置 libname |
   | Zink | — | 后置 | 1.20.1 原版不需要；要求 Vulkan 1.0 加 `KHR_maintenance1/5`、`dynamic_rendering`、`robustness2`，1.17+ 还需 `VK_EXT_depth_clip_enable`；仅在 Adreno 6xx/7xx + Turnip 或 Mali-G7x 级别稳定 |

3. **`.so` 放置与加载**：内置渲染器 `.so` 放 APK `lib/<abi>/`；`-Dorg.lwjgl.opengl.libname` 传**裸 soname**（`libng_gl4es.so`），只有数据目录内的库才传全路径。`LD_LIBRARY_PATH` 需包含 app 的 `nativeLibraryDir`、`jre/lib`、`jre/lib/server`；bionic 运行时必须经 `android_update_LD_LIBRARY_PATH` 刷新，`jvm_launch.rs` 已有该逻辑，复用到渲染器目录。
4. **LWJGL/GLFW**：使用 Libraries 提供的 Android natives。Minecraft 依赖 `org.lwjgl.glfw`，Android 无 GLFW 实现，必须注入 Java 侧 GLFW stub（与 Pojav/FCL 同做法的自有实现），不允许为此改动 Minecraft 类或禁用窗口。
5. **渲染器参数经既有字段下发，core 零改动**：所有渲染器所需参数走 core 已公开的 `LaunchOptions` 字段——libname 与渲染器标记放 `JavaOptions.extra_jvm_args`（如 `-Dorg.lwjgl.opengl.libname=libng_gl4es.so`、`-Dqomicex.renderer=ng-gl4es`），Android 版 LWJGL natives 走 `LaunchOptions.extra_libraries`，剔除桌面 natives 走 `remove_libraries`。渲染器相关环境变量由平台层在 `:game` 启动时读取 `-Dqomicex.renderer=` 后派生（ng-gl4es → `LIBGL_ES/LIBGL_GL/LIBGL_NORMALIZE`；zink → `GALLIUM_DRIVER/MESA_*`）。`JvmLaunchPlan.renderer_library` 与 `env` 保持占位（`None` / 空），是否把它们提升为一等字段由 core 团队后续决定，不在本任务内。
6. **缺失即明确失败**：渲染器 `.so` 或插件渲染器不可用时，启动前返回可读错误（哪个渲染器、缺哪个文件），不允许进入 JVM 后再崩溃。

## 方案细节

### EGL 桥

调用链固定为：

1. `setupBridgeWindow(Surface)` 收到 Surface；
2. `ANativeWindow_fromSurface` 取得原生窗口；
3. `eglGetDisplay(EGL_DEFAULT_DISPLAY)` 并调用 **`eglInitialize`**；返回 `EGL_FALSE` 时终止并回传可读错误（不得继续 `eglChooseConfig`，否则只会得到 `EGL_NOT_INITIALIZED`）；
4. `eglChooseConfig`，按 `LIBGL_ES` 选 ES2 或 ES3；无匹配配置时同样回传可读错误；
5. `eglCreateContext` 与 `eglCreateWindowSurface`；
6. `eglMakeCurrent`，每次前后台切换后重新绑定，随后由渲染线程 swap。

GL4ES 还需注册 `set_getmainfbsize`，否则窗口尺寸查询失效。

### Surface 生命周期

- `surfaceCreated` / `surfaceChanged`：更新 EGL 表面尺寸并重建 window surface；
- `surfaceDestroyed`：先 `eglMakeCurrent(EGL_NO_SURFACE)` 再释放表面，避免 Surface 悬垂；
- 旋转与切后台按 `GameActivity` 生命周期处理，不单独监听系统配置变化。

以上回调由 `GameActivity` 驱动，经 AIDL 或同进程直调通知 native 侧。

### 插件渲染器发现

仅按明确包名白名单查询已安装包，并在加载其原生库前**校验 APK 签名**：与内置的可信证书摘要逐项比对，不匹配（含调试签名、仿冒包）一律拒绝加载并提示用户重新安装官方版本。包名不构成信任依据。通过校验后才取 `ApplicationInfo.nativeLibraryDir` 加入搜索路径，不做广泛包扫描。

### 许可证

内置 NG-GL4ES 保留 MIT 声明文件；MobileGlues 不打包，仅在 UI 提示用户自行安装并附来源链接。

### 不做（本 ADR 范围外）

输入事件（触摸、虚拟控制器 #554）、Zink 的落地与设备白名单、渲染器运行期切换。

## 影响

- `Qomicex.Platform`：新增 EGL 桥与窗口层 FFI；`jvm_launch.rs` 按 `-Dqomicex.renderer=` 派生渲染器 env，并把 `LD_LIBRARY_PATH` 组装扩展到渲染器目录；`plan.rs` 不变（`renderer_library` 保持占位）
- 主仓后端：启动时按所选渲染器拼 `JavaOptions.extra_jvm_args`、`extra_libraries` 与 `remove_libraries`（均为 core 既有字段，不改 core）
- 主仓 Android：`src-tauri/gen/android` 的 `MainActivity` 增加全屏 `SurfaceView` 覆盖层并在游戏运行时显示；`IGameService` 增加 `setSurface` / `surfaceChanged` / `surfaceDestroyed`；`GameService` 转发到平台 EGL 桥；渲染器选择 UI 与缺失提示
- APK 体积：内置 NG-GL4ES 增加约 10MB natives（按 abi 分别计）
- 桌面：无行为变化，`renderer_library` 仍为 `None`，构建产物不新增 `.so`

## 风险与未决

- **窗口层改动集中在一处**：`MainActivity` 负责显示 Surface 覆盖层，`IGameService` 增加三个 Surface 方法；ADR-147 的启动链路（Service 内启动 JVM、AIDL 回传日志与退出）保持不变
- **GLFW stub 是长期维护面**：LWJGL 版本升级时 stub 需跟随，签名或回调变更会直接导致游戏启动失败
- **输入事件未定方案**：本 ADR 只保证渲染与窗口可用，触摸与虚拟控制器留待 #554；触摸需要从主进程的 Surface 覆盖层经同一 AIDL 通道转发
- **设备覆盖有限**：GL4ES 家族在部分 GPU 上花屏，Zink 门槛高；未做真机矩阵前不对「广泛兼容」做承诺
- **MobileGlues 插件路径的用户体验**：插件未安装时需明确提示与一键跳转，否则用户只会看到启动失败

## 验收

1. arm64 真机启动 Minecraft 1.20.1 进入主菜单，附截图；日志含 LWJGL 版本行与 OpenGL 版本行
2. 移除渲染器 `.so` 后启动：进程不启动且返回可读错误
3. 桌面构建产物无新增 `.so`，非 Android 目标的 `extra_jvm_args` 不含渲染器参数、`renderer_library` 仍为 `None`

## 修订记录

| 日期 | 版本 | 修改内容 | 修改人 |
|---|---|---|---|
| 2026-12-14 | v1.0 | 初版创建 | AI Agent |
| 2026-12-14 | v1.1 | 决策 5 改为经既有字段下发（`extra_jvm_args` / `extra_libraries` / `remove_libraries`），env 由平台按 `-Dqomicex.renderer=` 派生，明确 core 零改动 | AI Agent |
| 2026-12-14 | v1.2 | EGL 桥补 `eglInitialize` 与失败处理；插件渲染器加载前校验 APK 签名摘要 | AI Agent |
| 2026-12-14 | v1.3 | 决策 1 改为 Service + AIDL 单通道、Surface 经 AIDL 传递，不新增 Activity；影响与风险同步 | AI Agent |
