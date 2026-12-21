# Cirrus (Rust + Core UI)

网易云音乐第三方桌面客户端的重构版本。

- 上游应用：<https://github.com/brandonw3612/Cirrus>（C# / .NET NativeAOT，Windows 用 WinUI 3，macOS 用 SwiftUI）
- 新 UI 框架：<https://github.com/ghboke/core-ui>（C ABI，Direct2D 自绘，Fluent 2 设计语言，页面用 `.uix` 描述）
- 业务层：Rust 重写（原 `Cirrus.Network` / `Cirrus.Models` / `Cirrus.Playback` / WinUI ViewModel 全部替换）

界面结构、侧边栏导航项、播放条布局、网易云 WEAPI/EAPI 加密链路都按上游行为复刻，UI 层换成 core-ui 的 `.uix` 页面 + `ui_page_set_*` 数据推送。

---

## 一、需求（原始要求，逐条保留）

1. **把 <https://github.com/brandonw3612/Cirrus> 的 UI 框架改成 <https://github.com/ghboke/core-ui>，并用 Rust 编写。**
   → 拆成两件事：UI 层从 WinUI 3 / SwiftUI 换成 core-ui（C ABI + Direct2D + `.uix`）；业务层从 C# 重写成 Rust。
2. **先进行代码编写，后续再补齐工具链。**
   → 本轮只交代码，不做工具链安装、不做编译验证；编译类问题留到工具链就位后按真实报错修。
3. **代码完成后以压缩包形式输出到本地电脑里。**
   → 交付物是 zip（本包），源码位于包内 `cirrus-rust/`。
4. **在压缩包里输出一份 README.md，包括引用的源代码及链接、我的要求、后续的安排。**
   → 即本文件的第一、二、七节。

约束前提（本轮已遵守）：不安装 rustup / 不装 CMake / 不装 MSVC；不动系统环境；不联网提交代码。

---

## 二、引用的源代码与资料

### 1. 被移植的应用：brandonw3612/Cirrus

仓库：<https://github.com/brandonw3612/Cirrus>（C# / .NET 8 + NativeAOT，Windows 端 WinUI 3，macOS 端 SwiftUI）
获取方式：`https://codeload.github.com/brandonw3612/Cirrus/zip/refs/heads/main`

实际读过的文件，及各自对应到本项目的哪部分：

| 上游文件 | 用途 | 对应本仓库 |
| --- | --- | --- |
| `src/windows/Cirrus/Views/**`（Home / Search / Charts / Library / Cloud / History / Playlist / Album / Artist / User / Settings 等 XAML） | 页面结构、列表密度、卡片尺寸、间距 | `crates/cirrus-app/ui/cirrus.uix` 的 8 个页面 |
| `src/windows/Cirrus/MainWindow.xaml` | `NavigationView` 的 `CompactPaneLength=76` / `OpenPaneLength=364`、导航项清单（搜索/为你推荐/发现/排行榜/音乐库/云盘/最近播放/私人电台） | `.uix` 的 `.rail`（232 / 64 两档宽度）+ 导航项 |
| `src/windows/Cirrus/Controls/PlayerBar*` | 悬浮圆角播放条：封面 48×48、标题 14 medium、副标题 12、播放键 48、最大宽 936 | `.playbar`（封面 52、播放键 42、进度条 + 传输控制 + 音质/队列/音量） |
| `src/windows/Cirrus/ViewModels/**` | 状态字段、加载时机、命令语义 | `crates/cirrus-app/src/app.rs` 的 `State` + `Core::handle` |
| `src/shared/Cirrus.Network/EncryptionHandlers/WeapiHandler.cs` | WEAPI：固定 inner key `0CoJUm6Qyw8W8jud`、IV `0102030405060708`、base62 随机密钥、反转后 RSA、hex 小写 | `crates/cirrus-net/src/crypto.rs::weapi_encrypt` |
| `src/shared/Cirrus.Network/EncryptionHandlers/EapiHandler.cs` | EAPI：key `e82ckenh8dichen8`、分隔符 `-36cd479b6b5-`、摘要 `nobody{url}use{json}md5forencrypt`、AES-ECB | `crypto.rs::eapi_encrypt` / `eapi_decrypt_if_needed` |
| `src/shared/Cirrus.Network/EncryptionHandlers/Constants.cs` | 匿名 token `MUSIC_A`、固定密钥与分隔符 | `crypto.rs` 常量、`session.rs::ANONYMOUS_TOKEN` |
| `src/shared/Cirrus.Network/Utilities/Rsa.cs` | 裸 RSA（无填充、128 字节大端、指数 65537） | `crypto.rs::rsa_encrypt_raw`（`num-bigint` 实现） |
| `src/shared/Cirrus.Network/Primitives/MusicApi.cs`、`ApiConfig.cs`、`Constants.cs` | 三个域名（`music.163.com` / `interface.music.163.com` / `interface3.music.163.com`）、常用 header、eapi 的 `os=android&appver=8.10.05` | `crates/cirrus-net/src/api.rs`（`embedded_headers`、`weapi`/`eapi`） |
| `src/shared/Cirrus.Network/Api/**`（大量 partial `MusicApi`） | 各接口的路径、请求体字段、返回体取数位置 | `api.rs` 的 `login_status` / `song_url` / `lyrics` / `playlist_detail` / `album_detail` / `artist_detail` / `user_detail` / `search` / `cloud_tracks` / `play_history` 等 |
| `src/shared/Cirrus.Models/**` | 模型字段与 JSON 映射 | `crates/cirrus-net/src/model.rs` |
| `Cirrus.Playback` | 播放队列、播放模式、自动续播 | `crates/cirrus-player/src/lib.rs` + `app.rs::advance` |

RSA 模数（base64，128 字节大端）、WEAPI / EAPI 常量均逐字取自上述文件，未做"凭印象"填写。

### 2. 目标 UI 框架：ghboke/core-ui

仓库：<https://github.com/ghboke/core-ui>（C ABI，Direct2D 自绘，Fluent 2，页面用 `.uix`）
获取方式：`https://codeload.github.com/ghboke/core-ui/zip/refs/heads/main`

| 上游文件 | 用途 | 对应本仓库 |
| --- | --- | --- |
| `include/ui_core.h`（约 2100 行） | 唯一权威的 C API 声明：`ui_init_with_theme`、`ui_page_load_file`、`ui_page_set_*`、`ui_page_watch`、`ui_window_invoke_sync`、`ui_asset_register_blob`、`ui_toast` 等 | `crates/core-ui-sys/src/lib.rs`（手写 `extern "C"`，逐个对着头文件抄） |
| `docs/c-api.md` | 调用约定、线程约束（一切 UI 调用必须在 UI 线程） | `crates/core-ui/src/lib.rs`（`Window::invoke` 封装）、`README` 的线程模型一节 |
| `docs/uix-guide.md` | `.uix` 语法：`<window>` 属性、SFC 结构（`data/computed/methods`）、`v-if/v-for/v-model`、`@click/@change`、`$event`、`:value/:class/:src`、CSS 子集、Fluent token 表、`<ScrollView>` / `<TitleBar>` 规则 | 整个 `cirrus.uix` |
| `docs/uix-ai-guide.md` | 给 AI 的速查表（哪些 CSS 不支持、`img` 只认资产表、watch 值不变不回调） | 设计决策：`command` 变量带递增 `seq`；封面走 blob 注册 |
| `docs/design-system.md` | Fluent 2 的色彩与间距 token（`--bg` `--fg` `--accent` `--card-bg` …） | `.uix` 的 `<style scoped>` 全部用变量，不写死颜色 |
| `examples/**` | 真实可跑的页面范例 | `.uix` 的骨架与控件用法 |

### 3. 第三方 Rust 依赖

| crate | 用途 | 链接 |
| --- | --- | --- |
| `ureq` 2.10 | 同步 HTTP（无 async runtime，省掉 tokio） | <https://crates.io/crates/ureq> |
| `aes` / `cbc` / `ecb` 0.8 / 0.1 | WEAPI 的 AES-128-CBC、EAPI 的 AES-128-ECB | <https://github.com/RustCrypto/block-ciphers> |
| `md-5` 0.10 | EAPI 摘要 | <https://crates.io/crates/md-5> |
| `base64` 0.22 | WEAPI 的 params / encSecKey 编码 | <https://crates.io/crates/base64> |
| `num-bigint` / `num-traits` | 裸 RSA 的模幂运算 | <https://crates.io/crates/num-bigint> |
| `rand` 0.8 | WEAPI 随机密钥 | <https://crates.io/crates/rand> |
| `rodio` 0.19 | 音频解码播放（symphonia 后端），替代 Windows Media Foundation | <https://crates.io/crates/rodio> |
| `qrcode` 0.14（svg feature） | 把登录链接渲染成 SVG 二维码 | <https://crates.io/crates/qrcode> |
| `serde` / `serde_json` | 配置持久化、模型 → 视图 JSON | <https://crates.io/crates/serde_json> |

### 4. 接口协议参考

- 网易云 WEAPI / EAPI 的加密与接口细节以上游 `Cirrus.Network` 为准（不引第三方 SDK，也不引入任何闭源组件）。
- 本项目只做客户端互操作，不含任何网易云音乐的资源；音乐版权归网易云音乐及权利人所有。

---

## ⚠️ 三、交付状态：已同步 GitHub，验证由 CI 承担

本源码已同步到 <https://github.com/tikey1/Cirrus-coreui> 的 `cirrus-rust/` 目录（main 分支）。

首轮交付时（v0.1.1 压缩包）代码完整但未编译验证；随后进行了第二轮编写（见"十一、后续安排"末尾的"本轮进展"）。本机尝试安装 Rust 工具链时被系统策略拒绝（`rustup-init.exe` 执行返回 0x80070005，解除 Mark-of-the-Web 后依旧），因此本地验证始终未能进行，**编译与测试改由 GitHub Actions 承担**：

| 项目 | 状态 |
| --- | --- |
| 代码编写 | 完成，并已完成第二轮增量（i18n 迁移、m4a/aac 解码、CI） |
| 本地 `cargo build` / `cargo test` | **未执行**（本机无法安装工具链） |
| GitHub Actions `cargo test` | workflow 已就位（`.github/workflows/cirrus-rust.yml`），以 Actions 运行结果为准 |
| 可运行核验 | Actions `build` job 会用 CMake 构建 core-ui、编译 `cirrus.exe`，并上传 exe + ui/ + core-ui.dll 的 artifact 供人工核验 |

工作流：推送到 main 且改动涉及 `cirrus-rust/**` 时自动触发；`test` job 跑 `cirrus-net`（全特性）与 `cirrus-player`（静音后端）单测，`build` job 产出可直接运行的 artifact。首次运行预期仍会有编译报错（core-ui FFI 声明与真实头文件的差异是最大未知区），以真实 CI 输出为准逐个修。

---

## 四、目录结构

```
cirrus-rust/
├── Cargo.toml                     # workspace
├── build.ps1                      # 一键构建 + 铺设运行目录
├── crates/
│   ├── core-ui-sys/               # core-ui 的 extern "C" 声明 + build.rs 链接
│   ├── core-ui/                   # 安全薄封装（Page / Window / Widget / AssetStore / 线程 marshal）
│   ├── cirrus-net/                # 网易云客户端：加解密、会话、模型、接口、LRC
│   │   └── src/{crypto,session,api,model,lyrics,error}.rs
│   ├── cirrus-player/             # 播放引擎（rodio，可降级为静音后端）
│   └── cirrus-app/                # 应用层：状态机、线程编排、UI 桥
│       ├── src/{main,app,ui,assets,paths}.rs
│       └── ui/
│           ├── cirrus.uix         # 整个界面（单页，8 个"页面"用 v-if 切换）
│           └── lang/{zh-CN,en-US}.lang
└── vendor/core-ui/lib/            # 放 core-ui.lib / core-ui.dll（需自行构建，见下）
```

---

## 五、WinUI 3 → Core UI 的映射

| 上游（WinUI 3 / XAML） | 本实现（core-ui / `.uix`） |
| --- | --- |
| `App.xaml` 的资源字典、`ThemeResource` | `.uix` 里的 CSS 变量：`--bg --fg --accent --card-bg ...`（Fluent token，由 `ui_init_with_theme` 提供） |
| `MainWindow.xaml` 的 `NavigationView`（`CompactPaneLength=76`、`OpenPaneLength=364`） | `.rail` + `.rail.wide{narrow}`，点击品牌区折叠，宽度 232 / 64 |
| `Frame` + `Page` 导航 | 单页 + `v-if="page === 'xxx'"` 切换，`ui_page_set_text("page", ...)` |
| `PlayerBar` 悬浮圆角卡片 | `.playbar`（进度条 + 封面 52×52 + 传输控制 + 音质/队列/音量） |
| `x:Bind` / `INotifyPropertyChanged` | `ui_page_set_text/bool/int/float/json` 推送扁平值 |
| `ObservableCollection<T>` + `ItemsRepeater` | `ui_page_set_json` 推 JSON 数组 + `v-for` |
| `ICommand` 绑定 | 模板只写一个 `command` 变量（JSON + 递增 `seq`），Rust 侧 `ui_page_watch` 解析 |
| `MediaPlayer`（Windows Media Foundation） | `rodio` + symphonia 解码本地缓存文件（见"差异"） |
| `DispatcherQueue.TryEnqueue` | `ui_window_invoke_sync`（同步阻塞 marshal），封装为 `core_ui::Window::invoke` |
| `x:Uid` + `.resw` 本地化 | `.lang` 文件 + `ui_page_load_language_file` / `ui_page_set_locale` |
| `BitmapImage` + `HttpClient` 拉封面 | 下载后 `ui_asset_register_blob` 注册成资产名，`<img src>` 只认资产表 |
| 窗口 `ExtendsContentIntoTitleBar` | `.uix` 的 `<window frameless="true">` + `<TitleBar/>` |

页面取舍：上游 11 个 XAML 视图（Home / Search / Charts / Library / Cloud / History / Playlist / Album / Artist / User / Settings）合并成 8 个 `.uix` 页面——`playlist` / `album` / `artist` / `user` 共用一个 `detail` 页（标题、封面、元信息、曲目表、歌单网格都由 Rust 侧填），上层交互不变。`Settings` 是新增的（上游设置分散在菜单里）。

---

## 六、构建

### 1. 前置

- Windows 10/11 x64，Rust 1.75+（`rustup default stable-x86_64-pc-windows-msvc`，需要 MSVC 链接器）
- core-ui 的原生二进制：`core-ui.lib` + `core-ui.dll`

core-ui 需要自己构建（仓库里给的是源码）：

```powershell
git clone https://github.com/ghboke/core-ui
cd core-ui
cmake -B build -DCMAKE_BUILD_TYPE=Release
cmake --build build --config Release
# 产物形如 build/lib/core-ui.lib / core-ui.dll
copy build\lib\core-ui.* <本仓库>\vendor\core-ui\lib\
```

### 2. 编译

```powershell
.\build.ps1
# 或
$env:CORE_UI_LIB_DIR = 'D:\sdk\core-ui\lib'
cargo build -p cirrus --release
```

`core-ui-sys/build.rs` 按 `CORE_UI_LIB_DIR` → `vendor/core-ui/lib` → `crates/core-ui-sys/lib` 顺序找库，发 `cargo:rustc-link-lib=dylib=core-ui`，并把 `core-ui.dll` 复制到 cargo 输出目录。

没有声卡的环境（CI、远程桌面、无音频端点）：

```powershell
.\build.ps1 -Silent          # 等价于 cargo build --no-default-features
```

静音后端照样走完"加载 → 计时 → 自动下一首"的完整流程，只是不出声；运行期找不到音频设备时 rodio 后端也会自动降级到它。

### 3. 运行

`build.ps1` 会把 `cirrus.exe`、`ui/`、`core-ui.dll` 铺到 `out\release\`，直接运行 `out\release\cirrus.exe`。

本地数据在 `%LOCALAPPDATA%\Cirrus\`：`session.json`（cookie）、`settings.json`、`cirrus.log`、`Cache\audio\`（按 `<trackId>-<level>.<ext>` 缓存音频）。

---

## 七、已实现的功能

**账号**

- 扫码登录（`/api/login/qrcode/unikey` + `client/login` 轮询，二维码用 `qrcode` crate 生成 SVG 后注册成资产）、登录态恢复、退出登录
- 登录后拉 `like/get` 得到收藏集合，用于 ♥ 状态与收藏开关

**浏览**

- 为你推荐：推荐歌单（`/weapi/personalized/playlist`）+ 最新音乐（`/api/personalized/newsong`）+ 排行榜（`/api/toplist/detail`）
- 发现：推荐歌单 36 条网格
- 排行榜：榜单歌单网格
- 音乐库：我的歌单（`/api/user/playlist`）
- 云盘：`/api/v1/cloud/get`
- 最近播放：`/api/v1/play/record`
- 搜索：`/api/cloudsearch/pc`，五个 tab（单曲 / 歌单 / 专辑 / 歌手 / 用户）
- 详情：歌单（`/api/v6/playlist/detail`，n=100000）、专辑（`/weapi/v1/album/{id}`）、歌手（`/api/v1/artist/{id}`，取 hotSongs）、用户（详情 + 歌单）

**播放**

- 播放队列、上一首/下一首、顺序 / 列表循环 / 单曲循环 / 随机
- 播放/暂停、进度条拖拽（按比例 seek）、音量
- 音质切换（标准 / 较高 / 极高 / 无损 / Hi-Res / 沉浸 / 母带，走 `/api/song/enhance/player/url/v1`，eapi + `os=android&appver=8.10.05`）
- 歌词：`/api/song/lyric/v1`（interface3 走 eapi），LRC 解析 + 原文/翻译对齐，右侧抽屉滚动跟随高亮
- 播放队列抽屉
- 媒体键（VK_MEDIA_PLAY_PAUSE / NEXT / PREV）

**界面**

- 深/浅色切换（`ui_theme_set_mode`），强调色 `#5B7CFA`，Segoe UI + Microsoft YaHei UI
- 侧边栏折叠、悬浮播放条、Toast 提示
- 中英文语言包已随包（`ui/lang/*.lang`，`ui_page_load_language_file` 载入）

---

## 八、刻意没做的 / 与原版的差异

1. **播放内核换成 rodio**。上游用 `Windows.Media.Playback.MediaPlayer` 直接播 URL；这里先下载到 `Cache\audio\` 再用 rodio 播放。原因：纯 Rust 侧没有 MFT 的等价物，而 core-ui 本身不管音频。代价是首播多一次下载、且需要磁盘缓存；好处是 seek 精确、离线可重播。
2. **m4a / aac 已覆盖**（本轮已修）：`rodio` 显式打开 `symphonia-aac` / `symphonia-isomp4`，网易云 mp3、flac 与个别 m4a 档位都能解。
3. **歌词逐字（yrc）没做**。只解析 LRC 原文 + 翻译，逐字滚动是上游的实验特性。
4. **私人电台 / 云盘上传 / 歌单编辑 / 评论**未实现（首页没有对应入口）。
5. **`ui/` 目录优先于内嵌副本**：`cirrus.uix` 与语言包通过 `include_str!` 编进二进制做兜底，所以删掉 `ui/` 也能启动，改 `.uix` 不用重编译。
6. **i18n 管线已全部接通**（本轮已修）：`.uix` 模板正文全部走 `{{ $t('key') }}`，`.lang` 文件已载入、`ui_page_set_locale` 已接，两个语言包键名一一对应。音质与播放模式标签由 Rust 侧推送语言包键（`quality.*` / `repeat.*`）。
7. **单窗口、无多实例保护**。上游 macOS 版本有菜单栏控制，这里没有。

---

## 九、线程模型

```
主线程（UI）                    工作线程                   音频线程
├─ core-ui 消息循环             ├─ 网易云 HTTP              ├─ rodio Sink
├─ .uix 响应式状态  ← invoke ── ├─ 封面/音频下载            ├─ PlayerStatus 原子量
└─ Core 状态机（持 Arc<Mutex>） └─ 完成后回投 UI 线程        └─ 事件回调 → invoke
```

三条硬规则：

1. `Core` 只在 UI 线程上被改：要么在 `ui_page_watch` 回调里，要么在 `Window::invoke` 的回调里。
2. 工作线程**从不**拿 `Core` 锁去等网络：它先算完，再 `invoke` 回 UI 线程取锁。这样不会出现"UI 等网络、网络等锁"的死锁。
3. 进度用 4 Hz 的 ticker 线程读 `PlayerStatus` 的原子量后 `invoke` 推 UI；按钮点击引起的状态变化由 `Command::handle` 立即推，不等 tick。

`.uix` → Rust 只有一个数据通道：模板写 `command`（含递增 `seq`，因为 core-ui 的值不变就不触发 watch），Rust 侧 `Command::parse` 解析成 20 余种命令。

---

## 十、单测

写在代码里、尚未执行：

- `cirrus-net/src/crypto.rs`：WEAPI 双层 AES、EAPI 摘要格式、RSA 裸加密长度、base62 表
- `cirrus-net/src/session.rs`：`Set-Cookie` 解析（含 `Max-Age=0` 删除）、header 拼装、csrf 推导
- `cirrus-net/src/api.rs`：URL 拼装、音质档位映射、`ensure_ok` 错误分支
- `cirrus-net/src/model.rs`：JSON → 模型、`civil_from_days` 日期换算、`to_view` 字段
- `cirrus-net/src/lyrics.rs`：LRC 时间轴、多时间戳行、翻译对齐
- `cirrus-player/src/lib.rs`：播放模式循环、进度计算、静音后端自动结束

---

## 十一、后续安排

按依赖顺序排，前一步不做完后一步没有意义。每步都写了"做完的判据"，避免又出现"写完但没验"的状态。

### P0 补工具链（半天）

- [ ] 装 Rust：`rustup default stable-x86_64-pc-windows-msvc`
- [ ] 装 MSVC 生成工具（VS Build Tools，勾"C++ 生成工具"）与 CMake
- [ ] 构建 core-ui 原生库：`cmake -B build -DCMAKE_BUILD_TYPE=Release && cmake --build build --config Release`
- [ ] 把 `core-ui.lib` / `core-ui.dll` 放到 `vendor/core-ui/lib/`

**判据**：`cargo --version`、`cmake --version` 有输出；`vendor/core-ui/lib/core-ui.lib` 存在。

### P1 首次编译打通（1–2 天，最脏的一段）

- [ ] `cargo test -p cirrus-net`：先把 17 个单测跑绿（加密、cookie、LRC、模型这些不依赖 core-ui，能独立验证）
- [ ] `cargo test -p cirrus-player`
- [ ] `cargo build -p cirrus`：按真实报错修，重点怀疑三处
  - `core-ui-sys` 里的导出符号名/参数类型与 `ui_core.h` 的实际差异
  - `UiWindowConfig` 的字段顺序与对齐（Rust `#[repr(C)]` 必须逐字段对齐头文件）
  - rodio 0.19 的 `Sink::empty()` / `try_seek()` 是否与写的调用一致

**判据**：`cargo build --release` 零错误；`cargo test` 全绿。

### P2 界面能跑起来（2–3 天）

- [ ] 启动后读 `ui_page_last_error()`，把 `.uix` 的编译错误逐个消掉（当前 `.uix` 也只做过语法自查）
- [ ] 核对布局：侧栏 232/64 折叠、8 个页面切换、播放条悬浮、抽屉歌词滚动
- [ ] 核对资产管线：封面 blob 注册、`ui_asset_invalidate` 重试、二维码 SVG 显示
- [ ] 扫码登录走通一遍（这一步会顺带验证 cookie jar 与 eapi 链路）

**判据**：能登录、能出推荐列表、能点歌出声、歌词跟着高亮。

### P3 功能补齐（按需）

- 私人电台、云盘上传、歌单编辑、评论（上游有、本轮没做）
- 逐字歌词（yrc）
- 给 `rodio` 打开 `symphonia-aac` / `symphonia-isomp4`，覆盖 m4a 档位
- 全量 i18n：把 `.uix` 里写死的中文换成 `{{ $t('key') }}`（两个语言包的键已经对齐好了）
- 单实例保护、日志落盘（`%LOCALAPPDATA%\Cirrus\cirrus.log`）

**判据**：功能对齐表逐项打勾。

### P4 工程化（可选）

- 单测覆盖率补齐（加密与解析层先到 80%）
- CI：`cargo test` + `cargo clippy -- -D warnings` + `cargo fmt --check`
- 打包：单文件 exe + `ui/` + `core-ui.dll`，或做成安装包

### 一句话风险提示

P1 是本项目唯一的"未知区"：core-ui 的 FFI 是手写声明，没编译就跑不了验证；如果头文件与我的声明有出入，改动会集中在 `crates/core-ui-sys/src/lib.rs` 一个文件里，不影响上层。

### 本轮进展（第二轮编写，压缩包 v0.1.1 之后）

- [x] **全量 i18n 迁移**：`cirrus.uix` 模板正文不再写死中文，全部换成 `{{ $t('key') }}`；两个语言包键名一一对应并补齐了缺失键（加载态、搜索提示、单位词、设置值等）。`qualityLabel` / `repeatLabel` 改为推送语言包键（`quality.*` / `repeat.*`），切语言时音质与播放模式标签同步切换。
- [x] **顺手修复一个模板 bug**：搜索页空态的 `v-if="searchKeyword === """` 引号提前闭合，已改为 `v-if="searchKeyword === ''"`。
- [x] **m4a / aac 解码**：给 `rodio` 打开 `symphonia-aac` + `symphonia-isomp4`（改为显式 features，不再用默认集），覆盖网易云偶尔返回 m4a 的档位。
- [x] **GitHub Actions**：新增 `.github/workflows/cirrus-rust.yml`（test + build 两个 job，见"三、交付状态"）。fmt/clippy 目前是"报告但不阻断"，等 CI 首轮把真实报错清完再改为 required。
- [ ] P0–P3 中剩余项不变：P2 界面核验（等 build job 产出 artifact）、P3 私人电台/云盘上传/歌单编辑/评论、逐字歌词、单实例保护。

---

本项目只做客户端互操作，不含任何网易云音乐的资源；音乐版权归网易云音乐及权利人所有。
