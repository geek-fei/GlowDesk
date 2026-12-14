<img src="assets/GlowDesk.ico" width="80" alt="GlowDesk">

# GlowDesk · 浮光桌面

Windows x64 桌面图标格子与可选灵动岛。Rust + Win32，免安装。

程序已内嵌 16 至 256 像素的十档图标。EXE、系统托盘、窗口和灵动岛使用同一标志，无需单独下载 ICO。独立 ICO 可用于自定义快捷方式。

## 开始

从 [Releases](https://github.com/geek-fei/GlowDesk/releases) 下载 Windows EXE，放入固定目录，双击运行。程序未签名，请用 Get-FileHash 核对同一发布页的 SHA-256。升级时先退出旧进程，替换同名 EXE。新版仍为 v0.1.0，请以校验值区分。

启动后默认在主屏右侧显示应用与快捷方式、文件夹、桌面文件三个独立的半透明图标格子。最小化其他应用或左击通知区域的 GlowDesk 图标即可查看。格子不永久置顶。

| 操作 | 方法 |
| --- | --- |
| 打开文件 | 双击图标或名称。只打开可信项目 |
| 定位文件 | 右击图标，选择在资源管理器中定位 |
| 查看更多 | 格子内滚轮上下翻行 |
| 移动和缩放 | 拖动标题栏，拖动左右边缘、下边缘或底角调整大小 |
| 折叠 | 点击右上角箭头，或双击标题栏 |
| 刷新与隐藏 | 点击标题栏 •••，或右击格子。左击托盘重新显示全部 |
| 重置 | 右击托盘选择重置格子布局 |
| 开关 | 右击托盘分别设置启动时显示桌面格子、显示灵动岛、登录时自动启动 |
| 灵动岛 | 拖动 Logo移动，右击时钟可设置底部停靠、系统内存显示与 25 分钟专注 |
| 退出与卸载 | 先关闭登录自启，再从托盘退出，移除 EXE。可选清除下列偏好文件 |

程序在 %LOCALAPPDATA%\GlowDesk 下保存 preferences.txt 与 tile-0.txt 至 tile-2.txt。登录自启仅在用户勾选后写入 HKCU\Software\Microsoft\Windows\CurrentVersion\Run 的 GlowDesk 值。无后台服务。

## 范围

格子以虚拟视图显示个人和公共桌面的非隐藏、非系统顶层项目。显示期间每 5 秒检查变化。没有搜索框、整盘索引或上传。原文件及原桌面图标保留，可能同时看到两份入口。格子是独立窗口，不接管 Explorer，不支持拖入归档或文件夹映射。壁纸和原图标布局不变。主屏之外的布局在重启时限制回主屏。

## 编译与验证

Windows x64，Rust stable，推荐 MSVC 工具链。在仓库根目录执行：

    cargo test --locked
    cargo build --release --locked
    .\target\release\GlowDesk.exe

在交互式 Windows 桌面中运行 EXE 并传入 --smoke-test，可检查格子显隐、折叠、图标命中、托盘和灵动岛显示。测试约 3 秒自动退出。失败时在工作目录生成 smoke-error.log。

许可证 Apache-2.0。自动发布参见 .github/workflows/release.yml。
