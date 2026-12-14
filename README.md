# GlowDesk · 浮光桌面

轻量的 Windows 桌面分类启动器，用 Rust 与 Win32 编写。顶部悬浮条提供时钟、文件分类和 25 分钟专注计时。

## 下载和使用

从 [Releases](https://github.com/geek-fei/GlowDesk/releases) 下载 Windows x64 EXE，放进固定目录，双击启动。无需安装 Rust 或管理员权限。首版未做代码签名，可用 PowerShell 的 Get-FileHash 核对 SHA-256。

- 点击时钟或菜单图标，按类型浏览当前用户和公共桌面。选择文件将使用系统默认操作打开，请只打开可信项目。
- 拖动左侧星标移动悬浮条，点击菜单中的「恢复顶部居中」复位。
- 点击「开始专注」切换到倒计时，再次打开菜单可提前结束。计时结束会弹出提醒。
- 勾选「登录时自动启动」后，程序写入当前用户 HKCU\Software\Microsoft\Windows\CurrentVersion\Run 下的 GlowDesk 值。默认关闭。移动程序之前先取消勾选，再在新位置启动并重新开启。
- 停止时点菜单「退出浮光桌面」。卸载前先取消自启，然后退出并删除 EXE。

## v0.1.0 的边界

分类是打开菜单时即时生成的虚拟视图，按扩展名识别，不递归、不移动文件、不重排图标、不修改壁纸。隐藏项、系统文件和回收站等虚拟图标不列出。磁盘慢或重定向桌面可能影响菜单打开速度。自启由 Windows 调度，不保证先于桌面出现。

悬浮条默认置顶，可能遮挡其他窗口，可拖至空闲区域。位置和专注状态不跨进程保存。当前没有桌面分区框、自动全屏避让或媒体控制。

## 本地构建

Windows x64，Rust stable，推荐 MSVC 工具链和 Visual Studio C++ Build Tools。
在仓库根目录运行：

    cargo test --locked
    cargo build --release --locked
    .\target\release\GlowDesk.exe

传入 --smoke-test 会在约 3 秒后自动退出。测试只对临时文件夹中的样本进行读写。

## 发布

推送与 Cargo.toml 版本一致的 vX.Y.Z 标签。GitHub Actions 在 Windows 上测试、构建并发布版本化的 EXE、源码 ZIP 与 SHA256SUMS。源码包含 Cargo.lock，构建依赖由 Cargo 下载。

Apache-2.0，详见 LICENSE。
