<div align="center">
  <img src="assets/app_icon.png" alt="Rust 日历图标" width="72" height="72" />
  <h1>Rust 日历（rust-calendar）</h1>
  <p>基于 <strong>Rust + CPUI</strong> 纯 CPU 渲染打造的轻量 Windows 桌面日历<br />支持接管系统任务栏默认时钟、离线农历节气、中国法定节假日同步与实时天气</p>

  <p>
    <img src="https://img.shields.io/badge/Rust-1.89+-orange?logo=rust" alt="Rust" />
    <img src="https://img.shields.io/badge/UI-CPUI%200.4-3385FF" alt="CPUI" />
    <img src="https://img.shields.io/badge/Platform-Windows%2010%20%2F%2011-0078D6?logo=windows" alt="Windows" />
    <img src="https://img.shields.io/badge/License-MIT-green" alt="MIT License" />
  </p>
</div>

---

## 简介

**Rust 日历** 是一个专注「看日历」本身的原生 Windows 桌面小工具：

- **纯 CPU 渲染、零 GPU 依赖**：采用 [CPUI](https://github.com/DEEIX-AI/cpui) 即时模式原生渲染框架，单文件独立运行，无 WebView / Electron 运行时开销，隐藏时零重绘。
- **简洁卡片视觉**：无边框圆角白色浮窗，锚定在任务栏时钟上方，支持高 DPI 与多显示器。
- **开箱即用的离线体验**：农历、二十四节气、传统与常见节日、数九/三伏全部本地离线计算，并内置 2026 / 2027 年中国法定节假日数据兜底。

---

## 界面预览

<p align="center">
  <img src="docs/images/calendar-main.png" alt="主日历视图" width="240" />
  &nbsp;&nbsp;
  <img src="docs/images/calendar-holiday.png" alt="法定节假日与调休角标" width="240" />
  &nbsp;&nbsp;
  <img src="docs/images/weather-7day.png" alt="7天天气预报弹窗" width="220" />
</p>

<p align="center">
  <img src="docs/images/settings-dialog.png" alt="独立软件设置弹窗" width="540" />
</p>

---

## 核心功能

- **实时时钟与当日信息**
  - 顶部等宽大号实时时钟（精确到秒，仅在窗口显示时刷新）与当日公历、星期、农历展示。
  - 右侧内建矢量天气模块（晴、多云、阴、雾、雨、雪、雷阵雨）与实时温度；**点击天气图标或温度文字**可在右侧弹出包含今天在内的 **未来 7 天详细天气预报**（体感温度、湿度、风速、降水概率、温差色条及旋转刷新动效）。
- **离线黄历、每日日记与日程提醒**
  - **点击任意日期**在侧边弹出详情卡片，离线展示农历干支、冲煞、吉神方位、宜/忌与下一法定节假日倒计时。
  - **每日日记**：支持自动防抖持久化保存，有日记的日期在底部居中显示红点标记。
  - **日程提醒**：支持为今天及未来日期录入多条定时提醒（仅允许当前时间之后），有日程的日期在左上角显示铃铛图标；到点弹出独立置顶提醒窗并伴随系统提示音，支持「知道了」以及快捷/自定义时间「稍后提醒」，并可在设置页指定 5 档弹出位置（左上、左下、居中、右上、右下）及实时预览。
- **软件内自动更新**
  - 在「设置 → 关于软件」中支持启动自动检测与手动检查新版本、下载进度显示、SHA-256 校验与一键替换重启；遭遇 GitHub API 频率限制（HTTP 403）时自动回退至官方 Release 跳转页。
- **中国日历与法定节假日同步**
  - 周一至周日 7 列通透留白布局，周末红字、选中日期蓝色圆底高亮，支持年月快捷下拉与「今天」一键返回。
  - 本地离线计算农历、二十四节气、传统/常见节日与数九/三伏（基于 [`tyme4rs`](https://crates.io/crates/tyme4rs)）。
  - 自动在日期右上角标注中国法定放假 **「休」** 与调休补班 **「班」** 徽章。
  - 支持从国务院放假数据源（[`holiday-cn`](https://github.com/NateScarlet/holiday-cn)）多镜像故障转移同步当年及下一年数据，启动超过 24 小时后台静默更新，并持久化缓存到本地。
- **天气与城市切换**
  - 基于免费的 [Open-Meteo](https://open-meteo.com/) Forecast & Geocoding API（无需 API Key），支持中英文城市搜索与每 30 分钟后台自动刷新。
- **接管 Windows 任务栏默认日历**
  - 通过低级鼠标钩子（`WH_MOUSE_LL`）拦截任务栏时钟区域的左键点击，弹出/收起本日历面板；**不向 `explorer.exe` 注入 DLL**，退出时自动完整卸载钩子。
  - 按住 **`Shift` + 左键点击任务栏时钟** 可随时透传打开 Windows 原生日历。
- **独立弹窗设置与托盘管理**
  - 独立设置窗口，支持：随系统自动运行、**在系统托盘显示/隐藏图标**（关闭任务栏时钟接管时自动开启并锁定托盘图标，防止丢失软件入口）、失去焦点自动关闭日历窗口、**无级滑块调整日历窗口大小（100%～180%，天气与黄历侧边弹窗同步按比例缩放）**、提醒弹窗弹出位置选择与预览、开关系统时钟接管、手动同步节假日、切换天气城市、软件检查更新。
  - 单实例运行机制：隐藏托盘图标后，点击任务栏时钟或再次双击 `rust-calendar.exe` 均可直接唤出日历。

---

## 下载与使用

1. 前往本仓库的 [Releases 页面](https://github.com/niosn/rust-calendar/releases) 下载最新版本的 `rust-calendar.exe`（单文件绿色免安装）。
2. 双击运行即可在右下角弹出日历，同时驻留系统托盘。
3. 常用操作说明：
   - **左键点击任务栏时钟 / 托盘图标**：显示或隐藏日历面板。
   - **按 `Esc` 或点击窗口外部**：自动收起日历（可在设置中关闭）。
   - **按住 `Shift` 点击任务栏时钟**：临时打开 Windows 系统原生日历。
   - **静默后台启动**：支持命令行参数 `rust-calendar.exe --background`（开机自启默认使用此参数）。

> [!NOTE]
> 如果你的电脑上同时运行着其他接管任务栏时钟的软件，请先关闭它们的时钟接管功能或退出对应软件，以避免两个时钟钩子相互冲突。

---

## 本地数据目录

程序配置文件与离线缓存保存在当前用户的 AppData 目录：

```text
%APPDATA%\rust-calendar\
├── config.json     # 城市、开关状态、缩放比例、提醒位置与上次检查时间等配置
├── holidays.json   # 同步缓存的中国法定节假日与调休数据
├── weather.json    # 最近一次天气缓存
├── diaries.json    # 每日日记内容
└── reminders.json  # 日程提醒与稍后提醒状态
```

---

## 从源码构建

### 环境要求

- Windows 10 / Windows 11（64 位）
- Rust `1.89+`（MSVC 工具链）

### 构建与测试命令

```powershell
# 克隆仓库
git clone https://github.com/niosn/rust-calendar.git
cd rust-calendar

# 运行全部单元测试
cargo test

# 运行 Clippy 静态检查
cargo clippy --all-targets

# 编译 Release 单文件可执行程序（内嵌日历图标，无控制台黑框）
cargo build --release
```

编译产物位于 `target\release\rust-calendar.exe`。

---

## 项目结构

```text
src/
├── main.rs                 # 程序入口、单实例互斥与唤起、cpui 后台运行
├── config.rs               # 容错本地配置读写
├── calendar/               # tyme4rs 农历/节气/节日/数九三伏、离线黄历与月历网格模型
├── holiday/                # 内置 2026/2027 兜底数据与 holiday-cn 多镜像同步
├── weather/                # Open-Meteo 实时天气、中文城市搜索与本地缓存
├── diary/                  # 每日日记原子持久化存储
├── reminder/               # 日程提醒校验、调度、稍后提醒与原子存储
├── updater/                # GitHub Releases 更新检查（含 403 回退）、SHA-256 校验与安全替换
├── platform/               # Win32 时钟钩子、多屏 DPI 定位、原生托盘、提示音与开机自启
└── ui/                     # cpui 主题、时钟/矢量天气顶栏、月历网格、侧边弹窗、提醒弹窗与设置窗口
```

---

## 代码签名

Free code signing provided by [SignPath.io](https://signpath.io/), certificate by [SignPath Foundation](https://signpath.org/).

正式发布的 Windows 可执行文件均通过 GitHub Actions 在干净的托管构建环境中编译并提交签名，详情请参阅 [CODE_SIGNING_POLICY.md](CODE_SIGNING_POLICY.md)。

---

## 致谢

- [DEEIX-AI/cpui](https://github.com/DEEIX-AI/cpui) — 轻量级纯 CPU 渲染 Rust UI 框架
- [tyme4rs](https://crates.io/crates/tyme4rs) — 强大的中国农历、节气与历法工具库
- [NateScarlet/holiday-cn](https://github.com/NateScarlet/holiday-cn) — 国务院中国法定节假日与调休 JSON 数据源
- [Open-Meteo](https://open-meteo.com/) — 免费开源天气与地理编码 API

---

## 开源协议

本项目基于 [MIT License](LICENSE) 开源。
