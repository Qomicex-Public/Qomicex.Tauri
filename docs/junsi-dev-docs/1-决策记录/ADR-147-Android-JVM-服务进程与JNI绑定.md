# ADR-147 Android JVM 服务进程与JNI绑定

| 项目 | 内容 |
|---|---|
| 状态 | 已实施（#478 Phase 4；x86_64 模拟器验证通过，arm64 未验证） |
| 日期 | 2026-12-13 |
| 提案人 | AI Agent |
| 审批人 | JunSi_233 |
| 关联 | issue #478；ADR-146 |

## 背景

ADR-146 解决移动端后端与传输：进程内 axum 监听回环端口。启动 Minecraft 还要求在设备上运行 JVM，这一层由 `Qomicex.Platform` 承担，主仓只调用其公开面（`qomicex_platform::Platform::current()`）。

Android 上有三个硬约束决定架构形态：libjli 的 `JLI_Launch` 在 JVM 结束时调用 libc `exit()`；bionic 的动态库搜索路径受 namespace 限制；JLI 的 `RequiresSetenv()` 可能 exec 自身。三者分别决定进程模型、库加载顺序与 `LD_LIBRARY_PATH` 布局。

## 决策

1. **JVM 运行在 `:game` 进程的前台 Service 中，主进程只组装 plan 并等待结果**。`JLI_Launch` 返回后调用 libc `exit()`，若与 Tauri 主进程同进程，会连带析构 WebView 与后端宿主。进程模型参考 PojavLauncher：`:game` 进程专职跑 JVM，退出即结束该进程。主进程通过 AIDL（`IGameService` / `IGameCallback`）发起启动、接收日志流与退出回调，并以 Binder DeathRecipient 感知服务进程死亡。
2. **Rust 与 Kotlin 之间不用 Tauri `run_mobile_plugin`，而是在 platform crate 内手写 JNI 绑定**。主仓 `run_mobile_plugin` / `PluginHandle` 零引用，主仓只经 `qomicex_platform::Platform::current()` 使用平台能力。双向通道：
   - Rust → Kotlin：`jni` crate 的 `call_static_method`，类名 `com/qomicex/platform/PlatformBridge`、方法名与 JNI 签名硬编码；
   - Kotlin → Rust：5 个 `Java_com_qomicex_platform_PlatformBridge_*` 导出（`nativeInitialize`、`nativeRunJvm`、`nativeOnJvmLog`、`nativeOnJvmExit`、`nativeOnDialogResult`）。
3. **刻意偏离 issue #478 原文，不返工**。`run_mobile_plugin` 只提供 Rust → 插件单向 invoke，而 JVM 的日志流与退出回调必须由 Kotlin → Rust 主动上抛，必须另开通道；与其在插件系统之外再并存一套生命周期管理，不如把 JNI 与 AIDL 全部收在 platform crate。返工的唯一触发条件：#479 插件系统确实需要 `run_mobile_plugin`，届时两条通道可并存。
4. **JRE 库必须按绝对路径预加载**。bionic 的 `LD_LIBRARY_PATH` 与 `android_update_LD_LIBRARY_PATH` 只作用于默认 namespace，管不到 ART 的 `classloader-namespace`，导致 `libnio.so` 的 `DT_NEEDED libnet.so` 解析失败。做法：`dlopen` libjli 前遍历 `jre/lib` 与 `jre/lib/server` 下的 `.so`，逐个 `dlopen(RTLD_NOW | RTLD_GLOBAL)`，两轮遍历、单个失败忽略。与 PojavLauncher `initJVM()` 一致。
5. **`LD_LIBRARY_PATH` 必须以 `<jre>/lib/server` 开头**。JLI 的 `RequiresSetenv()` 在 `LD_LIBRARY_PATH` 中找到 `libjvm.so` 但不在首位时会 `exec` 自身一次；Android 禁止 exec 应用私有二进制，execv 失败后 JLI 直接 exit。首位放 `lib/server` 是消除该分支的唯一低成本手段。
6. **移除自定义 `exit` 拦截层**。实测 libjli 的 `exit` 绑定到 `libc.so`，platform crate 导出的 `exit` 从未被调用。`:game` 进程专职跑 JVM，`exit` 结束该进程即预期语义，无需 shim。
7. **跨仓 pin 必须同步**。`src-tauri` 与 `qomicex-core-rust` 对 `qomicex-platform` 的 rev 不一致时，同一 crate 出现两个 git 来源，链接期 duplicate symbol（`exit`、`Java_com_qomicex_platform_*`）。规则：平台 PR 先合，core 与主仓同时 bump。
8. **构建环境的两个硬性前置**：`build-tools` ≥ 35.0.1（35.0.0 的 aidl 把命令行写进生成文件注释，Windows 路径 `\src\universal\aidl` 会命中 javac 的 Unicode 转义预处理而报错）；bindgen 需要 `BINDGEN_EXTRA_CLANG_ARGS_<target>` 带 `--target=<triple><api>`。

## 方案细节

### 进程与生命周期

- 主进程 Kotlin 侧 `GameServiceClient` 绑定 `:game` 的 `GameService`（前台 Service，manifest 声明 FGS 类型），把平台层序列化的 plan 交给 `IGameService.startJvm`；`IGameCallback` 回传 stdout/stderr 日志与退出。
- 平台 Rust 侧 `nativeRunJvm` 在 `:game` 进程执行 `JLI_Launch`，日志经 fd 管道转 `nativeOnJvmLog`，返回后调 `nativeOnJvmExit`。
- 主进程 Rust 侧只做 plan 组装与等待，JVM 相关状态全部落在 `:game` 进程；服务进程死亡由 DeathRecipient 回报，主进程不因 JVM 结束而重启或崩溃。

### JNI 硬契约

以下名称改动必须同步全部调用点，禁止单侧重命名：`com/qomicex/platform/PlatformBridge`、5 个 native 方法名、各自 JNI 签名、AIDL 接口 `IGameService` / `IGameCallback` 及其方法签名。

### JRE 加载顺序

1. 由 Java home 拼出 `<jre>/lib` 与 `<jre>/lib/server` 的绝对路径；
2. 预加载 `.so`（两轮遍历，单个失败忽略）；
3. 设置 `LD_LIBRARY_PATH`，`<jre>/lib/server` 在首位；
4. `dlopen` libjli，取 `JLI_Launch` 调用。

### 不做（本 ADR 范围外）

渲染器 `.so`、EGL 参数、通知栏停止按钮；精确退出码。

## 影响

- `Qomicex.Platform`：新增 `android/jvm_launch.rs`（JLI 引导与库加载）、`android/jni_bridge.rs`（双向 JNI）、Android manifest 的 service 声明与 `PlatformBridge.kt`
- 主仓：`src-tauri/gen/android` 增加 `GameService` / `GameServiceClient` / AIDL / manifest FGS / probe 命令，`src-tauri` 与 `qomicex-core-rust` 同步平台 pin
- 桌面：无行为变化，JVM 启动仍走原 launch 路径

## 风险与未决

- **退出码恒为 `-1`**：JVM 关闭时 `exit()` → libc `__cxa_finalize` → libjvm 析构阶段 SIGSEGV（`fault addr 0x710bc7710460`，三轮一致）。`:game` 语义下进程必定死亡，结果正确但退出码不可用，精确退出码待后续（Pojav bytehook 方向）。
- **arm64 真机未验证**：当前仅在 x86_64 模拟器与 MuMu 上通过。
- **`system_dns` 已改为 ConnectivityManager**，运行时验证需触发联机功能才能覆盖。
- **渲染器 `.so`、EGL 参数、通知栏停止按钮未实现**，游戏画面与优雅停止尚不可用。

## 验收

1. `pnpm exec tauri android build --debug --apk` 通过
2. 设备 Probe2 输出含 `PROBE2_START ... OpenJDK 64-Bit Server VM` 与 `PROBE2_SLEEP_DONE`
3. JVM 运行期间主进程 pid 全程存活
4. `/proc/<pid>/maps` 含 `libjvm` / `libjli` / `libnet` / `libnio`
5. 无 `UnsatisfiedLinkError`


## 修订记录

| 日期 | 版本 | 修改内容 | 修改人 |
|---|---|---|---|
| 2026-12-13 | v1.0 | 初版创建 | AI Agent |