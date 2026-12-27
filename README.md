<div align="center">

<img src="apps/desktop/src-tauri/icons/128x128.png" width="88" alt="SharkBox RS Logo" />

<h1>SharkBox RS</h1>

<p><strong>轻量、零后台服务的开源智能散热器控制中心</strong><br />支持多品牌散热器自动识别、原版档位同步与自定义、拖拽温控曲线、按程序自动调速、RGB 音频律动与自定义 LCD 壁纸</p>

<p>
  <a href="https://github.com/NexusNeo9527/sharkbox-rs/releases/latest"><img src="https://img.shields.io/github/v/release/NexusNeo9527/sharkbox-rs?style=flat-square&color=12b886&label=Release" alt="Latest Release" /></a>
  <a href="https://github.com/NexusNeo9527/sharkbox-rs/releases"><img src="https://img.shields.io/github/downloads/NexusNeo9527/sharkbox-rs/total?style=flat-square&color=228be6&label=Downloads" alt="Downloads" /></a>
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
  <a href="#支持硬件">支持硬件</a> ·
  <a href="#常见问题">常见问题</a>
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

前往 [**GitHub Releases 最新版本**](https://github.com/NexusNeo9527/sharkbox-rs/releases/latest) 选择适合你的安装包：

| 包类型 | 文件示例 | 适用场景 |
| :--- | :--- | :--- |
| **NSIS 安装包（推荐）** | `SharkBox.RS_*_x64-setup.exe` | 双语向导安装，自动创建快捷方式与卸载入口 |
| **MSI 安装包** | `SharkBox.RS_*_x64_en-US.msi` | 标准 Windows 安装包，适合部署或静默安装 |
| **绿色便携单文件** | `sharkbox-desktop.exe` | 下载即用，无需安装 |
| **校验文件** | `SHA256SUMS.txt` | 用于核对安装包完整性 |

### 三步上手

1. **退出官方软件**：首次使用蓝牙连接前，先退出黑鲨装备箱（或在应用顶部提示栏点击**释放占用并重连**）。
2. **连接散热器**：插上 USB 数据线或打开蓝牙，SharkBox RS 会自动发现并直连设备；也可在「系统设置 → 扫描周边散热器」切换设备。
3. **按需配置**：在「程序规则」设置平时插电默认档位（如固定 2 档），绑定游戏规则自动拉高档位，或自定义温控曲线与 LCD 壁纸。

---

## 为什么选择 SharkBox RS

| 对比维度 | 官方黑鲨装备箱 | SharkBox RS |
| :--- | :--- | :--- |
| 安装体积 | **约 731 MB**（含 Qt5 WebEngine、日志与辅助组件） | **约 16 MB** 单可执行文件 |
| 程序架构 | 32 位主程序 + 64 位蓝牙代理 + .NET 组件 | 纯 64 位原生应用 |
| 常驻后台服务 | 3 个系统服务 | **0 个额外后台服务**（单实例托盘应用） |
| 后台挂机内存 | 通常 150+ MB | **约 ~20 MB**（关窗进托盘与静默启动自动销毁 WebView2 进程，仅保留纯 Rust 后端） |
| 温度读取方式 | 周期性拉起 `powershell.exe` 子进程 | 原生读取 `NVML` / `Lenovo WMI` / `HWiNFO64` / `ACPI` |
| 散热器兼容性 | 仅黑鲨指定型号 | 支持多品牌散热器自动识别与扩展 |
| 档位转速 | 固定不可改 | 自动同步原厂档位 + 按品牌预设 + 支持自定义 |
| 温控策略 | 固定预设档位 | 可视化拖拽曲线（滞回防抖 + 升降速斜率限制） |
| 按程序自动调速 | 不支持 | 全局默认策略 + 优先级规则引擎 + 进程/游戏库选择器 |
| 外观与语言 | 单一深色皮肤 | 精密硬件仪表双主题（深色碳黑 / 浅色阳极银），侧边栏一键切换主题与中/英文 |

---

## 核心功能

### 多品牌散热器连接与扩展
- **自动识别散热器**：自动发现已接入的 USB HID 与蓝牙智能散热器，避免无关外设干扰。
- **可扩展品牌支持**：内置黑鲨（BRB02 / BRB03）与杰理 `AE30` 通用兼容驱动；发现尚未适配的其他品牌智能散热器时，可一键**复制设备指纹**反馈适配。
- **USB / 蓝牙双模热切换**：插拔 USB 线缆时自动无缝切换，并记住上次连接的散热器。
- **能力自适应界面**：仪表盘量程、档位数量与灯效/屏幕控制会根据所连散热器的实际能力自动调整。

### 原版档位读取与自由自定义
- **自动同步原厂档位**：连接设备后自动读取固件内置的 1~4 档转速，与原版工具箱保持一致，也可随时一键**「同步原版档位」**。
- **分品牌默认表**：为黑鲨、飞智、雷蛇、红魔、Llano、IETS、MEMO 与通用杰理分别预设默认转速与量程，未知型号自动使用通用默认值。
- **按设备独立自定义**：在「概览 → 自定义档位」或「温控曲线」页面随时微调每一档转速，并支持一键恢复默认。

### 智能温控与程序规则
- **全局默认策略（插电 / 电池）**：在「程序规则」顶部可直接将插电默认设为固定 **2 档**（或任意档位、曲线、自定义 RPM、停转），无规则命中时稳稳运行不乱跳。
- **可视化拖拽温控曲线**：在图表中拖动控制节点（支持预设模板、键盘微调与 JSON 导入导出分享），实时显示当前工况交叉点，支持 `CPU`、`GPU`、较高值与加权混合温度源，内置滞回防抖与升降速斜率限制。
- **按程序自动调速**：编辑规则时可直接**「浏览文件」**选择 `.exe`、**「浏览文件夹」**添加目录、**「选择运行进程」**或**「选择游戏库」**（自动忽略壁纸软件等后台工具，避免误触发），支持规则搜索筛选与 JSON 导入导出分享，`进程运行中`、`前台`、`全屏独占`、电源条件、时间段、防抖延迟与退出余热保持。
- **夜间静音定时卡片**：一键开启跨午夜限速与自动关灯，避免夜间打游戏吵到他人。
- **温度历史回看与会话报告**：内置 30 分钟 CPU/GPU/RPM 曲线回看与自动/手动会话记录，可勾选两条记录并排对比压温效果。
- **规则联动 RGB & 模拟测试**：进入规则自动切换灯效，退出自动恢复；提供实时仲裁追踪与无副作用模拟器。

### RGB 灯效、音频律动与 LCD 屏幕
- **多样灯效控制**：7 种灯效模式、预设色板与自定义取色、亮度与速度调节，配备随色联动且可呼吸的实时灯带预览条，支持 BRB03 装饰灯带与档位指示灯。
- **系统音频律动**：实时跟随系统声音频率与音量律动。
- **自定义 LCD 布局与壁纸**：双层边框哑光 OLED/LCD 实时预览，自由调整屏幕监控项布局，内置 `428×142` 可视化裁剪器一键上传自定义壁纸。

### 日常体验细节
- **精密硬件仪表界面与快捷控制**：深色碳黑 / 浅色阳极银双主题，侧边栏一键切换主题与语言，顶栏胶囊实时聚合 CPU/GPU 温度与转速，并完整支持键盘导航与减弱动态效果（`prefers-reduced-motion`）。
- **桌面悬浮迷你窗**：置顶小窗实时显示温度与转速，支持鼠标滚轮直接切档。
- **切档提示与轻柔提示音**：规则命中或切档时弹出轻量提醒，可选开启升降档提示音。
- **按需重建窗口 & 单实例防多开**：首次打开居中显示；关窗进托盘或关闭悬浮窗时直接销毁 WebView2（`msedgewebview2.exe` 进程随之退出，仅留纯 Rust 托盘后端），再次点击托盘或重复双击时按需重建并恢复上次窗口位置与尺寸。
- **全局快捷键**：`Ctrl+Alt+0` 自动模式、`Ctrl+Alt+1~4` 快速切换 1~4 档（可在设置中开关）。
- **休眠停转与唤醒重连**：系统休眠前可选自动停转风扇，唤醒后立即重连设备。
- **零窗口静默自启 & 动态托盘**：开机静默启动时不创建任何 WebView2 窗口（挂机内存约 ~20 MB），托盘菜单实时同步语言、档位转速与当前激活状态（`●` 指示）；支持一键以管理员身份重启以解锁原生 CPU 温度读取。

---

## 支持硬件

| 设备型号 | 连接方式 | 当前状态 |
| :--- | :--- | :--- |
| **BS BRB02 Cooler Pro** | 蓝牙 BLE / USB 有线 | ✅ 已实机验证（调速 / 测速 / 原厂档位同步 / RGB / LCD） |
| **BS BRB03 Cooler** | 蓝牙 BLE / USB 有线 | 🟡 已支持识别、调速、装饰灯带与档位灯 |
| **通用杰理 `AE30` 蓝牙散热器** | 蓝牙 BLE | 🟡 兼容名称含散热标识的 `AE30` 协议散热器 |
| **其他品牌智能散热器**（飞智 / 雷蛇 / 红魔等） | USB HID / BLE | 🔍 可自动探测并导出设备指纹以便后续适配 |

> 注意：仅通过 5V USB 供电、不含数据通信芯片或蓝牙功能的普通散热底座不会被 Windows 系统识别，任何软件均无法控制。

---

## 常见问题

<details>
<summary><strong>如何让平时默认稳在 2 档、只有玩游戏才上 3 档，不来回跳动？</strong></summary>

1. 打开 **程序规则** → 顶部 **全局默认策略**，将 **插电默认 (AC)** 设为 **`2档 平衡`**。
2. 将游戏规则的触发时机设为 **`进程运行中`**（不要选「全屏独占」），动作设为 **`3档 强效`**，用 **「选择运行进程」** 或 **「选择游戏库」** 选中你的游戏即可。
3. 这样日常看全屏视频不会误升档，打游戏切桌面回消息也不会掉回 2 档。

</details>

<details>
<summary><strong>为什么连不上蓝牙？提示通道被占用怎么办？</strong></summary>

Windows 蓝牙同一时间只允许一个程序独占连接散热器。请先完全退出官方黑鲨装备箱；也可以直接点击界面顶部的冲突提示按钮 **「释放占用并重连」** 一键处理。

</details>

<details>
<summary><strong>CPU 温度没有显示怎么办？</strong></summary>

SharkBox RS 支持原生读取以下温度源：
1. **管理员模式原生 WMI**（如联想拯救者 `Lenovo WMI`，零第三方软件）：点击顶部提示或设置中的 **「以管理员身份重启」**。
2. **HWiNFO64**：在设置中开启「Shared Memory Support」。
3. **LibreHardwareMonitor**：开启内置 Remote Web Server（HTTP JSON 接口）。
4. 未开启以上工具时自动回退至 Windows 原生 `ACPI` 温区。

</details>

<details>
<summary><strong>为什么扫描不到我的其他牌子散热器？</strong></summary>

如果某款散热器扫描不到，通常是因为它属于**纯 5V USB 供电型**（没有数据通信芯片/蓝牙），Windows 系统本身看不到该设备。如果是带官方驱动/APP 的智能散热器，可在「系统设置 → 扫描周边散热器」后复制设备指纹并提交 Issue。

</details>

<details>
<summary><strong>Windows 弹出 SmartScreen「已保护你的电脑」警告？</strong></summary>

开源项目未购买商业代码签名证书，首次运行可能触发提示。确认文件来自本仓库 [GitHub Releases](https://github.com/NexusNeo9527/sharkbox-rs/releases/latest)（可配合 `SHA256SUMS.txt` 校验）后，点击「更多信息」→「仍要运行」即可。

</details>

<details>
<summary><strong>同时插着 USB 线和开着蓝牙会怎样？</strong></summary>

默认优先使用更稳定的 USB 有线连接；拔下 USB 线后自动无缝切回蓝牙，插回后自动切回 USB。

</details>

---

## 免责声明与开源协议

SharkBox RS 为**独立社区开源项目**，与黑鲨（Black Shark）及其他散热器厂商无任何隶属、授权或赞助关系。软件不包含恢复出厂设置或刷写固件等高风险操作，使用风险自负。

- 更新日志：[CHANGELOG.md](./CHANGELOG.md)
- 开源协议：[MIT License](./LICENSE)
