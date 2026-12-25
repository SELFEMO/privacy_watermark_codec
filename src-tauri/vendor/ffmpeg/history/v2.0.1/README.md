# FFmpeg licenses and source · FFmpeg 许可与源码

[中文说明](#中文说明) · [English](#english) · [License notice / 许可声明](LICENSE.txt) · [GPLv3](licenses/GPL-3.0.txt) · [Dependencies / 依赖清单](distribution/dependencies.json)

## 中文说明

下表对应 Privacy Watermark Codec v2.0.1 使用的原始工具。选择与**应用程序**系统和架构一致的记录，按 `tools` 中的 SHA-256 核对文件。每个目标包含 `ffmpeg`、`ffprobe` 和 `ffplay`。这些工具声明的许可为 GPL-3.0-or-later。第三方组件各自的版权及许可见依赖清单和随包许可文件。

**完整对应源码尚未核实齐全。** 每条记录的 `correspondingSourceUrl` 是该构建完整源码的获取入口，空值表示目前没有已核实的地址。下表的 FFmpeg 提交只标识上游版本。完整材料还需要对应的修改、适用依赖及控制构建和安装的脚本。具体待办见各记录的 `pending`。

| 应用目标 / App target | 版本 / Version | 上游源码基线 / Upstream baseline | 原件比对 / Binary match |
| --- | --- | --- | --- |
| [Windows x64](distribution/windows_x64.json) | n8.1.2-3-gdba917bab5-20260629 | [dba917bab5](https://github.com/FFmpeg/FFmpeg/tree/dba917bab5cfd5d519271cddbc1e6d5142512413) | 待核实 / Unverified |
| [Windows ARM64](distribution/windows_arm64.json) | n8.1.2-3-gdba917bab5-20260629 | [dba917bab5](https://github.com/FFmpeg/FFmpeg/tree/dba917bab5cfd5d519271cddbc1e6d5142512413) | 待核实 / Unverified |
| [Linux x64](distribution/linux_x64.json) | n8.1.2-3-gdba917bab5-20260629 | [dba917bab5](https://github.com/FFmpeg/FFmpeg/tree/dba917bab5cfd5d519271cddbc1e6d5142512413) | 待核实 / Unverified |
| [Linux ARM64](distribution/linux_arm64.json) | n8.1.2-3-gdba917bab5-20260629 | [dba917bab5](https://github.com/FFmpeg/FFmpeg/tree/dba917bab5cfd5d519271cddbc1e6d5142512413) | 待核实 / Unverified |
| [macOS Intel](distribution/macos_x64.json) | 8.1.2-tessus | [n8.1.2](https://github.com/FFmpeg/FFmpeg/tree/38b88335f99e76ed89ff3c93f877fdefce736c13) | 3/3 匹配 / Matched |
| [macOS Apple 芯片](distribution/macos_arm64.json) | `8.1.1-https://www.martin-riedl.de` | [n8.1.1](https://github.com/FFmpeg/FFmpeg/tree/239f2c733de417201d7ad3b3b8b0d9b63285b2b1) | 3/3 匹配 / Matched |

安装包只附带当前目标的分发记录。完整表格见[在线索引](https://github.com/SELFEMO/privacy_watermark_codec/blob/main/src-tauri/vendor/ffmpeg/README.md)。Each installer contains its own target record. The [online index](https://github.com/SELFEMO/privacy_watermark_codec/blob/main/src-tauri/vendor/ffmpeg/README.md) lists all six.

### 来源和摘要

- **macOS**　两组工具分别与 [Evermeet 的 Intel 发行包](https://evermeet.cx/ffmpeg/info/8.1.2) 和 [Martin Riedl 的 ARM64 发行包](https://ffmpeg.martin-riedl.de/info/detail/macos/arm64/1778761665_8.1.1) 解压后的文件一致。Intel 版 `ffplay` 有独立的编译参数。对未签名副本补签时，运行清单的 `originalSha256` 保存原件摘要，`sha256` 保存签名后运行文件的摘要。
- **Windows 和 Linux**　[候选构建任务](https://github.com/FFmpeg-Builds/FFmpeg-Builds/actions/runs/28375780784)和[当时的构建脚本](https://github.com/FFmpeg-Builds/FFmpeg-Builds/tree/7a83528ea3431e9eca982a712bc3a7cd0789d5d0)与版本线索相符。历史发布 `autobuild-2026-06-29-14-25` 已下线，尚缺原始归档及可核对的摘要。相邻日期的构建可能使用不同源码。
- **本地核对**　“诊断”展示当前目标的工具、路径和摘要。开发时按需执行 `git lfs pull` 和 `npm run ffmpeg:manifest`。发行打包仅使用指定目标的已登记文件。若来源、对应源码或第三方许可仍待核实，严格检查会停止打包。开发模式仍可使用本机工具。

## English

Choose the record in the table matching the **app's target**. The v2.0.1 tools declare GPL-3.0-or-later. The [dependency inventory](distribution/dependencies.json) separates provider records and build clues from verified files. The accompanying notices apply to their respective components.

**Complete corresponding source is still pending for all six targets.** Each record reserves `correspondingSourceUrl` for a verified copy of the sources for that build, including applicable dependencies, changes, and build and installation scripts. A null value means that no such location has been verified. The linked upstream commits identify FFmpeg baselines only. See `pending` for open items.

- **macOS**　The three originals for each CPU matched the extracted [Evermeet Intel](https://evermeet.cx/ffmpeg/info/8.1.2) or [Martin Riedl ARM64](https://ffmpeg.martin-riedl.de/info/detail/macos/arm64/1778761665_8.1.1) binaries. Intel `ffplay` has its own configuration. If packaging signs an unsigned copy, `originalSha256` in the runtime manifest identifies the original and `sha256` identifies the signed file.
- **Windows and Linux**　The [candidate build](https://github.com/FFmpeg-Builds/FFmpeg-Builds/actions/runs/28375780784) and [build scripts](https://github.com/FFmpeg-Builds/FFmpeg-Builds/tree/7a83528ea3431e9eca982a712bc3a7cd0789d5d0) match the version clues. The historical release `autobuild-2026-06-29-14-25` is unavailable. Its archive digests and the original binary match remain unverified.
- **Local checks**　Diagnostics shows paths and digests. Use `git lfs pull` and `npm run ffmpeg:manifest` for development. The packaging scripts accept only registered target files and stop if distribution materials are incomplete. Local development can still use machine-provided tools.

## 许可文本来源 / License text sources

- [FFmpeg COPYING files](https://github.com/FFmpeg/FFmpeg/tree/dba917bab5cfd5d519271cddbc1e6d5142512413) · GPL-2.0, GPL-3.0, LGPL-2.1, LGPL-3.0
- [GNU Library GPL 2.0 via SPDX](https://github.com/spdx/license-list-data/blob/8ef412df51e71cd92dafdf837676973375627222/text/LGPL-2.0-only.txt) · [Apache 2.0](https://www.apache.org/licenses/LICENSE-2.0.txt) · [Mozilla Public License 2.0](https://www.mozilla.org/MPL/2.0/index.txt)
- [GCC Runtime Library Exception 3.1](https://www.gnu.org/licenses/gcc-exception-3.1.html) · [libvorbis 1.3.7](licenses/libvorbis-1.3.7.txt)
