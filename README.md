<div align="center">

<img src="apps/desktop/src-tauri/icons/128x128.png" width="88" alt="SharkBox RS Logo" />

<h1>SharkBox RS</h1>

<p><strong>轻量、零后台服务的开源黑鲨散热器控制中心</strong><br />支持 USB 有线 / 蓝牙双模热切换、拖拽温控曲线、按程序自动调速、音频律动与自定义 LCD 壁纸</p>

<p>
  <a href="https://github.com/NexusNeo9527/sharkbox-rs/releases/latest"><img src="https://img.shields.io/github/v/release/NexusNeo9527/sharkbox-rs?style=flat-square&color=12b886&label=Release" alt="Latest Release" /></a>
  <a href="https://github.com/NexusNeo9527/sharkbox-rs/releases"><img src="https://img.shields.io/github/downloads/NexusNeo9527/sharkbox-rs/total?style=flat-square&color=228be6&label=Downloads" alt="Downloads" /></a>
  <a href="https://github.com/NexusNeo9527/sharkbox-rs/actions/workflows/ci.yml"><img src="https://github.com/NexusNeo9527/sharkbox-rs/actions/workflows/ci.yml/badge.svg?style=flat-square" alt="CI Status" /></a>
  <a href="https://www.microsoft.com/windows"><img src="https://img.shields.io/badge/Platform-Windows%2010%2F11%20x64-0078D6?style=flat-square&logo=windows" alt="Windows 10/11 x64" /></a>
  <a href="./LICENSE"><img src="https://img.shields.io/badge/License-MIT-12b886?style=flat-square" alt="MIT License" /></a>
</p>

<p>
  <strong>简体中文</strong> · <a href="./README.en.md">English</a>
</p>

<p>
  <a href="#下载与安装">下载与安装</a> ·
  <a href="#界面预览">界面预览</a> ·
  <a href="#核心功能">核心功能</a> ·
  <a href="#常见问题">常见问题</a> ·
  <a href="#开发者与高级选项">开发者与高级选项</a>
</p>

</div>

---

## 界面预览

<p align="center">
  <img src=".github/assets/dashboard.png" alt="SharkBox RS 概览界面" width="100%" />
</p>

| 温控曲线 | 程序规则与诊断 | 灯效与屏幕 |
| :---: | :---: | :---: |
| <img src=".github/assets/curves.png" alt="温控曲线" /> | <img src=".github/assets/rules.png" alt="程序规则与诊断" /> | <img src=".github/assets/lighting.png" alt="灯效与屏幕" /> |

---

## 下载与安装

前往 [**GitHub Releases 最新版本**](https://github.com/NexusNeo9527/sharkbox-rs/releases/latest) 选择适合你的版本：

| 包类型 | 文件示例 | 适用场景 |
| :--- | :--- | :--- |
| **NSIS 安装包（推荐）** | `SharkBox.RS_*_x64-setup.exe` | 双语向导安装，自动创建快捷方式与卸载入口 |
| **MSI 安装包** | `SharkBox.RS_*_x64_en-US.msi` | 标准 Windows 安装包，适合部署或静默安装 |
| **绿色免安装单文件** | `sharkbox-desktop.exe` | 下载即用，不写入安装目录 |
| **命令行工具** | `bs-cli.exe` | 设备诊断、无头后台守护、音频律动与更新检查 |
| **校验文件** | `SHA256SUMS.txt` | 用于核对安装包完整性 |

### 三步上手

1. **退出官方软件**：首次使用蓝牙连接前，先退出黑鲨装备箱（或在应用顶部提示栏点击**一键释放**）。
2. **连接散热器**：插上 USB 数据线或保持蓝牙开启，SharkBox RS 会自动发现并直连设备。
3. **按需配置**：拖动温控曲线、添加游戏自动调速规则，或上传你喜欢的 LCD 壁纸与灯效模板。

---

## 为什么选择 SharkBox RS

| 对比维度 | 官方黑鲨装备箱 (`BlackSharkEquipmentBox`) | SharkBox RS |
| :--- | :--- | :--- |
| 安装体积 | **约 731 MB**（含 Qt5 WebEngine、日志与辅助组件） | **约 14 MB** 单可执行文件 |
| 程序架构 | 32 位主程序 + 64 位蓝牙代理 + .NET 组件 | 纯 64 位原生 Rust + WebView2 |
| 常驻后台服务 | 3 个系统服务（`BlackShark` / `Brb02` / `Brb03`） | **0 个额外服务**（单托盘应用 / 可选无头守护） |
| 系统温度采集 | 周期性拉起 `powershell.exe` 子进程 | 原生 Win32 / NVML / `sysinfo`，零命令行轮询 |
| 温控策略 | 固定预设档位 | 可视化拖拽曲线，带滞回防抖与升降速斜率限制 |
| 按程序自动调速 | 不支持 | 优先级规则引擎（独占 / 限速、全屏、通配符、余热保持） |
| 外部联动接口 | 封闭 | 本地 HTTP REST API，支持脚本与宏键盘联动 |
| 外观与语言 | 单一深色皮肤 | 深色 / 浅色双主题，简体中文 / English |

---

## 核心功能

### 智能温控与规则引擎
- **可视化拖拽温控曲线**：在图表中直接拖动控制节点（`20–95°C` × `800–4000 RPM`），支持 `CPU`、`GPU`、`CPU/GPU 较高值` 与加权混合温度源，内置滞回防抖与非对称升降速斜率限制。
- **按程序自动调速**：支持精确进程名、目录通配符（可一键扫描并导入游戏库目录）、前台/全屏独占识别、插电/电池条件与跨午夜时间段。
- **独占与叠加双模式**：高优先级规则可独占接管档位或曲线；叠加限速规则可在指定时段（如 `23:00–07:00`）统一限制最高转速。
- **防抖、诊断与模拟**：内置生效延迟与退出余热保持，提供实时仲裁追踪、切换日志与无副作用 Dry-Run 模拟测试器。
- **规则联动 RGB 灯效**：进入规则时自动切换对应灯效，退出后自动恢复基础灯效。

### 连接、硬件与日常体验
- **USB 有线 / 蓝牙双模热切换**：插入或拔出 USB 线缆时自动秒级切换，无需重启应用。
- **官方服务冲突一键释放**：自动检测官方程序是否独占蓝牙通道，并在顶部提供一键释放与重连。
- **系统托盘与内置更新**：最小化至托盘后可右键快速切档；内置 GitHub Releases 更新检查，及时获取新版本。
- **JSON 配置分享**：单条自动化规则与 LCD 布局模板均可导出或导入 JSON，方便与朋友分享。

### RGB 灯效、音频律动与 LCD 屏幕
- **多样灯效控制**：7 种灯效模式、预设色板与自定义取色、亮度与速度调节，同时支持 BRB03 装饰灯带与档位指示灯。
- **系统音频律动**：基于原生 Windows 音频回环的实时频谱分析，让散热器灯效随音乐与游戏音效律动。
- **自定义 LCD 布局模板**：自由调整屏幕监控项与位置预设，实时同步系统温度与硬件指标。
- **自定义 LCD 壁纸上传**：内置 `428×142` 可视化裁剪器，一键将图片转为硬件格式并稳定分片上传。

---

## 支持硬件

| 设备型号 | 连接方式 | 当前状态 |
| :--- | :--- | :--- |
| **BS BRB02 Cooler Pro**（FW `3.0.3`） | 蓝牙 BLE | ✅ 已实机验证（读 / 写 / 回读 / 心跳 / RGB / LCD / 遥测推送） |
| **BS BRB02 Cooler Pro** | USB 有线（HID） | ✅ 已实现原生传输与热插拔自动切换 |
| **BS BRB03 Cooler** | 蓝牙 BLE & USB 有线 | 🟡 已实现编解码、识别与灯光控制（待实机验收） |

> 欢迎拥有 **BS BRB03 Cooler** 的用户提交测试反馈或日志，帮助完善实机兼容性。开发者可查阅 [crates/bs-protocol/PROTOCOL.md](./crates/bs-protocol/PROTOCOL.md) 了解完整协议规范。

---

## 常见问题

<details>
<summary><strong>为什么连不上蓝牙？提示通道被占用怎么办？</strong></summary>

Windows 蓝牙 GATT 同一时间只允许一个程序独占连接散热器。请先完全退出官方 `BlackSharkEquipmentBox.exe` 并停止 `Brb02Service.exe`；你也可以直接点击 SharkBox RS 界面顶部的冲突提示按钮，一键释放占用并自动重连。

</details>

<details>
<summary><strong>CPU 温度没有显示或读数偏慢怎么办？</strong></summary>

SharkBox RS 会优先通过原生 NVIDIA `NVML` 获取显卡温度。CPU 封装温度按以下顺序自动读取：
1. **HWiNFO64**（推荐）：在 HWiNFO64 设置中开启「Shared Memory Support」。
2. **LibreHardwareMonitor**：开启其内置 Remote Web Server（HTTP JSON 接口）。
3. **系统兜底**：未开启以上工具时自动回退至 `sysinfo` 传感器。

</details>

<details>
<summary><strong>Windows 弹出 SmartScreen「已保护你的电脑」警告？</strong></summary>

开源项目目前未购买昂贵的商业代码签名证书，首次运行未签名安装包或单文件时可能会触发 SmartScreen 提示。确认文件来自本仓库 [GitHub Releases](https://github.com/NexusNeo9527/sharkbox-rs/releases/latest)（可配合 `SHA256SUMS.txt` 核验）后，点击「更多信息」→「仍要运行」即可。你也可以自行从源码构建。

</details>

<details>
<summary><strong>同时插着 USB 线和开着蓝牙会怎样？</strong></summary>

SharkBox RS 会优先使用更稳定的 USB 有线连接。当你拔下 USB 线时，应用会自动检测热插拔事件并无缝回退到蓝牙模式；再次插回 USB 时会自动切回有线。

</details>

---

## 开发者与高级选项

<details>
<summary><strong>从源码构建与 CLI 命令</strong></summary>

#### 环境要求
- Windows 10/11（x64），已开启蓝牙
- [Rust](https://rustup.rs/)（通过 [rust-toolchain.toml](./rust-toolchain.toml) 固定为 `stable-x86_64-pc-windows-msvc`）
- Visual Studio 2022 Build Tools（MSVC + Windows SDK）
- [Node.js](https://nodejs.org/) 20+ 与 npm
- Microsoft Edge WebView2 Runtime（Windows 11 默认内置）

#### 构建桌面端与安装包

```powershell
# 构建前端与 Release 可执行文件（target\release\sharkbox-desktop.exe & bs-cli.exe）
.\scripts\build-desktop.ps1

# 构建 Tauri MSI + NSIS 安装包并生成校验文件到 dist-release\
.\scripts\build-installer.ps1

# 启动桌面端
.\scripts\run-desktop.ps1
```

#### 测试与 CLI 工具

```powershell
# 运行工作区全部单元测试
cargo test --workspace

# 扫描设备并检测官方服务冲突
cargo run -p bs-cli -- scan

# 实机只读查询（固件版本、档位预设、曲线、RGB、LCD 与心跳）
cargo run -p bs-cli -- info --listen-secs 3

# 实机安全读写回读并自动恢复全链路验证
cargo run -p bs-cli -- verify-live

# 启动无头后台引擎 + 本地 HTTP API（127.0.0.1:28920）
cargo run -p bs-cli -- serve

# 实时采集系统音频频谱并下发律动
cargo run -p bs-cli -- audio-sync --secs 30

# 检查 GitHub Releases 最新版本
cargo run -p bs-cli -- check-update
```

完整逆向帧格式、校验和说明（TX 与心跳累加和 vs RX `CRC-16/XMODEM` 低字节）与实机抓包记录请参阅 [crates/bs-protocol/PROTOCOL.md](./crates/bs-protocol/PROTOCOL.md)。

</details>

<details>
<summary><strong>本地 HTTP REST API</strong></summary>

运行 `sharkbox-desktop` 或 `bs-cli serve` 时，会在 `http://127.0.0.1:28920` 启动本地 Axum 服务（端口可在 `%APPDATA%\SharkBoxRS\config.json` 中修改）：

| 方法 | 路径 | 说明 |
| :--- | :--- | :--- |
| `GET` | `/api/status` | 设备状态、实时遥测、当前规则仲裁结果与切换记录 |
| `GET` | `/api/specs` | 本机静态硬件信息（系统、CPU、GPU、内存、磁盘） |
| `GET` / `PUT` | `/api/config` | 读取或原子保存配置（`%APPDATA%\SharkBoxRS\config.json`） |
| `GET` | `/api/processes` | 当前运行进程列表与前台窗口信息 |
| `GET` | `/api/game-dirs` | 自动检测到的 Steam / WeGame / Xbox / Games 目录通配符 |
| `POST` | `/api/simulate` | 无副作用模拟评估（Dry-Run） |
| `POST` | `/api/override` | 手动接管或恢复自动规则（`until_rule_change` / `minutes` / `permanent`） |
| `POST` | `/api/device/reconnect` | 触发扫描与重连 |
| `POST` | `/api/device/rgb` | 直接控制 RGB 开关与灯效 |
| `POST` | `/api/device/decorative-light` | 控制 BRB03 装饰灯带（`0x17`） |
| `POST` | `/api/device/gear-light` | 控制 BRB03 档位指示灯（`0x19`） |
| `POST` | `/api/device/lcd` | 直接控制 LCD 屏幕开关 |
| `POST` | `/api/device/lcd-layout` | 应用自定义 LCD 布局模板（`0xC2 SetLcdShowPos`） |
| `POST` | `/api/device/lcd-wallpaper` | 异步分片上传 `428×142` 自定义壁纸（`0xC4` / `0xA4:0xC6`） |
| `GET` | `/api/update/check` | 查询 GitHub Releases 最新版本与安装包下载链接 |
| `POST` | `/api/conflicts/stop` | 结束冲突的官方黑鲨进程 |

</details>

<details>
<summary><strong>项目结构</strong></summary>

```text
sharkbox-rs/
├── .github/
│   ├── assets/                 # README 界面预览截图
│   ├── ISSUE_TEMPLATE/         # Issue 表单模板与链接配置
│   ├── workflows/              # CI 构建测试与 Release 发布工作流
│   └── PULL_REQUEST_TEMPLATE.md
├── apps/
│   └── desktop/                # Tauri v2 + React 19 + TypeScript + Tailwind CSS v4 桌面端
├── crates/
│   ├── bs-protocol/            # 0xA5 帧编解码与 PROTOCOL.md 逆向协议规范
│   ├── bs-transport/           # WinRT BLE GATT、USB HID + 热插拔、冲突检测
│   ├── bs-telemetry/           # NVML、HWiNFO64、LHM HTTP、WASAPI FFT、电源与前台识别
│   ├── bs-engine/              # 温控曲线、优先级规则引擎、更新器、守护与 Axum API
│   └── bs-cli/                 # 命令行诊断工具、实机验证与无头守护
├── scripts/
│   ├── build-desktop.ps1       # 构建 Release 桌面端与 CLI 可执行文件
│   ├── build-installer.ps1     # 构建 Tauri MSI / NSIS 安装包与校验文件
│   └── run-desktop.ps1         # 启动桌面端
├── CHANGELOG.md                # 版本更新日志
├── CONTRIBUTING.md             # 贡献指南
└── rust-toolchain.toml         # 固定 Rust 工具链版本
```

</details>

---

## 免责声明与开源协议

SharkBox RS 为**独立社区开源项目**，与黑鲨（Black Shark）官方无任何隶属、授权或赞助关系。使用风险自负；软件常规界面已刻意排除恢复出厂设置与进入 Bootloader 等破坏性固件指令。

- 更新日志：[CHANGELOG.md](./CHANGELOG.md)
- 参与贡献：[CONTRIBUTING.md](./CONTRIBUTING.md)
- 开源协议：[MIT License](./LICENSE)
