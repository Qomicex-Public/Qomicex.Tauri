# ADR-151：CI 构建矩阵与交叉编译发布

## 背景

issue #480 Phase 6 要求桌面与 Android 调试链路并存，并让 FreeBSD / LoongArch / Android 进入 CI 构建矩阵与发布产物。原 `release.yml`（1909 行）与 `debug.yml`（1038 行）各自复制 7 个平台作业，x64/arm64 也几乎逐行重复；LoongArch64 在 release 走交叉编译、在 debug 走 QEMU 容器且使用 `--no-frozen-lockfile`；Android 只有 debug APK；FreeBSD 没有构建任务。

## 决策

1. 平台构建抽到 `.github/workflows/reusable-platform-build.yml`：一个 `select` job 按输入计算矩阵，一个 matrix `build` job 按平台参数执行；`release.yml` / `debug.yml` 只保留版本构造、quality-gate、清单合并与发布步骤。
2. 交叉编译优先，不使用 QEMU 或 FreeBSD VM：FreeBSD x64/arm64 用 `scripts/build-freebsd-sysroot.sh` 在 Ubuntu 上以 `15.1-RELEASE` base 组装 base + pkg sysroot（最低支持 FreeBSD 15.1），clang/lld 交叉编译，`scripts/package-freebsd.sh` 通过 `scripts/ci/make-freebsd-pkg.py` 产出 modern pkgng `.pkg`（`/usr/local` 布局、`+MANIFEST` / `+COMPACT_MANIFEST`、`FreeBSD_version=1501000`，可用 `pkg install` 安装）与 system 自更新 zip；LoongArch64 复用既有交叉编译链路并删除 debug 的 QEMU 容器路径。实测补充：`aarch64-unknown-freebsd` 无预编译 std，使用 pinned 1.95 + `rust-src` 的 `-Z build-std`；FreeBSD 上 `tauri-plugin-single-instance` 无 platform_impl，暂不注册（单实例/热路径深链转发在 FreeBSD 不可用）；FreeBSD 应用直接 `cargo build --features tauri/custom-protocol` 绕开 Tauri CLI 的 `rustup target list` 校验，并在编译前执行 `pnpm run build` 生成生产前端；netdev 0.31 在 aarch64 FreeBSD 的 `c_char` 类型问题由 `scripts/ci/patch-netdev-freebsd-arm64.sh` 临时修补。
3. Release 产物范围：现有桌面 7 平台 + FreeBSD x64/arm64 + LoongArch64 + Android arm64-v8a/armeabi-v7a/x86_64。`all+extras` 表示全部；`all+loongarch64` 保留兼容；新增 `freebsdArch`、`androidAbis` 输入。`build-matrix.yml` 使用 `extras` 在手动/定时任务中产出三平台 CI artifact。
4. Android release APK 需要仓库 secrets `ANDROID_KEYSTORE_BASE64` / `ANDROID_KEYSTORE_PASSWORD` / `ANDROID_KEY_ALIAS` / `ANDROID_KEY_PASSWORD`；按 ABI 分别产出 APK 作为 GitHub Release 资产，不写入桌面 `latest.json` / `updates.json`（`src-tauri/src/updater.rs` 仅 `cfg(desktop)` 编译）。
5. FreeBSD 只写 `updates.json` 的 `freebsd-x86_64-system` / `freebsd-aarch64-system` 条目；暂不写 `latest.json`，待 Tauri updater 对 FreeBSD target 的支持确认后再补。FreeBSD 自更新遵循 `Qomicex.Updater` 的 `system` 策略（根目录 overlay + `pkexec`/`sudo`）。
6. CI 清理：`android.yml` 增加 `changes` 路径过滤、Rust/Gradle 缓存并改为仅 PR 取消旧运行；`ci.yml` 保留 `plugin-ui-check` 独立作业以满足仓库 ruleset required check。

## 验证

- `node scripts/ci/select-platforms.mjs` 对各 `buildPlatform` / 架构输入输出矩阵条目。
- `python -c "import yaml; ..."` 解析所有 workflow / action YAML；`bash -n` 校验新增脚本。
- 需在 GitHub Actions 上实际运行 `build-matrix.yml` 与 `release.yml` `publish=false` 验证 FreeBSD 交叉 sysroot、Android 三 ABI 与全部既有平台无回归。

Refs: #480
