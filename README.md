# Loyal Packager

基于 **Tauri v2（Rust + React + TypeScript + Tailwind CSS）** 构建的多游戏 Unreal Engine IoStore Mod 打包器，当前支持 **NTE（异环 / UE5.6）** 完整打包流程，并为 **Silver Palace（白银之城 / UE5.4）** 预留可扩展修复管线。

## 核心特性

- **NTE（异环 · UE5.6）完整生产管线**（与 v2.6.0 行为 1:1 对齐）：
  - 源目录安全复制至 `%TEMP%\Loyal-Packager\<uuid>\staging`，绝不修改原始资源
  - 自动调用 `tools/nte/NteMorphTargetPatch.exe`（GBK/CP936 实时解码）修复形态键兼容数据
  - 调用 `tools/common/retoc.exe to-zen --version UE5_6`（配合同目录 `oo2core_9_win64.dll`）直转 Zen IoStore 三件套
  - 强校验 `retoc verify` 与 `retoc list` 索引计数
  - 兼容热重载的 `_P` 自动递增编号（`Mod_P` → `Mod_1_P` / `Mod_2_P`…）
  - 事务式原子发布（`.tmp` 暂存 → `.backup` 备份 → 原子切换 → 失败自动回滚）与 Windows Job Object 进程树取消
- **Silver Palace（白银之城 · UE5.4）预留架构**：
  - 独立游戏档案（`src-tauri/src/games/silver_palace.rs`），预设 `UE5_4` 与 `SilverPalace/Content`
  - 自动检测本地 `SilverPalace\Content\Paks\MOD` 目录
  - 可插拔 `PrePackHook` 修复阶段：当前跳过可选修复直接打包；放入 `tools/sp/SpPrePackPatch.exe` 自动接入，或直接在 `silver_palace.rs` 中实现 Rust 原生修补
- **极简桌面界面**：
  - 顶部游戏切换胶囊（按游戏独立持久化配置至 `%LOCALAPPDATA%\Loyal Packager\settings.json`）
  - 支持文件夹拖放、实时资源扫描摘要、输出名称实时预览、深/浅色主题、折叠式日志与工具状态面板

## 开发与构建

```powershell
# 安装前端依赖
npm install

# 启动开发模式（Tauri + Vite）
npm run tauri dev

# 构建前端并运行 Rust 核心测试
npm run build
cargo test --manifest-path src-tauri/Cargo.toml

# 构建桌面发行版
npm run tauri build
```

## 无头 CLI（用于脚本/自动化验收）

```powershell
cargo run --manifest-path src-tauri/Cargo.toml --no-default-features --bin loyal_pack_cli -- `
  --game nte `
  --source "D:\Neverness to Everness Mod Loader\cook\packager\xg" `
  --output "C:\temp\out" `
  --name elyms_P
```

可选参数：`--auto-number`（启用 `_P` 自动编号）、`--no-strict-verify`（仅对 Silver Palace 生效，允许 `retoc verify` 告警通过）。

## 目录结构与第三方工具

- `tools/common/retoc.exe`、`tools/common/oo2core_9_win64.dll`（Oodle 运行库已加入 `.gitignore`，需本地放置于 `retoc.exe` 同目录）
- `tools/nte/NteMorphTargetPatch.exe`
- `tools/sp/`（预留 SP 专用工具与可选 `SpPrePackPatch.exe`）

第三方许可证见 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) 与 `licenses/`。
