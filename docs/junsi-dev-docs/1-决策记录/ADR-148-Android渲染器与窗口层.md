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

3. **`.so` 放置与加载**：渲染器与 `libpojavexec.so` 均不随 APK 分发，按 ABI 在线下载到应用数据目录；渲染器落盘到 `{BaseDir}/renderers/<renderer>/<version>/<abi>/`。`-Dorg.lwjgl.opengl.libname` 传**安装后的完整路径**（如 `<BaseDir>/renderers/ng-gl4es/<version>/<abi>/libng_gl4es.so`），不使用裸 soname。`LD_LIBRARY_PATH` 需包含渲染器目录、app 的 `nativeLibraryDir`、`jre/lib`、`jre/lib/server`；bionic 运行时必须经 `android_update_LD_LIBRARY_PATH` 刷新，`jvm_launch.rs` 已有该逻辑。
4. **LWJGL/GLFW**：使用 Libraries 提供的 Android natives。Minecraft 依赖 `org.lwjgl.glfw`，Android 无 GLFW 实现，必须注入 Java 侧 GLFW stub（与 Pojav/FCL 同做法的自有实现），不允许为此改动 Minecraft 类或禁用窗口。
5. **渲染器参数经既有字段下发，core 零改动**：所有渲染器所需参数走 core 已公开的 `LaunchOptions` 字段——libname 与渲染器标记放 `JavaOptions.extra_jvm_args`（如 `-Dorg.lwjgl.opengl.libname=<BaseDir>/renderers/ng-gl4es/<version>/<abi>/libng_gl4es.so`、`-Dqomicex.renderer=ng-gl4es`），Android 版 LWJGL natives 走 `LaunchOptions.extra_libraries`，剔除桌面 natives 走 `remove_libraries`。渲染器相关环境变量由平台层在 `:game` 启动时读取 `-Dqomicex.renderer=` 后派生（ng-gl4es → `LIBGL_ES/LIBGL_GL/LIBGL_NORMALIZE`；zink → `GALLIUM_DRIVER/MESA_*`）。`JvmLaunchPlan.renderer_library` 与 `env` 保持占位（`None` / 空），是否把它们提升为一等字段由 core 团队后续决定，不在本任务内。
6. **缺失即明确失败**：渲染器 `.so` 或插件渲染器不可用时，启动前尝试按 ABI 补全下载与校验；网络、清单、下载或校验失败时返回可读错误（哪个渲染器、缺哪个文件），不允许进入 JVM 后再崩溃。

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

### ExecBridge 契约

`libpojavexec.so` 需要从 Android 侧接收窗口、输入与剪贴板事件。Pojav 的旧接口分散在 `net.kdt.pojavlaunch.*` 与 dalvik 侧 `org.lwjgl.glfw.CallbackBridge`，本仓已把 dalvik 侧入口统一为启动器自有类 `com.qomicex.platform.ExecBridge`，由 `libpojavexec.so` 的 `JNI_OnLoad` 注册：

- Kotlin `object`，17 个方法全部 `@JvmStatic external`（Kotlin `object` 的普通 `external fun` 会带实例接收者，`RegisterNatives` 签名必须与静态方法一致）：
  `setupBridgeWindow` / `releaseBridgeWindow`、`sendKey` / `sendChar` / `sendCursorPos` / `sendCursorEnter` / `sendMouseButton` / `sendScroll` / `sendScreenSize`、`setGrabbing` / `setWindowAttrib`、`getContentScale` / `getClipboard` / `setClipboard`、`setGamepadButton` / `setGamepadAxis` / `resetGamepad`。
- 加载方式：库不在 APK 的 `nativeLibraryDir`，而在应用数据根目录 `<ApplicationInfo.dataDir>/exec/libpojavexec.so`；`ExecBridge.install(appDataDir)` 用绝对路径 `System.load`。`QomicexApplication.onCreate` 在主进程与 `:game` 进程都尝试提前加载：首次安装时库尚未下载，主进程这次加载会失败且当前**不会**在下载完成后自动重试；主进程路径不实际消费 `ExecBridge`，真正绑定发生在 `:game` 进程（它在后端 `ensure_installed` 完成后才启动），因此 JVM 启动前 ART 侧 JNI 绑定已就绪。若后续主进程需要调用 `ExecBridge`，必须在下载完成后补一次显式 `ExecBridge.install` 重试。
- 线程与队列：`send*` 任意线程可调用，只入固定 8000 槽队列，渲染线程 `glfwPollEvents`（`pojavPumpEvents`）消费；满队列丢弃并累计计数；`setupBridgeWindow`/`releaseBridgeWindow` 在 UI 线程调用且必须早于 `glfwInit`；`getContentScale`/`getClipboard`/`setClipboard` 可能在渲染线程调用，`libpojavexec.so` 用缓存 `JavaVM*` 做 `AttachCurrentThread`。
- 可选回调：`ExecBridge.onGrabStateChanged(grabbing)`、`onDirectInputEnable()` 存在时被调用，缺失则静默跳过；启动器据此切换触摸的绝对/相对鼠标模式。`ExecBridge.accessAndroidClipboard(action, copy)` 为可选 helper，C 侧优先调用，否则回退到 `ActivityThread.currentApplication()` + `ClipboardManager` 反射。
- 手柄状态：`libpojavexec.so` 维护一份 `GLFWgamepadstate`（15 个按钮 + 6 个轴），`setGamepadButton`/`setGamepadAxis` 写对应下标、`resetGamepad` 清零；Android `KEYCODE_BUTTON_*` / `AXIS_*` 到 GLFW 索引的映射由启动器 Kotlin 层负责。
- 旧别名只保留 `net.kdt.pojavlaunch.utils.JREUtils.setupBridgeWindow` / `releaseBridgeWindow` 转发；其余 `net.kdt.*` 与旧 `org.lwjgl.glfw.CallbackBridge` native 入口不保留。
- 完整方法签名与源码说明见 Labs 仓库 `docs/exec-bridge.md`。

### libpojavexec.so 分发与实例 natives 加载

- 产物由 Qomicex.Libraries 的 `workflow/build-pojavexec.sh` 按 ABI 构建，经 Release `pojavexec-<version>` 与索引 `pojavexec/index.json` 分发；启动器从 `/api/pojavexec?os=android&arch=<arch>` 读取清单，按当前 ABI 选择资产。
- 下载由后端 `services/pojavexec.rs` 完成：复用已有文件时会校验清单声明的大小与 SHA1；新下载文件流式校验 SHA1（当前不在下载路径重复校验清单大小），先写入 `.tmp` 临时目录；安装时若目标已存在会先删除旧文件再 `rename` 新文件，两步之间目标文件短暂不存在，且 `rename` 失败不会恢复旧文件（不是原子替换）；失败返回含期望/实际 SHA1 的可读错误。渲染器目录 `renderers.rs` 采用同样的“已有文件校验大小、新下载校验 SHA1、先删旧目录再 rename”流程。
- 启动前 `endpoints/instance.rs` 先 `ensure_installed`，失败清进度并返回 `POJAVEXEC_UNAVAILABLE`，不进入 JVM。
- 游戏 JVM 内 GLFW 替身会调用 `System.loadLibrary("pojavexec")`。为避免在 Android 上对同一 `.so` 的绝对路径加载与 soname 加载产生第二份动态库实例（bionic 的 JVM/native 状态会分叉，`runtimeJavaVMPtr` 永远为空），`GameService` 在启动 JVM 前把 `<ApplicationInfo.dataDir>/exec` 追加到最后一个 `-Djava.library.path=` 参数，使 `System.loadLibrary("pojavexec")` 直接命中 `ExecBridge.install` 已用绝对路径加载的同一文件。不能在 gameDir 的 natives 目录创建符号链接：Android 公有存储（FUSE）拒绝 `symlink`，会导致公有游戏目录无法启动；复制 `.so` 则会引入第二份实例。另有公有游戏目录时，`GameService` 先把其中的 natives 复制到 `<ApplicationInfo.dataDir>/natives` 并改写 `java.library.path` 及相关 `-D` 目录参数，绕过 Android 链接器 `classloader-namespace` 无法访问共享存储的限制。
- 桌面平台不请求清单、不下载，`ensure_installed` 返回 `Ok(None)`/空列表。

### 渲染器预载与运行环境

平台层 `Qomicex.Platform/src/android/jvm_launch.rs` 在 `:game` 进程启动 JVM 前完成三件事：

1. 从 `plan.jvm_args` 读取 `-Dqomicex.renderer=<id>`，派生渲染器环境变量并写入子进程/本进程 env：
   - `ng-gl4es`：`POJAV_RENDERER=opengles3`、`FORCE_VSYNC=false`、`LIBGL_ES=3`、`LIBGL_GL=31`、`LIBGL_NORMALIZE=1`、`LIBGL_MIPMAP=3`、`LIBGL_NOINTOVLHACK=1`、`LIBGL_NOERROR=1`、`LIBGL_USE_MC_COLOR=1`（按 FCL 的 NGGL4ES 配置补齐）；
   - `zink`：`POJAV_RENDERER=vulkan_zink`、`FORCE_VSYNC=false` 及对应的 Gallium/Mesa 变量；
   - 未知渲染器记录告警，不污染已有 env。
2. `preload_renderer_library` 在 JVM 启动前 `dlopen` 预载渲染器库（`RTLD_NOW | RTLD_LOCAL`，不卸载）。这样 GL4ES 的硬件检测/初始化在游戏 EGL 上下文建立之前完成，避免初始化时销毁游戏已创建的 EGL 上下文。
3. 按 `plan.cwd` 切换进程工作目录到实例目录，JVM 返回后恢复原目录；工作目录错误时直接返回可读错误。`LD_LIBRARY_PATH` 同时包含 JRE `lib/server`、`jre/lib` 与渲染器目录（平台已通过 `android_update_LD_LIBRARY_PATH` 刷新）。

另外，core `services/launch/process.rs` 的 `LogGate` 增加 ready 标记：ready 之后即使 `pid == 0` 的日志行也会正常转发，避免渲染器/JVM 早期日志在 `:game` 路径被误丢。

### Android 渲染器设置（#553）

- 全局 `settings.json` 新增 `androidResolutionScale`（25–100，默认 100）与 `androidMaxFrameRate`（0 = 不限，10–260，默认 0），与既有 `androidRenderer`（默认 `ng-gl4es`）一并在读写时钳位/清理无效值。
- 实例独立配置 `qomicex.json` 支持同名可选覆盖字段 `androidRenderer` / `androidResolutionScale` / `androidMaxFrameRate`：`null` 或缺失跟随全局，写入前校验渲染器 id 字符集并规范化数值范围。
- 生效值按「实例 → 全局 → 默认」合并；普通启动与联机建房在 Android 下都先 `ensure_installed` 所选渲染器，再通过既有 `extra_jvm_args` 追加 `-Dorg.lwjgl.opengl.libname=<安装路径>`、`-Dqomicex.renderer=<id>`、`-Dqomicex.resolutionScale=<0.25–1>`、`-Dqomicex.maxFrameRate=<n>`。`JvmLaunchPlan.renderer_library` 仍保持 `None`（由平台层按 libname 预载）。
- 帧率上限大于 0 时，启动前校验 `options.json` 版本定义后将 `maxFps` 按行替换写入 `options.txt`，采用同目录临时文件 + rename 原子替换，写失败保留原文件并记录日志；选择「不限」（0）时不修改游戏内设置。
- 前端设置页与实例设置页的渲染器区块仅在 Android 平台渲染；渲染器选项来自 `/api/renderer` 清单（当前清单仅提供 `ng-gl4es`，不硬编码 Zink / VirGL）。
- 分辨率缩放参数已随启动 plan 下发；实际帧缓冲缩放由平台/原生层消费该参数实现，本次主仓改动不修改 `libpojavexec`。

### Android 兼容库适配

- `services/compat_libraries.rs` 的 `android_platform_arch` 补齐 `x86_64 -> x64` 映射，保证 x86_64 模拟器/设备拿到 Android x64 的 LWJGL natives。
- 移除桌面 natives 的规则从固定字符串扩展为解析 `{group, classifierKeep}`：按 group 展开同组下非 `classifierKeep` 的 `natives-*` 坐标并加入 `remove_libraries`。只删目标平台的 natives 变体，不误删同 group 的 Java jar 或其他 classifier（例如 `:unsafe`）。

### 许可证

内置 NG-GL4ES 保留 MIT 声明文件；MobileGlues 不打包，仅在 UI 提示用户自行安装并附来源链接。`libpojavexec.so` 上游为 PojavLauncher v3（LGPL-3.0-only，附 GPLv3 补充条款），源码与 LICENSE 归档在 Qomicex.Libraries，分发清单带来源与许可说明。

### 游戏内悬浮层与窗口方式（#555）

游戏内悬浮球、悬浮菜单、虚拟控制器、性能 HUD 与输入拦截层统一采用**应用内 overlay**，不申请 `SYSTEM_ALERT_WINDOW`。

#### 窗口方式对比

| 维度 | `SYSTEM_ALERT_WINDOW` 系统悬浮窗 | 应用内 overlay |
|---|---|---|
| 权限成本 | 需用户手动授予「显示在其他应用上层」，首次使用需引导跳转设置 | 无特殊权限，随应用正常权限模型 |
| 上架政策 | 应用商店对悬浮窗权限与用途有额外审查与限制 | 不触发悬浮窗权限相关政策 |
| 跨进程可行性 | 需 `WindowManager` 维护跨进程窗口，与已通过 AIDL 转发的 `Surface`/输入通道不统一 | 与现有 `MainActivity` + AIDL 单通道一致，无新增跨进程窗口 |
| 输入/Surface 复杂度 | 输入需经系统悬浮窗或额外注入，与游戏 `Surface` 的层级和焦点关系复杂 | `SurfaceView` 与 overlay 同处一个 Activity 的 View 层级，`Surface` 与输入已通过 AIDL 转发，无额外窗口 |

#### 结论与理由

采用应用内 overlay：主进程 `MainActivity` 在内容根视图上叠加统一的 `FrameLayout` 宿主，游戏期间隐藏底层 WebView 内容并把 `SurfaceView` 放回普通 z-order，悬浮球、菜单、控制器、性能 HUD 与输入拦截层都作为同一窗口内的子 View 叠加在游戏画面之上。

- 游戏画面显示期间由 `MainActivity` 承载 `SurfaceView` 与输入转发：画面可见时 `Surface` 与输入经 AIDL 从主进程转发给 `:game`；用户按 Home 使 Activity 进入后台时，`onPause()` 会释放游戏输入，但 `:game` 进程仍继续运行。因此设计不假设 Activity 在整个游戏生命周期持续处于前台，只要求画面可见期间宿主可用。
- FCL/ZL2 风格的输入层同样是在同 Activity 内叠加，不引入系统悬浮窗。

#### 行为说明

- 悬浮球可拖动并自动吸附屏幕左/右边缘，点击后在悬浮球所在侧贴边展开菜单（非固定居中）。
- 菜单默认内容由 `OverlayModule` 模块注入（游戏操作、虚拟控制器、手势、鼠标、手柄、陀螺仪、界面、日志、快捷输入、联机等）。
- 虚拟按键支持切换显示/隐藏与编辑布局；控制页提供控件边缘显示、编辑模式自动吸附与吸附间距。
- 手势页提供触控手势开关、标准/建筑触控模式、禁用仿基岩版手势、禁用左半屏触控、快捷栏规则（区域自定义、双击切换副手、长按打开背包、延迟与窗口）与触觉反馈强度。
- 鼠标页提供点击/拖动控制模式、实体鼠标控制开关、抓取与指针可见灵敏度、自绘指针尺寸与 X/Y 偏移；指针仅在非抓取时按设置绘制，不改变实际坐标。
- 性能浮层显示 FPS（应用侧帧回调统计的帧率，不等同于渲染器 GPU 帧统计）与设备内存，可拖动并持久化位置；支持最近 30 个样本的 FPS 折线图，返回启动器期间暂停刷新。
- 快捷输入在关闭菜单后依次向游戏发送 `T`、文本字符与 `Enter`；陀螺仪支持 X/Y 轴反转。
- 触控视角与手柄右摇杆灵敏度可调；悬浮球支持锁定位置。
- 「返回启动器」保留已挂载的 `SurfaceView`/EGL Surface 与 `GameServiceClient` 绑定，将启动器 WebView 恢复到前景并临时关闭覆盖层输入，避免销毁 EGL 上下文导致渲染线程异常；启动器右下角提供「继续游戏」按钮重新显示覆盖层，游戏进程不停止。
- 「停止游戏」复用 `GameServiceClient.stopActiveGames()` -> `service.stop()` 结束 `:game` 并回填退出状态。

#### 降级

本设计不申请 `SYSTEM_ALERT_WINDOW`，因此不存在悬浮窗权限被拒绝的降级路径；对下列异常做不崩溃降级：

- 宿主 Activity 缺失或不可用：跳过 overlay 挂载并记录日志。游戏仍可继续启动，但不会创建覆盖层 `SurfaceView`，`Surface` 与触摸输入不会转发给 `:game`。
- 内容根视图缺失：跳过 overlay 挂载并记录日志；同样不会绑定 `Surface` 与触摸输入转发。
- `GameService` 未就绪或断连：隐藏 overlay 并回填退出状态；快捷输入等服务的远程调用异常被捕获并忽略，不崩溃。
- 菜单动作不可用：停止游戏在当前无活动服务时为空操作，返回启动器在覆盖层为空时为空操作，不崩溃。
- 通知栏停止入口由 #551 单独跟踪，不依赖悬浮窗权限。

### 不做（本 ADR 范围外）

Zink 的落地与设备白名单、渲染器运行期切换。窗口/输入桥接协议（`ExecBridge`、`libpojavexec`）、触摸虚拟控制器与游戏内悬浮层属于本 ADR 的 Android 实现范围。

## 影响

- `Qomicex.Platform`：新增 EGL 桥与窗口层 FFI；`jvm_launch.rs` 按 `-Dqomicex.renderer=` 派生渲染器 env、启动前预载渲染器库、按 `plan.cwd` 切实例目录，并把 `LD_LIBRARY_PATH` 组装扩展到渲染器目录；`plan.rs` 不变（`renderer_library` 保持占位）
- 主仓后端：启动时先确保 `libpojavexec.so` 安装到 `{BaseDir}/exec`，再按所选渲染器拼 `JavaOptions.extra_jvm_args`、`extra_libraries` 与 `remove_libraries`（均为 core 既有字段，不改 core）；新增 `/api/pojavexec`、`/api/pojavexec/status` 与兼容库 x64/`classifierKeep` 展开
- 主仓 Android：`src-tauri/gen/android` 的 `MainActivity` 增加全屏 `SurfaceView` 覆盖层并在游戏运行时显示；`IGameService` 增加 `setSurface` / `surfaceChanged` / `surfaceDestroyed` 及输入转发方法；`GameService` 转发到平台 EGL 桥与 `ExecBridge`，并把私有 `exec` 目录追加到 `java.library.path`、把公有游戏目录 natives 暂存到私有目录；新增 `com.qomicex.platform.ExecBridge` 契约与 `QomicexApplication` 双进程预加载；渲染器选择 UI 与缺失提示；release R8 保留 `com.qomicex.platform.PlatformBridge` 的静态 JNI 方法及 native 方法声明，避免 `startJvm` 被裁剪后 JNI 抛 `NoSuchMethodError`
- APK 体积：渲染器 `.so`（NG-GL4ES 约 10MB，按 abi 分别计）与 `libpojavexec.so` 均不随 APK 分发，改为按 ABI 在线下载并校验
- 桌面：无行为变化，`renderer_library` 仍为 `None`，构建产物不新增 `.so`

### 初始化资源预下载（2026-12-17）

- 新增 `services/lwjgl.rs` 与 `/api/lwjgl/status`、`/api/lwjgl/download`：按当前平台（Android / Linux arm64·loongarch64 / FreeBSD 等）预下载 `legacy`、`3.3.3`、`3.4.1`、`3.4.3` 四桶 LWJGL 兼容库到启动器数据目录 `{BaseDir}/QML/Runtime/lwjgl`，与 Java 下载的 `QML/Runtime/Java` 同级。
- 普通启动与联机建房前，`materialize_into_game_dir` 按当前实例 `adaptation.libraries` 把缓存复制到 `{gameDir}/libraries`；缓存缺失时继续走既有缺失检查与网络补全，不改变启动兜底。
- 新增 `POST /api/pojavexec/download`；`libpojavexec.so` 仍固定落盘 `{BaseDir}/exec/libpojavexec.so`，启动时由 `GameService` 把 `<ApplicationInfo.dataDir>/exec` 追加到 JVM 的 `java.library.path`，不再向 gameDir natives 创建符号链接。
- Android 初始化向导新增 LWJGL 与 POJAVEXEC 项及一键下载；FreeBSD 等桌面平台初始化页按 `/api/lwjgl/status.supported` 展示可选 LWJGL 下载，不阻断跳过。

## 风险与未决

- **窗口层改动集中在一处**：`MainActivity` 负责显示 Surface 覆盖层，`IGameService` 增加三个 Surface 方法和输入转发方法；ADR-147 的启动链路（Service 内启动 JVM、AIDL 回传日志与退出）保持不变
- **GLFW stub 是长期维护面**：LWJGL 版本升级时 stub 需跟随，签名或回调变更会直接导致游戏启动失败
- **输入桥已接入、手势映射未完成**：`ExecBridge` 与 AIDL 输入通道已可转发键盘/鼠标/手柄事件；虚拟控制器按键的显示/隐藏、布局编辑与自定义已实现，仅手势映射留待 #554 后续阶段，不能因桥接已通就认为所有设备输入已验收完成
- **设备覆盖有限**：GL4ES 家族在部分 GPU 上花屏，Zink 门槛高；当前仅在 MuMu x86_64 模拟器完成主菜单与触摸点击冒烟，真机 arm64 仍需实测，未做真机矩阵前不对「广泛兼容」做承诺
- **MobileGlues 插件路径的用户体验**：插件未安装时需明确提示与一键跳转，否则用户只会看到启动失败
- **下载并发与校验**：渲染器/pojavexec 与安装流程共用下载校验逻辑但尚未串行化，替换采用“删旧再 rename”而非原子替换；主进程 `ExecBridge.install` 在首次下载前失败后不会自动重试。后续审查项需收敛；PKI/TLS 校验和失败清理必须持续覆盖

## 验收

1. arm64 真机启动 Minecraft 1.20.1 进入主菜单，附截图；日志含 LWJGL 版本行与 OpenGL 版本行
2. 网络与清单可用时移除渲染器 `.so` 或 `libpojavexec.so` 后启动：启动前自动重新下载、校验并加入库路径，然后正常进入 JVM；网络/清单不可用或下载、SHA1 校验失败时：进程不启动且返回可读错误（`RENDERER_UNAVAILABLE` / `POJAVEXEC_UNAVAILABLE`）
3. 桌面构建产物无新增 `.so`，非 Android 目标的 `extra_jvm_args` 不含渲染器参数、`renderer_library` 仍为 `None`
4. x86_64 模拟器端到端冒烟：Minecraft 1.20.1 进入主菜单，触摸点击可进入创建新世界界面；启动日志可见渲染器预载与 `LogGate` pid=0 日志

### MobileGlues 插件渲染器实现

- Android `RendererPlugins.kt` 按包名白名单 `com.fcl.plugin.mobileglues` 查询已安装插件，校验 APK 签名证书 SHA-256 为官方摘要 `324f4efaff81632373dec9bc714a904b64740249410b551b61805340e42ff5d5` 后返回 `versionName` 与 `nativeLibraryDir/libmobileglues.so`；`AndroidManifest.xml` 增加对应 `<queries>` 包可见性声明。
- 后端 `services/renderer_plugin.rs` 经 JNI 调用 Kotlin 检测；`services/renderers.rs` 的 `list` 追加（同名覆盖）`mobileglues` 条目并标记 `plugin: true`，`ensure_installed("mobileglues")` 直接返回插件库路径，不请求远程清单也不下载；未安装、签名不符或库缺失返回可读错误。
- 平台层 `Qomicex.Platform` 的 `apply_renderer_env` 增加 `mobileglues` 分支写入官方插件 pojavEnv：`POJAV_RENDERER=opengles3`、`FORCE_VSYNC=false`、`POJAVEXEC_EGL=libmobileglues.so`、`LIBGL_EGL=libmobileglues.so`、`LIBGL_ES=3`、`MG_COUNT_LAUNCH=1`；`FORCE_VSYNC` 为 `libpojavexec` 的 `pojavInitOpenGL` 所必需（缺失会空指针崩溃）；`LD_LIBRARY_PATH` 经 `libname` 父目录自动包含插件 `nativeLibraryDir`。
- 前端设置页、实例设置页与初始化向导的渲染器选项显示 `MobileGlues (MG)`，向导把 `plugin: true` 条目视为已安装，不再要求下载。
- 已知边界：渲染器列表在页面挂载时拉取，安装或卸载 MobileGlues 后需重新打开页面或重启启动器；当前仅完成单测与浏览器 UI 验证，真机启动验证待补。

## 修订记录

| 日期 | 版本 | 修改内容 | 修改人 |
|---|---|---|---|
| 2026-12-14 | v1.0 | 初版创建 | AI Agent |
| 2026-12-14 | v1.1 | 决策 5 改为经既有字段下发（`extra_jvm_args` / `extra_libraries` / `remove_libraries`），env 由平台按 `-Dqomicex.renderer=` 派生，明确 core 零改动 | AI Agent |
| 2026-12-14 | v1.2 | EGL 桥补 `eglInitialize` 与失败处理；插件渲染器加载前校验 APK 签名摘要 | AI Agent |
| 2026-12-14 | v1.3 | 决策 1 改为 Service + AIDL 单通道、Surface 经 AIDL 传递，不新增 Activity；影响与风险同步 | AI Agent |
| 2026-12-15 | v1.4 | 补充 ExecBridge 契约、`libpojavexec.so` 下载校验与实例 natives 链接、渲染器启动前预载/env/cwd、Android x64 与 `classifierKeep` 兼容库规则、`LogGate` pid=0 修复与许可证说明；同步影响/风险/验收 | AI Agent |
| 2026-12-15 | v1.5 | 按实现校正文档：渲染器全路径与在线下载约定、ExecBridge 主进程首次加载限制、下载大小校验与删旧再 rename 流程、缺失库自动补全与失败验收 | AI Agent |
| 2026-12-16 | v1.6 | 补充 #555 游戏内悬浮层：SYSTEM_ALERT_WINDOW 与应用内 overlay 对比、选择理由、行为说明（贴边菜单、返回启动器/继续游戏/停止游戏、虚拟按键、性能浮层、快捷输入、灵敏度）与不崩溃降级 | AI Agent |
| 2026-12-16 | v1.7 | 扩展 #555 悬浮窗设置：手势与快捷栏规则、鼠标模式/实体鼠标/可见灵敏度/自绘指针外观、触觉反馈、控件边缘与自动吸附、陀螺仪轴反转、悬浮球锁定与 FPS 折线图 | AI Agent |
| 2026-12-16 | v1.8 | 按 PR 评审校正文档：区分游戏画面可见与 Activity 生命周期、说明挂载失败时 Surface/触摸输入不转发、明确虚拟控制器 UI 已实现而手势映射未完成 | AI Agent |
| 2026-12-16 | v1.9 | 补充 #553 Android 渲染器设置：全局/实例字段与合并规则、启动参数（libname/renderer/resolutionScale/maxFrameRate）、`maxFps` 写入策略与分辨率缩放消费边界 | AI Agent |
| 2026-12-16 | v1.10 | 按 PR #565 评审修正：渲染器安装按目标目录串行化、建房渲染器准备移入后台任务、独立配置读写规范化与显式清空标记、`maxFps` 原子替换写入 | AI Agent |
| 2026-12-17 | v1.11 | 补充初始化资源预下载：LWJGL 四桶缓存到 `QML/Runtime/lwjgl`、启动复制到 gameDir/libraries，POJAVEXEC 下载端点与 Android/桌面向导行为 | AI Agent |
| 2026-12-17 | v1.12 | 补充 MobileGlues 插件渲染器发现（包名白名单 + 官方签名 SHA-256）与启动 env/UI 接入 | AI Agent |
| 2026-12-19 | v1.13 | 修复 Android 启动：release R8 保留 `PlatformBridge` JNI 静态方法与 native 方法；`libpojavexec.so` 不再符号链接到实例 natives，改由 `GameService` 把私有 exec 目录追加到 `java.library.path` 并暂存公有目录 natives，兼容公有游戏目录 FUSE | AI Agent |
