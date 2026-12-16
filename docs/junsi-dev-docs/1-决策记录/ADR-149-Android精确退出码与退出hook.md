# ADR-149：Android 精确退出码与退出 hook

## 背景

Android 上 JVM 运行在 `:game` 进程的 `GameService` 中，通过 `JLI_Launch` 启动。JVM 关闭时 JLI 调用 libc `exit(code)`，触发 `__cxa_finalize` 中的 libjvm 析构并稳定地 SIGSEGV，进程死亡，主进程只能从 `onServiceDisconnected` 拿到 `-1`。这破坏了桌面端已有的退出码分类（正常退出 / 玩家退出 / 崩溃）。

## 决策

1. 在 `:game` 进程启动 JVM 前，对 `libjli.so` 的 PLT/GOT 中 `exit` / `_exit` / `_Exit` 重定位项打 hook；同时后台线程等待 `libjvm.so` 加载后修补其同名重定位项（实测 JVM 关闭路径由 libjvm 调用 exit）。Android 上等价于 Pojav 使用的 ByteHook 思路，当前以主仓 `src-tauri/src/android_exit_hook.rs` 内自实现 ELF64 重定位修补实现。
2. hook 首次触发时把退出码写入应用私有目录 `jvm_exit_code` 文件，再用原始 `exit_group` 系统调用按同一退出码终止进程，不进入 libc `exit` 的 `__cxa_finalize`，因此顺带消除 libjvm 析构阶段的 SIGSEGV。
3. 主进程 `GameServiceClient.onServiceDisconnected` 读取该文件并把退出码交给现有 `PlatformBridge.deliverJvmExit` / `deliverExitOnce`；每次启动前删除旧文件，正常 `onExit(code)` 路径仍直接使用返回值并清理文件。
4. 被信号杀死或主动 `stopJvm` 杀死进程时文件不存在，仍回退 `-1`，保持现有「非 0 且失败」分类。

## 取舍

- 不采用 JLI 返回路径：JLI 结束时自身调用 `exit()`，拿不到返回值。
- 不在退出 hook 中回调 JNI/AIDL：`DestroyJavaVM` 后 JavaVM 已销毁，attach 线程回调不可靠；改用共享文件传递退出码。
- 当前实现面向 ELF64（arm64-v8a / x86_64）；32 位 ABI 后续如需要再补 ELF32 重定位解析。

## 验证

- Probe：`System.exit(7)` → 退出码 7；main 正常返回 → 0；空指针异常 → 非 0 且 `success=false`；重复三轮一致。
- logcat 确认不再出现退出阶段 `__cxa_finalize` SIGSEGV。

Refs: #547
