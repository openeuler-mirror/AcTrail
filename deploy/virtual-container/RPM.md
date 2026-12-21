# Kata 部署工具的 RPM 接入

本仓库提供 [install-tools.py](install-tools.py) 和所需的脚本、模块、模板。RPM 维护者把下列片段合入现有 AcTrail spec。安装后如何生成部署包，见[中文手册](../../docs/zh/guide/deploy_guide/virtual_container.md)和[英文手册](../../docs/en/guide/deploy_guide/virtual_container.md)。

## 接入 spec

以 openEuler 24.03 的目录布局为例，`%{_libexecdir}` 为 `/usr/libexec`。构建和部署主机都需要 Python 3，建议使用发行版的 Python 3.11。以下命令从源码根目录运行。

```spec
# 并入现有依赖，已有的项可省略
BuildRequires: python3
Requires: python3 bash coreutils findutils binutils gawk grep sed

# 追加到现有 %install
DESTDIR="%{buildroot}" /usr/bin/python3 deploy/virtual-container/install-tools.py

# 追加到现有 %check
test -x "%{buildroot}%{_libexecdir}/actrail/kata/host/cni-netns.sh"
/usr/bin/python3 -B "%{buildroot}%{_libexecdir}/actrail/kata/host/prepare-artifacts.py" --help >/dev/null

# 追加到现有 %files，父目录已归属本包时省略 %dir 那行
%dir %{_libexecdir}/actrail
%{_libexecdir}/actrail/kata
```

`DESTDIR` 指向临时安装根目录。例如设为 `/tmp/buildroot`，文件就写到 `/tmp/buildroot/usr/libexec/actrail/kata/`。用空的 buildroot 开始一次打包，避免残留旧文件。安装脚本拒绝空值、相对路径和根目录。安装后无需再设置该变量。

* 具体文件以安装脚本的 `EXECUTABLES`（0755）、`DATA` 与 `GUEST_PLUGIN`（0644）为准。仅安装 `host/`、`guest/`、`workload/` 和 `vsock-egress/` 中列出的内容。systemd 单元作为模板交付，按部署参数启用。
* 主包继续提供下表中的程序和运行库。若拆出 Kata 子包，子包应依赖同版本、同发行号和同架构的主包，工具文件只归一个包。
* 请勿在 `%install` 或 `%post` 中执行 `install-release.sh`、挂载磁盘、拉取镜像、启动服务或构建 Guest。保留用户已有的部署目录与链接，升级和卸载脚本均不清理 `/var/lib/actrail/kata/`。

## 文件与依赖清单

| 提供方 | 文件或命令 | 用途 |
| --- | --- | --- |
| AcTrail 主包 | `/usr/bin/actraild`、`/usr/bin/actrailctl`、`/usr/bin/actrailviewer` | Guest 服务与工具，客户端同时用于 workload |
| AcTrail 主包 | `/usr/bin/libactrail_tls_payload_probe_sync.so`、`/usr/bin/libactrail_tls_payload_probe_sync-musl.so` | glibc 和 musl 探针。部署工具可识别只有 glibc 探针的构建，支持 musl 时需同时提供第二个文件 |
| Kata 工具 | `/usr/libexec/actrail/kata/guest/otel-http/` 下的插件清单、配置模板和 schema | 打包时从源码的 `examples/plugins/builtin/otel-http/` 复制。不要链接到宿主运行配置，避免继承请求头及证书路径 |
| 部署宿主 | `util-linux`、`e2fsprogs`、`parted`、`systemd-udev`，可用的 loop 设备和挂载权限 | 注入和扩容镜像副本。程序的动态加载器与共享库需匹配目标架构 |
| 制作基础镜像的宿主 | `dnf`、`cpio`、`file`、`gzip`、`sfdisk`、`mkfs.ext4` 和配套 Kata initrd | 仅自行制作 openEuler Guest 时使用 |
| 业务网络 | `iproute`、`containernetworking-plugins` | `host/cni-netns.sh` 在宿主机创建和清理每个任务的网络命名空间 |
| 运行环境 | Kata 3.32、匹配的内核、VMM、virtiofsd、containerd 与 `ctr` | 后端、网络、可选 VSOCK 转发及 Collector 的配置见部署手册 |

## 交付检查

在临时目录检查安装结果，以下命令不需要虚拟化环境。

```bash
(
  set -eu
  buildroot=$(mktemp -d)
  trap 'rm -rf -- "$buildroot"' EXIT
  DESTDIR="$buildroot" python3 deploy/virtual-container/install-tools.py
  tools="$buildroot/usr/libexec/actrail/kata"
  python3 -B "$tools/host/prepare-artifacts.py" --help >/dev/null
  test -x "$tools/host/cni-netns.sh"
  test -x "$tools/guest/inject-image.sh"
  cmp examples/plugins/builtin/otel-http/otel-http.config.toml "$tools/guest/otel-http/otel-http.config.toml"
  test -x "$tools/workload/actrailctl.sh"
  find "$tools" -type f -printf '%m %p\n' | sort
)
```

构建 RPM 后用 `rpm -qpl "$RPM"` 核对归属。另在测试机按部署手册执行 `prepare-artifacts.py --activate`。源码版默认读取 `target/release/` 并使用 `local/kata/`，RPM 版默认读取 `/usr/bin/` 并使用 `/var/lib/actrail/kata/`。两者都由同一入口生成制品。

1. 检查 `current/<后端>-<network|vsock>` 指向的目录，顶层应只有 `guest.img`、`configuration-data.toml`、`workload-bundle/` 和 `manifest.json`。容器只读挂载该版本的 `workload-bundle/`。
2. 将相同命令中的 `--activate` 换成 `--check-only`，确认命中缓存且没有重建。
3. 修改 `--vcpus` 后先不加 `--activate` 或 `--check-only`，确认新包已准备，`current` 仍指向原包。再加 `--activate`，确认命中刚才的缓存且只有该后端和外送方式的链接更新。其他部署包应保留。
