# Rust 日历应用内自动更新设计说明

## 目标与背景

用户已通过 GitHub Releases 分发单文件绿色版 `rust-calendar.exe`（附带 `SHA256SUMS.txt`）。本次新增应用内自动更新功能（方案 A），让用户无需手动访问网页即可检查新版本、查看更新日志、校验完整性并一键替换重启生效；在网络波动或目录无写权限时提供「前往发布页」安全兜底。

## 方案对比

- **方案 A（已选定）：应用内检查 + 后台下载 + SHA-256 校验 + 原子替换重启**
  - 优点：单文件绿色版体验完整，校验 `SHA256SUMS.txt` 防损坏/防篡改，替换失败自动回滚保留原程序，网络或权限受限时可退回浏览器下载。
  - 权衡：需要处理 Windows 运行中 `.exe` 锁定问题（通过分离脚本等待旧进程释放后替换再拉起）及 `sha2` 轻量依赖。
- **方案 B（未选）：仅检查新版本并跳转浏览器手动下载**
  - 优点：实现最简单。
  - 缺点：每次更新仍需手动下载、退出旧程序、覆盖文件并重新运行，对常驻托盘/接管任务栏的桌面工具不够顺手。

## 核心设计

1. **版本检测与解析（`src/updater/mod.rs`）**
   - 运行时版本取自 `env!("CARGO_PKG_VERSION")`，同步修复「关于软件」页硬编码版本号。
   - 查询 `https://api.github.com/repos/niosn/rust-calendar/releases/latest`；过滤草稿与预发布版本，提取 `rust-calendar.exe` 与 `SHA256SUMS.txt` 资产链接，校验下载地址限定为 `https://` 且属于 GitHub 信任域名。
   - 语义化版本 `(major, minor, patch)` 比较（自动剥离前缀 `v`），仅当远端版本严格大于当前版本时判定为可更新。
   - 仅当配置项 `auto_check_updates = true` 且距离上次检查超过 24 小时，在启动时后台静默检查一次。
2. **后台下载与完整性校验（`src/updater/client.rs`）**
   - 流式下载到 `%APPDATA%\rust-calendar\updates\rust-calendar-update-<ver>.exe.part`，按块回报已下载字节数与总大小以更新 UI 进度。
   - 若该 Release 包含 `SHA256SUMS.txt`，强制先拉取并解析 `rust-calendar.exe` 对应的 64 位 SHA-256 摘要（兼容 UTF-8 BOM、CRLF 与 `*` 前缀），下载完成后校验 PE `MZ` 文件头与 SHA-256 一致；校验不通过立即删除 `.part` 并报错。
3. **Windows 安全替换与重启（`src/updater/apply.rs`）**
   - 启动替换前先探测当前 exe 所在目录是否可写；不可写（如 `Program Files`）直接提示并引导点「前往发布页」，不退出当前进程。
   - 可写时生成位于 `%TEMP%` 的一次性隐藏 PowerShell 替换脚本：等待当前 PID 退出 → 备份旧 exe 为 `.bak` → 重试移入新 exe（失败则回滚 `.bak`）→ 清理 `.bak` → 拉起新版本 → 删除脚本自身。
   - 替换脚本拉起成功后主程序卸载系统钩子并调用 `app.quit()` 正常退出（同时释放单实例互斥锁）。
4. **交互与视觉呈现（`src/ui/settings.rs`、`src/ui/mod.rs`、`src/config.rs`）**
   - `AppConfig` 新增 `auto_check_updates: bool`（默认 `true`）与 `last_update_check_unix: Option<i64>`（默认 `None`），向后兼容旧配置。
   - 发现新版本时，在日历右上角设置齿轮右上角与设置窗口侧栏「关于软件」旁展示极小蓝色圆点提示，不弹窗打扰。
   - 「关于软件」页新增「软件更新」卡片：自动检查开关、版本状态、更新日志预览、下载进度条/文字、「检查更新 / 立即更新」主按钮与「前往发布页」兜底按钮，所有交互控件均统一手型指针。

## 非目标

- 不引入 UAC 提权安装器（本软件为单文件免安装绿色版，遇到只读目录安全降级到浏览器下载）。
- 不做增量二进制补丁（单 exe 约 8–9 MB，整包下载配合 SHA-256 校验最可靠）。
